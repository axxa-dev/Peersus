//! The extensions a person has: installing, agreeing, granting, removing. Drawn as the Extensions and Permissions tabs of
//! the Settings page, which lends this part the room of the tab that is open.
use super::{
    Action,
    flow::{Flow, WHEEL_STEP},
    identity,
    room::Cx,
    shell::{Frame, Rgb, ink, mixed},
};
use crate::native::scrollbar::{StripViewport, Viewport};
use crate::{
    i18n,
    link::{self, Link},
    settings_index::Target,
    view::{self, SettingsTab, View},
};
use peersus_core::{
    config::{AutoUpdateChange, SettingsPatch},
    model::{Command, PluginInfo, SourceDir, Standing, StoreStatus},
    plugins::PluginId,
};
use std::{
    collections::{BTreeSet, HashMap},
    hash::Hash,
    path::PathBuf,
    time::Duration,
};
use tokio::sync::oneshot;
use xen::{
    Align, Description, Editor, Element, Event, Input, InputKind, KeyValue, Keystroke, NamedKey,
    Rect, Redraw, Role, Scroll,
};
use xen_kit::Strip;

mod agreement;
mod cards;
mod controls;
mod draw;
mod pages;
#[cfg(feature = "private-store")]
mod private;
#[cfg(test)]
pub(super) mod tests;

use agreement::{Agreement, Turn};
use controls::{At, Controls};

/// A position is only a lookup hint. A new occupant cannot inherit a press,
/// and a stale action is checked again even if dispatched before the next paint.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) struct Item {
    index: usize,
    key: u64,
}

impl Item {
    fn new(index: usize, id: impl Hash) -> Self {
        Self {
            index,
            key: identity(id),
        }
    }

    fn plugin(index: usize, info: &PluginInfo) -> Self {
        Self::new(
            index,
            (
                &info.id,
                &info.program,
                info.package.as_ref().map(|p| &p.version),
            ),
        )
    }

    fn resolve(self, plugins: &[PluginInfo]) -> Option<&PluginInfo> {
        plugins
            .get(self.index)
            .filter(|info| Self::plugin(self.index, info) == self)
    }

    fn listing(index: usize, listing: &peersus_core::model::StoreListing) -> Self {
        Self::new(
            index,
            (&listing.plugin, &listing.version, listing.newer_build),
        )
    }
}

/// The field's identity is independent of its position in the filtered catalogue.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Field {
    Search,
    Value(At),
    Secret(At),
    #[cfg(feature = "private-store")]
    Token,
}

/// Targets address the owner's last reading, not text supplied by an extension.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Act {
    Scroll,
    PermissionsScroll,
    Field(Field),
    ChooseFile,
    ChooseAnyway,
    DismissNotice,
    Refresh,
    Orders,
    DeviceRow(Item, Item),
    Order(view::StoreOrder),
    Details(Item),
    Store(Item),
    Install(Item),
    GiveUp(Item),
    Review(Item),
    Enable(Item),
    Approve(Item),
    Restart(Item),
    Automatic(Item),
    Remove(Item, bool),
    Keep,
    Permissions(Item),
    Allow(At),
    Toggle(At),
    Choice(At, usize),
    Save(At),
    Invoke(At, bool),
    Submit(At),
    Pages(Item),
    Guest(u16, u16),
    Agreement(Turn),
    #[cfg(feature = "private-store")]
    Private(private::Act),
}

fn target(act: Act) -> Action {
    Action::Manage(act)
}

/// Results wake the window once. No frame or owner refresh waits on a picker or action.
fn reply<T: Send + 'static>(
    link: &Link,
    redraw: Option<Redraw>,
    task: impl Future<Output = T> + Send + 'static,
) -> oneshot::Receiver<T> {
    let (mut sender, receiver) = oneshot::channel();
    link.executor().spawn(async move {
        // Leaving a field drops its receiver. Do not retain a credential waiting on an obsolete prompt.
        let answer = tokio::select! {
            biased;
            () = sender.closed() => return,
            result = task => result,
        };
        if sender.send(answer).is_ok()
            && let Some(redraw) = redraw
        {
            redraw.request();
        }
    });
    receiver
}

#[derive(Default)]
struct Owner {
    link: Option<Link>,
    redraw: Option<Redraw>,
    #[cfg(test)]
    sent: Vec<Command>,
}

