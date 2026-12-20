//! Practice owns another window model. Its pages and async operations receive a local link;
//! no picker, camera, selected file or command can reach the real device through that link.
#[path = "coach.rs"]
mod coach;
#[path = "walk.rs"]
mod flow;
mod sandbox;
mod sim;

use super::{Act, startup::unix_now};
use crate::{
    Page, i18n,
    link::Link,
    native::{Action, App, send, shell::Frame},
    theme::Palette,
    view::{self, CircleAct, View},
};
use flow::{Outcome, Press, Step, Tour};
use sandbox::Sandbox;
use std::{
    path::PathBuf,
    sync::{Arc, Mutex, MutexGuard, mpsc},
    time::{Duration, Instant},
};
use xen::{Editor, Event, Input, InputKind, Redraw, Render, Scene};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Control {
    Start,
    Name,
    Submit,
    Skip,
    Finish,
    Continue,
    Back,
    Sample,
    Scroll,
}
fn action(control: Control) -> Action {
    Action::Chrome(Act::Coach(control))
}

struct Run {
    step: Step,
    tour: Tour,
    revision: u64,
}
impl Run {
    fn press(&mut self, press: Press, reduced: bool) -> bool {
        let fraction =
            (press == Press::CancelTransfer).then(|| sandbox::ongoing(&self.tour, reduced).percent);
        match self.tour.press(self.step, press) {
            Outcome::Ignored => return false,
            Outcome::Moved(step) => {
                self.step = step;
                if let Some(p) = fraction {
                    self.tour.data.cancelled_percent = p;
                }
            }
            Outcome::Stayed => {}
        }
        self.revision = self.revision.wrapping_add(1);
        true
    }
}
fn locked(run: &Mutex<Run>) -> MutexGuard<'_, Run> {
    run.lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

