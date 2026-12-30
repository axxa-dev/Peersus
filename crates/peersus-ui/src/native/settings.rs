//! The Settings page and its tabs. The tabs that stand in files of their own (languages, binds, diagnostics, about) are
//! drawn and driven through the same shape this page has; the extensions' tabs belong to [`super::manage`].
mod about;
mod appearance;
mod binds;
mod device;
mod diagnostics;
mod languages;
mod network;
mod overview;
mod search;

#[cfg(test)]
pub(super) use about::testing::group_edge;

#[cfg(not(target_os = "android"))]
pub(crate) fn run_renderer_sample(args: &[String]) -> Option<std::process::ExitCode> {
    appearance::run_renderer_sample(args)
}

use super::{
    Action,
    flow::{Flow, PageArea, WHEEL_STEP},
    icons, manage,
    room::Cx,
    shell::{Frame, ink},
};
use crate::native::scrollbar::Viewport;
use crate::{
    Page, glyph,
    link::{self, Link},
    settings_index::Target,
    view::{SearchPill, SettingsTab, Sidebar, View},
};
pub(super) use device::{Percent, nearby_trouble_words};
use peersus_core::{
    config::{CustomTheme, SettingsPatch},
    model::Command,
};
use std::time::{Duration, Instant};
use xen::{
    Align, Description, Editor, Element, Event, Input, InputKind, KeyValue, Keystroke, NamedKey,
    Rect, Redraw, Role, Value,
};
use xen_kit::{GlideState, OverflowLine, Tabs, motion::Marker};

const GROUP_GAP: f32 = 28.;

pub(crate) enum Wish {
    Tutorial,
    /// A concrete contribution and device, not a row number in a changing list.
    Manage(Target),
}

fn action(act: Act) -> Action {
    Action::Settings(act)
}

