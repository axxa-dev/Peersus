//! One window's navigation, previews, motion and owner history.
use super::{bar::Bar, notes::Notes, owner::Signals, tutorial};
use crate::native::{Action, App, settings::Percent};
use crate::{
    Page,
    link::Session,
    navigation::{NavEntry, contributed_entries, nav_entries},
    view::{self, Form, SettingsTab, View},
};
use peersus_api::chord::Chord;
use peersus_core::{config::CustomTheme, model::Command};
use std::time::{Duration, Instant};
use xen::{Rect, Scene};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Act {
    Brand,
    Gear,
    Quick,
    MenuScroll,
    Tab(SettingsTab),
    Approach,
    Previous,
    Next,
    RailScroll,
    Sheet,
    Back,
    Block,
    Bell,
    KeepScroll,
    Clear,
    Remove(u64),
    Dismiss(u64),
    Answer(u64, u16),
    Open(u64),
    NoticesScroll,
    Restart,
    Confirm,
    Reset,
    Coach(tutorial::Control),
}

pub(crate) struct State {
    pub(in crate::native) form: Form,
    pub(in crate::native) inside: Rect,
    pub(in crate::native) fingers: view::Fingers,
    pub(super) held: bool,
    pub(super) safe: view::SafeArea,
    pub(super) dock: view::WindowBar,
    pub(super) bar: Bar,
    pub(super) entries: Vec<NavEntry>,
    pub(super) notes: Notes,
    pub(super) signals: Signals,
    pub(super) menu: bool,
    pub(super) reduced: bool,
    pub(super) focused: bool,
    pub(super) visible: bool,
    on_screen: bool,
    pub(super) maximised: bool,
    fullscreen: bool,
    /// The desktop put the window against an edge of the screen or against another window.
    tiled: bool,
    pub(super) opened: Option<u64>,
    pub(super) announced: bool,
    pub(in crate::native) practice: bool,
    pub(in crate::native) stopped: bool,
    pub(in crate::native) tour: Option<Box<tutorial::Practice>>,
    pub(in crate::native) preview: Option<CustomTheme>,
    pub(super) sizes: Option<(f32, Option<f32>)>,
    pub(super) zoom: Option<f32>,
    pub(super) saved: (f32, Option<f32>),
    pub(super) colours: Option<[u32; 9]>,
    pub(super) last_chord: Option<(Chord, Instant)>,
    pub(super) back_since_ms: Option<u64>,
    /// Headless advances scene time only, not the monotonic input clock.
    #[cfg(test)]
    pub(super) key_event_time: Option<Instant>,
    pub(super) now: Instant,
    pub(super) epoch: Instant,
    pub(super) open: Option<Page>,
    pub(super) identity: bool,
    pub(super) sure: bool,
    pub(super) busy: bool,
    pub(super) outcome: Option<Result<(), &'static str>>,
    pub(in crate::native) renderer: Option<xen::RendererStatus>,
    pub(in crate::native) change: Option<xen::Renderer>,
    render_choice: peersus_core::config::Renderer,
    #[cfg(all(feature = "demo", not(target_os = "android")))]
    pub(super) probe: Option<crate::probe::Probe>,
}

fn sizes(view: Option<&View>) -> (f32, Option<f32>) {
    view.map_or((1., None), |v| {
        (
            v.settings.scale,
            v.settings
                .scale_text_separately
                .then_some(v.settings.text_scale),
        )
    })
}