impl Owner {
    fn ask(&mut self, command: Command) {
        if let Some(link) = &self.link {
            link.send(command);
        } else {
            #[cfg(test)]
            if !matches!(
                command,
                Command::AnswerExtensionPrompt {
                    secret: Some(_),
                    ..
                }
            ) {
                self.sent.push(command);
            }
        }
    }
}

/// Coordinates are content-relative until painting. Only the exact owner, peer and declaration match a search hit.
#[derive(Default)]
struct Anchor {
    selected: Option<Target>,
    seeking: bool,
    found: Option<f32>,
}

impl Anchor {
    fn mark(
        &mut self,
        frame: &mut Frame<'_>,
        flow: &Flow,
        start: f32,
        matches: impl FnOnce(&Target) -> bool,
    ) {
        if !self.selected.as_ref().is_some_and(matches) {
            return;
        }
        if flow.draw {
            super::icons::ring(
                frame.scene,
                Rect::new(flow.x - 4., start - 3., flow.w + 8., flow.y - start + 6.),
                9.,
                frame.palette.receive,
            );
        } else if self.seeking {
            self.found = Some((start - 8.).max(0.));
            self.seeking = false;
        }
    }
}

#[derive(Default)]
pub(crate) struct State {
    owner: Owner,
    opener: Option<link::UrlOpener>,
    picker: Option<link::PluginPicker>,
    choosing: Option<oneshot::Receiver<view::Install>>,
    language: Option<i18n::Language>,
    drop_point: Option<(f32, f32)>,
    drop_area: Rect,
    notice: bool,
    refused: Option<&'static str>,
    serial: Option<Option<u64>>,
    linked: Option<PluginId>,
    store_jump: bool,
    wanted: Option<PluginId>,
    agreement: Option<Agreement>,
    scroll: Viewport,
    permissions: Viewport,
    listed: bool,
    shown: bool,
    visible: bool,
    anchor: Anchor,
    cards: cards::Cards,
    expanded: Option<PluginId>,
    asking: view::RemoveAsk,
    opened: BTreeSet<PluginId>,
    active: Option<Field>,
    controls: Controls,
    pages: pages::Embedded,
    #[cfg(feature = "private-store")]
    private: private::Catalog,
}

impl Drop for State {
    fn drop(&mut self) {
        self.controls.away(&mut self.owner);
    }
}

impl State {
    /// A platform may offer its own document picker or browser and a store address at launch.
    pub(super) fn platform(&mut self, platform: &link::Platform) {
        self.opener.clone_from(&platform.open_url);
        self.picker.clone_from(&platform.plugin_picker);
        self.pages.platform(platform);
        if let Some(plugin) = platform
            .opened_with
            .as_deref()
            .and_then(peersus_core::model::store_link_plugin)
        {
            self.open_store(plugin);
        }
    }

    pub(super) fn mounted(&mut self, redraw: Redraw, link: Option<&Link>) {
        self.owner.redraw = Some(redraw);
        self.owner.link = link.cloned();
    }

    pub(super) fn refreshed(&mut self, view: &View, link: Option<&Link>) {
        self.owner.link = link.cloned();
        let serial = view.store.asked.as_ref().map(|asked| asked.serial);
        if let Some(previous) = self.serial.replace(serial)
            && let Some(asked) = &view.store.asked
            && previous != Some(asked.serial)
        {
            self.open_store(asked.plugin.clone());
        }
        self.cards.refresh();
        self.pages.changed();
        self.opened
            .retain(|id| view.plugins.iter().any(|info| &info.id == id));
        if let view::RemoveAsk::Asking(id) = &self.asking
            && !view.plugins.iter().any(|info| &info.id == id)
        {
            self.asking = view::RemoveAsk::None;
        }
        self.controls
            .refresh(view, &mut self.owner, &mut self.active);
        self.follow_agreement(view);
        if self.visible
            && let Some(id) = self.cards.arrival(view)
        {
            self.jump(Target::Plugin(id));
        }
    }

    /// Taken once by the shell, which knows whether Settings is a page or a sheet.
    pub(crate) fn take_store_jump(&mut self) -> bool {
        std::mem::take(&mut self.store_jump)
    }