struct Saved {
    generation: u64,
    finish: bool,
    result: Result<(), &'static str>,
}
pub(in crate::native) struct Practice {
    owner: Link,
    sandbox: Arc<Sandbox>,
    running: Arc<Mutex<Run>>,
    page: App,
    replies: tokio::task::JoinHandle<()>,
    redraw: Redraw,
    generation: u64,
    revision: u64,
    restore: u64,
    entered: Instant,
    published: Instant,
    name: Editor,
    editing: bool,
    scroll: crate::native::scrollbar::Viewport,
    saving: Option<mpsc::Receiver<Saved>>,
    error: Option<&'static str>,
    finished: bool,
    reduced: bool,
    code: Option<xen::Picture>,
    note: Option<String>,
    /// The other device must show the exact round committed to the local page, even
    /// when a new answer arrives from its command task midway through painting.
    round: Option<sim::Round>,
    step: Step,
    attempts: u8,
}
impl Drop for Practice {
    fn drop(&mut self) {
        self.replies.abort();
    }
}
impl Practice {
    #[cfg(test)]
    pub(super) fn pair_choices(&self) -> (u8, u8) {
        let round = self.round.as_ref().unwrap();
        let correct = round.chosen();
        (
            correct,
            *round.ours.iter().find(|n| **n != correct).unwrap(),
        )
    }
    #[cfg(test)]
    pub(super) fn scene_is(&self, name: &str) -> bool {
        matches!(
            (self.step, name),
            (Step::ShowCode, "show") | (Step::Sending, "send") | (Step::Receiving, "receive")
        )
    }
    fn new(owner: &Link, language: i18n::Language, redraw: Redraw) -> Result<Self, String> {
        let (sandbox, mut commands) = Sandbox::new(owner, language);
        let sandbox = Arc::new(sandbox);
        let saved = owner.client().snapshot();
        let reduced = saved.settings.reduced_motion;
        let seed = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |t| t.as_nanos() as u64)
            ^ u64::from(std::process::id()).rotate_left(32);
        let tour = Tour::new(seed).restarted();
        let mut page = App::over(None, Some(View::of(&sandbox.publish(Step::Intro, &tour))))?;
        page.local = Some(sandbox.link.clone());
        page.chrome.practice = true;
        page.page = Page::Send;
        page.mounted(redraw.clone());
        let running = Arc::new(Mutex::new(Run {
            tour,
            step: Step::Intro,
            revision: 0,
        }));
        let task_run = running.clone();
        let endpoint = Arc::downgrade(&sandbox);
        let wake = redraw.clone();
        let replies = owner.executor().spawn(async move {
            while commands
                .answer_next(|command| {
                    let sandbox = endpoint.upgrade()?;
                    let mut run = locked(&task_run);
                    let (reply, action) = sandbox.command(run.step, &run.tour, command)?;
                    if reply.is_ok()
                        && let Some(action) = action
                    {
                        if !run.press(action, reduced) {
                            return Some(Err("That practice action is not available now"));
                        }
                        wake.request();
                    }
                    Some(reply)
                })
                .await
            {}
        });
        let now = Instant::now();
        let code = sandbox
            .invitation
            .as_deref()
            .and_then(|code| peersus_net::invitation::Invitation::compact_for_qr(code).ok())
            .and_then(|s| crate::qr::raster(&s))
            .and_then(|r| crate::native::receive::Drawn::picture(r.side, r.rgba));
        Ok(Self {
            owner: owner.clone(),
            sandbox,
            running,
            page,
            replies,
            redraw,
            generation: u64::MAX,
            revision: u64::MAX,
            restore: u64::MAX,
            entered: now,
            published: now,
            name: Editor::new(InputKind::Text, saved.settings.device_name.clone()),
            editing: false,
            scroll: Default::default(),
            saving: None,
            error: None,
            finished: false,
            reduced,
            code,
            note: None,
            round: None,
            step: Step::Intro,
            attempts: 0,
        })
    }
    pub(in crate::native) fn editor(&mut self) -> Option<(Action, &mut Editor)> {
        (self.step == Step::Name && self.editing).then_some((action(Control::Name), &mut self.name))
    }
    pub(super) fn back(&mut self) {
        if self.saving.is_some() {
            return;
        }
        self.editing = false;
        let mut run = locked(&self.running);
        if let Some(step) = run.tour.back() {
            run.step = step;
            run.revision = run.revision.wrapping_add(1);
        }
    }
    fn submit(&mut self, finish: bool) {
        if self.saving.is_some() {
            return;
        }
        self.editing = false;
        let name = self.name.text().trim();
        let real = self.owner.client().snapshot();
        let device_name =
            (self.step == Step::Name && !name.is_empty() && name != real.settings.device_name)
                .then(|| name.to_owned());
        let tutorial_seen = (finish && !real.settings.tutorial_seen).then_some(true);
        if self.owner.read_only() || device_name.is_none() && tutorial_seen.is_none() {
            if finish {
                self.finished = true;
            } else {
                locked(&self.running).press(Press::Named, self.reduced);
            }
            return;
        }
        let (send, result) = mpsc::channel();
        self.saving = Some(result);
        self.error = None;
        let generation = self.generation;
        let client = self.owner.client().clone();
        let redraw = self.redraw.clone();
        self.owner.executor().spawn(async move {
            let result = client
                .command(peersus_core::model::Command::PatchSettings {
                    patch: Box::new(peersus_core::config::SettingsPatch {
                        device_name,
                        tutorial_seen,
                        ..Default::default()
                    }),
                })
                .await
                .map(|_| ());
            let _ = send.send(Saved {
                generation,
                finish,
                result,
            });
            redraw.request();
        });
    }
    fn saving(&mut self) {
        let Some(receiver) = &self.saving else {
            return;
        };
        let saved = match receiver.try_recv() {
            Ok(saved) => saved,
            Err(mpsc::TryRecvError::Empty) => return,
            Err(mpsc::TryRecvError::Disconnected) => {
                self.error = Some("Could not save settings");
                self.saving = None;
                return;
            }
        };
        self.saving = None;
        if let Err(message) = saved.result {
            self.error = Some(message);
        } else if saved.finish {
            self.finished = true;
        } else if saved.generation == self.generation {
            locked(&self.running).press(Press::Named, self.reduced);
        }
    }
    fn wishes(&mut self) {
        for wish in self.page.send.wishes() {
            let press = match wish {
                send::Wish::Pick => Press::Circle(CircleAct::Choose),
                send::Wish::Peer(id) => {
                    let Some(index) = self.sandbox.peer_index(&id) else {
                        continue;
                    };
                    Press::Peer(index)
                }
            };
            if locked(&self.running).press(press, self.reduced) {
                self.redraw.request();
            }
        }
    }
    fn event(&mut self, target: Action, event: Event) -> bool {
        if let Action::Chrome(Act::Coach(control)) = target {
            match (control, event) {
                (Control::Name, Event::Press) => self.editing = true,
                (Control::Name, Event::Input(Input::Cancel | Input::Blur | Input::Dismiss)) => {
                    self.editing = false
                }
                (Control::Name, Event::Input(Input::Type)) => {}
                (Control::Name, Event::Input(Input::Submit)) | (Control::Submit, Event::Press) => {
                    self.submit(false)
                }
                (Control::Skip | Control::Finish, Event::Press) => self.submit(true),
                (Control::Back, Event::Press) => self.back(),
                (Control::Start, Event::Press) => {
                    return locked(&self.running).press(Press::Start, self.reduced);
                }
                (Control::Continue, Event::Press) => {
                    return locked(&self.running).press(Press::Continue, self.reduced);
                }
                (Control::Sample, Event::Press) => {
                    return locked(&self.running).press(Press::Sample, self.reduced);
                }
                (Control::Scroll, event) => return self.scroll.input(event),
                _ => return false,
            }
            return true;
        }
        if self.step.covers_page() {
            return false;
        }
        match (target, event) {
            (Action::Open(page), Event::Press) => {
                let mut run = locked(&self.running);
                let step = run.step;
                if let Some(next) = run.tour.navigate(step, page) {
                    run.step = next;
                    run.revision = run.revision.wrapping_add(1);
                }
                true
            }
            (Action::Chooser, Event::Press) => {
                locked(&self.running).press(Press::Switcher(!self.page.choosing), self.reduced)
            }
            (Action::Choose(index), Event::Press) => {
                let Some((plugin, id)) = self.sandbox.choice(usize::from(index)) else {
                    return false;
                };
                let Some(index) = self.sandbox.extension(&plugin, &id) else {
                    return false;
                };
                let mut run = locked(&self.running);
                let taken = run.press(Press::Extension(index), self.reduced);
                if taken && run.step == Step::SwitchChoice {
                    run.press(Press::Switcher(false), self.reduced);
                }
                taken
            }
            (Action::Chrome(Act::Gear | Act::Tab(_)), _) => false,
            _ => {
                let taken = self.page.event(target, event);
                self.wishes();
                taken
            }
        }
    }
    fn publish(&mut self, scene: &mut Scene<Action>, language: i18n::Language) {
        let now = scene.now();
        let mut run = locked(&self.running);
        let step = run.step;
        if self.generation == run.tour.generation
            && let Some((ms, _)) = step.timed(self.reduced)
        {
            let elapsed = now.saturating_duration_since(self.entered);
            let limit = Duration::from_millis(ms);
            if elapsed >= limit
                && let Some(next) = run.tour.elapse(step)
            {
                run.step = next;
                run.revision = run.revision.wrapping_add(1);
            }
        }
        let step = run.step;
        if self.generation != run.tour.generation {
            self.generation = run.tour.generation;
            self.entered = now;
            self.error = None;
            self.attempts = 0;
            self.step = step;
            self.scroll = Default::default();
            self.editing = false;
            self.page.page = step.page().unwrap_or(if step == Step::Done {
                Page::Extensions
            } else {
                Page::Send
            });
            // The previous step exposed the last device. Return to the circle before
            // measuring its opening, not one clipped edge at a time afterwards.
            if step == Step::HoldCircle {
                self.page.event(
                    Action::Send(send::Act::Scroll),
                    Event::Scroll(xen::Scroll::Home),
                );
            }
        }
        let elapsed = now.saturating_duration_since(self.entered);
        if let Some((ms, _)) = step.timed(self.reduced) {
            scene.request_frame_in(Duration::from_millis(ms).saturating_sub(elapsed));
        }
        let refresh = !self.reduced
            && (matches!(step, Step::Sending | Step::Receiving | Step::Fireworks)
                || step == Step::Transfers && elapsed < Duration::from_millis(sim::ONGOING_MS));
        if refresh {
            scene.request_frame_in(Duration::from_millis(125));
        }
        if self.revision == run.revision
            && (!refresh
                || now.saturating_duration_since(self.published) < Duration::from_millis(125))
        {
            return;
        }
        if self.revision != run.revision {
            self.round.clone_from(&run.tour.data.round);
            self.note = flow::note(step, &run.tour.data, language);
            if step == Step::Offer
                && run.tour.data.declined
                && let Some(note) = self.note.as_mut()
            {
                note.push('\n');
                note.push_str(i18n::translate(
                    language,
                    "In practice the offer stays, so that you can try Accept.",
                ));
            }
        }
        self.published = now;
        self.revision = run.revision;
        let snapshot = self.sandbox.publish(step, &run.tour);
        let mut view = View::of(&snapshot);
        view.transfers_at_start = [sandbox::QR_TRANSFER, sandbox::SENT]
            .map(str::to_owned)
            .into();
        self.page.view = Some(view);
        self.page.chrome.updated(self.page.view.as_ref());
        self.page.chosen = self.sandbox.choice(run.tour.data.extension);
        self.page.choosing = step == Step::SwitchChoice;
        if self.restore != run.tour.restore {
            self.restore = run.tour.restore;
            let paths = matches!(step, Step::MakeCode | Step::SavedPeer | Step::HoldCircle)
                .then(|| PathBuf::from(sandbox::FILE))
                .into_iter()
                .collect();
            let batch = match step {
                Step::SentByCode => Some(sandbox::QR_TRANSFER),
                Step::SentDirect => Some(sandbox::SENT),
                _ => None,
            };
            let recipient = run.tour.data.peer.and_then(|n| self.sandbox.peer_id(n));
            self.page.send.practice(
                paths,
                recipient,
                batch.map(str::to_owned).into_iter().collect(),
            );
        }
        self.page.follow_pictures();
    }
}
impl App {
    pub(in crate::native) fn restart_tutorial(&mut self) {
        if self.chrome.tour.is_some() {
            return;
        }
        let (Some(owner), Some(redraw)) = (self.link(), self.redraw.clone()) else {
            return;
        };
        match Practice::new(owner, self.language(), redraw) {
            Ok(practice) => {
                self.chrome.menu = false;
                self.choosing = false;
                self.chrome.tour = Some(Box::new(practice));
            }
            Err(reason) => self.chrome.notes.say(reason, self.chrome.now),
        }
    }
    pub(in crate::native) fn tour_event(&mut self, target: Action, event: Event) -> bool {
        self.chrome
            .tour
            .as_mut()
            .is_some_and(|p| p.event(target, event))
    }
    pub(in crate::native) fn paint_tour(
        &mut self,
        scene: &mut Scene<Action>,
        palette: Palette,
        language: i18n::Language,
    ) -> bool {
        let Some(practice) = self.chrome.tour.as_mut() else {
            return false;
        };
        practice.saving();
        if practice.finished {
            self.chrome.tour = None;
            scene.request_frame_in(Duration::ZERO);
            return false;
        }
        practice.publish(scene, language);
        let bounds = self.chrome.inside;
        practice.page.chrome.held = self.chrome.held;
        practice.page.chrome.focused = self.chrome.focused;
        practice.page.chrome.maximised = self.chrome.maximised;
        practice
            .page
            .chrome
            .preview
            .clone_from(&self.chrome.preview);
        if let (Some(view), Some(owner)) = (practice.page.view.as_mut(), self.view.as_ref()) {
            let s = &owner.settings;
            view.settings.scale = s.scale;
            view.settings.scale_text_separately = s.scale_text_separately;
            view.settings.text_scale = s.text_scale;
            view.settings.theme = s.theme;
            view.settings.accent = s.accent;
            view.settings.window_buttons = s.window_buttons;
            view.settings.window_buttons_side = s.window_buttons_side;
            view.settings.desktop_bar_position = s.desktop_bar_position;
            view.settings.custom_theme.clone_from(&s.custom_theme);
            view.languages.clone_from(&owner.languages);
        }
        if !practice.step.covers_page() {
            practice.page.compose(scene, bounds);
            practice.wishes();
        }
        let mut frame = Frame {
            scene,
            palette,
            language,
            form: self.chrome.form,
            reduced: self.chrome.reduced,
            bounds,
            faces: &self.faces,
            pictures: &self.pictures,
        };
        practice.coach(&mut frame, self.chrome.dock, self.chrome.held);
        frame.tips();
        true
    }
}
