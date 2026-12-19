//! Watchers request a frame only on changes. Dropping a window cancels its own watchers.
use super::{Act, State};
use crate::{
    i18n,
    link::{self, Link},
    native::{Action, App},
    view,
};
#[cfg(target_os = "linux")]
use peersus_api::chord::Chord;
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::Duration,
};
use tokio::{sync::watch, task::JoinHandle};
use xen::{Rect, Redraw, Scene};

type Area = (i32, i32, i32, i32);
#[derive(Default)]
pub(super) struct Signals {
    tasks: Vec<JoinHandle<()>>,
    heartbeat: Option<peersus_diagnostics::incident::Heartbeat>,
    ended: Arc<AtomicBool>,
    area: Option<watch::Receiver<Area>>,
    reset: Option<mpsc::Receiver<Result<(), &'static str>>>,
    #[cfg(target_os = "linux")]
    chords: Option<tokio::sync::mpsc::Receiver<Chord>>,
}
impl Drop for Signals {
    fn drop(&mut self) {
        for task in &self.tasks {
            task.abort();
        }
    }
}
impl Signals {
    fn wake<T: Send + Sync + 'static>(
        &mut self,
        link: &Link,
        mut updates: watch::Receiver<T>,
        redraw: &Redraw,
    ) {
        let redraw = redraw.clone();
        self.tasks.push(link.executor().spawn(async move {
            while updates.changed().await.is_ok() {
                redraw.request();
            }
        }));
    }
}
impl State {
    /// Only a development window with an installed watchdog keeps a heartbeat. The tick
    /// belongs to the event loop, not an executor that could keep running if it froze.
    pub(super) fn diagnostic_beat(&mut self, scene: &mut Scene<Action>) {
        if !peersus_diagnostics::DEVELOPMENT
            || self.practice
            || peersus_diagnostics::incident::report_folder().is_none()
        {
            return;
        }
        if self.visible && self.focused {
            self.signals
                .heartbeat
                .get_or_insert_with(|| peersus_diagnostics::incident::watch("window-loop"))
                .tick();
            scene.request_frame_in(Duration::from_secs(1));
        } else {
            self.signals.heartbeat = None;
        }
    }
    pub(super) fn update_safe_area(&mut self, scene: &Scene<Action>, bounds: Rect) {
        let Some(area) = &self.signals.area else {
            return;
        };
        let scale = f64::from(scene.ui_scale * scene.system_scale);
        let screen = (
            (f64::from(bounds.w) * scale).round() as u32,
            (f64::from(bounds.h) * scale).round() as u32,
        );
        self.safe = view::SafeArea::from_physical(*area.borrow(), screen, scale);
    }
}
impl App {
    pub(in crate::native) fn mount_chrome(&mut self, redraw: Redraw) {
        let Some(session) = &self.session else {
            return;
        };
        let Ok(link) = &session.link else {
            return;
        };
        let signals = &mut self.chrome.signals;
        signals.wake(link, session.system_theme.clone(), &redraw);
        if let Some(front) = &session.front {
            front.tell(self.chrome.focused);
        }
        if let Some(activity) = session.platform.activity.clone() {
            signals.wake(link, activity, &redraw);
        }
        if let Some(area) = session.platform.safe_area.clone() {
            let updates = link::watch_safe_area(area, Duration::from_millis(250));
            signals.area = Some(updates.clone());
            signals.wake(link, updates, &redraw);
        }
        #[cfg(target_os = "linux")]
        if !link.read_only() {
            let (send, recv) = tokio::sync::mpsc::channel(16);
            signals.chords = Some(recv);
            signals.tasks.push(
                link.executor()
                    .spawn(outside(link.clone(), send, redraw.clone())),
            );
        }
        let mut updates = link.client().subscribe();
        let stale = self.stale.clone();
        let ended = signals.ended.clone();
        let owner = link.clone();
        signals.tasks.push(link.executor().spawn(async move {
            loop {
                let latest = updates.borrow_and_update().clone();
                i18n::follow(owner.client(), &latest.languages).await;
                stale.store(true, Ordering::Release);
                redraw.request();
                if updates.changed().await.is_err() {
                    break;
                }
            }
            #[cfg(all(unix, not(target_os = "android")))]
            if owner.client().snapshot().update.status
                == peersus_core::model::UpdateStatus::Restarting
            {
                owner.follow_restart().await;
            }
            #[cfg(not(target_os = "android"))]
            match owner.owner_ending().await {
                Some(true) => std::process::exit(0),
                Some(false) => owner.start_again_unasked(),
                None => {}
            }
            ended.store(true, Ordering::Release);
            redraw.request();
        }));
        if !link.read_only()
            && !link.client().snapshot().settings.tutorial_seen
            && std::env::var_os("PEERSUS_PAGE").is_none_or(|v| v.is_empty())
        {
            self.restart_tutorial();
        }
    }
    #[cfg(test)]
    pub(in crate::native) fn signal_owner_end(&self) {
        self.chrome.signals.ended.store(true, Ordering::Release);
    }

