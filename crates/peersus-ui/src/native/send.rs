//! The Send page: what is chosen to be sent, to whom, and how the sending goes.
mod birds;
mod destinations;
mod fuse;
mod owner;
mod page;
mod portal;
#[cfg(all(test, not(target_os = "android")))]
pub(super) mod tests;

use super::{Action, flow::PageArea, identity, peers, room::Cx, shell::Frame, transfers};
use crate::native::scrollbar::Viewport;
use crate::{
    Page, i18n, intake,
    link::{self, Link},
    view::{self, View},
};
use destinations::Menu;
pub(super) use fuse::spark_frame;
use owner::{Bridge, Code, Files};
use peersus_api::contributions::MediaClass;
use peersus_core::model::{Command, FileDestination, PeerId, StagedText};
use std::{
    path::PathBuf,
    time::{Duration, Instant, SystemTime},
};
use xen::{Editor, Event, Input, KeyValue, Keystroke, NamedKey, Redraw};

/// Keep reasons and counts rather than paths or already translated words.
#[derive(Clone, Copy)]
pub(super) enum SendNotice {
    Message(&'static str),
    Refused(u32),
    ItemsRefused(u32),
    Intake(intake::Summary),
}

impl SendNotice {
    pub(super) fn intake(intake: &intake::Intake) -> Option<Self> {
        let summary = intake::Summary::from(intake);
        (summary != intake::Summary::default()).then_some(Self::Intake(summary))
    }