fn patch(cx: &Cx<'_>, patch: SettingsPatch) {
    if !cx.link.is_some_and(Link::read_only) {
        cx.ask(Command::PatchSettings {
            patch: Box::new(patch),
        });
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Field {
    Search,
    Name,
    Colour,
    ThemeName,
    Exchange,
    Filter,
    NewRelay,
    Address,
    Token,
    Timeout,
    Direct,
    Retry,
}

impl Field {
    fn kind(self) -> InputKind {
        match self {
            Self::Search | Self::Filter => InputKind::Search,
            Self::NewRelay | Self::Address => InputKind::Address,
            Self::Token => InputKind::Password,
            Self::Timeout | Self::Direct | Self::Retry => InputKind::Number,
            _ => InputKind::Text,
        }
    }
}

/// The keyboard belongs to one field at a time. Editors are created only as the fields are reached.
#[derive(Default)]
struct Fields {
    active: Option<Field>,
    entries: Vec<(Field, Editor)>,
}

impl Fields {
    fn get(&mut self, field: Field) -> &mut Editor {
        let at = self
            .entries
            .iter()
            .position(|(id, _)| *id == field)
            .unwrap_or_else(|| {
                self.entries.push((field, Editor::new(field.kind(), "")));
                self.entries.len() - 1
            });
        &mut self.entries[at].1
    }

    fn text(&self, field: Field) -> &str {
        self.entries
            .iter()
            .find(|(id, _)| *id == field)
            .map_or("", |(_, editor)| editor.text())
    }

    fn clear(&mut self, field: Field) {
        if let Some((_, editor)) = self.entries.iter_mut().find(|(id, _)| *id == field) {
            editor.set("");
        }
        if self.active == Some(field) {
            self.active = None;
        }
    }
}

/// A single outstanding operation and its answer for the next frame. Dropping the receiver cannot
/// deliver the old operation's answer to a new page or a new selection.
struct Job<T>(Option<tokio::sync::oneshot::Receiver<T>>);

impl<T> Default for Job<T> {
    fn default() -> Self {
        Self(None)
    }
}

impl<T: Send + 'static> Job<T> {
    fn start(
        &mut self,
        link: &Link,
        redraw: Option<&Redraw>,
        task: impl Future<Output = T> + Send + 'static,
    ) {
        let (send, receive) = tokio::sync::oneshot::channel();
        let wake = redraw.cloned();
        self.0 = Some(receive);
        link.executor().spawn(async move {
            let answer = task.await;
            if send.send(answer).is_ok()
                && let Some(redraw) = wake
            {
                redraw.request();
            }
        });
    }

    fn take(&mut self) -> Option<T> {
        use tokio::sync::oneshot::error::TryRecvError;
        let answer = self.0.as_mut()?.try_recv();
        if matches!(answer, Err(TryRecvError::Empty)) {
            return None;
        }
        self.0 = None;
        answer.ok()
    }

    fn busy(&self) -> bool {
        self.0.is_some()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Preference {
    Background,
    PrivateMode,
    SendInstantly,
    ResumeTransfers,
    NearbySend,
    AutoSave,
    TwoFingerSettings,
    BackTwiceToLeave,
    InstallDebuggableBuilds,
    UpdateAutomatically,
    RestartAfterUpdate,
    CollapseToIcons,
    ExtensionPagesApart,
    ReducedMotion,
}

impl Preference {
    fn patch(self, on: bool) -> SettingsPatch {
        let mut patch = SettingsPatch::default();
        match self {
            Self::Background => patch.background = Some(on),
            Self::PrivateMode => patch.private_mode = Some(on),
            Self::SendInstantly => patch.send_instantly = Some(on),
            Self::ResumeTransfers => patch.resume_transfers = Some(on),
            Self::NearbySend => patch.nearby_send = Some(on),
            Self::AutoSave => patch.auto_save = Some(on),
            Self::TwoFingerSettings => patch.two_finger_settings = Some(on),
            Self::BackTwiceToLeave => patch.back_twice_to_leave = Some(on),
            Self::InstallDebuggableBuilds => patch.install_debuggable_builds = Some(on),
            Self::UpdateAutomatically => patch.update_automatically = Some(on),
            Self::RestartAfterUpdate => patch.restart_after_update = Some(on),
            Self::CollapseToIcons => patch.collapse_to_icons = Some(on),
            Self::ExtensionPagesApart => patch.extension_pages_together = Some(!on),
            Self::ReducedMotion => patch.reduced_motion = Some(on),
        }
        patch
    }
}

/// What a press, a key or a wheel on this part of the window is addressed to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Act {
    /// The page, to the wheel.
    Scroll,
    SideScroll,
    Fact(usize),
    Tab(SettingsTab),
    Profile,
    Tutorial,
    Find,
    Hit(usize),
    Field(Field),
    Toggle(Preference, bool),
    Device(device::Act),
    Appearance(appearance::Act),
    Network(network::Act),
    Languages(languages::Act),
    Binds(binds::Act),
    Diagnostics(diagnostics::Act),
    About(about::Act),
}

/// What this part of the window keeps from one frame to the next.
#[derive(Default)]
pub(crate) struct State {
    /// The group that is read now: the one gone to, then the one the page was scrolled to.
    pub(crate) tab: SettingsTab,
    /// Held only while the person tries a palette or a size; no owner setting changes on preview.
    pub(crate) preview_theme: Option<CustomTheme>,
    pub(crate) preview_sizes: Option<(f32, Option<f32>)>,
    renderer: Option<xen::RendererStatus>,
    platform: link::Platform,
    link: Option<Link>,
    redraw: Option<Redraw>,
    wishes: Vec<Wish>,
    facts: [GlideState; 12],
    fields: Fields,
    scroll: Viewport,
    sidebar: Viewport,
    rail_enter: Option<Instant>,
    groups: [(SettingsTab, f32); SettingsTab::ALL.len()],
    compact: bool,
    visible: bool,
    /// The phone shell still paints a departing sheet. It cannot start a second visit or a new watcher.
    away: bool,
    last: Option<SettingsTab>,
    jump: bool,
    /// Where the last jump ended. The group gone to stays the current one until the page is scrolled from there, also when the
    /// page ends before that group can reach its top.
    landed: Option<f32>,
    /// Where the current group began when it was last drawn. A group above it that grows (a list that arrived) does not move what
    /// is read.
    began: Option<(SettingsTab, f32)>,
    selected: Option<SettingsTab>,
    search: search::Search,
    hint: search::Hint,
    device: device::Device,
    appearance: appearance::Appearance,
    network: network::Network,
    languages: languages::State,
    binds: binds::State,
    diagnostics: diagnostics::State,
    about: about::State,
}

impl State {
    pub(super) fn observe_press(&mut self) {
        if self.visible && self.compact {
            self.hint.activity();
        }
    }

    pub(super) fn search_covers(&self, (x, y): (f32, f32)) -> bool {
        self.visible && self.search.bounds.contains(x, y)
    }

    /// Go to a group, also when the Settings page is already on screen.
    pub(crate) fn open(&mut self, tab: SettingsTab) {
        self.tab = tab;
        self.search.close(&mut self.fields);
        self.fields.active = None;
        self.device.menu = false;
        self.selected = None;
        self.jump = true;
    }

    pub(super) fn wishes(&mut self) -> std::vec::Drain<'_, Wish> {
        self.wishes.drain(..)
    }

    pub(super) fn platform(&mut self, platform: &link::Platform) {
        self.platform = platform.clone();
        self.device.platform_changed();
        self.search.invalidate();
        self.languages.platform(platform);
        self.about.platform(platform);
        self.diagnostics.platform(platform);
    }

    pub(super) fn page(&mut self, open: Page) {
        self.away = open != Page::Settings;
        if self.away && self.visible {
            self.visible = false;
            self.search.close(&mut self.fields);
            self.fields.active = None;
            self.leave();
            self.last = None;
            self.hint = Default::default();
            self.scroll = Viewport::default();
            self.selected = None;
        }
    }

    pub(super) fn renderer_changed(&mut self, status: &xen::RendererStatus) {
        self.renderer = Some(status.clone());
        self.diagnostics.renderer_changed(status);
    }

    pub(super) fn focus(&mut self, focused: bool, _cx: &mut Cx<'_>) -> bool {
        self.device.focused = focused;
        self.languages.focus(focused);
        self.about.focus(focused);
        self.diagnostics.focus(focused);
        focused && self.visible
    }

    pub(crate) fn recording(&self) -> bool {
        self.binds.recording()
    }

    pub(super) fn key_up(&mut self, key: &Keystroke<'_>) -> bool {
        self.binds.key_up(key)
    }

    /// The group that is read now, by how far the page is scrolled.
    fn follow_scroll(&mut self) {
        let offset = self.scroll.offset();
        if self
            .landed
            .is_some_and(|landed| (landed - offset).abs() < 1.)
        {
            return;
        }
        self.landed = None;
        let shown = SettingsTab::shown();
        let tops = self.groups.map(|(_, top)| top);
        let end = offset + 1. >= self.scroll.limit();
        let current = crate::view::current_group(&tops[..shown.len()], offset, 80., end);
        self.tab = shown[current.unwrap_or(0)];
        self.last = Some(self.tab);
    }

    /// Whether any part of a group stands within `part` of the page.
    fn group_within(&self, group: SettingsTab, part: std::ops::Range<f32>) -> bool {
        let shown = &self.groups[..SettingsTab::shown().len()];
        let Some(at) = shown.iter().position(|(tab, _)| *tab == group) else {
            return false;
        };
        shown[at].1 < part.end && shown.get(at + 1).is_none_or(|(_, next)| *next > part.start)
    }

    fn leave(&mut self) {
        self.device.leave();
        self.appearance.leave();
        self.network.leave(&mut self.fields);
        self.preview_theme = None;
        self.preview_sizes = None;
    }

    pub(super) fn back(&mut self, _cx: &mut Cx<'_>) -> bool {
        if self.device.menu {
            self.device.menu = false;
        } else if self.search.open.is_open() {
            self.search.close(&mut self.fields);
        } else if self.fields.active.take().is_none() {
            return false;
        }
        true
    }

    /// Once, when the window exists: `redraw` asks for a frame from any thread.
    pub(super) fn mounted(&mut self, redraw: Redraw, link: Option<&Link>) {
        self.link = link.cloned();
        self.redraw = Some(redraw.clone());
        self.device.watch(&self.platform, link, &redraw);
        self.languages.mounted(redraw.clone(), link);
        self.binds.mounted(redraw.clone(), link);
        self.diagnostics.mounted(redraw.clone(), link);
        self.about.mounted(redraw.clone(), link);
    }

    /// Each time the owner's snapshot changed, before the frame that shows it.
    pub(super) fn refreshed(&mut self, view: &View, link: Option<&Link>) {
        self.search.invalidate();
        self.device
            .refresh(view, &mut self.fields, &mut self.preview_sizes);
        self.network.refresh(view, &mut self.fields);
        self.appearance.refresh(view, &mut self.fields);
        self.languages.refreshed(view, link);
        self.binds.refreshed(view, link);
        self.diagnostics.refreshed(view, link);
        self.about.refreshed(view, link);
    }

    /// What the person did to `act`. Returns whether a frame is needed.
    pub(super) fn event(&mut self, act: Act, event: Event, cx: &mut Cx<'_>) -> bool {
        self.hint.activity();
        let handled = match (act, event) {
            (Act::Scroll, event) => self.scroll.input(event),
            (Act::SideScroll, event) => self.sidebar.input(event),
            (Act::Fact(index), event) => self
                .facts
                .get_mut(index)
                .is_some_and(|line| OverflowLine::changed(&event, line)),
            (Act::Tab(tab), Event::Press) => {
                self.open(tab);
                true
            }
            (Act::Profile, Event::Press) => {
                self.open(Sidebar::PROFILE);
                true
            }
            (Act::Tutorial, Event::Press) => {
                self.wishes.push(Wish::Tutorial);
                true
            }
            (Act::Find, Event::Press) => {
                self.search.toggle(&mut self.fields);
                true
            }
            (Act::Hit(index), Event::Press) => {
                let Some(entry) = self.search.hits.get(index) else {
                    return false;
                };
                let target = entry.target.clone();
                self.open(target.tab());
                self.selected = Some(self.tab);
                if matches!(self.tab, SettingsTab::Extensions | SettingsTab::Permissions) {
                    self.wishes.push(Wish::Manage(target));
                }
                true
            }
            (Act::Field(field), Event::Press) => {
                self.fields.active = Some(field);
                true
            }
            (Act::Field(field), Event::Input(input)) => self.input(field, input),
            (Act::Toggle(which, on), Event::Press) => {
                patch(cx, which.patch(!on));
                true
            }
            (Act::Device(act), event) => self.device_event(act, event, cx),
            (Act::Appearance(act), event) => self.appearance_event(act, event, cx),
            (Act::Network(act), event) => self.network.event(act, event, cx, &mut self.fields),
            (Act::Languages(act), event) => self.languages.event(act, event, cx),
            (Act::Binds(act), event) => self.binds.event(act, event, cx),
            (Act::Diagnostics(act), event) => self.diagnostics.event(act, event, cx),
            (Act::About(act), event) => self.about.event(act, event, cx),
            _ => false,
        };
        if self.about.take_replay() {
            self.wishes.push(Wish::Tutorial);
        }
        handled
    }

    fn input(&mut self, field: Field, input: Input) -> bool {
        if self.fields.active != Some(field) {
            return false;
        }
        match input {
            Input::Blur | Input::Cancel | Input::Dismiss | Input::Complete | Input::Submit => {
                if input == Input::Cancel && field == Field::Search {
                    self.search.close(&mut self.fields);
                }
                self.fields.active = None;
            }
            Input::Type => match field {
                Field::Search => self.search.typed(&mut self.fields),
                Field::Colour => self
                    .appearance
                    .colour(&self.fields, &mut self.preview_theme),
                Field::Filter => self.network.filter(&self.fields),
                _ => {}
            },
            _ => return false,
        }
        true
    }

    /// The field of this part that holds the keyboard, if one does.
    pub(super) fn editor(&mut self) -> Option<(Act, &mut Editor)> {
        if !self.visible || self.device.menu {
            return None;
        }
        if let Some(field) = self.fields.active {
            return Some((Act::Field(field), self.fields.get(field)));
        }
        if self.search.searching(&self.fields) {
            return None;
        }
        match self.tab {
            SettingsTab::Languages => self
                .languages
                .editor()
                .map(|(act, editor)| (Act::Languages(act), editor)),
            SettingsTab::Binds => self
                .binds
                .editor()
                .map(|(act, editor)| (Act::Binds(act), editor)),
            SettingsTab::Diagnostics => self
                .diagnostics
                .editor()
                .map(|(act, editor)| (Act::Diagnostics(act), editor)),
            SettingsTab::About => self
                .about
                .editor()
                .map(|(act, editor)| (Act::About(act), editor)),
            _ => None,
        }
    }

    /// A key, before the field that holds the keyboard sees it. Returns whether it was taken.
    pub(super) fn key(&mut self, key: &Keystroke<'_>, cx: &mut Cx<'_>) -> bool {
        if !self.visible || (*cx.page != Page::Settings && !self.compact) {
            return false;
        }
        self.hint.activity();
        if self.recording() {
            return self.binds.key(key, cx);
        }
        if matches!(
            key.key,
            KeyValue::Named(NamedKey::GoBack | NamedKey::Escape)
        ) && self.back(cx)
        {
            return true;
        }
        if self.device.menu {
            return false;
        }
        let handled = match self.tab {
            SettingsTab::Languages => self.languages.key(key, cx),
            SettingsTab::Binds => self.binds.key(key, cx),
            SettingsTab::Diagnostics => self.diagnostics.key(key, cx),
            SettingsTab::About => self.about.key(key, cx),
            _ => false,
        };
        if handled || self.editor().is_some() {
            return handled;
        }
        if self.device_key(key, cx) {
            return true;
        }
        !self.compact && self.search.carry(key, &mut self.fields)
    }
}

impl Frame<'_> {
    /// Settings can be a page under the bar or a sheet in front of it.
    pub(super) fn settings(
        &mut self,
        view: &View,
        page: PageArea,
        state: &mut State,
        manage: &mut manage::State,
    ) -> super::flow::PageRange {
        let rect = page.clear();
        let compact = self.form.settings_places_come_from_the_top();
        let first = !state.visible;
        if first && !state.away {
            state.about.begin_visit(view);
        }
        let changed = state.last != Some(state.tab) || compact != state.compact;
        let now = self.scene.now();
        if changed {
            state.jump = true;
            state.last = Some(state.tab);
            state.compact = compact;
        }
        state.visible = !state.away;
        if first && !compact && !view.settings.reduced_motion {
            state.rail_enter = Some(now);
        }
        state.device.menu_room = rect;
        if let Some(theme) = &state.preview_theme {
            self.palette = crate::theme::Palette::custom(theme);
        }
        let margin = self.form.page_side_margin();
        let side = if compact {
            if page.top > 0. {
                self.scene.quad(page.viewport, 0., ink(self.palette.raised));
            }
            0.
        } else {
            self.settings_sidebar(view, rect, state)
        };
        let right = if compact { search::CLEAR } else { margin };
        let body = rect.at(
            side + margin,
            0.,
            (rect.w - side - margin - right).max(0.),
            rect.h,
        );
        let searching = state.search.searching(&state.fields);
        if state.search.showing != searching {
            if searching {
                state.leave();
            }
            state.scroll = Viewport::default();
            state.search.showing = searching;
            // The group that was read before the search is read again after it.
            state.jump = !searching;
        }
        if !searching && state.visible {
            state.prepare_device(view, self);
            state.prepare_appearance(view);
            state.network.prepare();
        }
        let padding = self.form.page_vertical_padding();
        // One document in both forms, each group under its heading; the sidebar and the phone's rail go to a group and show
        // which one is read. The search control floats over the document and its clearance scrolls with the last row.
        let foot = SearchPill::CLEAR + padding;
        if searching {
            state
                .search
                .update(view, self, &state.fields, &state.platform, body.w);
        }
        let document = PageArea {
            viewport: body.band(-page.top, body.h + page.top + page.bottom),
            top: page.top + padding,
            bottom: page.bottom,
            pinned: false,
        };
        self.settings_sheet(view, document, foot, state, manage);
        if body.h > 0. {
            state.jump = false;
        }
        self.search_pill(rect, body, state, view.settings.reduced_motion);
        if compact && state.visible && state.platform.back.is_some() {
            state.hint.paint(self, view, state.link.as_ref());
        }
        (&state.scroll).into()
    }

    fn settings_sheet(
        &mut self,
        view: &View,
        document: PageArea,
        foot: f32,
        state: &mut State,
        manage: &mut manage::State,
    ) {
        let area = document.clear();
        let mut measured = Flow {
            x: area.x,
            w: area.w,
            y: 0.,
            draw: false,
        };
        self.settings_groups(view, &mut measured, state, manage);
        let height = measured.y + foot;
        let extent = document.top + height + document.bottom;
        // A page that became shorter moves what is read by itself when it is fitted.
        let held = state.scroll.offset();
        if !state
            .scroll
            .fit(document.viewport.h, extent, self.wheel_step())
        {
            return;
        }
        if !state.search.showing {
            let groups = &state.groups[..SettingsTab::shown().len()];
            // What an extension's list asks to show moves only who reads that list.
            if let Some((_, anchor)) = manage.take_anchor().filter(|(tab, _)| *tab == state.tab)
                && let Some((_, top)) = groups.iter().find(|(tab, _)| *tab == state.tab)
            {
                state
                    .scroll
                    .scroll_to(top + self.group_title_height(state.tab) + GROUP_GAP + anchor);
                state.landed = Some(state.scroll.offset());
            } else if state.jump {
                state.scroll.scroll_to_anchor(groups, &state.tab);
                state.landed = Some(state.scroll.offset());
            } else if let Some((tab, before)) = state.began
                && let Some((_, top)) = groups.iter().find(|(which, _)| *which == tab)
                && (top - before).abs() >= 0.5
            {
                let still = state
                    .landed
                    .is_some_and(|landed| (landed - held).abs() < 1.);
                state.scroll.scroll_to(held + top - before);
                state.landed = still.then(|| state.scroll.offset());
            }
            let read = state.tab;
            state.follow_scroll();
            if state.tab != read && !state.compact {
                // The sidebar of this frame is painted already.
                self.scene.request_frame_in(Duration::ZERO);
            }
            state.began = state
                .groups
                .iter()
                .find(|(tab, _)| *tab == state.tab)
                .copied();
            let offset = state.scroll.offset();
            let shown = offset..offset + document.viewport.h;
            // The relays are asked only for somebody who sees them.
            if state.group_within(SettingsTab::Network, shown.clone()) {
                state.network.seen(state.link.as_ref());
            }
            // A binding being recorded out of sight would take the keys meant for what is in sight.
            if state.recording() && !state.group_within(SettingsTab::Binds, shown) {
                state.binds.stop();
            }
        }
        // A field that is written in stands above the search control, which floats over the foot of the page.
        let room = area.band(0., (area.h - foot).max(0.));
        state.scroll.follow(room);
        // The scroll range is already fitted above. A lifted relay can cast into the page
        // margins without enlarging the wheel target or scrolling past either end.
        let viewport = document.viewport;
        let body = viewport.band(-state.scroll.offset(), extent);
        let wheel = if state.compact {
            viewport
        } else {
            let margin = self.form.page_side_margin();
            viewport.at(-margin, 0., viewport.w + 2. * margin, viewport.h)
        };
        self.watch_scroll(wheel, action(Act::Scroll));
        self.scene.on_scroll(wheel, action(Act::Scroll));
        let before = self.faces.written.take();
        self.clipped(state.network.lift_clip(viewport.intersect(body)), |frame| {
            let mut flow = Flow {
                x: body.x,
                w: body.w,
                y: body.y + document.top,
                draw: true,
            };
            frame.settings_groups(view, &mut flow, state, manage);
        });
        self.keep_written(&mut state.scroll, room, before);
        let rail = if state.compact {
            // The group buttons must clear the fixed header when Settings is a page.
            // Their lane is shorter, but a track press still moves one full viewport.
            PageArea {
                viewport: viewport.at(0., 0., viewport.w + search::CLEAR, viewport.h),
                top: document.top - self.form.page_vertical_padding(),
                ..document
            }
        } else {
            wheel.into()
        };
        if let Some(track) = self.scrollbar(rail, &mut state.scroll, action(Act::Scroll))
            && state.compact
            && !state.search.showing
            && rail.clear().h > 64.
        {
            self.group_marks(rail.clear(), state, track);
        }
    }

    fn group_title_height(&self, which: SettingsTab) -> f32 {
        self.faces
            .bold
            .measure(self.tr(which.title()), 26. * self.scene.text_scale)
            .height
    }

    fn settings_groups(
        &mut self,
        view: &View,
        flow: &mut Flow,
        state: &mut State,
        manage: &mut manage::State,
    ) {
        if state.search.showing {
            return self.settings_hits(flow, &state.search);
        }
        for (index, &which) in SettingsTab::shown().iter().enumerate() {
            if !flow.draw {
                state.groups[index] = (which, flow.y);
            }
            let title = flow.take(self.group_title_height(which));
            if flow.draw {
                self.label(self.tr(which.title()), 26., self.palette.text, true)
                    .align(if state.compact {
                        Align::Center
                    } else {
                        Align::Start
                    })
                    .shrink_to_fit(12.)
                    .paint(self.scene, title);
                if state.selected == Some(which) {
                    icons::ring(self.scene, title, 12., self.palette.receive);
                }
            }
            flow.gap(GROUP_GAP);
            match which {
                SettingsTab::Overview => self.overview(view, flow, &mut state.facts),
                SettingsTab::Device => self.settings_device(view, flow, state),
                SettingsTab::Appearance => self.settings_appearance(view, flow, state),
                SettingsTab::Themes => self.settings_themes(view, flow, state),
                SettingsTab::Network => self.settings_network(view, flow, state),
                SettingsTab::About => self.settings_about_in(view, flow, &mut state.about),
                SettingsTab::Languages => {
                    self.settings_languages_in(view, flow, &mut state.languages)
                }
                SettingsTab::Binds => self.settings_binds_in(view, flow, &mut state.binds),
                SettingsTab::Diagnostics => {
                    self.settings_diagnostics_in(view, flow, &mut state.diagnostics)
                }
                SettingsTab::Extensions | SettingsTab::Permissions => {
                    let tab = flow.take(self.manage_height(view, flow.w, manage, which));
                    if flow.draw && self.scene.visible(tab).h > 0. {
                        if which == SettingsTab::Permissions {
                            self.manage_permissions(view, tab, manage);
                        } else {
                            self.manage(view, tab, manage);
                        }
                    }
                }
            }
            if index + 1 < SettingsTab::shown().len() {
                flow.gap(GROUP_GAP);
            }
        }
    }

    fn settings_sidebar(&mut self, view: &View, area: Rect, state: &mut State) -> f32 {
        let target = Sidebar::WIDE
            .min(area.w - 2. * self.form.page_side_margin() - Sidebar::NARROW)
            .max(Sidebar::NARROW);
        let width = if let Some(start) = state.rail_enter {
            let from = if view.settings.collapse_to_icons {
                Sidebar::NARROW
            } else {
                0.
            };
            let ms = Sidebar::duration_ms(from, target, view.settings.reduced_motion);
            let progress = self.scene.entrance(start, Duration::from_millis(ms));
            if progress >= 1. {
                state.rail_enter = None;
            }
            from + (target - from) * progress
        } else {
            target
        };
        let bar = area.at(0., 0., width, area.h);
        self.scene.quad(bar, 0., ink(self.palette.sidebar));
        let row = 50.;
        let height = (row * SettingsTab::shown().len() as f32 + 64.).max(bar.h);
        let tab_top = |index: usize, which| {
            if which == Sidebar::FOOT {
                height - 108.
            } else {
                6. + row * index as f32
            }
        };
        if state.jump
            && state.sidebar.fit(bar.h, height, WHEEL_STEP)
            && let Some(index) = SettingsTab::shown()
                .iter()
                .position(|tab| *tab == state.tab)
        {
            let top = tab_top(index, state.tab);
            state.sidebar.reveal(top..top + row - 6.);
        }
        if height > bar.h {
            self.watch_scroll(bar, action(Act::SideScroll));
        }
        let Self {
            scene,
            palette,
            language,
            form,
            reduced,
            bounds,
            faces,
            pictures,
        } = self;
        state.sidebar.content(
            scene,
            bar,
            height,
            WHEEL_STEP,
            action(Act::SideScroll),
            |scene, body| {
                let mut frame = Frame {
                    scene,
                    palette: *palette,
                    language: *language,
                    form: *form,
                    reduced: *reduced,
                    bounds: *bounds,
                    faces,
                    pictures,
                };
                let names = Sidebar::names_at(width) > 0. && width > 86.;
                for (index, &which) in SettingsTab::shown().iter().enumerate() {
                    let y = tab_top(index, which);
                    let rect = body.at(0., y, width, row - 6.);
                    let id = action(Act::Tab(which));
                    let current = state.tab == which;
                    let hover = frame.scene.feedback.hovered == Some(id)
                        || frame.scene.feedback.focused == Some(id);
                    let fill = if current || hover {
                        palette.surface
                    } else {
                        palette.sidebar
                    };
                    let caption = frame.tr(which.title());
                    let description = Description::new(Role::Tab, rect)
                        .name(caption)
                        .target(id)
                        .value(Value::Selected(current));
                    let open = frame.near_or(id, current);
                    frame.scene.describe(description, |scene| {
                        scene.quad(rect, 12., ink(fill));
                        if current {
                            scene.quad(rect.at(14., 13., 3., 18.), 2., ink(palette.active_icons));
                        }
                        let icon =
                            rect.at(if names { 29. } else { 11. }, 11., glyph::LIST, glyph::LIST);
                        let line = if current {
                            palette.text
                        } else {
                            glyph::resting_ink(palette)
                        };
                        icons::on(
                            scene,
                            icon,
                            glyph::name_of_tab(which),
                            (palette.send, line, fill),
                            open,
                        );
                        scene.control(rect, id);
                    });
                    if names {
                        frame.cut_line(
                            rect.at(63., 0., (rect.w - 77.).max(0.), rect.h),
                            caption,
                            15.,
                            if current { palette.text } else { palette.muted },
                        );
                    }
                    if !names || frame.width(caption, 15., false) > rect.w - 77. {
                        frame.tip(id, rect, caption);
                    }
                }
                let profile = body.at(0., body.h - 58., width, 52.);
                let name = &view.settings.device_name;
                let id = action(Act::Profile);
                frame.scene.describe(
                    Description::new(Role::Button, profile)
                        .target(id)
                        .name(name),
                    |s| {
                        if s.feedback.hovered == Some(id) {
                            s.quad(profile, 12., ink(palette.surface));
                        }
                        s.control(profile, id);
                    },
                );
                frame.avatar(
                    profile.at(if names { 14. } else { 4. }, 8., 36., 36.),
                    view.profile_picture,
                    name,
                );
                if names {
                    let fit = Sidebar::fit_name(name, Sidebar::PROFILE_CHARACTERS);
                    frame.cut_line(
                        profile.at(62., 0., (profile.w - 76.).max(0.), 52.),
                        &fit,
                        15.,
                        palette.text,
                    );
                    if fit != *name {
                        frame.tip(id, profile, name);
                    }
                } else {
                    frame.tip(id, profile, name);
                }
            },
        );
        self.scrollbar(bar, &mut state.sidebar, action(Act::SideScroll));
        width
    }

    /// What this part draws over the whole window, after the page and the bar: its dialogs and sheets.
    pub(super) fn settings_over(&mut self, view: &View, state: &mut State) {
        if view.settings.reduced_motion
            && let Some(id @ Action::Settings(Act::Fact(_))) = self.scene.feedback.pressed
        {
            self.held_tip(id);
        }
        for line in &mut state.facts {
            line.finish_frame();
        }
        self.settings_languages_over(view, &mut state.languages);
        self.settings_binds_over(view, &mut state.binds);
        self.settings_diagnostics_over(view, &mut state.diagnostics);
        self.settings_about_over(view, state);
        if state.visible {
            self.settings_language_menu(view, state);
        }
    }

    fn setting_note(&mut self, flow: &mut Flow, english: &str) {
        self.words(flow, self.tr(english), 13., self.palette.muted, false);
    }

    fn setting_title(&mut self, flow: &mut Flow, english: &str) {
        self.words(flow, self.tr(english), 16., self.palette.text, true);
        flow.gap(6.);
    }

    fn setting_toggle(
        &mut self,
        flow: &mut Flow,
        title: &str,
        note: &str,
        on: bool,
        which: Preference,
    ) {
        let wide = self.form == crate::view::Form::Wide;
        let start = flow.y;
        self.card(flow, |frame, flow| {
            if wide {
                let top = flow.y;
                let width = flow.w;
                flow.w = (width - 48.).max(0.);
                frame.words(flow, frame.tr(title), 16., frame.palette.text, true);
                frame.setting_note(flow, note);
                flow.w = width;
                flow.y = flow.y.max(top + 28.);
                if flow.draw {
                    let track = Rect::new(
                        flow.x + width - 48.,
                        top + (flow.y - top - 28.) / 2.,
                        48.,
                        28.,
                    );
                    frame.setting_track(track, frame.tr(title), on, Act::Toggle(which, on), true);
                }
            } else {
                frame.setting_switch(flow, title, on, Act::Toggle(which, on), true);
                flow.gap(4.);
                frame.setting_note(flow, note);
            }
        });
        if wide && on && flow.draw {
            icons::ring(
                self.scene,
                Rect::new(flow.x, start, flow.w, flow.y - start),
                12.,
                self.palette.send,
            );
        }
        flow.gap(14.);
    }

    fn setting_switch(&mut self, flow: &mut Flow, title: &str, on: bool, act: Act, enabled: bool) {
        let top = flow.y;
        let width = flow.w;
        flow.w = (width - 56.).max(0.);
        let title = self.tr(title);
        self.words(flow, title, 16., self.palette.text, true);
        flow.w = width;
        flow.y = flow.y.max(top + 24.);
        if flow.draw {
            let track = Rect::new(flow.x + width - 44., top, 44., 24.);
            self.setting_track(track, title, on, act, enabled);
        }
    }

    fn setting_track(&mut self, rect: Rect, title: &str, on: bool, act: Act, enabled: bool) {
        let mut theme = self.kit();
        theme.control = ink(self.palette.border);
        if self.form == crate::view::Form::Wide {
            theme.text = ink(self.palette.muted);
        }
        let switch = xen_kit::Switch::new(action(act), on, &theme).named(title);
        if enabled {
            switch.paint(self.scene, rect);
        } else {
            self.scene.inert(rect, |scene| switch.paint(scene, rect));
        }
    }

    fn settings_field(&mut self, rect: Rect, fields: &mut Fields, field: Field, name: &str) {
        if self.scene.visible(rect).h <= 0. {
            return;
        }
        let focused = fields.active == Some(field);
        self.field(
            rect,
            action(Act::Field(field)),
            fields.get(field),
            self.tr(name),
            focused,
        );
    }

    fn setting_input(&mut self, flow: &mut Flow, fields: &mut Fields, field: Field, name: &str) {
        let rect = flow.take(if self.form == crate::view::Form::Wide {
            34.
        } else {
            42.
        });
        if flow.draw {
            self.settings_field(rect, fields, field, name);
        }
    }

    fn choice_width(&self, label: &str) -> f32 {
        self.width(label, 15., false) + 2. * 24.
    }

    /// The desktop selector wraps its labels; each option keeps its own width.
    /// Xen supplies the same moving marker as the equal-width phone control.
    pub(super) fn measured_choices<const N: usize>(
        &mut self,
        area: Rect,
        options: [(&str, Action); N],
        selected: usize,
        marker: &mut Marker,
        reduced: bool,
        (role, accent): (Role, super::shell::Rgb),
    ) {
        use xen_kit::motion::{Brush, Slime};
        let widths = options.map(|(label, _)| self.choice_width(label));
        let total = widths.iter().sum::<f32>();
        let panel = area.at(0., 0., area.w.min(total + 8.), area.h);
        let lane = panel.inset(4., 4.);
        if lane.w <= 0. || lane.h <= 0. || selected >= N {
            return;
        }
        let scale = lane.w / total;
        let p = self.palette;
        self.scene.quad(panel, 14., ink(p.border));
        self.scene.quad(panel.inset(1., 1.), 13., ink(p.raised));
        let mut left = 0.;
        let cells = widths.map(|width| {
            let rect = Rect::new(left, 0., width * scale, lane.h);
            left += rect.w;
            rect
        });
        marker.paint(
            self.scene,
            lane,
            cells[selected],
            Brush {
                ink: ink(accent),
                radius: 10.,
            },
            &Slime::DEFAULT,
            reduced,
        );
        for (index, ((label, id), cell)) in options.into_iter().zip(cells).enumerate() {
            let rect = lane.at(cell.x, cell.y, cell.w, cell.h);
            let on = index == selected;
            self.scene.describe(
                Description::new(role, rect)
                    .name(label)
                    .target(id)
                    .value(Value::Selected(on)),
                |s| {
                    s.control(rect, id);
                    s.cursor(rect, xen::Cursor::Pointer);
                },
            );
            let colour = if on {
                (xen_kit::SegmentLook::default().foreground)(ink(accent))
            } else {
                ink(p.muted)
            };
            self.faces
                .regular
                .label(label, 15., colour)
                .align(Align::Center)
                .shrink_to_fit(10.)
                .paint(self.scene, rect);
            if self.scene.feedback.focused == Some(id) {
                icons::ring(self.scene, rect, 10., p.text);
            }
        }
    }

    fn setting_choices<const N: usize>(
        &mut self,
        rect: Rect,
        options: [(&str, Act); N],
        selected: usize,
        marker: &mut Marker,
        reduced: bool,
        enabled: bool,
    ) {
        if self.scene.visible(rect).h <= 0. {
            return;
        }
        let labels = options.map(|(words, _)| self.tr(words));
        if self.form == crate::view::Form::Wide && enabled {
            let accent = if matches!(
                options.first(),
                Some((_, Act::Appearance(appearance::Act::Renderer(_))))
            ) {
                (240, 240, 236)
            } else {
                self.palette.send
            };
            self.measured_choices(
                rect,
                std::array::from_fn::<_, N, _>(|i| (labels[i], action(options[i].1))),
                selected,
                marker,
                reduced,
                (Role::Tab, accent),
            );
            return;
        }
        let mut theme = self.kit();
        let widest = labels
            .iter()
            .map(|name| self.width(name, 14., false))
            .fold(1., f32::max);
        let share = ((rect.w - 8.) / N as f32 - 6.).max(1.);
        theme.text_size = (15. * share / widest).clamp(10., 15.);
        let choices = Tabs::segmented(&labels, selected, marker, &theme)
            .reduced_motion(reduced)
            .on_select(|i| action(options[i].1));
        if enabled {
            choices.paint(self.scene, rect);
        } else {
            self.scene.inert(rect, |scene| choices.paint(scene, rect));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        native::{
            App,
            tests::{casters, darker, named, rgb, shot, shot_at},
        },
        view::tests::{peer, snapshot_with},
    };
    use xen::{Headless, Pointer, Scroll};

    #[test]
    fn the_apart_switch_saves_the_opposite_of_pages_together() {
        assert_eq!(
            Preference::ExtensionPagesApart
                .patch(true)
                .extension_pages_together,
            Some(false)
        );
        assert_eq!(
            Preference::ExtensionPagesApart
                .patch(false)
                .extension_pages_together,
            Some(true)
        );
    }

    fn showing(tab: SettingsTab, size: (u32, u32)) -> Headless<App> {
        let mut snapshot =
            snapshot_with(vec![peer("Desk", true), peer("Atlas", false)], Vec::new());
        snapshot.settings.device_name = "Studio".into();
        snapshot.settings.reduced_motion = true;
        let mut app = App::showing(View::of(&snapshot));
        app.page = Page::Settings;
        app.settings.open(tab);
        let mut host = Headless::new(app, size.0, size.1);
        host.frame();
        host
    }

    fn shows(host: &Headless<App>, text: &str) -> bool {
        let scene = host.scene();
        scene.primitives.iter().any(|p|matches!(p,xen::Primitive::Text{range,..} if scene.text.get(range.clone())==Some(text)))
    }

    fn assert_choice(host: &Headless<App>, choices: &[&str], selected: &str) {
        for &name in choices {
            assert_eq!(
                host.find(Role::Tab, name).unwrap().value,
                Value::Selected(name == selected),
                "{name}"
            );
        }
    }

    #[test]
    fn the_search_shadow_follows_the_floating_shape_not_the_settings_cards() {
        let size = (1200, 780);
        let mut host = showing(SettingsTab::Overview, size);
        change_view(&mut host, |v| {
            v.settings.theme = peersus_core::config::Theme::Light
        });
        let button = host.find(Role::Button, "Search settings").unwrap().bounds;
        for open in [false, true] {
            if open {
                assert!(host.click_on(Role::Button, "Search settings"));
                host.frame();
            }
            let [shape]: [_; 1] = casters(&host, 20.).try_into().unwrap();
            assert_eq!(shape.w > button.w, open);
            assert!(casters(&host, 16.).is_empty());
            let x = shape.x + shape.w;
            let y = shape.y + shape.h / 2. + 5.;
            darker(
                rgb(&mut host, size, x + 3., y),
                rgb(&mut host, size, x + 25., y),
            );
            shot(
                &mut host,
                if open {
                    "settings-search-open"
                } else {
                    "settings-search-closed"
                },
            );
        }
    }

    #[test]
    fn settings_sidebar_profile_controls_and_search_have_one_keyboard() {
        let mut host = showing(SettingsTab::Overview, (1200, 780));
        assert!(shows(&host, "HOW THINGS STAND"));
        assert!(shows(&host, "2 (1 online)"));
        assert!(host.find(Role::Button, "Show the tutorial again").is_some());
        shot(&mut host, "settings-overview");
        assert!(host.click_on(Role::Button, "Studio"));
        host.frame();
        assert!(shows(&host, "THIS DEVICE"));
        shot(&mut host, "settings-device");
        assert!(host.click_on(Role::TextField, "Device name"));
        host.frame();
        host.type_text("x");
        host.frame();
        assert!(host.app().settings.fields.text(Field::Name).contains('x'));
        assert!(!host.app().settings.search.open.is_open());
        host.key(Keystroke::new(KeyValue::Named(NamedKey::Escape)));
        host.frame();
        host.type_text("lang");
        host.frame();
        assert!(host.find(Role::Button, "Language · Device").is_some());
        assert_eq!(host.app().settings.fields.text(Field::Search), "lang");
        shot(&mut host, "settings-results");
        for _ in 0..4 {
            host.key(Keystroke::new(KeyValue::Named(NamedKey::Backspace)));
        }
        host.frame();
        assert!(shows(&host, "THIS DEVICE"));
        assert!(!host.app().settings.search.open.is_open());
        let button = host.find(Role::Button, "Search settings").unwrap().bounds;
        assert_eq!(button.w, SearchPill::SIZE);
        assert!(host.click_on(Role::Button, "Search settings"));
        host.frame();
        assert_eq!(
            host.find(Role::Button, "Search settings").unwrap().bounds,
            button
        );
        host.type_text("theme");
        host.frame();
        assert!(host.click_on(Role::Button, "CUSTOM THEME · Themes"));
        host.frame();
        assert_eq!(host.app().settings.tab, SettingsTab::Themes);
        assert!(!host.app().settings.search.open.is_open());
        assert!(shows(&host, "MORE THEMES"));
        assert!(!shows(&host, "Bar position"));
        shot(&mut host, "settings-themes");
        assert!(host.click_on(Role::Tab, "Appearance"));
        host.frame();
        assert!(shows(&host, "Bar position"));
        assert!(!shows(&host, "MORE THEMES"));
        shot(&mut host, "settings-appearance");
        assert!(host.click_on(Role::Tab, "Network"));
        host.frame();
        assert!(host.find(Role::TextField, "Search relays").is_some());
        shot(&mut host, "settings-network");
    }

    #[test]
    fn the_sheet_runs_under_the_search_control_and_its_end_stands_clear_of_it() {
        for size in [(390, 844), (1200, 780)] {
            let mut host = showing(SettingsTab::Device, size);
            let search =
                |host: &Headless<App>| host.find(Role::Button, "Search settings").unwrap().bounds;
            let under = |host: &Headless<App>| {
                let pill = search(host);
                host.scene().described().iter().any(|d| {
                    !d.blocked
                        && !matches!(d.target, Some(Action::Scrollbar(_)))
                        && matches!(d.role, Role::Switch | Role::TextField | Role::Slider)
                        && d.bounds.h > 0.
                        && d.bounds.y < pill.y + pill.h
                        && d.bounds.y + d.bounds.h > pill.y
                })
            };
            // Mid-page the sheet is painted down to the foot of the page: rows stand beside and below the control's top.
            // Do not assume one particular switch is just above the fold.
            // Move in increments smaller than the pill until one crosses it.
            for _ in 0..30 {
                if under(&host) {
                    break;
                }
                scroll(&mut host, Scroll::Pixels(20.));
            }
            let pill = search(&host);
            let lowest = host
                .scene()
                .described()
                .iter()
                .filter(|d| {
                    !d.blocked
                        && !matches!(d.target, Some(Action::Scrollbar(_)))
                        && matches!(d.role, Role::Switch | Role::TextField | Role::Slider)
                })
                .map(|d| d.bounds.y + d.bounds.h)
                .fold(0., f32::max);
            assert!(under(&host));
            assert!(
                lowest > pill.y,
                "{size:?}: rows end at {lowest}, the control starts at {}",
                pill.y
            );
            // At the end of the sheet nothing a person edits is left under it.
            for _ in 0..60 {
                let before = host.app().settings.scroll.offset();
                scroll(&mut host, Scroll::Pixels(400.));
                if host.app().settings.scroll.offset() == before {
                    break;
                }
            }
            assert_eq!(
                host.app().settings.scroll.offset(),
                host.app().settings.scroll.limit()
            );
            assert!(
                !under(&host),
                "{size:?}: a control ends under the search control"
            );
        }
    }

    #[test]
    fn phone_group_marks_scroll_the_sheet_and_language_picker_covers_search() {
        const SIZE: (u32, u32) = (420, 900);
        let mut host = showing(SettingsTab::Overview, SIZE);
        assert!(shows(&host, "HOW THINGS STAND"));
        assert!(host.find(Role::Button, "Show the tutorial again").is_some());
        assert!(!shows(&host, "Settings"));
        for tab in SettingsTab::shown() {
            assert!(named(&host, Role::Tab).iter().any(|s| s == tab.title()));
        }
        let (lane, _, limit) = crate::native::tests::bar(&host, action(Act::Scroll));
        let state = &host.app().settings;
        let device = state
            .groups
            .iter()
            .find(|(tab, _)| *tab == SettingsTab::Device)
            .unwrap()
            .1;
        let mark = host.find(Role::Tab, "Device").unwrap().bounds;
        let content = limit + lane.y + lane.h;
        let expected = lane.y + 19. + ((lane.h - 6.) * device / content).max(24.);
        assert!(
            (mark.y + mark.h / 2. - expected).abs() < 0.1,
            "{mark:?} / {expected}"
        );
        shot_at(&mut host, "settings-phone", SIZE);
        assert!(host.click_on(Role::Tab, "Device"));
        host.frame();
        assert_eq!(host.app().settings.scroll.offset(), device);
        let selected = host.find(Role::Tab, "Device").unwrap().bounds;
        assert_eq!(selected.w, 32.);
        assert!((selected.y + 16. - expected).abs() < 0.1);
        assert!(host.find(Role::TextField, "Device name").is_some());
        shot_at(&mut host, "settings-phone-device", SIZE);
        host.advance(Duration::from_secs(2));
        host.frame();
        assert_eq!(host.find(Role::Tab, "Device").unwrap().bounds, selected);
        assert!(crate::native::tests::thumb(&host, lane).is_none());
        assert!(host.click_on(Role::Button, "English"));
        host.frame();
        assert!(host.find(Role::Dialog, "Language").is_some());
        assert!(host.find(Role::Slider, "Position").is_none());
        assert!(!host.click_on(Role::Button, "Search settings"));
        shot_at(&mut host, "settings-phone-picker", SIZE);
        host.key(Keystroke::new(KeyValue::Named(NamedKey::Escape)));
        host.frame();
        assert!(host.find(Role::Dialog, "Language").is_none());
        for (tab, name) in [
            ("Appearance", "settings-phone-appearance"),
            ("Themes", "settings-phone-themes"),
            ("Network", "settings-phone-network"),
        ] {
            assert!(host.click_on(Role::Tab, tab));
            host.frame();
            assert_eq!(host.app().settings.tab.title(), tab);
            shot_at(&mut host, name, SIZE);
        }
        assert!(host.click_on(Role::Button, "Search settings"));
        host.frame();
        host.type_text("tutorial");
        host.frame();
        assert!(
            host.find(Role::Button, "Show the tutorial again · About")
                .is_some()
        );
        shot_at(&mut host, "settings-phone-search", SIZE);
        assert!(host.click_on(Role::Button, "Show the tutorial again · About"));
        host.frame();
        assert_eq!(host.app().settings.tab, SettingsTab::About);
        assert!(host.find(Role::Button, "Show the tutorial again").is_some());
    }

    #[test]
    fn device_size_is_previewed_during_drag_and_copy_direction_replaces_actions() {
        let mut host = showing(SettingsTab::Device, (1200, 780));
        let mut inbox = commands(&mut host);
        let slider = host
            .find(Role::Slider, "Interface and text size")
            .unwrap()
            .bounds;
        let at = |fraction: f32| slider.x + fraction * slider.w;
        let y = slider.y + slider.h / 2.;
        host.press(Pointer::Mouse, at(0.20), y);
        host.move_to(Pointer::Mouse, at(0.60), y);
        host.frame();
        assert_eq!(host.app().settings.preview_sizes, Some((1.5, None)));
        assert_eq!(host.app().view.as_ref().unwrap().settings.scale, 1.);
        host.release(Pointer::Mouse, at(0.60), y);
        host.frame();
        assert!(
            matches!(take(&host,&mut inbox),Command::PatchSettings{patch} if patch.scale==Some(1.5) && patch.text_scale.is_none())
        );
        // The viewport has just zoomed to 150%; use a point inside it at both scales.
        scroll(&mut host, Scroll::End);
        assert!(
            host.find(Role::Button, "Copy").is_some()
                && host.find(Role::Button, "Save as…").is_some()
        );
        assert!(host.click_on(Role::Tab, "Import"));
        host.frame();
        assert_choice(&host, &["Export", "Import"], "Import");
        assert!(
            host.find(Role::Button, "Paste").is_some()
                && host.find(Role::Button, "Load file…").is_some()
        );
        assert!(host.find(Role::Button, "Save as…").is_none());
        shot(&mut host, "settings-import");
        assert!(host.click_on(Role::Tab, "Export"));
        host.frame();
        assert_choice(&host, &["Export", "Import"], "Export");
        assert!(host.find(Role::Button, "Load file…").is_none());
    }

    /// A native host over an in-memory command endpoint. Attaching after mount avoids any
    /// desktop services or system clipboard access in these interaction tests.
    fn commands(host: &mut Headless<App>) -> peersus_app::runtime::LocalCommands {
        let (_, records) =
            tokio::sync::watch::channel(std::sync::Arc::new(snapshot_with(Vec::new(), Vec::new())));
        let (client, mut inbox) = peersus_app::runtime::Client::local(records);
        let executor = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            .enable_all()
            .build()
            .unwrap();
        let session = link::Session::over(client, executor);
        host.app_mut().session = Some(session);
        host.frame();
        assert!(matches!(take(host, &mut inbox), Command::WindowOpened {}));
        inbox
    }

    fn take(host: &Headless<App>, inbox: &mut peersus_app::runtime::LocalCommands) -> Command {
        let mut command = None;
        let link = host.app().session.as_ref().unwrap().link.as_ref().unwrap();
        link.executor().block_on(async {
            let received = tokio::time::timeout(
                Duration::from_secs(3),
                inbox.answer_next(|cmd| {
                    command = Some(cmd);
                    Some(Ok(peersus_app::runtime::Reply::Applied))
                }),
            )
            .await
            .unwrap();
            assert!(received);
        });
        command.unwrap()
    }

    fn edit(host: &mut Headless<App>, name: &str, text: &str) {
        assert!(
            host.click_on(Role::TextField, name),
            "{name}: {:?}",
            named(host, Role::TextField)
        );
        host.frame();
        host.key(Keystroke::new(KeyValue::Character("a")).modifiers(xen::Modifiers::CONTROL));
        host.type_text(text);
        host.frame();
    }

    #[test]
    fn identity_switches_and_appearance_controls_submit_only_the_chosen_patch() {
        use peersus_core::config::{DesktopBarPosition, WindowButtons, WindowButtonsSide};
        let mut host = showing(SettingsTab::Device, (1200, 780));
        let mut inbox = commands(&mut host);
        edit(&mut host, "Device name", "  Writing desk  ");
        assert!(host.click_on(Role::Button, "Save"));
        host.frame();
        assert!(
            matches!(take(&host,&mut inbox),Command::PatchSettings{patch} if patch.device_name.as_deref()==Some("Writing desk"))
        );
        assert!(host.click_on(Role::Switch, "Size text separately"));
        host.frame();
        assert!(
            matches!(take(&host,&mut inbox), Command::PatchSettings{patch} if patch.scale_text_separately==Some(true) && patch.text_scale==Some(1.) && patch.scale.is_none())
        );
        assert!(host.click_on(Role::Tab, "Appearance"));
        host.frame();
        assert!(host.click_on(Role::Tab, "Bottom"));
        host.frame();
        assert!(
            matches!(take(&host,&mut inbox), Command::PatchSettings{patch} if patch.desktop_bar_position==Some(DesktopBarPosition::Bottom))
        );
        assert!(host.click_on(Role::Tab, "Show on approach"));
        host.frame();
        assert!(
            matches!(take(&host,&mut inbox),Command::PatchSettings{patch} if patch.window_buttons==Some(WindowButtons::OnApproach))
        );
        assert!(host.click_on(Role::Tab, "Left"));
        host.frame();
        assert!(
            matches!(take(&host,&mut inbox),Command::PatchSettings{patch} if patch.window_buttons_side==Some(WindowButtonsSide::Left))
        );
        assert!(host.click_on(Role::Tab, "Themes"));
        host.frame();
        assert!(host.click_on(Role::Tab, "Light"));
        host.frame();
        assert!(
            matches!(take(&host, &mut inbox), Command::PatchSettings { patch } if patch.theme == Some(peersus_core::config::Theme::Light) && patch.custom_theme.is_none())
        );
        assert!(host.click_on(Role::Button, "Sky"));
        host.frame();
        assert!(
            matches!(take(&host,&mut inbox),Command::PatchSettings{patch} if patch.accent==Some(crate::theme::ACCENTS[1].send))
        );
        assert!(host.click_on(Role::Tab, "Appearance"));
        host.frame();
        assert!(host.click_on(Role::Tab, "Software"));
        host.frame();
        assert!(
            matches!(take(&host,&mut inbox),Command::PatchSettings{patch} if patch.renderer==Some(peersus_core::config::Renderer::Software))
        );
        scroll(&mut host, Scroll::End);
        assert!(host.click_on(Role::Switch, "Each extension on its own page"));
        host.frame();
        assert!(
            matches!(take(&host,&mut inbox),Command::PatchSettings{patch} if patch.extension_pages_together==Some(false))
        );
        let before = host.app().view.as_ref().unwrap().settings.collapse_to_icons;
        assert!(host.click_on(Role::Switch, "Keep icons when the bar is closed"));
        host.frame();
        assert!(
            matches!(take(&host, &mut inbox), Command::PatchSettings { patch } if patch.collapse_to_icons == Some(!before))
        );
        assert!(host.click_on(Role::Switch, "Reduce motion"));
        host.frame();
        assert!(
            matches!(take(&host, &mut inbox), Command::PatchSettings { patch } if patch.reduced_motion == Some(false))
        );
    }

    #[test]
    fn theme_changes_preview_immediately_warn_and_require_explicit_replacement() {
        use peersus_core::config::{Theme, ThemeColor};
        let mut host = showing(SettingsTab::Themes, (1200, 780));
        host.app_mut()
            .view
            .as_mut()
            .unwrap()
            .settings
            .saved_themes
            .insert("Desktop".into(), CustomTheme::default());
        let mut inbox = commands(&mut host);
        host.wheel(420., 370., Scroll::Pixels(140.));
        host.frame();
        let roles = action(Act::Appearance(appearance::Act::Roles));
        let outer = host.app().settings.scroll.offset();
        let (lane, _, _) = crate::native::tests::bar(&host, roles);
        host.wheel(lane.x + 10., lane.y + 10., Scroll::End);
        host.frame();
        let (_, selected, limit) = crate::native::tests::bar(&host, roles);
        assert_eq!(selected, limit);
        assert_eq!(host.app().settings.scroll.offset(), outer);
        host.wheel(lane.x + 10., lane.y + 10., Scroll::Home);
        host.frame();
        edit(&mut host, "#RRGGBB", "#33");
        assert!(shows(
            &host,
            "Enter six hexadecimal RGB digits, such as #708090."
        ));
        edit(&mut host, "#RRGGBB", "#EEF2EE");
        assert!(shows(
            &host,
            "Low contrast: “Primary text” on “Page background” may be hard to read."
        ));
        assert_eq!(
            host.app().settings.preview_theme.as_ref().unwrap().colors[&ThemeColor::Background],
            [238, 242, 238]
        );
        assert!(
            host.app()
                .view
                .as_ref()
                .unwrap()
                .settings
                .custom_theme
                .colors
                .is_empty()
        );
        shot(&mut host, "settings-theme-contrast");
        host.wheel(520., 665., Scroll::Pixels(86.));
        host.frame();
        assert!(host.click_on(Role::Button, "Reset selected element"));
        host.frame();
        assert_eq!(host.app().settings.fields.text(Field::Colour), "#000000");
        assert!(host.click_on(Role::Button, "Discard changes"));
        host.frame();
        assert!(host.app().settings.preview_theme.is_none());
        assert!(shows(
            &host,
            "Changes discarded; saved preferences are unchanged."
        ));
        host.wheel(500., 664., Scroll::Pixels(394.));
        host.frame();
        edit(
            &mut host,
            "Paste exported theme JSON here",
            r#"{"version":1,"name":"Desktop","palette":{"base":"light"}}"#,
        );
        assert!(host.click_on(Role::Button, "Import JSON for preview"));
        host.frame();
        assert_eq!(host.app().settings.fields.text(Field::ThemeName), "Desktop");
        assert!(host.click_on(Role::Button, "Save named theme"));
        host.frame();
        assert!(host.click_on(Role::Button, "Confirm replace existing theme"));
        host.frame();
        assert!(
            matches!(take(&host,&mut inbox),Command::PatchSettings{patch} if patch.theme==Some(Theme::Custom) && patch.save_theme.as_ref().is_some_and(|theme|theme.name=="Desktop" && theme.palette.base==peersus_core::config::ThemeBase::Light))
        );
    }

    #[test]
    fn managed_updates_expose_only_the_store_action_and_watch_for_progress() {
        use link::{
            ManagedUpdateAction as Update, ManagedUpdateChannel, ManagedUpdateState as Status,
            ManagedUpdates, UrlOpener,
        };
        use std::sync::{Arc, Mutex};
        let mut host = showing(SettingsTab::Device, (1200, 780));
        let (send, state) = tokio::sync::watch::channel(Status::Available { build: 42 });
        let actions = Arc::new(Mutex::new(Vec::new()));
        let pressed = actions.clone();
        let offered = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let opened = offered.clone();
        host.app_mut().settings.platform(&link::Platform {
            managed_updates: Some(ManagedUpdates {
                state,
                act: Arc::new(move |action| {
                    pressed.lock().unwrap().push(action);
                    true
                }),
                channel: Some(ManagedUpdateChannel {
                    url: "synthetic".into(),
                    title: "Testing program",
                    detail: "Join to receive test builds from this store.",
                }),
            }),
            open_url: Some(UrlOpener(Arc::new(move |url| {
                opened.store(url == "synthetic", std::sync::atomic::Ordering::Release);
                true
            }))),
            ..Default::default()
        });
        host.frame();
        scroll(&mut host, Scroll::End);
        assert!(shows(&host, "Build 42 is available from the store."));
        assert!(host.find(Role::Tab, "Pre-release").is_none());
        assert!(host.click_on(Role::Button, "Testing program"));
        host.frame();
        assert!(offered.load(std::sync::atomic::Ordering::Acquire));
        assert!(host.click_on(Role::Button, "Update"));
        host.frame();
        send.send_replace(Status::Downloading {
            downloaded: 1,
            total: 4,
        });
        host.frame();
        assert!(shows(&host, "Downloading the update… 25%"));
        assert!(host.find(Role::Button, "Update").is_none());
        shot(&mut host, "settings-store");
        send.send_replace(Status::Ready);
        host.frame();
        assert!(host.click_on(Role::Button, "Restart to finish"));
        assert_eq!(*actions.lock().unwrap(), [Update::Update, Update::Finish]);
    }

    #[test]
    fn settings_group_navigation_is_available_while_a_delegated_tab_is_open() {
        let mut host = showing(SettingsTab::Languages, (1200, 780));
        for tab in [
            SettingsTab::Binds,
            SettingsTab::Diagnostics,
            SettingsTab::About,
            SettingsTab::Extensions,
            SettingsTab::Permissions,
            SettingsTab::Overview,
        ] {
            assert!(host.click_on(Role::Tab, tab.title()));
            host.frame();
            assert_eq!(host.app().settings.tab, tab);
        }
        assert!(shows(&host, "HOW THINGS STAND"));
    }

    fn click_action(host: &mut Headless<App>, act: Act) {
        let rect = host
            .scene()
            .described()
            .iter()
            .find(|desc| desc.target == Some(action(act)) && !desc.blocked)
            .unwrap_or_else(|| panic!("target not on screen: {act:?}"))
            .bounds;
        host.click(rect.x + rect.w / 2., rect.y + rect.h / 2.);
        host.frame();
    }

    #[test]
    fn relay_order_drags_disabled_targets_and_tokens_use_only_the_private_command() {
        use peersus_core::relay::{RelayPolicy, RelayTarget};
        let mut host = showing(SettingsTab::Overview, (1200, 780));
        let mut inbox = commands(&mut host);
        let mut view = host.app().view.clone().unwrap();
        view.settings.theme = peersus_core::config::Theme::Light;
        let personal = RelayTarget::Custom("https://relay.example.org".into());
        view.settings.network.relay_policy = Some(RelayPolicy {
            targets: vec![personal.clone(), RelayTarget::Public],
            disabled: [0].into_iter().collect(),
            ..Default::default()
        });
        let owner = host
            .app()
            .session
            .as_ref()
            .unwrap()
            .link
            .as_ref()
            .unwrap()
            .clone();
        host.app_mut().settings.link = Some(owner.clone());
        host.app_mut().settings.refreshed(&view, Some(&owner));
        host.app_mut().view = Some(view);
        assert!(host.click_on(Role::Tab, "Network"));
        host.frame();
        assert!(matches!(
            take(&host, &mut inbox),
            Command::ProbeRelays { only: None }
        ));
        let handle = host.find(Role::Button, "1. example.org").unwrap().bounds;
        let (x, y) = (handle.x + 14., handle.y + 30.);
        let size = (1200, 780);
        let gap = |host: &mut Headless<App>| rgb(host, size, handle.x + 100., handle.y + 64.);
        let plain = gap(&mut host);
        assert!(casters(&host, 12.).is_empty());
        host.press(Pointer::Mouse, x, y);
        host.move_to(Pointer::Mouse, x, y + 66.);
        host.frame();
        assert_eq!(
            host.find(Role::Button, "1. example.org").unwrap().bounds.y,
            handle.y + 66.
        );
        let [lifted]: [_; 1] = casters(&host, 12.).try_into().unwrap();
        assert_eq!(lifted.y, handle.y + 66.);
        darker(gap(&mut host), plain);
        let y_mid = lifted.y + lifted.h / 2.;
        darker(
            rgb(&mut host, size, lifted.x - 2., y_mid),
            rgb(&mut host, size, lifted.x - 16., y_mid),
        );
        shot(&mut host, "settings-relay-lift");
        host.release(Pointer::Mouse, x, y + 66.);
        host.frame();
        assert!(casters(&host, 12.).is_empty());
        assert_eq!(gap(&mut host), plain);
        let Command::PatchSettings { patch } = take(&host, &mut inbox) else {
            panic!("expected relay patch");
        };
        assert_eq!(patch.allow_relay, Some(true));
        let policy = patch.relay_policy.unwrap();
        assert_eq!(policy.targets[1], personal);
        assert!(policy.disabled.contains(&1) && !policy.disabled.contains(&0));
        assert!(policy.is_valid());
        click_action(&mut host, Act::Network(network::Act::Edit(0)));
        host.wheel(650., 560., Scroll::Pixels(384.));
        host.frame();
        assert!(host.click_on(Role::Button, "Ping"));
        host.frame();
        assert!(
            matches!(take(&host,&mut inbox),Command::ProbeRelays{only:Some(key)} if key==personal.probe_key())
        );
        edit(
            &mut host,
            "Access token (kept on this device only)",
            "synthetic-private-draft",
        );
        assert!(
            host.app_mut()
                .settings
                .editor()
                .is_some_and(|(_, e)| e.kind == InputKind::Password)
        );
        assert!(!host.scene().text.contains("synthetic-private-draft"));
        assert!(
            !host
                .scene()
                .described()
                .iter()
                .any(|d| host.scene().name(d).contains("synthetic-private-draft"))
        );
        assert!(host.click_on(Role::Button, "Save token"));
        host.frame();
        assert_eq!(host.app().settings.fields.text(Field::Token), "");
        assert!(matches!(
            take(&host, &mut inbox),
            Command::SetRelayToken { .. }
        ));
        assert!(host.click_on(Role::Button, "Remove"));
        host.frame();
        assert!(shows(&host, "Remove this relay?"));
        assert!(host.click_on(Role::Button, "Cancel"));
        host.frame();
        assert!(!shows(&host, "Remove this relay?"));
        shot(&mut host, "settings-relay-detail");
    }

    #[test]
    fn a_bad_relay_address_or_wait_is_reported_without_discarding_the_draft() {
        let mut host = showing(SettingsTab::Network, (1200, 780));
        edit(
            &mut host,
            "New relay: relay.example.org",
            "not a valid server",
        );
        click_action(&mut host, Act::Network(network::Act::Add));
        scroll(&mut host, Scroll::End);
        assert!(shows(
            &host,
            "Enter the relay server, for example relay.example.org"
        ));
        assert_eq!(
            host.app().settings.fields.text(Field::NewRelay),
            "not a valid server"
        );
        edit(&mut host, "Direct wait (ms)", "2");
        click_action(&mut host, Act::Network(network::Act::Advanced));
        assert!(shows(&host, "Enter valid relay timings"));
        assert_eq!(host.app().settings.fields.text(Field::Direct), "2");
    }

    #[test]
    fn a_chosen_picture_is_bounded_cropped_to_the_middle_and_the_rest_is_released() {
        use std::{
            io::{Seek, Write},
            sync::Arc,
        };
        let mut host = showing(SettingsTab::Device, (1200, 780));
        let mut inbox = commands(&mut host);
        pick(&mut host, b"not an image".to_vec());
        assert!(host.click_on(Role::Button, "Choose a profile picture (PNG or JPEG)"));
        super::about::testing::until(&mut host, "invalid picture", |h| {
            shows(h, "Choose a PNG or a JPEG picture.")
        });
        assert!(host.app().view.as_ref().unwrap().profile_picture.is_none());
        let held = peersus_net::held::Held::default();
        let picked = peersus_net::picked::Picked::new(held.clone());
        let submit = picked.clone();
        let image = image::ImageBuffer::from_fn(4, 2, |x, _| image::Rgba([x as u8, 17, 31, 255]));
        let mut bytes = std::io::Cursor::new(Vec::new());
        image.write_to(&mut bytes, image::ImageFormat::Png).unwrap();
        host.app_mut().settings.platform(&link::Platform {
            file_picker: Some(link::FilePicker {
                picked,
                open: Arc::new(move |many| {
                    assert!(!many);
                    let mut file = tempfile::tempfile().unwrap();
                    file.write_all(bytes.get_ref()).unwrap();
                    file.rewind().unwrap();
                    submit.file(file, "photo.png".into());
                    submit.file(tempfile::tempfile().unwrap(), "extra.png".into());
                    submit.finished();
                }),
            }),
            ..Default::default()
        });
        assert!(host.click_on(Role::Button, "Choose a profile picture (PNG or JPEG)"));
        host.frame();
        let Command::SetProfilePicture { picture } = take(&host, &mut inbox) else {
            panic!("expected only the selected pixels");
        };
        assert_eq!((picture.width(), picture.height()), (2, 2));
        assert_eq!(&picture.rgba()[..8], &[1, 17, 31, 255, 2, 17, 31, 255]);
        assert!(held.is_empty());
        change_view(&mut host, |view| {
            view.profile_picture = Some(picture.digest())
        });
        assert!(host.click_on(Role::Button, "Remove"));
        host.frame();
        assert!(matches!(
            take(&host, &mut inbox),
            Command::ClearProfilePicture {}
        ));
    }

    #[test]
    fn the_self_update_channel_patches_preference_without_installing() {
        use peersus_core::{config::UpdateChannel, model::UpdateStatus};
        let mut host = showing(SettingsTab::Device, (1200, 780));
        let mut inbox = commands(&mut host);
        let update = &mut host.app_mut().view.as_mut().unwrap().update;
        update.status = UpdateStatus::Available;
        update.offered = Some("99.0.0-demo".into());
        update.channel = Some(UpdateChannel::Stable);
        host.frame();
        scroll(&mut host, Scroll::End);
        assert!(shows(&host, "Version 99.0.0-demo is available."));
        assert!(host.click_on(Role::Tab, "Pre-release"));
        host.frame();
        let Command::PatchSettings { patch } = take(&host, &mut inbox) else {
            panic!("expected a channel preference")
        };
        assert_eq!(patch.update_channel, Some(UpdateChannel::PreRelease));
        let choices = ["Stable", "Pre-release"];
        assert_choice(&host, &choices, "Stable");
        change_view(&mut host, |view| view.update.channel = patch.update_channel);
        assert_choice(&host, &choices, "Pre-release");
        let update = &mut host.app_mut().view.as_mut().unwrap().update;
        update.status = UpdateStatus::Unsupported;
        host.frame();
        assert!(host.find(Role::Tab, "Pre-release").is_none());
        assert!(host.find(Role::Switch, "Update automatically").is_none());
    }

    fn pick(host: &mut Headless<App>, bytes: Vec<u8>) {
        use std::{
            io::{Seek, Write},
            sync::Arc,
        };
        let picked = peersus_net::picked::Picked::new(Default::default());
        let submit = picked.clone();
        host.app_mut().settings.platform(&link::Platform {
            file_picker: Some(link::FilePicker {
                picked,
                open: Arc::new(move |_| {
                    let mut file = tempfile::tempfile().unwrap();
                    file.write_all(&bytes).unwrap();
                    file.rewind().unwrap();
                    submit.file(file, "chosen".into());
                    submit.finished();
                }),
            }),
            ..Default::default()
        });
    }

    fn until(host: &mut Headless<App>, condition: impl Fn(&Headless<App>) -> bool) {
        let limit = Instant::now() + Duration::from_secs(5);
        while !condition(host) {
            assert!(Instant::now() < limit, "the picker did not finish in time");
            if !host.needs_frame() {
                std::thread::park_timeout(Duration::from_millis(5));
            }
            if host.needs_frame() {
                host.frame();
                scroll(host, Scroll::End);
            }
        }
    }

    #[test]
    fn portable_import_requires_explicit_consent_and_rejects_an_oversized_file() {
        let mut host = showing(SettingsTab::Device, (1200, 780));
        let mut inbox = commands(&mut host);
        scroll(&mut host, Scroll::End);
        assert!(host.click_on(Role::Tab, "Import"));
        host.frame();
        pick(
            &mut host,
            vec![0; peersus_core::config::MAX_SETTINGS_BYTES + 1],
        );
        assert!(host.click_on(Role::Button, "Load file…"));
        until(&mut host, |h| {
            shows(h, "A settings file must be at most 64 KiB.")
        });
        assert!(host.find(Role::Button, "Apply").is_none());
        let imported = peersus_core::Settings {
            private_mode: true,
            ..Default::default()
        }
        .portable();
        pick(&mut host, imported.to_document().into_bytes());
        for control in ["Cancel", "Apply"] {
            assert!(host.click_on(Role::Button, "Load file…"));
            until(&mut host, |h| h.find(Role::Button, "Apply").is_some());
            assert!(!host.app().view.as_ref().unwrap().settings.private_mode);
            assert!(host.click_on(Role::Button, control));
            host.frame();
            if control == "Cancel" {
                assert!(shows(&host, "Nothing was changed."));
            }
        }
        assert!(
            matches!(take(&host,&mut inbox),Command::ImportSettings{settings} if settings.to_document()==imported.to_document())
        );
        until(&mut host, |h| shows(h, "Settings applied."));
        assert!(host.find(Role::Button, "Apply").is_none());
    }

    #[test]
    fn key_chords_do_not_start_search_and_dragging_a_result_never_chooses_it() {
        let mut host = showing(SettingsTab::Overview, (1200, 780));
        host.key(Keystroke::new(KeyValue::Character("l")).modifiers(xen::Modifiers::CONTROL));
        assert!(!host.app().settings.search.open.is_open());
        host.type_text("a");
        host.frame();
        let first = host
            .find(Role::Button, "Appearance · Appearance")
            .unwrap()
            .bounds;
        let (x, y) = (first.x + first.w / 2., first.y + first.h / 2.);
        host.press(Pointer::Mouse, x, y);
        host.move_to(Pointer::Mouse, x, y - 60.);
        host.release(Pointer::Mouse, x, y - 60.);
        host.frame();
        assert!(host.app().settings.search.open.is_open());
        assert_eq!(host.app().settings.tab, SettingsTab::Overview);
        assert!(host.app().settings.scroll.offset() > 0.);
        assert!(host.click_on(Role::Button, "Search settings"));
        host.frame();
        assert!(shows(&host, "HOW THINGS STAND"));
    }

    #[test]
    fn phone_gear_and_back_dismiss_the_picker_before_the_sheet_and_leave_no_active_editor() {
        use crate::view::BackHint;
        use std::sync::Arc;
        let mut snapshot = snapshot_with(Vec::new(), Vec::new());
        snapshot.settings.device_name =
            "A device with a name long enough to overflow the fact column".into();
        snapshot.settings.reduced_motion = false;
        let mut app = App::showing(View::of(&snapshot));
        app.page = Page::Send;
        app.settings.platform(&link::Platform {
            back: Some(link::BackControl {
                leave: Arc::new(|| panic!("closing Settings must not leave the application")),
                hint: Arc::new(|_| panic!("closing Settings must not ask for a second Back")),
            }),
            ..Default::default()
        });
        let mut host = Headless::new(app, 420, 900);
        let settle = |host: &mut Headless<App>| {
            host.frame();
            host.advance(Duration::from_millis(300));
            host.frame();
        };
        settle(&mut host);
        assert!(host.click_on(Role::Button, "Settings"));
        settle(&mut host);
        assert!(host.app().settings.visible);
        assert!(
            host.find(Role::Text, &snapshot.settings.device_name)
                .is_some()
        );
        let hint = |host: &Headless<App>| {
            host.scene().primitives.iter().any(|primitive|matches!(primitive,xen::Primitive::Quad{rect,..} if rect.x==BackHint::REST && rect.w==BackHint::SIZE && rect.h==BackHint::SIZE))
        };
        host.advance(Duration::from_millis(500));
        host.frame();
        assert!(hint(&host));
        let [disc]: [_; 1] = casters(&host, 28.).try_into().unwrap();
        assert_eq!(casters(&host, 0.), [disc]);
        let y = disc.y + disc.h / 2.;
        let rim = rgb(&mut host, (420, 900), disc.x - 1., y);
        let halo = rgb(&mut host, (420, 900), disc.x - 10., y);
        assert!(rim[0] > rim[2] && halo[2] > halo[0], "{rim:?} {halo:?}");
        shot_at(&mut host, "settings-back-hint", (420, 900));
        host.advance(Duration::from_secs(2));
        host.frame();
        assert!(!hint(&host));
        assert!(casters(&host, 28.).is_empty() && casters(&host, 0.).is_empty());
        assert_ne!(rgb(&mut host, (420, 900), disc.x - 10., y), halo);
        host.advance(Duration::from_secs(20));
        host.frame();
        host.advance(Duration::from_millis(500));
        host.frame();
        assert!(hint(&host));
        host.advance(Duration::from_secs(21));
        host.frame();
        assert!(!hint(&host));
        assert!(host.click_on(Role::Tab, "Device"));
        settle(&mut host);
        for _ in 0..2 {
            assert!(host.click_on(Role::Button, "English"));
            settle(&mut host);
            assert!(host.find(Role::Dialog, "Language").is_some());
            host.key(Keystroke::new(KeyValue::Named(NamedKey::Escape)));
            settle(&mut host);
            assert!(host.app().settings.visible && host.find(Role::Dialog, "Language").is_none());
        }
        host.key(Keystroke::new(KeyValue::Named(NamedKey::Escape)));
        host.frame();
        assert!(!host.app().settings.visible);
        assert!(host.app_mut().settings.editor().is_none());
        settle(&mut host);
        assert_eq!(host.app().page, Page::Send);
        assert!(host.find(Role::Button, "Search settings").is_none());
    }

    /// A step in the Settings document, away from inner lists (theme elements, relay list).
    fn scroll(host: &mut Headless<App>, by: Scroll) {
        if matches!(by, Scroll::Home | Scroll::End) && !host.app().settings.compact {
            return super::about::testing::group_edge(host, matches!(by, Scroll::End));
        }
        let x = if host.app().settings.compact {
            24.
        } else {
            310.
        };
        host.wheel(x, 330., by);
        host.frame();
    }

    fn reach(host: &mut Headless<App>, role: Role, label: &str) -> Rect {
        for _ in 0..24 {
            // The search control floats over the foot of the page: a control is reached once it stands above it,
            // which the room at the end of the sheet always allows.
            let foot = host
                .find(Role::Button, "Search settings")
                .map_or(f32::INFINITY, |search| search.bounds.y);
            let found = host.find(role, label).filter(|item| item.bounds.h >= 20.);
            if let Some(item) = &found
                && item.bounds.y + item.bounds.h <= foot
            {
                return item.bounds;
            }
            let before = host.app().settings.scroll.offset();
            let step = found.map_or(270., |item| item.bounds.y + item.bounds.h - foot + 8.);
            scroll(host, Scroll::Pixels(step));
            if host.app().settings.scroll.offset() == before {
                break;
            }
        }
        panic!("could not reach {label}: {:?}", named(host, role));
    }

    fn change_view(host: &mut Headless<App>, change: impl FnOnce(&mut View)) {
        let app = host.app_mut();
        let view = app.view.as_mut().unwrap();
        change(view);
        app.settings.refreshed(view, None);
        host.frame();
    }

    #[test]
    fn scrollbar_in_the_language_popup_stays_visible_and_does_not_scroll_settings() {
        use crate::native::tests::{bar, thumb};
        use peersus_core::{config::Language, model::LanguageFile};
        for (size, name) in [
            ((1200, 780), "scroll-language"),
            ((420, 900), "scroll-language-phone"),
        ] {
            let mut host = showing(SettingsTab::Device, size);
            change_view(&mut host, |view| {
                view.languages.offered = [
                    ("cs", "Čeština"),
                    ("de", "Deutsch"),
                    ("es", "Español"),
                    ("fr", "Français"),
                    ("it", "Italiano"),
                    ("nl", "Nederlands"),
                    ("pl", "Polski"),
                    ("pt", "Português"),
                    ("ro", "Română"),
                    ("sv", "Svenska"),
                    ("tr", "Türkçe"),
                    ("fi", "Suomi"),
                    ("da", "Dansk"),
                    ("no", "Norsk"),
                    ("hu", "Magyar"),
                    ("is", "Íslenska"),
                    ("hr", "Hrvatski"),
                    ("lv", "Latviešu"),
                    ("lt", "Lietuvių"),
                    ("sk", "Slovenčina"),
                ]
                .into_iter()
                .map(|(tag, name)| LanguageFile {
                    language: Language::parse(tag).unwrap(),
                    name: name.into(),
                    translated: crate::i18n::messages(),
                    bytes: 24 * 1024,
                    machine: false,
                })
                .collect();
            });
            if size.0 > 1000 {
                host.wheel(650., 330., Scroll::Pixels(48.));
                host.frame();
                let (lane, _, _) = bar(&host, action(Act::Scroll));
                assert!(thumb(&host, lane).is_some());
                shot_at(&mut host, "scroll-settings", size);
                scroll(&mut host, Scroll::Home);
            }
            let outer = host.app().settings.scroll.offset();
            assert!(host.click_on(Role::Button, "English"));
            host.frame();
            host.advance(Duration::from_secs(2));
            host.frame();
            let target = action(Act::Device(device::Act::MenuScroll));
            let (lane, offset, limit) = bar(&host, target);
            assert_eq!(offset, 0.);
            assert!(thumb(&host, lane).is_some());
            let popup = host.find(Role::Dialog, "Language").unwrap().bounds;
            assert_eq!(lane.intersect(popup), lane);
            shot_at(&mut host, name, size);
            host.click(lane.x + 10., lane.y + lane.h - 8.);
            host.frame();
            assert_eq!(bar(&host, target).1, lane.h.min(limit));
            assert_eq!(host.app().settings.scroll.offset(), outer);
            host.wheel(lane.x + 8., lane.y + 18., Scroll::Home);
            host.frame();
            assert_eq!(bar(&host, target).1, 0.);
            host.click(lane.x - 1., lane.y + 18.);
            host.frame();
            assert!(host.find(Role::Dialog, "Language").is_none());
        }
    }

    #[test]
    fn the_real_owner_keeps_the_window_edge_and_separate_text_scale_only_on_release() {
        use super::about::testing;
        use peersus_core::config::DesktopBarPosition;
        let root = tempfile::tempdir().unwrap();
        let (mut host, owner) = testing::owner(
            root.path(),
            SettingsTab::Appearance,
            testing::WIDE,
            std::convert::identity,
        );
        let gear = host.find(Role::Button, "Settings").unwrap().bounds;
        assert!(gear.y < 80.);
        for (caption, choice) in [
            ("Bar position", "Top"),
            ("Buttons", "Always shown"),
            ("Buttons side", "As the system"),
        ] {
            let label = testing::text(&host, caption);
            let selected = host.find(Role::Tab, choice).unwrap().bounds;
            assert!(
                selected.x > label.x
                    && (selected.y + selected.h / 2. - label.y - label.h / 2.).abs() < 5.
            );
        }
        testing::press(&mut host, Role::Tab, "Bottom");
        testing::until(&mut host, "saved bottom bar", |h| {
            owner.snapshot().settings.desktop_bar_position == DesktopBarPosition::Bottom
                && h.find(Role::Button, "Settings")
                    .is_some_and(|b| b.bounds.y > 690.)
        });
        assert_choice(&host, &["Top", "Bottom"], "Bottom");
        let search = host.find(Role::Button, "Search settings").unwrap().bounds;
        assert!(search.y + search.h < host.find(Role::Button, "Settings").unwrap().bounds.y);
        shot(&mut host, "settings-bottom-bar");
        testing::press(&mut host, Role::Tab, "Device");
        testing::press(&mut host, Role::Switch, "Size text separately");
        testing::until(&mut host, "separate text slider", |h| {
            h.find(Role::Slider, "Text size").is_some()
        });
        let slider = host.find(Role::Slider, "Text size").unwrap().bounds;
        let y = slider.y + slider.h / 2.;
        host.press(Pointer::Mouse, slider.x + slider.w * 0.2, y);
        host.move_to(Pointer::Mouse, slider.x + slider.w * 0.6, y);
        host.frame();
        assert!(shows(&host, "150 %"));
        assert_eq!(owner.snapshot().settings.text_scale, 1.);
        host.release(Pointer::Mouse, slider.x + slider.w * 0.6, y);
        testing::until(&mut host, "saved text size", |h| {
            owner.snapshot().settings.text_scale == 1.5 && h.app().settings.preview_sizes.is_none()
        });
        assert_eq!(owner.snapshot().settings.scale, 1.);
        shot(&mut host, "settings-text-scale");
        let scene = host.scene();
        let (size, lines, clip) = scene
            .primitives
            .iter()
            .find_map(|primitive| match primitive {
                xen::Primitive::Text {
                    size, range, clip, ..
                } if scene.text[range.clone()].starts_with("Icons and spacing grow together") => {
                    Some((*size, scene.text[range.clone()].lines().count(), *clip))
                }
                _ => None,
            })
            .expect("separate text scaling help");
        assert!(
            lines >= 2 && clip.h >= lines as f32 * size,
            "{lines} lines of {size}px clipped to {clip:?}"
        );
        let saved = peersus_net::settings::SettingsStore::open(
            root.path().join("tabs-fixture").join("preferences.json"),
        )
        .unwrap();
        assert_eq!(saved.current().text_scale, 1.5);
        assert_eq!(
            saved.current().desktop_bar_position,
            DesktopBarPosition::Bottom
        );
        let mut snapshot = (*owner.snapshot()).clone();
        snapshot.settings = saved.current().clone();
        let rebooted = testing::open(&snapshot, SettingsTab::Device, testing::WIDE);
        assert!(rebooted.find(Role::Button, "Settings").unwrap().bounds.y > 690.);
        assert!(shows(&rebooted, "150 %"));
    }

    #[test]
    fn device_preferences_follow_the_snapshot_and_only_change_the_selected_preference() {
        use peersus_core::model::UpdateStatus;
        let mut host = showing(SettingsTab::Device, (1200, 780));
        let mut inbox = commands(&mut host);
        change_view(&mut host, |view| view.update.status = UpdateStatus::Idle);
        for (title, which) in [
            ("Run in the background", Preference::Background),
            ("Private mode", Preference::PrivateMode),
            ("Send instantly", Preference::SendInstantly),
            (
                "Continue interrupted transfers",
                Preference::ResumeTransfers,
            ),
            ("Devices nearby", Preference::NearbySend),
            ("Save incoming files on their own", Preference::AutoSave),
            ("Update automatically", Preference::UpdateAutomatically),
            ("Restart after an update", Preference::RestartAfterUpdate),
        ] {
            if which == Preference::NearbySend
                && !cfg!(any(target_os = "android", target_os = "linux"))
            {
                continue;
            }
            reach(&mut host, Role::Switch, title);
            let Value::On(on) = host.find(Role::Switch, title).unwrap().value else {
                panic!("switch expected")
            };
            assert!(host.click_on(Role::Switch, title));
            host.frame();
            let Command::PatchSettings { patch } = take(&host, &mut inbox) else {
                panic!("expected a preference edit");
            };
            let before = host.app().view.as_ref().unwrap().settings.clone();
            let mut expected = before.clone();
            match which {
                Preference::Background => expected.background = !on,
                Preference::PrivateMode => expected.private_mode = !on,
                Preference::SendInstantly => expected.send_instantly = !on,
                Preference::ResumeTransfers => expected.resume_transfers = !on,
                Preference::NearbySend => expected.nearby_send = !on,
                Preference::AutoSave => expected.auto_save = !on,
                Preference::UpdateAutomatically => expected.update_automatically = !on,
                Preference::RestartAfterUpdate => expected.restart_after_update = !on,
                _ => unreachable!(),
            }
            assert_eq!(patch.apply(&before).unwrap(), expected, "{title}");
            assert_eq!(host.find(Role::Switch, title).unwrap().value, Value::On(on));
            change_view(&mut host, |v| v.settings = expected);
            assert_eq!(
                host.find(Role::Switch, title).unwrap().value,
                Value::On(!on)
            );
        }
    }

    #[test]
    fn the_phone_overview_and_tutorial_use_real_history_and_preserve_seen() {
        use super::about::testing;
        use peersus_core::model::{PeerId, TransferState};
        let name = PeerId("history-example".to_owned());
        let mut snapshot = testing::snapshot();
        for (index, state) in [
            TransferState::Complete,
            TransferState::Complete,
            TransferState::Running,
            TransferState::Cancelled,
        ]
        .into_iter()
        .enumerate()
        {
            let mut record = crate::replay_fixture::transfer(index, &name, None, 0);
            record.state = state;
            snapshot.transfers.push(record);
        }
        let host = testing::open(&snapshot, SettingsTab::Overview, (335, 1100));
        let value = |key| {
            let label = testing::text(&host, key);
            let scene = host.scene();
            scene.primitives.iter().find_map(|p| match p {
                xen::Primitive::Text { range, x, y, .. }
                    if *x > label.x + 80. && (*y - label.y).abs() < 12. =>
                {
                    scene.text.get(range.clone())
                }
                _ => None,
            })
        };
        for (label, expected) in [
            ("Files in all", "2"),
            ("Files sent", "1"),
            ("Files received", "1"),
        ] {
            assert_eq!(value(label), Some(expected));
        }
        assert!(host.scene().described().iter().any(|d| d.target
            == Some(action(Act::Device(device::Act::RemovePicture)))
            && d.blocked
            && host.scene().name(d) == "Remove"));
        assert!(
            host.scene()
                .described()
                .iter()
                .filter(|d| matches!(
                    d.target,
                    Some(Action::Settings(Act::Field(_) | Act::Device(_)))
                ))
                .all(|d| d.bounds.x + d.bounds.w <= 335. - search::CLEAR)
        );
        let root = tempfile::tempdir().unwrap();
        let (mut host, owner) = testing::owner(
            root.path(),
            SettingsTab::Overview,
            (335, 1100),
            std::convert::identity,
        );
        testing::press(&mut host, Role::Button, "Show the tutorial again");
        assert!(testing::shows(&host, "Make files fly."));
        assert!(owner.snapshot().settings.tutorial_seen);
    }

    #[test]
    fn the_language_picker_scales_rows_from_the_top_left_without_reflow() {
        let size = (420, 900);
        let mut host = showing(SettingsTab::Device, size);
        change_view(&mut host, |v| v.settings.reduced_motion = false);
        assert!(host.click_on(Role::Button, "English"));
        host.frame();
        let duration = Duration::from_millis(crate::view::Popup::DURATION_MS);
        host.advance(duration / 4);
        host.frame();
        let moving = host.find(Role::Dialog, "Language").unwrap().bounds;
        let row = host.find(Role::Button, "English").unwrap();
        let bounds = row.bounds;
        let y = bounds.y + bounds.h / 2.;
        assert_eq!(host.scene().target(bounds.x + bounds.w - 2., y), row.target);
        assert_ne!(host.scene().target(bounds.x + bounds.w + 2., y), row.target);
        shot_at(&mut host, "settings-picker-arriving", size);
        host.advance(duration * 3 / 4);
        host.frame();
        let full = host.find(Role::Dialog, "Language").unwrap().bounds;
        let motion = crate::view::Popup::at(0.25);
        assert!((moving.x - full.x).abs() < 0.01);
        assert!((moving.y - full.y - motion.lift).abs() < 0.01);
        assert!((moving.w - full.w * motion.scale).abs() < 0.01);
        let row = host.find(Role::Button, "English").unwrap().bounds;
        assert!((bounds.h - row.h * motion.scale).abs() < 0.01);
        assert!((bounds.y - moving.y - (row.y - full.y) * motion.scale).abs() < 0.01);
    }

    #[test]
    fn language_and_group_selection_work_with_an_open_field_and_moving_pill() {
        use super::about::testing;
        for size in testing::SIZES {
            let mut host = showing(SettingsTab::Device, size);
            change_view(&mut host, |v| v.settings.reduced_motion = false);
            let search = host.find(Role::Button, "Search settings").unwrap().bounds;
            testing::press(&mut host, Role::Button, "Search settings");
            host.advance(Duration::from_millis(220));
            host.frame();
            let field = host
                .find(Role::TextField, "Search settings")
                .unwrap()
                .bounds;
            assert!(field.w > search.w * 2. && field.x < search.x);
            assert_eq!(
                host.find(Role::Button, "Search settings").unwrap().bounds,
                search
            );
            host.type_text("NoResultImpossible");
            host.frame();
            assert!(testing::shows(
                &host,
                "Nothing in Settings looks like that."
            ));
            edit(&mut host, "Search settings", "language");
            testing::press(&mut host, Role::Button, "Language · Device");
            assert_eq!(host.app().settings.tab, SettingsTab::Device);
            assert!(!host.app().settings.search.open.is_open());
            host.advance(Duration::from_millis(220));
            host.frame();
            testing::press(&mut host, Role::Button, "English");
            host.advance(Duration::from_millis(220));
            host.frame();
            assert!(host.find(Role::Dialog, "Language").is_some());
            assert!(host.find(Role::Button, "Search settings").is_none());
            if size == testing::WIDE {
                shot(&mut host, "settings-picker");
            }
            host.click(12., 150.);
            host.frame();
            host.advance(Duration::from_millis(220));
            host.frame();
            assert!(host.find(Role::Dialog, "Language").is_none());
            assert_eq!(
                host.find(Role::Button, "Search settings").unwrap().bounds,
                search
            );
        }
    }

    #[test]
    fn a_field_low_on_the_page_is_painted_in_the_first_frame_the_keyboard_takes_its_place() {
        // What is out of sight is not painted, and on a phone a field that is not painted loses the keyboard: the window grows
        // back, the field asks for the keyboard again, and the two come and go without end.
        let mut host = showing(SettingsTab::Network, (390, 844));
        let label = "New relay: relay.example.org";
        let below = reach(&mut host, Role::TextField, label);
        assert!(below.y > 422., "low enough for the keyboard to cover it");
        assert!(host.click_on(Role::TextField, label));
        host.frame();
        for height in [422, 844, 422] {
            host.resize(390, height);
            host.frame();
            let field = host
                .find(Role::TextField, label)
                .unwrap_or_else(|| panic!("the field is gone at a height of {height}"));
            assert!(field.target.is_some());
            let search = host.find(Role::Button, "Search settings").unwrap().bounds;
            assert!(field.bounds.y >= 0. && field.bounds.y + field.bounds.h <= search.y);
        }
        host.type_text("relay.example.org");
        host.frame();
        assert!(host.find(Role::TextField, label).is_some());
    }

    #[test]
    fn personal_relays_keep_rank_and_timing_and_only_explicit_removal_drops_them() {
        use network::Act as Net;
        use peersus_core::{
            config::BindChange,
            relay::{RelayOrder, RelayTarget},
        };
        let mut host = showing(SettingsTab::Network, (1200, 780));
        let mut inbox = commands(&mut host);
        let mut commit = |host: &mut Headless<App>| {
            let Command::PatchSettings { patch } = take(host, &mut inbox) else {
                panic!("relay preference expected");
            };
            let policy = patch.relay_policy.clone().unwrap();
            assert!(policy.is_valid());
            assert_eq!(patch.allow_relay, Some(policy.has_enabled_targets()));
            assert_eq!(
                patch.bind,
                policy
                    .has_enabled_targets()
                    .then_some(BindChange::Automatic)
            );
            let saved = patch
                .apply(&host.app().view.as_ref().unwrap().settings)
                .unwrap();
            change_view(host, |v| v.settings = saved);
            policy
        };
        for (title, wanted) in [
            ("Priority", RelayOrder::Priority),
            ("Sequential", RelayOrder::Sequential),
            ("Automatic", RelayOrder::Automatic),
        ] {
            assert!(host.click_on(Role::Tab, title));
            host.frame();
            assert_eq!(commit(&mut host).order, wanted);
            assert_choice(&host, &["Automatic", "Priority", "Sequential"], title);
        }
        edit(
            &mut host,
            "New relay: relay.example.org",
            "  relay.example.org/  ",
        );
        click_action(&mut host, Act::Network(Net::Add));
        let added = commit(&mut host);
        assert_eq!(
            added.targets.last(),
            Some(&RelayTarget::Custom("https://relay.example.org".into()))
        );
        let at = added.targets.len() - 1;
        let key = added.targets[at].probe_key();
        reach(&mut host, Role::TextField, "Relay timeout (ms)");
        edit(&mut host, "Relay timeout (ms)", "1700");
        scroll(&mut host, Scroll::Pixels(80.));
        click_action(&mut host, Act::Network(Net::Timeout));
        let timed = commit(&mut host);
        assert_eq!(timed.timings[&key].failover_wait_ms, 1700);
        assert_eq!(timed.timings[&key].retry_primary_ms, timed.retry_primary_ms);
        scroll(&mut host, Scroll::Home);
        reach(&mut host, Role::TextField, "relay.example.org");
        edit(&mut host, "relay.example.org", "second.example.org");
        reach(&mut host, Role::Button, "Change address");
        click_action(&mut host, Act::Network(Net::Address));
        let changed = commit(&mut host);
        assert_eq!(
            changed.targets[at].url(),
            Some("https://second.example.org")
        );
        assert_eq!(changed.timings_of(at).failover_wait_ms, 1700);
        assert!(!changed.timings.contains_key(&key));
        reach(&mut host, Role::Button, "Use list-wide timings");
        click_action(&mut host, Act::Network(Net::Defaults));
        let reset = commit(&mut host);
        assert_eq!(
            reset.timings_of(at).failover_wait_ms,
            reset.failover_wait_ms
        );
        reach(&mut host, Role::Button, "Remove");
        click_action(&mut host, Act::Network(Net::Remove));
        reach(&mut host, Role::Button, "Cancel");
        click_action(&mut host, Act::Network(Net::Confirm));
        assert_eq!(commit(&mut host).targets.len(), at);
        scroll(&mut host, Scroll::Home);
        for index in 0..at {
            click_action(&mut host, Act::Network(Net::Enabled(index)));
            let next = commit(&mut host);
            assert!(next.disabled.contains(&index));
        }
        assert!(
            !host
                .app()
                .view
                .as_ref()
                .unwrap()
                .settings
                .network
                .allow_relay
        );
        assert!(shows(&host, "No relay"));
        scroll(&mut host, Scroll::End);
        edit(&mut host, "Direct wait (ms)", "2500");
        edit(&mut host, "Retry preferred relay (ms)", "40000");
        click_action(&mut host, Act::Network(Net::Advanced));
        let saved = commit(&mut host);
        assert_eq!(
            (saved.direct_wait_ms, saved.retry_primary_ms),
            (2500, 40000)
        );
    }

    #[test]
    fn long_relay_lists_scroll_filter_and_expose_latency_without_copying_a_token() {
        use peersus_core::{
            model::RelayProbe,
            relay::{RelayDiagnostics, RelayHealth, RelayOrder, RelayPolicy, RelayTarget},
        };
        let mut host = showing(SettingsTab::Network, (420, 900));
        change_view(&mut host, |v| {
            let targets: Vec<_> = (0..12)
                .map(|i| RelayTarget::Custom(format!("https://site-{i}.example")))
                .collect();
            v.relay_probes
                .insert(targets[11].probe_key(), RelayProbe::Answered { ms: 37 });
            v.relay = Some(RelayDiagnostics {
                health: RelayHealth::Connected,
                active_target: Some(11),
            });
            v.settings.network.relay_policy = Some(RelayPolicy {
                targets,
                order: RelayOrder::Priority,
                ..Default::default()
            });
        });
        assert!(
            host.scene()
                .text
                .contains("Home relay connected · site-11.example")
        );
        assert!(host.find(Role::Switch, "12. site-11.example").is_none());
        let first = host.find(Role::Switch, "1. site-0.example").unwrap().bounds;
        host.wheel(first.x, first.y + 5., Scroll::End);
        host.frame();
        assert!(host.find(Role::Switch, "12. site-11.example").is_some());
        let filter = action(Act::Network(network::Act::FilterScroll));
        let (_, value, limit) = crate::native::tests::bar(&host, filter);
        assert_eq!(value, limit);
        edit(&mut host, "Search relays", "SITE-11");
        assert!(!host.scene().described().iter().any(|d| {
            matches!(d.target, Some(target @ Action::Scrollbar(_)) if target.content() == filter)
        }));
        assert!(host.scene().text.contains("37 ms"));
        assert!(host.find(Role::Switch, "1. site-0.example").is_none());
        click_action(&mut host, Act::Network(network::Act::Edit(11)));
        scroll(&mut host, Scroll::Pixels(365.));
        assert!(host.find(Role::Button, "Change address").is_some());
        assert!(host.find(Role::Button, "Save token").is_none());
        shot_at(&mut host, "settings-phone-relay-detail", (420, 900));
    }

    #[test]
    fn invalid_theme_documents_do_not_replace_the_draft_and_removal_requires_two_presses() {
        use peersus_core::config::{Theme, ThemeBase};
        let mut host = showing(SettingsTab::Themes, (1200, 780));
        let mut inbox = commands(&mut host);
        change_view(&mut host, |v| {
            v.settings.saved_themes.insert(
                "Paper".into(),
                CustomTheme {
                    base: ThemeBase::Light,
                    ..Default::default()
                },
            );
        });
        reach(&mut host, Role::Button, "Load Paper");
        assert!(host.click_on(Role::Button, "Load Paper"));
        host.frame();
        assert!(
            matches!(take(&host,&mut inbox),Command::PatchSettings{patch} if patch.theme==Some(Theme::Custom) && patch.custom_theme.as_ref().is_some_and(|t|t.base==ThemeBase::Light))
        );
        assert_eq!(host.app().settings.fields.text(Field::ThemeName), "Paper");
        reach(&mut host, Role::TextField, "Paste exported theme JSON here");
        edit(
            &mut host,
            "Paste exported theme JSON here",
            r#"{"version":2,"name":"Maybe","palette":{}}"#,
        );
        reach(&mut host, Role::Button, "Import JSON for preview");
        assert!(host.click_on(Role::Button, "Import JSON for preview"));
        host.frame();
        assert_eq!(host.app().settings.fields.text(Field::ThemeName), "Paper");
        assert!(host.app().settings.preview_theme.is_none());
        scroll(&mut host, Scroll::Home);
        scroll(&mut host, Scroll::Pixels(130.));
        assert!(super::about::testing::shows(
            &host,
            "This theme format version is not supported."
        ));
        assert!(host.click_on(Role::Button, "Dark base"));
        host.frame();
        assert_eq!(
            host.app().settings.preview_theme.as_ref().unwrap().base,
            ThemeBase::Dark
        );
        assert!(host.click_on(Role::Button, "Cards and panels"));
        host.frame();
        edit(&mut host, "#RRGGBB", "123456");
        assert_eq!(
            host.app()
                .settings
                .preview_theme
                .as_ref()
                .unwrap()
                .colors
                .get(&peersus_core::config::ThemeColor::Surface),
            Some(&[18, 52, 86])
        );
        reach(&mut host, Role::Button, "Remove");
        assert!(host.click_on(Role::Button, "Remove"));
        host.frame();
        assert!(host.find(Role::Button, "Confirm removal").is_some());
        shot(&mut host, "settings-library");
        assert!(host.click_on(Role::Button, "Confirm removal"));
        host.frame();
        assert!(
            matches!(take(&host,&mut inbox),Command::PatchSettings{patch} if patch.forget_theme.as_deref()==Some("Paper") && patch.custom_theme.is_none())
        );
    }

    #[test]
    fn a_saved_metal_preference_is_not_mislabeled_as_automatic() {
        let mut host = showing(SettingsTab::Appearance, (1200, 780));
        scroll(&mut host, Scroll::Pixels(380.));
        assert_eq!(
            host.find(Role::Tab, "Metal").is_some(),
            cfg!(target_os = "macos")
        );
        change_view(&mut host, |v| {
            v.settings.renderer = peersus_core::config::Renderer::Metal;
        });
        assert!(shows(&host, "Saved preference: Metal"));
        assert_choice(&host, &["Automatic", "Metal"], "Metal");
    }

    #[test]
    fn the_renderer_picker_offers_only_compiled_backends_and_keeps_a_foreign_preference() {
        use crate::renderer_settings::backend_name;
        use xen::Backend::{Metal, OpenGl, Software, Vulkan};
        let apple = cfg!(target_vendor = "apple");
        let mut host = showing(SettingsTab::Appearance, (1200, 780));
        scroll(&mut host, Scroll::Pixels(380.));
        let offered = |host: &Headless<App>| {
            [Metal, Vulkan, OpenGl, Software]
                .map(|b| host.find(Role::Tab, backend_name(b)).is_some())
        };
        // Without ANGLE the engine's wgpu has no OpenGL on Apple systems, and Metal exists only there.
        assert_eq!(offered(&host), [apple, true, !apple, true]);
        change_view(&mut host, |v| {
            v.settings.renderer = if apple {
                peersus_core::config::Renderer::OpenGl
            } else {
                peersus_core::config::Renderer::Metal
            };
        });
        assert_eq!(offered(&host), [true; 4]);
    }

    #[test]
    fn renderer_status_and_preference_are_distinct_and_a_refusal_is_shown() {
        use xen::{Backend, RendererFailure, RendererStatus};
        let mut host = showing(SettingsTab::Appearance, (1200, 780));
        let mut inbox = commands(&mut host);
        host.app_mut().settings.renderer_changed(&RendererStatus {
            active: Backend::Software,
            software_adapter: false,
            failures: vec![
                (Backend::Vulkan, RendererFailure::Presentation),
                (Backend::OpenGl, RendererFailure::Adapter),
            ],
        });
        scroll(&mut host, Scroll::Pixels(380.));
        for text in [
            "In use now: Software",
            "Saved preference: Automatic",
            "Vulkan stopped working while this window was open.",
            "OpenGL could not start on this display.",
        ] {
            assert!(shows(&host, text), "{text}");
        }
        assert!(host.find(Role::Button, "Compare renderers").is_some());
        assert!(host.click_on(Role::Tab, "Vulkan"));
        host.frame();
        let owner = host.app().session.as_ref().unwrap().link.as_ref().unwrap();
        owner.executor().block_on(async {
            assert!(tokio::time::timeout(Duration::from_secs(3),inbox.answer_next(|cmd|{
                assert!(matches!(cmd,Command::PatchSettings{patch} if patch.renderer==Some(peersus_core::config::Renderer::Vulkan)));
                Some(Err("refused"))
            })).await.unwrap());
        });
        super::about::testing::until(&mut host, "renderer refusal", |h| {
            shows(h, "The renderer preference could not be saved. Try again.")
        });
        shot(&mut host, "settings-renderer");
    }

    #[test]
    fn isolated_sessions_do_not_open_system_dialogs_or_read_the_clipboard() {
        let mut host = showing(SettingsTab::Device, (1200, 780));
        let _inbox = commands(&mut host);
        let link = host.app().session.as_ref().unwrap().link.as_ref().unwrap();
        let local = link.over_local(link.client().clone(), "No external input");
        host.app_mut().settings.link = Some(local.clone());
        std::sync::Arc::get_mut(host.app_mut().session.as_mut().unwrap())
            .unwrap()
            .link = Ok(local);
        host.frame();
        assert!(host.click_on(Role::Button, "Choose a profile picture (PNG or JPEG)"));
        host.frame();
        assert!(shows(&host, "No external input"));
        assert!(!shows(&host, "Start when you sign in"));
        scroll(&mut host, Scroll::End);
        for title in ["Copy", "Save as…", "Choose folder"] {
            assert!(!host.click_on(Role::Button, title));
        }
        assert!(host.click_on(Role::Tab, "Import"));
        host.frame();
        for title in ["Paste", "Load file…"] {
            assert!(!host.click_on(Role::Button, title));
        }
        assert!(host.click_on(Role::Tab, "Themes"));
        host.frame();
        scroll(&mut host, Scroll::End);
        for title in [
            "Export / copy theme JSON",
            "Import theme file…",
            "Export theme file…",
        ] {
            assert!(!host.click_on(Role::Button, title));
        }
    }

    #[cfg(any(target_os = "linux", target_os = "macos", windows))]
    #[test]
    fn startup_reports_the_system_choice_not_the_running_instance_or_background_setting() {
        use super::about::testing;
        use peersus_app::service::Status;
        const TITLE: &str = "Start when you sign in";
        for size in testing::SIZES {
            let mut host = showing(SettingsTab::Device, size);
            let _inbox = commands(&mut host);
            // Supply a manager reply before mounting the link: no system service is queried or changed.
            let status = |enabled| Status {
                enabled,
                #[cfg(target_os = "linux")]
                installed: true,
                #[cfg(target_os = "linux")]
                running: !enabled,
                #[cfg(target_os = "linux")]
                lingering: Some(true),
                #[cfg(target_os = "macos")]
                requires_approval: false,
            };
            let app = host.app_mut();
            app.settings.device.startup_reply(Ok(status(false)));
            app.settings.link = app.session.as_ref().unwrap().link.as_ref().ok().cloned();
            host.frame();
            reach(&mut host, Role::Switch, TITLE);
            scroll(&mut host, Scroll::Pixels(192.));
            assert_eq!(
                host.find(Role::Switch, TITLE).unwrap().value,
                Value::On(false)
            );
            #[cfg(target_os = "linux")]
            assert!(testing::shows(
                &host,
                "it is running now until you sign out."
            ));
            host.app_mut()
                .settings
                .device
                .startup_reply(Ok(status(true)));
            host.frame();
            assert_eq!(
                host.find(Role::Switch, TITLE).unwrap().value,
                Value::On(true)
            );
            #[cfg(target_os = "linux")]
            {
                assert!(testing::shows(&host, "it is not running now."));
                assert!(testing::shows(
                    &host,
                    "The keyring is locked until you sign in"
                ));
            }
            #[cfg(target_os = "macos")]
            {
                host.app_mut().settings.device.startup_reply(Ok(Status {
                    enabled: false,
                    requires_approval: true,
                }));
                host.frame();
                assert_eq!(
                    host.find(Role::Switch, TITLE).unwrap().value,
                    Value::On(true)
                );
                assert!(testing::shows(
                    &host,
                    "Approval is required in System Settings"
                ));
                assert!(!testing::shows(
                    &host,
                    "On: Peersus starts with your session"
                ));
            }
            let name = if size == testing::WIDE {
                "settings-startup"
            } else {
                "settings-phone-startup"
            };
            shot_at(&mut host, name, size);
            host.app_mut()
                .settings
                .device
                .startup_reply(Err("Cannot read service status".into()));
            host.frame();
            assert!(host.find(Role::Switch, TITLE).is_none());
            assert!(shows(&host, "Cannot read service status"));
        }
    }

    #[test]
    fn settings_on_a_held_landscape_screen_keeps_the_place_bar_live_and_unselected() {
        use std::sync::Arc;
        let mut host = showing(SettingsTab::Overview, (915, 412));
        let _inbox = commands(&mut host);
        let app = host.app_mut();
        let session = Arc::get_mut(app.session.as_mut().unwrap()).unwrap();
        session.platform.back = Some(link::BackControl {
            leave: Arc::new(|| panic!("a tab press must not leave the application")),
            hint: Arc::new(|_| panic!("a tab press is not a system Back")),
        });
        app.settings.platform(&session.platform);
        app.chrome = crate::native::chrome::State::new(Some(session), app.view.as_ref());
        app.page = Page::Send;
        host.frame();
        let receive = host.find(Role::Tab, "RECEIVE").unwrap().bounds;
        assert!(receive.x < 72.);
        assert_eq!(
            host.find(Role::Tab, "SEND").unwrap().value,
            Value::Selected(true)
        );
        assert!(host.click_on(Role::Button, "Settings"));
        host.frame();
        assert!(super::about::testing::text(&host, "HOW THINGS STAND").x >= receive.x + receive.w);
        for place in ["SEND", "RECEIVE", "PEERS", "TRANSFERS"] {
            assert_eq!(
                host.find(Role::Tab, place).unwrap().value,
                Value::Selected(false)
            );
        }
        shot_at(&mut host, "settings-landscape", (915, 412));
        assert!(host.click_on(Role::Tab, "RECEIVE"));
        host.frame();
        assert_eq!(host.app().page, Page::Receive);
        assert_eq!(
            host.find(Role::Tab, "RECEIVE").unwrap().value,
            Value::Selected(true)
        );
        assert!(host.find(Role::Button, "Search settings").is_none());
    }

    #[test]
    fn permissions_and_camera_controls_follow_the_supplied_platform_and_report_back_to_it() {
        use device::Act as Dev;
        use peersus_core::config::NoticePlace;
        use std::sync::{Arc, mpsc};
        let (sender, answers) = mpsc::channel::<String>();
        let action = |name: &'static str| {
            let tx = sender.clone();
            Arc::new(move || tx.send(name.to_owned()).unwrap())
        };
        let mut host = showing(SettingsTab::Device, (420, 900));
        let mut inbox = commands(&mut host);
        let camera = sender.clone();
        let mut platform = link::Platform {
            notifications: Some(link::NotificationsControl {
                allowed: Arc::new(|| false),
                open: action("notifications"),
            }),
            overlay: Some(link::OverlayControl {
                allowed: Arc::new(|| false),
                open: action("overlay"),
            }),
            battery: Some(link::BatteryControl {
                unrestricted: Arc::new(|| true),
                open: action("battery"),
            }),
            privileged: Some(link::PrivilegedProviders {
                list: Arc::new(|| {
                    vec![link::ProviderState {
                        name: "Fixture".into(),
                        status: link::ProviderStatus::Waiting,
                        in_use: true,
                    }]
                }),
                request: action("permission"),
            }),
            camera_choice: Some(link::CameraChoice {
                list: Arc::new(|| "bad row\n1\t28\t0\t1\n2\t56\t8\t0".into()),
                choose: Arc::new(move |id| camera.send(id.to_owned()).unwrap()),
            }),
            ..Default::default()
        };
        host.app_mut().settings.platform(&platform);
        host.frame();
        reach(&mut host, Role::Button, "Top");
        for (act, name) in [
            (Dev::Notifications, "notifications"),
            (Dev::Overlay, "overlay"),
        ] {
            click_action(&mut host, Act::Device(act));
            assert_eq!(answers.try_recv().unwrap(), name);
        }
        assert!(host.find(Role::Button, "Left").is_none());
        assert!(host.click_on(Role::Button, "Top"));
        host.frame();
        assert!(
            matches!(take(&host,&mut inbox),Command::PatchSettings{patch} if patch.notice_place==Some(NoticePlace::Top))
        );
        scroll(&mut host, Scroll::Pixels(285.));
        click_action(&mut host, Act::Device(Dev::Battery));
        assert_eq!(answers.try_recv().unwrap(), "battery");
        assert!(super::about::testing::shows(&host, "Waiting for an answer"));
        assert!(!host.click_on(Role::Button, "Request permission"));
        platform.privileged.as_mut().unwrap().list = Arc::new(|| {
            vec![link::ProviderState {
                name: "Fixture".into(),
                status: link::ProviderStatus::NotAllowed,
                in_use: true,
            }]
        });
        host.app_mut().settings.platform(&platform);
        host.frame();
        click_action(&mut host, Act::Device(Dev::Provider));
        assert_eq!(answers.try_recv().unwrap(), "permission");
        reach(&mut host, Role::Button, "Wide 1");
        assert_eq!(
            host.find(Role::Button, "Wide 1").unwrap().value,
            Value::Selected(true)
        );
        assert!(host.click_on(Role::Button, "Main 2 · 8 cm"));
        host.frame();
        assert_eq!(answers.try_recv().unwrap(), "2");
        assert_eq!(
            host.find(Role::Button, "Main 2 · 8 cm").unwrap().value,
            Value::Selected(true)
        );
        assert!(host.click_on(Role::Button, "Automatic"));
        host.frame();
        assert_eq!(answers.try_recv().unwrap(), "");
        scroll(&mut host, Scroll::Pixels(112.));
        assert!(host.scene().described().iter().any(|d| d.blocked
            && d.target == Some(Action::Settings(Act::Device(Dev::Scan)))
            && host.scene().name(d) == "Test the camera"));
        assert!(!host.click_on(Role::Button, "Test the camera"));
        shot_at(&mut host, "settings-phone-platform", (420, 900));
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn the_android_consents_are_read_once_a_frame_although_both_passes_lay_them_out() {
        use std::sync::{
            Arc,
            atomic::{AtomicUsize, Ordering},
        };
        let reads = Arc::new(AtomicUsize::new(0));
        let counted = |answer: bool| -> Arc<dyn Fn() -> bool + Send + Sync> {
            let reads = reads.clone();
            Arc::new(move || {
                reads.fetch_add(1, Ordering::Relaxed);
                answer
            })
        };
        let mut host = showing(SettingsTab::Device, (420, 900));
        let platform = link::Platform {
            notifications: Some(link::NotificationsControl {
                allowed: counted(false),
                open: Arc::new(|| ()),
            }),
            overlay: Some(link::OverlayControl {
                allowed: counted(true),
                open: Arc::new(|| ()),
            }),
            battery: Some(link::BatteryControl {
                unrestricted: counted(true),
                open: Arc::new(|| ()),
            }),
            ..Default::default()
        };
        host.app_mut().settings.platform(&platform);
        reach(&mut host, Role::Button, "Allow");
        for _ in 0..3 {
            let before = reads.load(Ordering::Relaxed);
            host.advance(Duration::from_millis(16));
            host.frame();
            assert_eq!(reads.load(Ordering::Relaxed) - before, 3);
        }
        assert!(host.find(Role::Button, "Allow").is_some());
    }

    #[test]
    fn only_a_live_measurement_can_set_near_and_saving_it_stops_the_lease() {
        let mut host = showing(SettingsTab::Device, (1200, 780));
        let mut inbox = commands(&mut host);
        change_view(&mut host, |view| {
            view.settings.nearby_send = true;
            view.nearby_strongest = Some(-55);
            view.nearby_measuring = false;
        });
        reach(&mut host, Role::Button, "Measure");
        scroll(&mut host, Scroll::Pixels(128.));
        assert!(host.click_on(Role::Button, "Measure"));
        host.frame();
        assert!(matches!(take(&host, &mut inbox), Command::MeasureNearby {}));
        assert!(host.find(Role::Button, "Stop measuring").is_some());
        assert!(host.find(Role::Button, "Set near from here").is_none());
        change_view(&mut host, |view| view.nearby_measuring = true);
        assert!(host.click_on(Role::Button, "Set near from here"));
        host.frame();
        let expected = peersus_core::nearby::near_at_from(-55);
        assert!(
            matches!(take(&host,&mut inbox),Command::PatchSettings{patch} if patch.nearby_near_at==Some(expected))
        );
        change_view(&mut host, |view| {
            view.settings.nearby_near_at = Some(expected)
        });
        assert!(host.find(Role::Button, "Measure").is_some());
        assert!(host.find(Role::Button, "Set near from here").is_none());
        assert!(host.click_on(Role::Button, "Reset"));
        host.frame();
        assert!(
            matches!(take(&host,&mut inbox),Command::PatchSettings{patch} if patch.nearby_near_at==Some(0))
        );
    }

    #[test]
    fn update_and_folder_actions_are_only_offered_for_the_matching_owner_state() {
        use peersus_core::{config::SaveFolderChange, model::UpdateStatus};
        let mut host = showing(SettingsTab::Device, (1200, 780));
        let mut inbox = commands(&mut host);
        change_view(&mut host, |view| {
            view.settings.save_folder = Some("fixture-folder".into());
            view.update.status = UpdateStatus::NotConfigured;
        });
        scroll(&mut host, Scroll::End);
        assert!(shows(&host, "fixture-folder"));
        assert!(!shows(&host, "UPDATES"));
        assert!(host.click_on(Role::Button, "Use none"));
        host.frame();
        assert!(
            matches!(take(&host, &mut inbox), Command::PatchSettings { patch } if matches!(patch.save_folder, Some(SaveFolderChange::Default)))
        );
        change_view(&mut host, |view| {
            view.settings.save_folder = None;
            view.update.status = UpdateStatus::Idle;
        });
        assert!(host.find(Role::Button, "Use none").is_none());
        reach(&mut host, Role::Button, "Check for updates");
        assert!(host.click_on(Role::Button, "Check for updates"));
        host.frame();
        assert!(matches!(take(&host, &mut inbox), Command::UpdateCheck {}));
        change_view(&mut host, |view| {
            view.update.status = UpdateStatus::Checking
        });
        assert!(host.find(Role::Button, "Check for updates").is_none());
        change_view(&mut host, |view| {
            view.update.status = UpdateStatus::Failed;
            view.update.error = Some("The download was interrupted.".into());
            view.update.offered = Some("99.1".into());
        });
        assert!(shows(&host, "The download was interrupted."));
        assert!(host.click_on(Role::Button, "Update now"));
        host.frame();
        assert!(matches!(take(&host, &mut inbox), Command::UpdateInstall {}));
        change_view(&mut host, |view| {
            view.update.status = UpdateStatus::Installing
        });
        assert!(host.find(Role::Button, "Update now").is_none());
        change_view(&mut host, |view| {
            view.update.status = UpdateStatus::Installed
        });
        assert!(host.click_on(Role::Button, "Restart now"));
        host.frame();
        assert!(matches!(take(&host, &mut inbox), Command::UpdateRestart {}));
    }

    #[test]
    fn narrow_interface_size_is_capped_to_a_usable_width_and_reset_restores_normal_size() {
        let mut host = showing(SettingsTab::Device, (420, 900));
        let mut inbox = commands(&mut host);
        let slider = host.find(Role::Slider, "Interface and text size").unwrap();
        assert_eq!(
            slider.value,
            Value::Number {
                value: 100.,
                min: 75.,
                max: 140.
            }
        );
        let rect = slider.bounds;
        let y = rect.y + rect.h / 2.;
        host.press(Pointer::Mouse, rect.x + rect.w / 2., y);
        host.move_to(Pointer::Mouse, rect.x + rect.w + 40., y);
        host.frame();
        assert_eq!(host.app().settings.preview_sizes, Some((1.4, None)));
        host.release(Pointer::Mouse, rect.x + rect.w + 40., y);
        host.frame();
        assert!(
            matches!(take(&host,&mut inbox),Command::PatchSettings{patch} if patch.scale==Some(1.4))
        );
        change_view(&mut host, |view| view.settings.scale = 1.4);
        reach(&mut host, Role::Button, "Reset");
        click_action(&mut host, Act::Device(device::Act::ResetScale(false)));
        assert!(
            matches!(take(&host,&mut inbox),Command::PatchSettings{patch} if patch.scale==Some(1.) && patch.text_scale.is_none())
        );
    }

    #[test]
    fn overview_wraps_whole_fact_names_at_the_separate_text_size() {
        use super::about::testing;
        let mut snapshot = testing::snapshot();
        snapshot.settings.desktop_bar_position = peersus_core::config::DesktopBarPosition::Bottom;
        snapshot.settings.scale_text_separately = true;
        snapshot.settings.text_scale = 1.5;
        for (width, height) in [(760, 560), (600, 560), (390, 830), (300, 830)] {
            let mut host = testing::open(&snapshot, SettingsTab::Overview, (width, height));
            // Center both rows inside the small desktop viewport; a viewport edge is an intentional clip.
            if width >= height {
                scroll(&mut host, Scroll::Pixels(108.));
            }
            shot_at(
                &mut host,
                &format!("settings-overview-text-150-{width}"),
                (width, height),
            );
            let scene = host.scene();
            assert_eq!(scene.text_scale, 1.5);
            for name in ["Runs in the background", "Transfers in progress"] {
                let (size, lines, clip) = scene
                    .primitives
                    .iter()
                    .find_map(|primitive| match primitive {
                        xen::Primitive::Text {
                            size, range, clip, ..
                        } if scene.text[range.clone()].replace('\n', " ") == name => {
                            Some((*size, scene.text[range.clone()].lines().count(), *clip))
                        }
                        _ => None,
                    })
                    .unwrap_or_else(|| panic!("missing fact {name} at {width}"));
                assert_eq!(size, 21.);
                // Short values leave the remaining width to the name. Test
                // both a single line and real wrapping in each form.
                if width == 390 || width == 760 {
                    assert_eq!(lines, 1, "{name} should use the spare value width");
                } else {
                    assert!(lines >= 2, "{width}: {name} must wrap, not shrink");
                }
                assert!(
                    clip.h >= lines as f32 * size,
                    "{width}: {name} needs {lines} lines of {size}px, clipped to {clip:?}"
                );
            }
        }
    }

    #[test]
    fn clipboard_exports_portable_settings_and_the_named_draft_and_never_auto_applies() {
        let mut host = showing(SettingsTab::Device, (1200, 780));
        let mut inbox = commands(&mut host);
        change_view(&mut host, |view| view.settings.private_mode = true);
        scroll(&mut host, Scroll::End);
        assert!(host.click_on(Role::Button, "Copy"));
        host.frame();
        let copied = xen::clipboard::read().unwrap();
        assert_eq!(
            copied,
            host.app()
                .view
                .as_ref()
                .unwrap()
                .settings
                .portable()
                .to_document()
        );
        assert!(!copied.contains("Studio"));
        assert!(host.click_on(Role::Tab, "Import"));
        host.frame();
        assert!(xen::clipboard::write(" "));
        assert!(host.click_on(Role::Button, "Paste"));
        host.frame();
        scroll(&mut host, Scroll::End);
        assert!(shows(&host, "There is no text on the clipboard."));
        assert!(host.find(Role::Button, "Apply").is_none());
        assert!(xen::clipboard::write(&copied));
        assert!(host.click_on(Role::Button, "Paste"));
        host.frame();
        scroll(&mut host, Scroll::End);
        assert!(host.click_on(Role::Button, "Cancel"));
        host.frame();
        assert!(host.find(Role::Button, "Apply").is_none());
        assert!(host.click_on(Role::Tab, "Themes"));
        host.frame();
        reach(&mut host, Role::TextField, "Your theme name");
        edit(&mut host, "Your theme name", "Rain");
        reach(&mut host, Role::Button, "Export / copy theme JSON");
        assert!(host.click_on(Role::Button, "Export / copy theme JSON"));
        host.frame();
        let copied = xen::clipboard::read().unwrap();
        assert_eq!(copied, host.app().settings.fields.text(Field::Exchange));
        let document: serde_json::Value = serde_json::from_str(&copied).unwrap();
        assert_eq!(document["name"], "Rain");
        assert_eq!(document["version"], 1);
        // The first owner command must still be the next intentional preference change.
        assert!(host.click_on(Role::Tab, "Appearance"));
        host.frame();
        scroll(&mut host, Scroll::End);
        assert!(host.click_on(Role::Switch, "Reduce motion"));
        host.frame();
        assert!(
            matches!(take(&host,&mut inbox),Command::PatchSettings{patch} if patch.reduced_motion==Some(false))
        );
    }
}