    pub(crate) fn open_store(&mut self, plugin: PluginId) {
        self.store_jump = true;
        self.linked = Some(plugin);
    }

    /// A result from the settings index. The room can be measured again at any width before the jump is taken.
    pub(crate) fn jump(&mut self, target: Target) {
        match &target {
            Target::PluginPermissions(plugin) | Target::Permission { plugin, .. } => {
                self.opened.insert(plugin.clone());
            }
            Target::Plugin(_) | Target::Setting { .. } | Target::Action { .. } => {
                self.cards.query.set("");
                self.cards.dirty = true;
            }
            Target::Group(_) => return,
        }
        self.anchor = Anchor {
            selected: Some(target),
            seeking: true,
            found: None,
        };
    }

    /// The Settings page owns the scrolling: the group what was sought stands in, and its place there.
    pub(crate) fn take_anchor(&mut self) -> Option<(SettingsTab, f32)> {
        let found = self.anchor.found.take()?;
        Some((self.anchor.selected.as_ref()?.tab(), found))
    }

    fn store_link(&mut self, view: &View) {
        if matches!(view.store.status, StoreStatus::Idle | StoreStatus::Loading) {
            return;
        }
        let Some(plugin) = self.linked.take() else {
            return;
        };
        self.jump(Target::Plugin(plugin.clone()));
        if view::store_can_act(&view.store)
            && view
                .store
                .listings
                .iter()
                .any(|entry| entry.plugin == plugin)
            && !view
                .plugins
                .iter()
                .chain(&view.staged)
                .any(|info| info.id == plugin)
        {
            self.fetch(plugin);
        }
    }

    fn fetch(&mut self, plugin: PluginId) {
        self.wanted = Some(plugin.clone());
        self.owner.ask(Command::StoreInstall { plugin });
    }

    fn follow_agreement(&mut self, view: &View) {
        if self
            .agreement
            .as_ref()
            .is_some_and(|shown| !shown.current(view))
        {
            self.agreement = None;
        }
        if self.agreement.is_none()
            && let Some(wanted) = &self.wanted
        {
            if let Some(package) = view.staged.iter().find(|p| p.from_store && &p.id == wanted) {
                self.wanted = None;
                self.read(package, false);
            } else if view.store.status == StoreStatus::Failed {
                self.wanted = None;
            }
        }
    }

    fn read(&mut self, info: &PluginInfo, review: bool) {
        match Agreement::open(info, review) {
            Ok(agreement) => {
                self.active = None;
                self.refused = None;
                self.agreement = Some(agreement);
            }
            Err(words) => self.refused = Some(words),
        }
    }

    pub(super) fn modal(&self) -> bool {
        self.agreement.is_some()
    }

    pub(super) fn owner_stopped(&mut self) {
        self.agreement = None;
        self.wanted = None;
    }

    pub(super) fn back(&mut self, cx: &mut Cx<'_>) -> bool {
        if let Some(agreement) = &mut self.agreement {
            agreement.cancel(&mut self.owner);
            return true;
        }
        self.visible && self.active.is_none() && self.pages.back(cx)
    }

    pub(super) fn focus(&mut self, focused: bool, _cx: &mut Cx<'_>) -> bool {
        let changed = self.pages.focus(focused);
        (!focused && self.agreement.as_mut().is_some_and(Agreement::stop_hold)) || changed
    }

    /// Only guest content requests raw, positioned wheel input. Xen routes
    /// ordinary horizontal strips and their vertical-wheel fallback.
    pub(crate) fn wheel_at(
        &mut self,
        act: Act,
        point: (f32, f32),
        delta: (f32, f32),
        precise: bool,
    ) -> bool {
        if self.modal() || !self.visible {
            return false;
        }
        match act {
            Act::Guest(instance, index) => self.pages.wheel(
                instance,
                index,
                point,
                delta,
                precise,
                self.owner.link.as_ref(),
            ),
            _ => false,
        }
    }

    /// Only a visible guest box that asked for multiple contacts can claim a touch. A warning always uses its own hold.
    pub(crate) fn raw_touch(
        &mut self,
        id: u64,
        phase: peersus_api::elements::PointerPhase,
        point: (f32, f32),
    ) -> bool {
        self.visible
            && !self.modal()
            && self
                .pages
                .raw_touch(id, phase, point, self.owner.link.as_ref())
    }