impl State {
    pub(in crate::native) fn new(session: Option<&Session>, view: Option<&View>) -> Self {
        let now = Instant::now();
        let platform = session.map(|s| &s.platform);
        let held = cfg!(target_os = "android") || platform.is_some_and(|p| p.back.is_some());
        let identity = session.is_some_and(|s| {
            matches!(&s.link,
            Err(crate::link::Offline::NotStarted(Some(reason)))
                if reason.starts_with(peersus_app::IDENTITY_STARTUP_ERROR_PREFIX))
        });
        let mut state = Self {
            form: Form::Wide,
            inside: Rect::default(),
            fingers: Default::default(),
            held,
            safe: Default::default(),
            dock: Form::Wide.window_bar(Default::default()),
            bar: Bar::new(now),
            entries: Vec::new(),
            notes: Notes::new(view),
            signals: Signals::default(),
            menu: session.is_some() && std::env::var("PEERSUS_MENU").is_ok_and(|v| v == "1"),
            reduced: false,
            focused: true,
            visible: true,
            on_screen: true,
            maximised: false,
            fullscreen: false,
            tiled: false,
            opened: view.and_then(|v| v.opened.as_ref().map(|a| a.serial)),
            announced: false,
            practice: false,
            stopped: false,
            tour: None,
            preview: None,
            sizes: None,
            zoom: None,
            saved: sizes(view),
            colours: None,
            last_chord: None,
            back_since_ms: None,
            #[cfg(test)]
            key_event_time: None,
            now,
            epoch: now,
            open: None,
            identity,
            sure: false,
            busy: false,
            outcome: None,
            renderer: None,
            change: None,
            render_choice: view.map(|v| v.settings.renderer).unwrap_or_default(),
            #[cfg(all(feature = "demo", not(target_os = "android")))]
            probe: None,
        };
        state.updated(view);
        state
    }

    pub(in crate::native) fn updated(&mut self, view: Option<&View>) {
        let Some(v) = view else {
            return;
        };
        self.entries = nav_entries(self.form, &contributed_entries(v));
        self.notes.follow(v, self.now);
        self.reduced = v.settings.reduced_motion;
        let next = sizes(view);
        if self.saved != next {
            self.saved = next;
            self.zoom = None;
        }
        if self.render_choice != v.settings.renderer {
            self.render_choice = v.settings.renderer;
            self.change = Some(crate::renderer_settings::engine_renderer(
                self.render_choice,
            ));
        }
    }
    pub(in crate::native) fn notice(&mut self, words: String) {
        self.notes.say(words, self.now);
    }
    pub(in crate::native) fn scale(&self, width: f32, view: Option<&View>) -> f32 {
        let saved = self.sizes.unwrap_or_else(|| sizes(view));
        self.zoom
            .unwrap_or(saved.0)
            .clamp(Percent::MIN, Percent::largest(width))
    }
    pub(super) fn zoom(&mut self, key: &str) -> bool {
        let by = match key {
            "+" | "=" => Percent::STEP,
            "-" | "_" => -Percent::STEP,
            "0" => {
                self.zoom = None;
                return true;
            }
            _ => return false,
        };
        let current = self.zoom.unwrap_or(self.saved.0);
        self.zoom =
            Some((((current + by) * 100.).round() / 100.).clamp(Percent::MIN, Percent::MAX));
        true
    }
    pub(in crate::native) fn caption_height(&self) -> f32 {
        if self.dock.opens_up() || self.sheet() {
            0.
        } else {
            self.dock.height
        }
    }
    pub(in crate::native) fn sheet(&self) -> bool {
        self.menu && self.form.settings_places_come_from_the_top()
    }
    pub(in crate::native) fn shielded(&self) -> bool {
        self.menu && !self.sheet() || self.notes.open
    }
    pub(in crate::native) fn in_piece(&self, (x, y): (f32, f32)) -> bool {
        self.bar.pieces.iter().enumerate().any(|(i, piece)| {
            if self.form != Form::Wide {
                return piece.contains(x, y);
            }
            let radius = piece.h / 2.;
            let left = if i == 0 { 0. } else { radius };
            let right = if i == 1 { 0. } else { radius };
            piece.contains_rounded([left, right, right, left], x, y)
        })
    }
    pub(in crate::native) fn observe_press(&mut self, point: (f32, f32)) {
        self.activity(None);
        self.bar.observe_press(point);
    }

    pub(in crate::native) fn activity(&mut self, target: Option<Action>) {
        self.bar.activity(self.now, target);
        if self.notes.open {
            self.notes.touched = self.now;
        }
    }
    /// Follow the fitted document, not wheel deltas: a nested list or a
    /// clamped swipe may consume input without moving the page at all.
    pub(in crate::native) fn scrolled(&mut self, offset: f32) {
        if !self.sheet() && !self.practice && offset != self.bar.page_offset {
            self.bar.page_offset = offset;
            if self.form.header_hides_on_scroll() {
                self.bar.hide = self.bar.hide.after(offset);
            }
        }
    }
}

