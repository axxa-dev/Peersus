//! Optional destinations for the current selection. The owner checks the selection, grants
//! and file content again when invoked. A running action can always be cancelled.
use super::{Act, Action, Bridge, Cx, Files, Frame};
use crate::native::scrollbar::Viewport;
use crate::{
    i18n,
    native::{
        contributed::{MENU_GAP, MENU_PADDING},
        flow::Flow,
        shell::ink,
    },
    view::{self, View},
};
use peersus_api::{
    contributions::{Action as Contribution, ActionInput, MediaClass},
    permission::Permission,
};
use peersus_core::{
    model::{ActionState, Command, PeerId, PluginInfo, PluginStatus, Standing},
    plugins::{Grants, PluginId},
};
use std::time::{Duration, Instant};
use xen::{Align, Description, Editor, Element, Input, InputKind, Rect, Role};
use xen_kit::{PopupPlacement, PopupSide};

fn granted(plugin: &PluginInfo, action: &Contribution, held: Option<&Grants>) -> bool {
    let allowed = |owner, name| {
        Permission::new(owner, name)
            .is_some_and(|permission| held.is_some_and(|grants| grants.allows(&permission)))
    };
    plugin.standing == Standing::Ready
        && plugin.status == PluginStatus::Running
        && (action.input != ActionInput::SharedText
            || allowed(
                peersus_api::HOST,
                peersus_app::runtime::PEERS_SEND_CAPABILITY,
            ))
        && action
            .capability
            .as_deref()
            .is_none_or(|name| allowed(plugin.id.as_str(), name))
}

/// A selection made by another client has no local paths. Its in-flight actions must
/// remain reachable, and its local file outcomes still belong in the picker.
fn has_activity(view: &View) -> bool {
    view.actions
        .iter()
        .filter(|status| status.peer.is_none() || status.state == ActionState::Running)
        .any(|status| {
            view.plugins.iter().any(|plugin| {
                plugin.id == status.plugin
                    && plugin.manifest.contributions.actions.iter().any(|action| {
                        action.id == status.action
                            && matches!(
                                action.input,
                                ActionInput::SelectedFile | ActionInput::SharedText
                            )
                    })
            })
        })
}

/// The host reports bytes independently of the action's eventual success.
fn running(language: i18n::Language, bytes: Option<(u64, u64)>) -> (String, f32) {
    let cancel = i18n::translate(language, "Cancel");
    let (caption, fraction) = match bytes {
        None | Some((_, 0)) => (i18n::translate(language, "Working…").to_owned(), 0.),
        Some((sent, total)) if sent >= total => {
            (i18n::translate(language, "Finishing…").to_owned(), 1.)
        }
        Some((sent, total)) => {
            let percent = (u128::from(sent) * 100 / u128::from(total)) as u8;
            (format!("{percent}%"), f32::from(percent) / 100.)
        }
    };
    (format!("{caption} · {cancel}"), fraction)
}

#[derive(Clone, PartialEq, Eq)]
struct Target {
    plugin: PluginId,
    action: String,
    peer: Option<PeerId>,
}

struct Choice {
    key: Target,
    label: String,
    caption: String,
    matches: bool,
    progress: Option<(String, f32)>,
    enabled: bool,
    destructive: bool,
}

#[derive(Default)]
pub(super) struct Menu {
    pub(super) open: bool,
    pub(super) anchor: Option<Rect>,
    pub(super) scroll: Viewport,
    rows: Vec<Choice>,
    title: String,
    serial: Option<u64>,
    running: usize,
    confirming: Option<(Target, String)>,
    field: Option<Editor>,
    active: bool,
    filter: String,
    started: Option<Instant>,
}

impl Menu {
    pub(super) fn close(&mut self) {
        self.open = false;
        self.confirming = None;
        self.field = None;
        self.filter.clear();
        self.active = false;
        self.scroll = Viewport::default();
    }

    pub(super) fn toggle(&mut self) -> bool {
        if self.open {
            self.close();
        } else {
            self.open = true;
            self.searchable();
            self.refilter();
        }
        true
    }

    fn searchable(&mut self) {
        if self.open && self.rows.len() > 6 {
            self.field
                .get_or_insert_with(|| Editor::new(InputKind::Search, ""));
        } else {
            self.field = None;
            self.filter.clear();
            self.active = false;
        }
    }

    pub(super) fn focus(&mut self) -> bool {
        self.active = self.open && self.field.is_some();
        self.active
    }