    /// The drop belongs to an embedded page only inside that page's visible, clipped bounds.
    pub(crate) fn drop_point(&mut self, point: Option<(f32, f32)>) {
        self.drop_point = point;
    }

    /// Hover and release share the same clipped hit test. A global drop is not an implicit invitation to a guest.
    pub(crate) fn drop_wanted(&self, point: (f32, f32)) -> bool {
        self.visible
            && !self.modal()
            && self
                .owner
                .link
                .as_ref()
                .and_then(Link::external_input_error)
                .is_none()
            && ((self.choosing.is_none() && self.drop_area.contains(point.0, point.1))
                || self.pages.drop_wanted(point, self.owner.link.as_ref()))
    }

    /// A drop never installs anything. The owner reads one path and returns a waiting card.
    pub(super) fn dropped(&mut self, paths: &[PathBuf], cx: &mut Cx<'_>) -> bool {
        let point = self.drop_point.take();
        if self.modal() {
            return true;
        }
        if !self.visible || paths.is_empty() {
            return false;
        }
        if let Some(words) = cx.link.and_then(Link::external_input_error) {
            self.refused = Some(words);
        } else if let Some((x, y)) = point
            && !self.drop_area.contains(x, y)
        {
            return self.pages.dropped(paths, (x, y), cx);
        } else if self.choosing.is_none() {
            let paths = paths.to_vec();
            if let Some(link) = cx.link {
                self.choosing = Some(reply(link, self.owner.redraw.clone(), async move {
                    tokio::task::spawn_blocking(move || {
                        view::Install::of_drop(paths, view::DropKind::of)
                    })
                    .await
                    .unwrap_or(view::Install::Refuse(view::Install::UNREADABLE))
                }));
            } else {
                self.stage(view::Install::of_drop(paths, view::DropKind::of));
            }
        }
        true
    }

    fn stage(&mut self, chosen: view::Install) {
        match chosen {
            view::Install::Nothing => (),
            view::Install::Refuse(words) => self.refused = Some(words),
            view::Install::Take(path) => {
                if let Some(source) = SourceDir::new(path) {
                    self.refused = None;
                    self.owner.ask(Command::StageInstall { source });
                } else {
                    self.refused = Some(view::Install::UNREADABLE);
                }
            }
        }
    }

    fn choose(&mut self, explained: bool) {
        if let Some(words) = self
            .owner
            .link
            .as_ref()
            .and_then(Link::external_input_error)
        {
            self.refused = Some(words);
            return;
        }
        self.notice = !explained;
        if self.notice || self.choosing.is_some() {
            return;
        }
        self.refused = None;
        if let Some(picker) = &self.picker {
            self.refused = (picker.0)().err();
            return;
        }
        #[cfg(not(target_os = "android"))]
        if let Some(link) = &self.owner.link {
            let title = i18n::translate(
                self.language.unwrap_or(i18n::Language::ENGLISH),
                "Choose a plugin archive (.tar, .tar.gz, .tgz)",
            )
            .to_owned();
            self.choosing = Some(reply(link, self.owner.redraw.clone(), async move {
                rfd::AsyncFileDialog::new()
                    .set_title(title)
                    .pick_file()
                    .await
                    .map_or(view::Install::Nothing, |file| {
                        view::Install::Take(file.path().to_owned())
                    })
            }));
            return;
        }
        self.refused = Some("The plugin picker is unavailable");
    }

    fn answers(&mut self) {
        if let Some(receiver) = &mut self.choosing {
            match receiver.try_recv() {
                Err(oneshot::error::TryRecvError::Empty) => (),
                result => {
                    self.choosing = None;
                    self.stage(result.unwrap_or(view::Install::Refuse(view::Install::UNREADABLE)));
                }
            }
        }
        self.controls.answers();
        #[cfg(feature = "private-store")]
        self.private.answer();
    }