impl App {
    pub(in crate::native) fn prepare(&mut self, scene: &mut Scene<Action>, bounds: Rect) {
        self.chrome.preview.clone_from(&self.settings.preview_theme);
        if self.chrome.sizes != self.settings.preview_sizes {
            self.chrome.zoom = None;
        }
        self.chrome.sizes = self.settings.preview_sizes;
        self.chrome.now = scene.now();
        // A message arriving after a long idle period starts its lifetime on this frame.
        self.follow();
        self.drain_signals();
        let before = self.chrome.form;
        let form = Form::of(bounds.w, bounds.h, self.chrome.held);
        self.chrome.form = form;
        if before != form {
            self.chrome.bar.reset();
            if (before == Form::Wide) != (form == Form::Wide) {
                self.faces.for_form(form);
            }
        }
        let view = self.view.as_ref();
        let position = view
            .map(|v| v.settings.desktop_bar_position)
            .unwrap_or_default();
        self.chrome.dock = form.window_bar(position);
        self.chrome.reduced = view.is_some_and(|v| v.settings.reduced_motion);
        let (_, text) = self.chrome.sizes.unwrap_or_else(|| sizes(view));
        scene.text_scale = text.map_or(1., |size| size / scene.ui_scale);
        // Only the root can apply host changes. Xen consumes a renderer
        // request at the start of the next draw, before composition.
        if !self.chrome.practice
            && (self.chrome.change.is_some()
                || self.chrome.scale(bounds.w * scene.ui_scale, view) != scene.ui_scale)
        {
            scene.request_frame_in(Duration::ZERO);
        }
        self.chrome.update_safe_area(scene, bounds);
        let safe = self.chrome.safe;
        let inside = bounds.at(
            safe.left,
            safe.top,
            bounds.w - safe.left - safe.right,
            bounds.h - safe.top - safe.bottom,
        );
        self.chrome.inside = inside;
        self.chrome.visible = self
            .session
            .as_ref()
            .and_then(|s| s.platform.activity.as_ref())
            .is_none_or(|a| {
                let a = a.borrow();
                a.resumed && a.screen_on
            })
            && self.chrome.on_screen
            && inside.w > 0.
            && inside.h > 0.;
        if !self.chrome.held
            && !self.chrome.maximised
            && !self.chrome.fullscreen
            && !self.chrome.practice
            && !self.chrome.sheet()
            && !self.manage.modal()
            && !self.receive.modal()
        {
            scene.window_resize(6.);
        }
        self.chrome.diagnostic_beat(scene);
        if self.chrome.preview.is_none()
            && let Some(set) = self
                .session
                .as_ref()
                .and_then(|s| s.platform.appearance.as_ref())
        {
            let p = self.palette();
            let colours = [
                p.surface,
                p.raised,
                p.border,
                p.text,
                p.muted,
                p.receive,
                p.bad,
                p.button,
                p.button_text,
            ]
            .map(crate::native::shell::ink);
            if self.chrome.colours != Some(colours) {
                (set.set)(&colours);
                self.chrome.colours = Some(colours);
            }
        }
        if !self.chrome.practice && self.chrome.tour.is_none() && !self.chrome.stopped {
            self.requests();
            if !self.chrome.announced
                && let Some(link) = self.link()
            {
                link.send(Command::WindowOpened {});
                self.chrome.announced = true;
            }
        }
        if self.chrome.open != Some(self.page) {
            self.changed_page();
        }
        // Paint once, including the corners an opaque presenter will show. The host
        // cuts the final composited scene only when its surface supports alpha.
        if !self.chrome.practice {
            let background = crate::native::shell::ink(self.palette().background);
            scene.window_backdrop(background);
            scene.quad(bounds, 0., background);
            let chrome = &self.chrome;
            let edged = chrome.maximised || chrome.fullscreen || chrome.tiled;
            if !form.header_hides_on_scroll() && !edged {
                scene.window_outline(12.);
            }
        }
    }