    pub(super) fn drain_signals(&mut self) {
        if self.chrome.signals.ended.load(Ordering::Acquire) {
            self.chrome.stopped = true;
            self.chrome.tour = None;
            self.chrome.menu = false;
            // Recovery replaces the whole window. No invisible dialog may
            // keep the keyboard or send a dismissal to the stopped owner.
            self.manage.owner_stopped();
            self.receive.owner_stopped();
        }
        if let Some(done) = &self.chrome.signals.reset {
            let outcome = match done.try_recv() {
                Ok(outcome) => Some(outcome),
                Err(mpsc::TryRecvError::Disconnected) => {
                    Some(Err("The identity could not be reset"))
                }
                Err(mpsc::TryRecvError::Empty) => None,
            };
            if let Some(result) = outcome {
                self.chrome.outcome = Some(result);
                self.chrome.busy = false;
                self.chrome.signals.reset = None;
            }
        }
        #[cfg(target_os = "linux")]
        while let Some(chord) = self
            .chrome
            .signals
            .chords
            .as_mut()
            .and_then(|inbox| inbox.try_recv().ok())
        {
            if self.chrome.tour.is_none() && !self.chrome.stopped && !self.chrome.shielded() {
                self.run_chord(chord);
            }
        }
    }
    pub(super) fn recovery(&mut self, act: Act) -> bool {
        if self.chrome.busy || (!self.chrome.stopped && self.view.is_some()) {
            return false;
        }
        #[cfg(not(target_os = "android"))]
        match act {
            Act::Restart => {
                link::start_afresh();
                self.chrome.outcome = Some(Err("Peersus could not be started again"));
            }
            Act::Confirm if self.chrome.identity && self.chrome.outcome != Some(Ok(())) => {
                self.chrome.sure = true
            }
            Act::Reset
                if self.chrome.identity
                    && self.chrome.sure
                    && self.chrome.outcome != Some(Ok(())) =>
            {
                let (done, result) = mpsc::channel();
                self.chrome.busy = true;
                self.chrome.signals.reset = Some(result);
                let redraw = self.redraw.clone();
                let started = std::thread::Builder::new()
                    .name("peersus-identity-reset".into())
                    .spawn(move || {
                        let outcome = peersus_app::instance::data_directory()
                            .ok_or("There is no data directory to look in")
                            .and_then(|folder| peersus_app::identity::reset(&folder));
                        let _ = done.send(outcome);
                        if let Some(redraw) = redraw {
                            redraw.request();
                        }
                    });
                if started.is_err() {
                    self.chrome.busy = false;
                    self.chrome.outcome = Some(Err("The identity could not be reset"));
                }
            }
            _ => return false,
        }
        #[cfg(target_os = "android")]
        let _ = act;
        !cfg!(target_os = "android")
    }
}

/// The portal remembers the bindings we asked for. Re-register only when that set changes.
#[cfg(target_os = "linux")]
async fn outside(link: Link, send: tokio::sync::mpsc::Sender<Chord>, redraw: Redraw) {
    use crate::outside_chords::Outside;
    let (heard, mut keys) = tokio::sync::mpsc::unbounded_channel();
    let mut snapshots = link.client().subscribe();
    let mut registered = None;
    let mut outside = None;
    loop {
        let current = snapshots.borrow_and_update().clone();
        let settings = &current.settings;
        if settings.bindings_outside && !settings.bindings.is_empty() {
            if registered.as_ref() != Some(&settings.bindings) {
                let rows = view::bind_rows(&view::View::of(&current));
                let lang = i18n::shown(&current.languages).language;
                let asked = settings
                    .bindings
                    .iter()
                    .map(|(key, target)| {
                        let words = rows.iter().find(|r| &r.target == target).map_or_else(
                            || key.to_string(),
                            |r| {
                                let label = match &r.from {
                                    Some(from) => format!("{from}: {}", r.label),
                                    None => i18n::translate(lang, &r.label).to_owned(),
                                };
                                if let Some(device) = &r.device {
                                    format!("{label} ({device})")
                                } else {
                                    label
                                }
                            },
                        );
                        (*key, words)
                    })
                    .collect();
                outside
                    .get_or_insert_with(|| Outside::start(heard.clone()))
                    .ask(asked);
                registered = Some(settings.bindings.clone());
            }
        } else {
            registered = None;
            outside = None;
        }
        tokio::select! {
            changed=snapshots.changed()=>if changed.is_err(){break;},
            key=keys.recv()=>{
                let Some(key)=key else{break;};
                if registered.as_ref().is_some_and(|bindings|bindings.contains_key(&key)) && send.try_send(key).is_ok(){redraw.request();}
            }
        }
    }
}