    pub(super) fn event(&mut self, act: Act, event: Event, cx: &mut Cx<'_>) -> bool {
        let Some(view) = cx.view else {
            return false;
        };
        if let Some(dialog) = &mut self.agreement {
            return match act {
                Act::Agreement(turn) => {
                    dialog.event(turn, event, view, &mut self.owner, self.opener.as_ref())
                }
                _ => false,
            };
        }
        match (act, event) {
            (Act::Scroll, event) => self.scroll.input(event),
            (Act::PermissionsScroll, event) => self.permissions.input(event),
            (Act::Orders, event) => self.cards.strip.input(event),
            (Act::DeviceRow(plugin, peer), event) => {
                plugin.resolve(&view.plugins).is_some()
                    && view
                        .devices
                        .get(peer.index)
                        .is_some_and(|d| peer.key == identity(&d.id))
                    && self.controls.pan(plugin.index, peer.index, &event)
            }
            (Act::Pages(index), event) => {
                self.pages.scroll(index, event, view)
                    || matches!(event, Event::Scroll(by) if self.scroll.scroll(by))
            }
            (Act::Guest(instance, index), event) => {
                self.pages.event(instance, index, event, cx.link)
            }
            (Act::Field(field), Event::Press) => {
                self.active = Some(field);
                true
            }
            (Act::Field(field), Event::Input(input)) if self.active == Some(field) => {
                if matches!(input, Input::Blur | Input::Dismiss | Input::Cancel) {
                    self.active = None;
                }
                match (field, input) {
                    (Field::Search, Input::Type) => {
                        self.cards.dirty = true;
                        self.anchor = Anchor::default();
                        self.scroll.scroll(Scroll::Home);
                    }
                    (Field::Value(at), Input::Submit) => {
                        self.controls.save(view, at, &mut self.owner)
                    }
                    (Field::Secret(at), Input::Submit | Input::Blur | Input::Dismiss) => {
                        self.controls.submit(view, at, &mut self.owner)
                    }
                    #[cfg(feature = "private-store")]
                    (Field::Token, Input::Submit) => {
                        self.private.press(private::Act::Save, &self.owner)
                    }
                    _ => (),
                }
                true
            }
            (_, Event::Press) => self.press(view, act),
            _ => false,
        }
    }

    fn press(&mut self, view: &View, act: Act) -> bool {
        match act {
            Act::ChooseFile => self.choose(view.settings.outside_store_risk_accepted),
            Act::ChooseAnyway if self.notice => self.choose(true),
            Act::DismissNotice => self.notice = false,
            Act::Refresh if view::store_can_act(&view.store) => {
                self.owner.ask(Command::StoreRefresh {})
            }
            Act::Order(order) => self.cards.sort(view, order),
            Act::Details(row) => {
                let Some(id) = self
                    .cards
                    .id(view, row.index)
                    .filter(|id| identity(id) == row.key)
                else {
                    return false;
                };
                self.expanded = (self.expanded.as_ref() != Some(id)).then(|| id.clone());
            }
            Act::Store(index) if view::store_can_act(&view.store) => {
                let Some(listing) = view
                    .store
                    .listings
                    .get(index.index)
                    .filter(|listing| Item::listing(index.index, listing) == index)
                else {
                    return false;
                };
                if view.staged.iter().any(|p| p.id == listing.plugin)
                    || view
                        .plugins
                        .iter()
                        .find(|p| p.id == listing.plugin)
                        .is_some_and(|info| {
                            view::StoreRow::of_installed(listing, info).action
                                != view::StoreAction::Update
                        })
                {
                    return false;
                }
                self.fetch(listing.plugin.clone());
            }
            Act::Install(index) | Act::GiveUp(index) => {
                let Some(info) = index.resolve(&view.staged) else {
                    return false;
                };
                if matches!(act, Act::GiveUp(_)) {
                    self.owner.ask(Command::CancelInstall {
                        plugin: info.id.clone(),
                    });
                } else {
                    self.read(info, false);
                }
            }
            Act::Review(index)
            | Act::Enable(index)
            | Act::Restart(index)
            | Act::Approve(index)
            | Act::Automatic(index)
            | Act::Remove(index, _)
            | Act::Permissions(index) => {
                let Some(info) = index.resolve(&view.plugins) else {
                    return false;
                };
                return self.installed(view, info, act);
            }
            Act::Keep => self.asking = view::RemoveAsk::None.cancelled(),
            Act::Allow(at) => return self.controls.allow(view, at, &mut self.owner),
            Act::Toggle(at) | Act::Choice(at, _) => {
                return self.controls.change(view, at, act, &mut self.owner);
            }
            Act::Save(at) => self.controls.save(view, at, &mut self.owner),
            Act::Invoke(at, confirm) => {
                return self.controls.invoke(view, at, confirm, &mut self.owner);
            }
            Act::Submit(at) => self.controls.submit(view, at, &mut self.owner),
            #[cfg(feature = "private-store")]
            Act::Private(op) => {
                self.active = None;
                self.private.press(op, &self.owner);
            }
            _ => return false,
        }
        true
    }