    pub(super) fn words(self, language: i18n::Language) -> String {
        match self {
            Self::Message(message) => i18n::translate(language, message).to_owned(),
            Self::Refused(count) => i18n::format(
                language,
                "{refused} selected files could not be offered.",
                &[("refused", &count.to_string())],
            ),
            Self::ItemsRefused(count) => i18n::format(
                language,
                "{refused} selected items could not be offered.",
                &[("refused", &count.to_string())],
            ),
            Self::Intake(summary) => summary.words_in(language).unwrap_or_default(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Act {
    Scroll,
    Portal,
    Device(u64),
    Add,
    Remove(usize),
    RemoveText,
    Clear,
    FilesScroll,
    Here(transfers::HereAct),
    Destinations,
    Destination(u64),
    Search,
    MenuScroll,
    Dismiss,
}

/// Only an isolated tutorial window substitutes its own picker and recipient.
pub(crate) enum Wish {
    Pick,
    Peer(String),
}

/// A projection of one owner snapshot and one selection. Animated frames only read it.
struct Display {
    circle: view::CircleView,
    code: Option<view::CodeCircle>,
    words: view::CircleWords,
    unavailable: bool,
    batch: Vec<view::Progress>,
    prepared: Vec<String>,
    result_shown: bool,
    preview: Option<String>,
    waiting: Option<String>,
    notice: Option<String>,
    statuses: Vec<Option<String>>,
    language: i18n::Language,
}

#[derive(Default)]
pub(crate) struct State {
    bridge: Bridge,
    practice: bool,
    wishes: Vec<Wish>,
    visible: bool,
    chosen: Vec<String>,
    near_before: Option<Vec<String>>,
    serial: Option<u64>,
    handing_text: Option<u64>,
    files: Files,
    inspected: bool,
    class: Option<MediaClass>,
    notice: Option<SendNotice>,
    share_error: Option<&'static str>,
    code: Option<Code>,
    ids: Vec<String>,
    handed: usize,
    lap: view::Lap,
    result: Option<(view::Lap, Duration)>,
    origin: Option<(Instant, Duration)>,
    dirty: bool,
    display: Option<Display>,
    portal: portal::Portal,
    birds: birds::Birds,
    scroll: Viewport,
    files_scroll: Viewport,
    file_layout: page::FileLayout,
    here: transfers::Here,
    menu: Menu,
    pointing: Option<(u64, Instant, bool)>,
}

impl State {
    pub(super) fn platform(&mut self, platform: &link::Platform) {
        self.bridge.picker.clone_from(&platform.file_picker);
        self.bridge.selected.clone_from(&platform.selected_action);
        self.bridge.shares.clone_from(&platform.shared_text);
        self.here.platform(platform);
    }

    pub(super) fn mounted(&mut self, redraw: Redraw, link: Option<&Link>) {
        if let Some(link) = link {
            self.bridge.mount(redraw, link);
        }
    }

    pub(super) fn refreshed(&mut self, _view: &View, _link: Option<&Link>) {
        self.dirty = true;
    }

    pub(super) fn settled(&mut self, cx: &mut Cx<'_>) -> bool {
        let arrived = self.arrivals(cx);
        let answered = *cx.page == Page::Send && self.answers(cx);
        self.dirty |= answered;
        arrived || answered
    }

    /// Leaving the page releases the registry guards; the window keeps the chosen devices.
    pub(super) fn page(&mut self, open: Page) {
        if open != Page::Send && self.visible {
            self.bridge.leave();
            *self = Self {
                bridge: std::mem::take(&mut self.bridge),
                chosen: std::mem::take(&mut self.chosen),
                here: std::mem::take(&mut self.here),
                practice: self.practice,
                wishes: std::mem::take(&mut self.wishes),
                share_error: self.share_error,
                ..Self::default()
            };
        }
    }

    /// Restore a previously admitted tutorial selection. A real pick always goes through intake.
    pub(crate) fn practice(
        &mut self,
        paths: Vec<PathBuf>,
        peer: Option<String>,
        batch: Vec<String>,
    ) {
        self.practice = true;
        self.files = Files::default();
        self.files.add(paths);
        self.chosen = peer.into_iter().collect();
        self.ids = batch;
        self.code = None;
        self.result = None;
        self.lap = self.lap.next();
        self.dirty = true;
    }

    pub(super) fn wishes(&mut self) -> std::vec::Drain<'_, Wish> {
        self.wishes.drain(..)
    }

    /// Picker and window drops are identical offers. Neither sends nor opens a folder.
    pub(super) fn dropped(&mut self, paths: &[PathBuf], cx: &mut Cx<'_>) -> bool {
        let taken = self.take_paths(paths, cx);
        self.dirty |= taken;
        taken
    }

    pub(super) fn focus(&mut self, focused: bool, _cx: &mut Cx<'_>) -> bool {
        self.birds.focus(focused);
        if focused {
            return self.visible && !self.chosen.is_empty();
        }
        self.portal.cancel();
        self.menu.blur();
        self.visible
    }

    pub(super) fn back(&mut self, _cx: &mut Cx<'_>) -> bool {
        if !self.menu.open {
            return false;
        }
        self.menu.close();
        true
    }

    fn unavailable(&self) -> bool {
        self.display
            .as_ref()
            .is_some_and(|display| display.unavailable)
    }

    fn draft<'v>(&self, view: &'v View) -> Option<&'v StagedText> {
        view.staged_text
            .as_ref()
            .filter(|draft| Some(draft.serial) != self.handing_text)
    }

    fn count(&self, view: &View) -> usize {
        view::staged_count(
            self.files.paths.files().len(),
            self.files.names.len(),
            self.draft(view),
        )
    }

    fn new_choice(&mut self, view: &View) {
        self.lap = self.lap.next();
        self.result = None;
        self.ids = view::ids_kept_on_new_choice(
            &view.transfers,
            &self.ids,
            self.code.as_ref().and_then(Code::generation),
        );
        self.code = None;
        self.inspected = false;
        self.class = None;
        self.menu.close();
        self.portal.cancel();
        self.dirty = true;
    }

    /// The owner's deadlines are Unix seconds. Measure elapsed time on the same monotonic
    /// clock as the scene, including in the headless host.
    fn time(&mut self, now: Instant) -> Duration {
        let (start, unix) = *self.origin.get_or_insert_with(|| {
            (
                now,
                SystemTime::now()
                    .duration_since(SystemTime::UNIX_EPOCH)
                    .unwrap_or_default(),
            )
        });
        unix.saturating_add(now.saturating_duration_since(start))
    }

    fn update(&mut self, view: &View, language: i18n::Language, now: Duration) {
        let serial = view.staged_text.as_ref().map(|d| d.serial);
        if self.serial != serial {
            self.serial = serial;
            if serial != self.handing_text {
                self.handing_text = None;
            }
            if serial.is_some() {
                self.new_choice(view);
            }
            self.dirty = true;
        }
        if let Some(code) = &mut self.code
            && code.ready.is_some()
            && code.made_at.is_zero()
        {
            code.made_at = now;
        }
        let expired = self
            .code
            .as_ref()
            .and_then(|code| code.ready.as_ref())
            .is_some_and(|ready| view::code_expired(ready.expires_at, now.as_secs()));
        let faded = self
            .result
            .is_some_and(|(lap, end)| !view::shows_result(lap, self.lap, millis(end), millis(now)));
        if !self.dirty
            && let Some(display) = &self.display
            && display.language == language
            && !(display.result_shown && faded || display.circle.shows_code && expired)
        {
            return;
        }
        self.near(view);
        let state = view.send_state(&self.chosen);
        let aim = view::aim_of(&state);
        let code = self.code.as_ref().and_then(|code| code.state(view, now));
        self.withdraw(code.as_ref(), &aim, now);
        let batch = view::batch_of(
            &view.transfers,
            &self.ids,
            self.code.as_ref().and_then(Code::generation),
        );
        let listed = self.count(view);
        let inputs = view::CircleInputs {
            listed,
            aim,
            send_instantly: view.settings.send_instantly,
            code: code.clone(),
            batch: &batch,
            handed_over: self.handed,
        };
        let mut circle = view::circle_view(&inputs);
        let unavailable = state == view::SendState::ChosenUnavailable;
        let ended = matches!(view::stage_of(&inputs), view::Stage::Ended { .. });
        if !ended {
            self.result = None;
        } else if self.result.is_none() {
            self.result = Some((self.lap, now));
        }
        let show = self
            .result
            .is_none_or(|(lap, end)| view::shows_result(lap, self.lap, millis(end), millis(now)));
        let with_text = self.handing_text.is_some()
            || self.code.as_ref().is_some_and(|code| code.includes_text)
            || batch.iter().any(|item| !item.item.is_file());
        let words = view::item_circle_words_in(
            language,
            &circle,
            code.as_ref(),
            self.chosen.len(),
            show,
            with_text,
        );
        if unavailable {
            circle.does = None;
        }
        let draft = self.draft(view);
        let waiting = view
            .near_waiting(
                &self.chosen,
                !self.files.names.is_empty() && draft.is_none(),
            )
            .map(|peer| {
                i18n::format(
                    language,
                    "{device} is near. Open Receive on it and these files go to it.",
                    &[("device", &peer.name)],
                )
            });
        if !self.inspected
            && (self.files.single_path().is_some() || self.files.single_held().is_some())
            && view.plugins.iter().any(|plugin| {
                plugin.manifest.contributions.actions.iter().any(|action| {
                    action
                        .accepts
                        .as_ref()
                        .is_some_and(|classes| !classes.is_empty())
                })
            })
        {
            self.inspected = true;
            self.bridge.inspect(&self.files, self.lap);
        }
        self.menu.refresh(
            view,
            &self.files,
            (self.lap, draft.map(|d| d.serial)),
            self.class,
            circle.shows_code,
            language,
        );
        let making = self
            .code
            .as_ref()
            .filter(|code| code.ready.is_none())
            .map(|code| code.names.as_slice());
        let shown = self
            .code
            .as_ref()
            .filter(|_| circle.shows_code)
            .map(|code| code.names.as_slice());
        let prepared = view::names_under_circle(self.files.names.clone(), making, shown);
        self.display = Some(Display {
            circle,
            code,
            words,
            unavailable,
            batch,
            waiting,
            language,
            prepared,
            result_shown: show,
            notice: self
                .share_error
                .map(SendNotice::Message)
                .or(self.notice)
                .map(|notice| notice.words(language)),
            preview: draft.map(|d| view::text_preview(&d.text)),
            statuses: view.devices.iter().map(view::Device::status_line).collect(),
        });
        self.dirty = false;
    }

    fn does(&self) -> Option<view::CircleDoes> {
        self.display.as_ref()?.circle.does
    }

    fn activate(&mut self, view: &View, act: view::CircleAct) {
        match (act, self.does()) {
            (view::CircleAct::Choose, Some(view::CircleDoes::ChooseFiles)) => {
                self.choose(self.bridge.link.clone().as_ref());
            }
            (view::CircleAct::MakeCode, Some(view::CircleDoes::MakeCode))
                if self.chosen.is_empty() =>
            {
                self.hand_over(view, Vec::new(), true);
            }
            (
                view::CircleAct::Send,
                Some(view::CircleDoes::HoldToSend | view::CircleDoes::TapToSend),
            ) => {
                if let view::SendState::Ready(devices) = view.send_state(&self.chosen) {
                    let targets = devices
                        .into_iter()
                        .map(|id| FileDestination::Peer { peer: PeerId(id) })
                        .collect();
                    self.hand_over(view, targets, false);
                }
            }
            _ => return,
        }
        self.dirty = true;
    }

    pub(super) fn event(&mut self, act: Act, event: Event, cx: &mut Cx<'_>) -> bool {
        let Some(view) = cx.view else { return false };
        match (act, event) {
            (Act::Here(target), event) => return self.here.event(target, event, cx),
            (Act::Scroll, event) => return self.scroll.input(event),
            (Act::FilesScroll, event) => {
                return self.files_scroll.input(event)
                    || matches!(event, Event::Scroll(by) if self.scroll.scroll(by));
            }
            (Act::Portal, Event::Drag(drag)) => {
                let Some(act) = self.portal.drag(drag, self.does(), &mut self.scroll) else {
                    return false;
                };
                self.activate(view, act);
                return true;
            }
            (Act::Portal, Event::Press) => {
                // Keyboard activation is a tap, never permission to bypass hold-to-send.
                let act = match self.does() {
                    Some(view::CircleDoes::ChooseFiles) => view::CircleAct::Choose,
                    Some(view::CircleDoes::MakeCode) => view::CircleAct::MakeCode,
                    Some(view::CircleDoes::TapToSend) => view::CircleAct::Send,
                    _ => return false,
                };
                self.activate(view, act);
            }
            (Act::Device(key), Event::Press) => {
                let Some(device) =
                    peers::known(view, key).filter(|device| device.presence.reachable())
                else {
                    return false;
                };
                if self.practice {
                    self.wishes.push(Wish::Peer(device.id.clone()));
                } else if let Some(at) = self.chosen.iter().position(|id| *id == device.id) {
                    self.chosen.remove(at);
                } else {
                    self.chosen.push(device.id.clone());
                }
                self.portal.cancel();
            }
            (Act::Add, Event::Press) => self.choose(cx.link),
            (Act::Remove(index), Event::Press) if self.files.remove(index) => self.new_choice(view),
            (Act::RemoveText | Act::Clear, Event::Press) => {
                if let Some(serial) = self.draft(view).map(|d| d.serial) {
                    cx.ask(Command::ClearStagedText { serial });
                }
                if act == Act::Clear {
                    self.files = Files::default();
                }
                self.new_choice(view);
            }
            (Act::Dismiss, Event::Press) => return self.back(cx),
            (Act::Destinations, Event::Press) => return self.menu.toggle(),
            (Act::Destination(key), Event::Press) => {
                return self.menu.run(key, &self.files, &self.bridge, cx);
            }
            (Act::MenuScroll, event) => return self.menu.scroll.input(event),
            (Act::Search, Event::Press) => return self.menu.focus(),
            (Act::Search, Event::Input(input)) => {
                if input == Input::Cancel {
                    return self.back(cx);
                }
                return self.menu.input(input);
            }
            _ => return false,
        }
        self.dirty = true;
        true
    }

    pub(super) fn editor(&mut self) -> Option<(Act, &mut Editor)> {
        self.menu.editor().map(|editor| (Act::Search, editor))
    }

    pub(super) fn key(&mut self, key: &Keystroke<'_>, cx: &mut Cx<'_>) -> bool {
        if *cx.page != Page::Send {
            return false;
        }
        if matches!(
            key.key,
            KeyValue::Named(NamedKey::GoBack | NamedKey::BrowserBack | NamedKey::Escape)
        ) {
            return self.back(cx);
        }
        if self.menu.open || key.repeat || key.modifiers.alt() {
            return false;
        }
        let paste = matches!(key.key, KeyValue::Character("v" | "V"))
            && (key.modifiers.control() || key.modifiers.meta());
        if !paste && key.key != KeyValue::Named(NamedKey::Paste) {
            return false;
        }
        self.paste(cx);
        self.dirty = true;
        true
    }
}

fn millis(time: Duration) -> u64 {
    u64::try_from(time.as_millis()).unwrap_or(u64::MAX)
}

impl Frame<'_> {
    pub(super) fn send(
        &mut self,
        view: &View,
        page: PageArea,
        state: &mut State,
    ) -> super::flow::PageRange {
        state.visible = true;
        let now = state.time(self.scene.now());
        state.update(view, self.language, now);
        let act = state.portal.tick(self.scene, state.does());
        if act != view::CircleAct::Nothing {
            state.activate(view, act);
            state.update(view, self.language, now);
        }
        let mut scroll = std::mem::take(&mut state.scroll);
        self.scene.describe(
            xen::Description::new(xen::Role::List, page.viewport)
                .target(Action::Send(Act::Scroll))
                .name(self.tr("SEND")),
            |_| {},
        );
        state.menu.anchor = None;
        self.scrolled(
            page,
            &mut scroll,
            Action::Send(Act::Scroll),
            |frame, flow| frame.send_in(view, state, flow, now),
        );
        state.scroll = scroll;
        (&state.scroll).into()
    }

    pub(super) fn send_over(&mut self, page: xen::Rect, state: &mut State) {
        self.destination_menu(page, &mut state.menu);
    }
}