    pub(in crate::native) fn navigate(&mut self, page: Page) {
        self.chrome.menu = false;
        self.chrome.notes.open = false;
        self.page = page;
        self.choosing = false;
        self.scroll = Default::default();
        self.chrome.bar.reset();
        self.chrome.back_since_ms = None;
    }
    pub(in crate::native) fn changed_page(&mut self) {
        self.chrome.bar.reset();
        self.chrome
            .bar
            .enter(self.chrome.open, self.page, self.chrome.now);
        self.chrome.open = Some(self.page);
        self.choosing = false;
        self.scroll = Default::default();
        self.chrome.back_since_ms = None;
    }
    pub(super) fn settings_at(&mut self, tab: SettingsTab) {
        self.settings.open(tab);
        if self.chrome.form.settings_places_come_from_the_top() {
            self.chrome.menu = true;
            self.chrome.notes.open = false;
            self.choosing = false;
        } else {
            self.navigate(Page::Settings);
        }
    }

    fn requests(&mut self) {
        let Some(view) = self.view.as_ref() else {
            return;
        };
        let mut next = None;
        if let Some(asked) = &view.opened
            && self.chrome.opened != Some(asked.serial)
        {
            self.chrome.opened = Some(asked.serial);
            #[cfg(not(target_os = "android"))]
            self.command.get_or_insert(xen::WindowCommand::Focus);
            let pages =
                crate::navigation::pages_here(view, peersus_api::contributions::Placement::Primary);
            let together = crate::navigation::pages_share_a_place(
                view.settings.extension_pages_together,
                pages.len(),
            );
            if let Some((plugin, page)) = pages.into_iter().find(|(p, _)| p.id == asked.plugin) {
                next = Some(if together {
                    self.chosen = Some((plugin.id.clone(), page.id.clone()));
                    Page::Extensions
                } else {
                    Page::Contributed(crate::navigation::tab_key(plugin.id.as_str(), &page.id))
                });
            } else if let Some(link) = self.link() {
                link.send(Command::ShowStoreEntry {
                    plugin: asked.plugin.clone(),
                });
            }
        }
        if matches!(self.page, Page::Contributed(_) | Page::Extensions)
            && !self.chrome.entries.iter().any(|e| e.page == self.page)
            && next.is_none()
        {
            let guests = self
                .chrome
                .entries
                .get(Page::MAIN.len()..)
                .unwrap_or_default();
            next = Some(
                guests
                    .iter()
                    .find(|e| e.page == Page::Extensions)
                    .or_else(|| {
                        guests
                            .first()
                            .filter(|_| self.page == Page::Extensions && guests.len() == 1)
                    })
                    .map_or(Page::Send, |e| e.page),
            );
        }
        if self.manage.take_store_jump() {
            self.settings_at(SettingsTab::Extensions);
        }
        if let Some(page) = next {
            self.navigate(page);
        }
    }

    pub(in crate::native) fn report_window(&mut self, state: &xen::WindowState) -> bool {
        let visible = state.visible && !state.minimized;
        let changed = self.chrome.maximised != state.maximized
            || self.chrome.fullscreen != state.fullscreen
            || self.chrome.tiled != state.tiled.any()
            || self.chrome.on_screen != visible;
        self.chrome.fullscreen = state.fullscreen;
        self.chrome.tiled = state.tiled.any();
        self.chrome.maximised = state.maximized;
        self.chrome.on_screen = visible;
        // While something inside it is typed in, this is the one the person is in all the same.
        let active = state.focused || state.active;
        if self.chrome.focused == active {
            changed
        } else if active == state.focused {
            xen::Render::focus_changed(self, active) || changed
        } else {
            self.focus_window(active) || changed
        }
    }

    pub(in crate::native) fn focus_window(&mut self, focused: bool) -> bool {
        if self.chrome.focused == focused {
            return false;
        }
        self.chrome.focused = focused;
        if let Some(front) = self.session.as_ref().and_then(|s| s.front.as_ref()) {
            front.tell(focused);
        }
        if !focused {
            self.chrome.fingers.clear();
            self.chrome.bar.close_batch();
            self.faces.tips.get_mut().dismiss();
        }
        true
    }
}