    fn installed(&mut self, view: &View, info: &PluginInfo, act: Act) -> bool {
        let plugin = info.id.clone();
        match act {
            Act::Permissions(_) => {
                if !self.opened.remove(&plugin) {
                    self.opened.insert(plugin);
                }
            }
            Act::Review(_) => self.read(info, true),
            Act::Remove(_, confirm) => {
                let (next, remove) = self.asking.clone().pressed(&plugin);
                if remove != confirm {
                    return false;
                }
                self.asking = next;
                if remove {
                    self.expanded = None;
                    self.owner.ask(Command::RemovePackage { plugin });
                } else {
                    self.expanded = Some(plugin);
                }
            }
            Act::Automatic(_)
                if view
                    .store
                    .listings
                    .iter()
                    .any(|entry| entry.plugin == plugin) =>
            {
                let on = !view.settings.auto_update.contains(&plugin);
                self.owner.ask(Command::PatchSettings {
                    patch: Box::new(SettingsPatch {
                        auto_update: Some(AutoUpdateChange { plugin, on }),
                        ..Default::default()
                    }),
                });
            }
            _ => {
                let actions = view::PluginActions::for_plugin(info);
                let command = match (act, actions.main) {
                    (Act::Approve(_), view::PluginMain::Approve { program }) => {
                        Command::ApprovePlugin { plugin, program }
                    }
                    (Act::Restart(_), _) if actions.can_restart => {
                        Command::RestartPlugin { plugin }
                    }
                    (Act::Enable(_), view::PluginMain::Enable | view::PluginMain::Disable) => {
                        if info.standing == Standing::Ready {
                            Command::DisablePlugin { plugin }
                        } else {
                            Command::EnablePlugin { plugin }
                        }
                    }
                    _ => return false,
                };
                self.owner.ask(command);
            }
        }
        true
    }

    pub(super) fn editor(&mut self) -> Option<(Act, &mut Editor)> {
        if self.modal() {
            return None;
        }
        let Some(field) = self.active else {
            return self.pages.editor();
        };
        let editor = match field {
            Field::Search => &mut self.cards.query,
            Field::Value(at) => self.controls.value_editor(at)?,
            Field::Secret(at) => self.controls.secret_editor(at)?,
            #[cfg(feature = "private-store")]
            Field::Token => self.private.editor()?,
        };
        Some((Act::Field(field), editor))
    }

    pub(super) fn key(&mut self, key: &Keystroke<'_>, cx: &mut Cx<'_>) -> bool {
        if self.modal() {
            if matches!(
                key.key,
                KeyValue::Named(NamedKey::Escape | NamedKey::GoBack | NamedKey::BrowserBack)
            ) {
                return self.back(cx);
            }
            return false;
        }
        self.active.is_none() && self.visible && self.pages.key(key, cx.link)
    }
}

impl Frame<'_> {
    /// The agreement is painted last even if an owner event changed the page under it.
    pub(super) fn manage_over(&mut self, view: &View, state: &mut State, room: Rect) {
        state.visible = std::mem::take(&mut state.shown);
        state.pages.finish();
        if !std::mem::take(&mut state.listed) {
            state.active = None;
            state.controls.away(&mut state.owner);
            state.pages.away();
            state.cards.leave();
            state.expanded = None;
            state.asking = view::RemoveAsk::None;
            state.notice = false;
            state.scroll = Viewport::default();
            #[cfg(feature = "private-store")]
            state.private.close();
        }
        state.follow_agreement(view);
        if state.visible && !state.modal() {
            state.pages.over(self, view, room);
        }
        if let Some(dialog) = &mut state.agreement
            && dialog.paint(self, view.settings.reduced_motion)
        {
            state.agreement = None;
        }
    }
}