    pub(super) fn blur(&mut self) {
        self.active = false;
    }

    pub(super) fn editor(&mut self) -> Option<&mut Editor> {
        self.field.as_mut().filter(|_| self.active)
    }

    pub(super) fn input(&mut self, input: Input) -> bool {
        match input {
            Input::Type => {
                let Some(editor) = &self.field else {
                    return false;
                };
                self.filter = editor.text().to_lowercase();
                self.refilter();
                self.scroll = Viewport::default();
                self.confirming = None;
            }
            Input::Blur | Input::Dismiss | Input::Submit => self.blur(),
            _ => return false,
        }
        true
    }

    pub(super) fn shown(&self) -> bool {
        !self.rows.is_empty()
    }

    /// The compatibility probe is cosmetic, and is never needed for text-only selections.
    pub(super) fn refresh(
        &mut self,
        view: &View,
        files: &Files,
        text: Option<u64>,
        class: Option<MediaClass>,
        code: bool,
        language: i18n::Language,
    ) {
        let single = files.single_path().is_some() || files.single_held().is_some();
        let text_file = text.is_some() && files.names.is_empty();
        let class = if text_file {
            Some(MediaClass::Text)
        } else {
            class
        };
        let invoke_file = single || text_file;
        let offer_file = invoke_file || text.is_none();
        let was_running = self.running;
        self.running = 0;
        self.rows.clear();
        self.serial = text;
        let mut sources = 0;
        let mut source = "";
        if !code && (text.is_some() || single || has_activity(view)) {
            for plugin in &view.plugins {
                let before = self.rows.len();
                for action in &plugin.manifest.contributions.actions {
                    let mut add = |device: Option<&view::Device>| {
                        let status = view.actions.iter().find(|status| {
                            status.plugin == plugin.id
                                && status.action == action.id
                                && status.peer.as_ref().map(|peer| &peer.0)
                                    == device.map(|device| &device.id)
                        });
                        let active =
                            status.is_some_and(|status| status.state == ActionState::Running);
                        let allowed = device.map_or_else(
                            || granted(plugin, action, view.grants.get(&plugin.id)),
                            |device| {
                                device.presence == view::Presence::Online
                                    && granted(plugin, action, device.grants.get(&plugin.id))
                            },
                        );
                        let enabled = if device.is_some() {
                            if !(active || text.is_some() && allowed) {
                                return;
                            }
                            text.is_some() && allowed
                        } else {
                            if !(active || offer_file && action.accepts_file(class)) {
                                return;
                            }
                            invoke_file && action.accepts_file(class) && allowed
                        };
                        let label = action.short_label.as_deref().unwrap_or(&action.label);
                        let label = device
                            .map_or_else(|| label.to_owned(), |d| format!("{label} · {}", d.name));
                        let progress = active
                            .then(|| running(language, status.and_then(|status| status.progress)));
                        let caption = if let Some((caption, _)) = &progress {
                            self.running += 1;
                            format!("{label} · {caption}")
                        } else if let Some(status) = status {
                            format!(
                                "{label} · {}",
                                i18n::translate(language, view::action_words(Some(status.state)))
                            )
                        } else {
                            label.clone()
                        };
                        let key = Target {
                            plugin: plugin.id.clone(),
                            action: action.id.clone(),
                            peer: device.map(|d| PeerId(d.id.clone())),
                        };
                        self.rows.push(Choice {
                            key,
                            label,
                            caption,
                            progress,
                            matches: true,
                            enabled: active || enabled,
                            destructive: action.destructive,
                        });
                    };
                    match action.input {
                        ActionInput::SelectedFile => add(None),
                        ActionInput::SharedText if action.needs_device => {
                            for device in &view.devices {
                                add(Some(device));
                            }
                        }
                        _ => {}
                    }
                }
                if before != self.rows.len() {
                    sources += 1;
                    source = plugin
                        .package
                        .as_ref()
                        .map_or(plugin.id.as_str(), |package| package.name.as_str());
                }
            }
        }
        if !self.shown() {
            self.close();
            self.started = None;
            return;
        }
        if was_running != self.running {
            self.started = None;
        }
        let title = if sources == 1 {
            source
        } else {
            i18n::translate(language, "Destinations")
        };
        title.clone_into(&mut self.title);
        self.searchable();
        self.refilter();
        if self.confirming.as_ref().is_some_and(|(key, _)| {
            !self
                .rows
                .iter()
                .any(|row| row.key == *key && row.enabled && row.progress.is_none())
        }) {
            self.confirming = None;
        }
    }

    fn refilter(&mut self) {
        for row in &mut self.rows {
            row.matches = self.filter.is_empty() || row.label.to_lowercase().contains(&self.filter);
        }
    }

    fn listed(&self, row: &Choice) -> bool {
        row.progress.is_some() || self.open && row.matches
    }

    fn caption<'a>(&'a self, row: &'a Choice) -> &'a str {
        self.confirming
            .as_ref()
            .filter(|(key, _)| *key == row.key)
            .map_or(row.caption.as_str(), |(_, label)| label.as_str())
    }

    pub(super) fn run(
        &mut self,
        index: usize,
        files: &Files,
        bridge: &Bridge,
        cx: &Cx<'_>,
    ) -> bool {
        let Some(row) = self
            .rows
            .get(index)
            .filter(|row| row.enabled && self.listed(row))
        else {
            return false;
        };
        let Some(view) = cx.view else { return false };
        if row.progress.is_none()
            && row.destructive
            && !self
                .confirming
                .as_ref()
                .is_some_and(|(key, _)| *key == row.key)
        {
            let confirm = i18n::format(
                i18n::shown(&view.languages).language,
                "Confirm {label}",
                &[("label", &row.label)],
            );
            self.confirming = Some((row.key.clone(), confirm));
            return true;
        }
        let Target {
            plugin,
            action,
            peer,
        } = row.key.clone();
        if row.progress.is_some() {
            cx.ask(Command::CancelAction {
                plugin,
                action,
                peer,
            });
        } else if let Some(peer) = peer {
            let Some(selection) = self.serial else {
                return false;
            };
            cx.ask(Command::InvokeSharedText {
                plugin,
                action,
                peer,
                selection,
            });
        } else if let Some(serial) = self.serial.filter(|_| files.names.is_empty()) {
            cx.ask(Command::InvokeStagedTextFileAction {
                plugin,
                action,
                serial,
            });
        } else if let Some(run) = &bridge.selected {
            (run.0)(
                plugin,
                action,
                files.single_path().cloned(),
                files.single_held().cloned(),
            );
        } else if let Some(path) = files.single_path() {
            cx.ask(Command::InvokeSelectedPathAction {
                plugin,
                action,
                path: path.clone(),
            });
        } else {
            return false;
        }
        self.close();
        true
    }
}

impl Frame<'_> {
    pub(super) fn destination_button(&mut self, menu: &mut Menu, area: Rect, reduced: bool) {
        let running = (!menu.open && menu.running == 1)
            .then(|| {
                menu.rows.iter().enumerate().find_map(|(index, row)| {
                    row.progress.as_ref().map(|progress| (index, progress))
                })
            })
            .flatten();
        let (action, text, fraction) = running.map_or(
            (Act::Destinations, menu.title.as_str(), 0.),
            |(index, (caption, fraction))| (Act::Destination(index), caption.as_str(), *fraction),
        );
        let action = Action::Send(action);
        let max = if running.is_some() {
            240.
        } else {
            (self.button_width(text) + 10.).max(120.)
        };
        let width = if running.is_some() && !reduced {
            let started = *menu.started.get_or_insert(self.scene.now());
            200. + 40. * self.scene.entrance(started, Duration::from_millis(220))
        } else {
            max
        };
        let (w, h) = (width.min(area.w), 44_f32.min(area.h));
        let button = area.at((area.w - w) / 2., (area.h - h) / 2., w, h);
        menu.anchor = Some(button);
        let theme = self.kit();
        let fit = self
            .faces
            .regular
            .clamp(text, 14. * self.scene.text_scale, (w - 16.).max(0.), 1);
        let face = &self.faces.regular;
        let child = xen::element(|s: &mut xen::Scene<Action>, rect: Rect| {
            let inner = rect.inset(6., 6.);
            if fraction > 0. {
                s.veil(
                    inner.at(0., 0., inner.w * fraction, inner.h),
                    6.,
                    theme.accent,
                    0.2,
                );
            }
            let label = face.label(&fit, 14., theme.text).align(Align::Center);
            let height = label.measure_in(s).height;
            label.paint(s, rect.band((rect.h - height) / 2., height));
        });
        xen_kit::Button::new(action, child, &theme)
            .named(text)
            .paint(self.scene, button);
    }

    pub(super) fn destination_menu(&mut self, page: Rect, menu: &mut Menu) {
        let Some(anchor) = menu.anchor.take().filter(|_| menu.open || menu.running > 1) else {
            return;
        };
        if self.scene.visible(anchor).h <= 0. {
            return;
        }
        let phone = self.form.header_hides_on_scroll();
        let pad = if phone { MENU_PADDING } else { 8. };
        let room = if phone {
            page
        } else {
            self.bounds.inset(pad, pad)
        };
        let width = menu
            .rows
            .iter()
            .filter(|row| menu.listed(row))
            .map(|row| self.width(menu.caption(row), 15., false) + 44.)
            .fold(anchor.w.max(180.), f32::max)
            .min(room.w)
            .min(self.bounds.w * 0.8 + 44.)
            .min(456.);
        let mut body = Flow {
            x: 0.,
            w: (width - 2. * pad).max(0.),
            y: 0.,
            draw: false,
        };
        self.destination_rows(menu, &mut body);
        let header = if menu.field.is_some() { 48. } else { 0. };
        let height = (body.y + header + 2. * pad).min(if phone { room.h } else { 440. });
        let panel = PopupPlacement {
            side: PopupSide::Below,
            align: if phone { Align::Start } else { Align::Center },
            gap: if phone { MENU_GAP } else { 6. },
        }
        .place(anchor, (width, height), room);
        if panel.w <= 2. * pad || panel.h < header + 2. * pad {
            menu.close();
            return;
        }
        let palette = self.palette;
        if menu.open {
            let bounds = self.bounds;
            let close = self.tr("Close");
            let dismiss = Action::Send(Act::Dismiss);
            self.scene.modal(|scene| {
                scene.describe(
                    Description::new(Role::Button, bounds)
                        .target(dismiss)
                        .name(close),
                    |s| s.hit(bounds, dismiss),
                );
            });
        }
        let radius = if phone { 12. } else { 13. };
        self.scene
            .clip_rounded(panel, radius, |s| s.inert(panel, |_| {}));
        self.scene
            .describe(Description::new(Role::List, panel).name(&menu.title), |s| {
                s.quad(panel, radius, ink(palette.border));
                s.quad(panel.inset(1., 1.), radius - 1., ink(palette.raised));
            });
        let inside = panel.inset(pad, pad);
        if let Some(editor) = &mut menu.field {
            let search = self.tr("Search");
            self.field(
                inside.band(0., 40.),
                Action::Send(Act::Search),
                editor,
                search,
                menu.active,
            );
        }
        let mut scroll = std::mem::take(&mut menu.scroll);
        self.scrolled_by(
            inside.band(header, (inside.h - header).max(0.)),
            (0., 0.),
            &mut scroll,
            Action::Send(Act::MenuScroll),
            |frame, flow| frame.destination_rows(menu, flow),
        );
        menu.scroll = scroll;
    }

    fn destination_rows(&mut self, menu: &Menu, flow: &mut Flow) {
        let p = self.palette;
        for (index, choice) in menu
            .rows
            .iter()
            .enumerate()
            .filter(|(_, row)| menu.listed(row))
        {
            let caption = menu.caption(choice);
            let action = Action::Send(Act::Destination(index));
            let text = self.faces.regular.wrap(
                caption,
                15. * self.scene.text_scale,
                (flow.w - 24.).max(1.),
            );
            let label = self.label(
                &text,
                15.,
                if choice.enabled { p.text } else { p.muted },
                false,
            );
            let height = label.measure_in(self.scene).height;
            let row = flow.take((height + 20.).max(42.));
            if !flow.draw || self.scene.visible(row).h <= 0. {
                continue;
            }
            let description = Description::new(Role::Button, row)
                .target(action)
                .name(caption);
            let paint = |scene: &mut xen::Scene<Action>| {
                if choice.enabled
                    && (scene.feedback.hovered == Some(action)
                        || scene.feedback.focused == Some(action))
                {
                    scene.quad(row, 8., ink(p.surface));
                }
                label.paint(scene, row.inset(12., (row.h - height) / 2.));
            };
            if choice.enabled {
                self.scene.describe(description, paint);
                self.scene.control(row, action);
            } else {
                self.scene.inert(row, |s| s.describe(description, paint));
                self.scene.on_scroll(row, Action::Send(Act::MenuScroll));
            }
        }
    }
}
