//! Every control is addressed by its extension, declaration and optional device. No permission switch computes a
//! replacement grant set. The owner merges a single change with what it holds when the command arrives.
use super::*;
use peersus_api::{
    contributions::{Action as Declared, ActionInput, Kind, Scope, Setting},
    permission::Permission,
};
use peersus_core::{
    model::{ActionState, ExtensionSecret, PeerId},
    plugins::{Grants, Value, Values},
};
use view::{Device, Presence, action_ready as ready};
use zeroize::Zeroize;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) struct At {
    plugin: usize,
    peer: Option<usize>,
    item: usize,
    key: u64,
}

fn peer_id(device: &Device) -> PeerId {
    PeerId(device.id.clone())
}

fn setting_key(setting: &Setting) -> impl Hash {
    let resource = setting.public_read.as_ref().map(|r| (&r.origin, &r.root));
    let choices = match &setting.kind {
        Kind::Choice { choices, .. } => Some(choices),
        _ => None,
    };
    (&setting.id, resource, choices)
}

impl At {
    fn key(info: &PluginInfo, device: Option<&Device>, declaration: impl Hash) -> u64 {
        identity((&info.id, device.map(|d| &d.id), declaration))
    }

    fn new(
        (plugin, info): (usize, &PluginInfo),
        peer: Option<(usize, &Device)>,
        item: usize,
        declaration: impl Hash,
    ) -> Self {
        Self {
            plugin,
            peer: peer.map(|(i, _)| i),
            item,
            key: Self::key(info, peer.map(|(_, d)| d), declaration),
        }
    }

    fn context(self, view: &View) -> Option<(&PluginInfo, Option<&Device>)> {
        let plugin = view.plugins.get(self.plugin)?;
        let peer = match self.peer {
            Some(index) => Some(view.devices.get(index)?),
            None => None,
        };
        Some((plugin, peer))
    }

    fn setting(self, view: &View) -> Option<(&PluginInfo, &Setting, Option<&Device>)> {
        let (info, device) = self.context(view)?;
        let setting = info.manifest.contributions.settings.get(self.item)?;
        (device.is_some() == (setting.scope == Scope::Device)
            && self.key == Self::key(info, device, setting_key(setting)))
        .then_some((info, setting, device))
    }

    fn action(self, view: &View) -> Option<(&PluginInfo, &Declared, Option<&Device>)> {
        let (info, device) = self.context(view)?;
        let action = info.manifest.contributions.actions.get(self.item)?;
        (action.needs_device == device.is_some()
            && action.input != ActionInput::SelectedFile
            && self.key == Self::key(info, device, &action.id))
        .then_some((info, action, device))
    }
}

fn values<'a>(view: &'a View, plugin: &PluginId, device: Option<&Device>) -> Option<&'a Values> {
    match device {
        Some(device) => view.plugin_values.get(&peer_id(device))?.get(plugin),
        None => view.settings.plugins.get(plugin),
    }
}

fn setting_value(
    view: &View,
    plugin: &PluginId,
    setting: &Setting,
    device: Option<&Device>,
) -> Value {
    values(view, plugin, device).map_or_else(
        || Value::default_for(&setting.kind),
        |values| values.effective(setting),
    )
}

fn change(
    info: &PluginInfo,
    setting: &Setting,
    device: Option<&Device>,
    value: Value,
) -> Option<Command> {
    value.check(&setting.kind).ok()?;
    let plugin = info.id.clone();
    let id = setting.id.clone();
    match (&setting.public_read, value) {
        (Some(resource), Value::Toggle(enabled))
            if device.is_none() && resource.url().is_some() =>
        {
            Some(Command::SetPublicReadSetting {
                plugin,
                setting: id,
                resource: resource.clone(),
                enabled,
            })
        }
        (None, value) => Some(Command::SetPluginSetting {
            plugin,
            peer: device.map(peer_id),
            setting: id,
            value,
        }),
        _ => None,
    }
}

fn offered<'a>(
    view: &'a View,
    info: &'a PluginInfo,
    device: Option<&'a Device>,
) -> (&'a [Permission], Option<&'a Grants>) {
    match device {
        Some(device) => (&info.grantable.per_device, device.grants.get(&info.id)),
        None => (&info.grantable.outright, view.grants.get(&info.id)),
    }
}

fn status(
    view: &View,
    info: &PluginInfo,
    action: &Declared,
    device: Option<&Device>,
) -> Option<ActionState> {
    view::action_status(view, info, action, device).map(|state| state.state)
}

fn prompt(
    view: &View,
    info: &PluginInfo,
    status: Option<ActionState>,
    device: Option<&Device>,
) -> Option<u64> {
    if status != Some(ActionState::Running) || device.is_some() {
        return None;
    }
    view.extension_prompts
        .iter()
        .find(|p| p.plugin == info.id)
        .map(|p| p.id)
}

#[derive(PartialEq, Eq)]
struct Address {
    plugin: PluginId,
    id: String,
    peer: Option<PeerId>,
}

impl Address {
    fn new(info: &PluginInfo, id: &str, device: Option<&Device>) -> Self {
        Self {
            plugin: info.id.clone(),
            id: id.to_owned(),
            peer: device.map(peer_id),
        }
    }
    fn matches(&self, info: &PluginInfo, id: &str, device: Option<&Device>) -> bool {
        self.plugin == info.id
            && self.id == id
            && self.peer.as_ref().map(|p| &p.0) == device.map(|d| &d.id)
    }
}

struct Draft {
    address: Address,
    saved: Value,
    editor: Editor,
    invalid: bool,
}

struct Secret {
    address: Address,
    editor: Editor,
    request: Option<u64>,
    pending: Option<oneshot::Receiver<Result<link::SecretActionReply, String>>>,
    answered: bool,
    saved: bool,
    error: Option<&'static str>,
}

impl Drop for Secret {
    fn drop(&mut self) {
        self.editor.drain().zeroize();
    }
}

impl Secret {
    fn new(info: &PluginInfo, action: &Declared, request: Option<u64>) -> Self {
        Self {
            address: Address::new(info, &action.id, None),
            editor: Editor::new(InputKind::Password, ""),
            request,
            pending: None,
            answered: false,
            saved: false,
            error: None,
        }
    }
    fn busy(&self) -> bool {
        self.answered || self.pending.is_some()
    }
    fn dismiss(&mut self, owner: &mut Owner) {
        if self.pending.take().is_some() {
            owner.ask(Command::CancelAction {
                plugin: self.address.plugin.clone(),
                action: self.address.id.clone(),
                peer: None,
            });
        } else if let Some(id) = self.request.take()
            && !self.answered
            && owner.link.as_ref().is_none_or(|link| {
                link.client()
                    .snapshot()
                    .extension_prompts
                    .iter()
                    .any(|prompt| prompt.id == id)
            })
        {
            owner.ask(Command::AnswerExtensionPrompt {
                id,
                accepted: false,
                secret: None,
                remove: false,
            });
        }
    }
}

#[derive(Default)]
struct DeviceStrip {
    state: StripViewport,
    // The search hit is discovered during measurement, before the row is painted.
    jump: Option<usize>,
}

#[derive(Clone, Copy)]
enum DeviceColumn<'a> {
    Identity,
    Setting(usize, &'a Setting),
    Action(usize, &'a Declared),
}

#[derive(Default)]
pub(super) struct Controls {
    drafts: HashMap<At, Draft>,
    secrets: HashMap<At, Secret>,
    confirming: HashMap<At, Address>,
    strips: HashMap<(usize, usize), DeviceStrip>,
}

impl Controls {
    pub(super) fn pan(&mut self, plugin: usize, peer: usize, event: &Event) -> bool {
        self.strips
            .get_mut(&(plugin, peer))
            .is_some_and(|strip| strip.state.input(*event))
    }

    pub(super) fn away(&mut self, owner: &mut Owner) {
        for (_, mut field) in self.secrets.drain() {
            field.dismiss(owner);
        }
        self.drafts.clear();
        self.confirming.clear();
        self.strips.clear();
    }

    /// A filtered or replaced card no longer owns a draft or an unanswered request.
    pub(super) fn retain(
        &mut self,
        view: &View,
        cards: &cards::Cards,
        owner: &mut Owner,
        active: &mut Option<Field>,
    ) {
        let current = |at: &At| {
            view.plugins
                .get(at.plugin)
                .is_some_and(|p| cards.includes(view, &p.id))
        };
        self.drafts.retain(|at, _| current(at));
        self.strips.retain(|(plugin, peer), _| {
            view.devices.get(*peer).is_some()
                && view
                    .plugins
                    .get(*plugin)
                    .is_some_and(|p| cards.includes(view, &p.id))
        });
        self.confirming.retain(|at, _| current(at));
        self.secrets.retain(|at, field| {
            if current(at) {
                return true;
            }
            field.dismiss(owner);
            false
        });
        if matches!(active,Some(Field::Value(at) | Field::Secret(at)) if !current(at)) {
            *active = None;
        }
    }

    pub(super) fn refresh(&mut self, view: &View, owner: &mut Owner, active: &mut Option<Field>) {
        self.drafts.retain(|at, draft| {
            at.setting(view).is_some_and(|(info, setting, device)| {
                draft.address.matches(info, &setting.id, device)
                    && draft.saved == setting_value(view, &info.id, setting, device)
            })
        });
        self.confirming.retain(|at, address| {
            at.action(view).is_some_and(|(info, action, device)| {
                address.matches(info, &action.id, device) && action.destructive
            })
        });
        self.secrets.retain(|at, field| {
            let Some((info, action, None)) = at
                .action(view)
                .filter(|(info, action, peer)| field.address.matches(info, &action.id, *peer))
            else {
                field.dismiss(owner);
                return false;
            };
            let request = prompt(view, info, status(view, info, action, None), None);
            if request != field.request {
                field.editor.drain().zeroize();
                field.request = request;
                field.answered = false;
                field.error = None;
            }
            request.is_some() || action.input == ActionInput::SecretText
        });
        if matches!(active,Some(Field::Value(at)) if !self.drafts.contains_key(at))
            || matches!(active,Some(Field::Secret(at)) if !self.secrets.contains_key(at))
        {
            *active = None;
        }
    }

    pub(super) fn answers(&mut self) {
        for field in self.secrets.values_mut() {
            if let Some(receiver) = &mut field.pending {
                match receiver.try_recv() {
                    Err(oneshot::error::TryRecvError::Empty) => continue,
                    Ok(Ok(link::SecretActionReply::Accepted)) => {
                        field.saved = true;
                        field.error = None;
                    }
                    Ok(Ok(link::SecretActionReply::Blocked)) => field.error = Some("Not ready."),
                    _ => field.error = Some("The action did not accept the value"),
                }
                field.pending = None;
            }
        }
    }

    pub(super) fn value_editor(&mut self, at: At) -> Option<&mut Editor> {
        self.drafts.get_mut(&at).map(|d| &mut d.editor)
    }
    pub(super) fn secret_editor(&mut self, at: At) -> Option<&mut Editor> {
        self.secrets
            .get_mut(&at)
            .filter(|field| !field.busy())
            .map(|field| &mut field.editor)
    }

    pub(super) fn save(&mut self, view: &View, at: At, owner: &mut Owner) {
        let Some((info, setting, device)) = at.setting(view) else {
            return;
        };
        let Some(draft) = self
            .drafts
            .get_mut(&at)
            .filter(|d| d.address.matches(info, &setting.id, device))
        else {
            return;
        };
        let value = match setting.kind {
            Kind::Number { .. } => draft.editor.text().parse().ok().map(Value::Number),
            Kind::Text { .. } => Some(Value::Text(draft.editor.text().to_owned())),
            _ => None,
        };
        let command = value.and_then(|value| change(info, setting, device, value));
        draft.invalid = command.is_none();
        if let Some(command) = command {
            owner.ask(command);
        }
    }

    pub(super) fn change(&self, view: &View, at: At, act: Act, owner: &mut Owner) -> bool {
        let Some((info, setting, device)) = at.setting(view) else {
            return false;
        };
        let value = match (&setting.kind, act) {
            (Kind::Toggle { .. }, Act::Toggle(_)) => {
                let Value::Toggle(on) = setting_value(view, &info.id, setting, device) else {
                    return false;
                };
                Value::Toggle(!on)
            }
            (Kind::Choice { choices, .. }, Act::Choice(_, index)) => {
                let Some(choice) = choices.get(index) else {
                    return false;
                };
                Value::Text(choice.clone())
            }
            _ => return false,
        };
        let Some(command) = change(info, setting, device, value) else {
            return false;
        };
        owner.ask(command);
        true
    }

    pub(super) fn allow(&self, view: &View, at: At, owner: &mut Owner) -> bool {
        let Some((info, device)) = at.context(view) else {
            return false;
        };
        let (offered, held) = offered(view, info, device);
        let Some(permission) = offered
            .get(at.item)
            .filter(|p| p.is_valid() && at.key == At::key(info, device, p))
        else {
            return false;
        };
        let on = !held.is_some_and(|grants| grants.allows(permission));
        owner.ask(Command::Allow {
            plugin: info.id.clone(),
            permission: permission.clone(),
            peer: device.map(peer_id),
            on,
        });
        true
    }

    pub(super) fn invoke(
        &mut self,
        view: &View,
        at: At,
        confirmed: bool,
        owner: &mut Owner,
    ) -> bool {
        let Some((info, action, device)) = at.action(view) else {
            return false;
        };
        let status = status(view, info, action, device);
        if action.input == ActionInput::SecretText || prompt(view, info, status, device).is_some() {
            return false;
        }
        let (plugin, id, peer) = (info.id.clone(), action.id.clone(), device.map(peer_id));
        if status == Some(ActionState::Running) {
            self.confirming.remove(&at);
            owner.ask(Command::CancelAction {
                plugin,
                action: id,
                peer,
            });
        } else if !ready(view, info, action, device) {
            return false;
        } else if action.destructive && !confirmed {
            self.confirming
                .insert(at, Address::new(info, &action.id, device));
        } else {
            if action.destructive
                && !self
                    .confirming
                    .remove(&at)
                    .is_some_and(|a| a.matches(info, &action.id, device))
            {
                return false;
            }
            owner.ask(Command::InvokeAction {
                plugin,
                action: id,
                peer,
            });
        }
        true
    }

    pub(super) fn submit(&mut self, view: &View, at: At, owner: &mut Owner) {
        let Some((info, action, None)) = at.action(view) else {
            return;
        };
        let Some(field) = self.secrets.get_mut(&at) else {
            return;
        };
        let status = status(view, info, action, None);
        let request = prompt(view, info, status, None);
        if field.busy()
            || field.editor.text().is_empty()
            || request != field.request
            || !field.address.matches(info, &action.id, None)
            || (request.is_none()
                && (status == Some(ActionState::Running) || !ready(view, info, action, None)))
        {
            return;
        }
        // Validation consumes and wipes rejected strings. Keep the editable draft for correction on failure.
        let secret = match ExtensionSecret::try_from(field.editor.text().to_owned()) {
            Ok(value) => value,
            Err(reason) => {
                field.error = Some(reason);
                return;
            }
        };
        field.editor.drain().zeroize();
        field.error = None;
        if action.input == ActionInput::SecretText {
            let Some(link) = &owner.link else {
                field.error = Some("Application stopped");
                return;
            };
            let save = link.invoke_with_secret(info.id.clone(), action.id.clone(), secret, request);
            field.pending = Some(reply(link, owner.redraw.clone(), save));
        } else if let Some(id) = request {
            owner.ask(Command::AnswerExtensionPrompt {
                id,
                accepted: true,
                secret: Some(secret),
                remove: false,
            });
            field.answered = true;
        }
    }
}

impl Frame<'_> {
    pub(super) fn permission_cards(&mut self, flow: &mut Flow, view: &View, state: &mut State) {
        let p = self.palette;
        self.section(flow, "WHAT EACH PLUGIN MAY DO");
        if view.plugins.is_empty() {
            flow.gap(14.);
            self.words(
                flow,
                self.tr("No plugins installed, so nothing to allow."),
                16.,
                p.muted,
                false,
            );
        }
        let empty = Grants::default();
        for (index, info) in view.plugins.iter().enumerate() {
            flow.gap(14.);
            let start = flow.y;
            let open = state.opened.contains(&info.id);
            self.manager_card(flow, false, |frame, inside| {
                if !state.cards.accepted(index) {
                    frame.words(inside, info.id.as_str(), 17., p.text, true);
                    frame.words(inside, frame.tr(cards::INVALID), 13., p.bad, false);
                    return;
                }
                let global = view.grants.get(&info.id).unwrap_or(&empty);
                let summary = view::PermissionSummary::of(
                    info,
                    global,
                    view.devices.iter().filter_map(|d| d.grants.get(&info.id)),
                );
                let name = info
                    .package
                    .as_ref()
                    .map_or(info.id.as_str(), |package| &package.name);
                let wide = frame.form == view::Form::Wide;
                let leading = if wide {
                    frame.width("▾", 16., false) + 10.
                } else {
                    30.
                };
                let mut title = Flow {
                    x: inside.x + leading,
                    y: inside.y,
                    w: (inside.w - leading).max(0.),
                    draw: inside.draw,
                };
                frame.words(&mut title, name, 17., p.text, true);
                title.gap(if wide { 2. } else { 4. });
                frame.words(
                    &mut title,
                    &summary.words_in(frame.language),
                    13.,
                    p.muted,
                    false,
                );
                let head = inside.take(title.y - inside.y);
                if inside.draw {
                    frame.manager_disclosure(
                        head,
                        name,
                        open,
                        Act::Permissions(Item::plugin(index, info)),
                    );
                }
                if !open {
                    return;
                }
                if info.grantable.outright.is_empty() && info.grantable.per_device.is_empty() {
                    inside.gap(12.);
                    frame.manager_note(inside, "It cannot be granted anything.");
                    return;
                }
                if !info.grantable.outright.is_empty() {
                    frame.permission_scope(inside, view, (index, info), None, &mut state.anchor);
                }
                if !info.grantable.per_device.is_empty() {
                    if view.devices.is_empty() {
                        inside.gap(12.);
                        frame.manager_note(
                            inside,
                            "Pair a device to allow this plugin anything for it.",
                        );
                    }
                    for (n, device) in view.devices.iter().enumerate() {
                        frame.permission_scope(
                            inside,
                            view,
                            (index, info),
                            Some((n, device)),
                            &mut state.anchor,
                        );
                    }
                }
            });
            state.anchor.mark(
                self,
                flow,
                start,
                |t| matches!(t,Target::PluginPermissions(id) if id==&info.id),
            );
        }
    }

    fn permission_scope(
        &mut self,
        flow: &mut Flow,
        view: &View,
        (plugin, info): (usize, &PluginInfo),
        peer: Option<(usize, &Device)>,
        anchor: &mut Anchor,
    ) {
        let p = self.palette;
        let device = peer.map(|(_, device)| device);
        let (offered, held) = offered(view, info, device);
        let count = view::PermissionSummary {
            allowed: offered
                .iter()
                .filter(|permission| held.is_some_and(|g| g.allows(permission)))
                .count(),
            offered: offered.len(),
            devices: 0,
        };
        let title = device.map_or_else(
            || self.tr("NOT TIED TO ANY DEVICE").to_owned(),
            |device| {
                i18n::format(
                    self.language,
                    "FOR {device}",
                    &[("device", &device.name.to_uppercase())],
                )
            },
        );
        flow.gap(18.);
        let rule = flow.take(1.);
        if flow.draw {
            self.scene.quad(rule, 0., ink(p.border));
        }
        flow.gap(12.);
        self.words(flow, &title, 12., p.muted, true);
        flow.gap(3.);
        self.words(flow, &count.words_in(self.language), 12., p.muted, false);
        for (item, permission) in offered.iter().enumerate() {
            flow.gap(8.);
            if !permission.is_valid() {
                self.words(flow, self.tr(cards::INVALID), 13., p.bad, false);
                continue;
            }
            let start = flow.y;
            let at = At::new((plugin, info), peer, item, permission);
            let allowed = held.is_some_and(|g| g.allows(permission));
            self.manager_switch(
                flow,
                &permission.to_string(),
                allowed,
                Act::Allow(at),
                p.send,
            );
            let words = view::PermissionRows::words_in(self.language, info, permission);
            self.words(flow, &words, 13., p.muted, false);
            anchor.mark(self, flow, start, |target| {
                matches!(target, Target::Permission { plugin, permission: wanted, peer }
                    if plugin == &info.id && permission == wanted
                        && peer.as_ref().map(|id| &id.0) == device.map(|d| &d.id))
            });
        }
    }

    pub(super) fn extension_controls(
        &mut self,
        flow: &mut Flow,
        view: &View,
        state: &mut State,
        index: usize,
        info: &PluginInfo,
    ) {
        use peersus_api::platform::OperatingSystem;
        let p = self.palette;
        flow.gap(12.);
        if let Some(platforms) = &info.manifest.platforms {
            let names = platforms
                .iter()
                .map(|os| match os {
                    OperatingSystem::Android => "Android",
                    OperatingSystem::Linux => "Linux",
                    OperatingSystem::Macos => "macOS",
                    OperatingSystem::Windows => "Windows",
                    OperatingSystem::Ios => "iOS",
                    OperatingSystem::Freebsd => "FreeBSD",
                })
                .collect::<Vec<_>>()
                .join(" · ");
            let words = i18n::format(
                self.language,
                "Supported platforms: {platforms}",
                &[("platforms", &names)],
            );
            self.words(flow, &words, 12., p.muted, false);
        } else {
            self.words(
                flow,
                self.tr("Platform support not declared by this legacy plugin."),
                12.,
                p.muted,
                false,
            );
        }
        let controls = &info.manifest.contributions;
        for (item, setting) in controls
            .settings
            .iter()
            .enumerate()
            .filter(|(_, s)| s.scope == Scope::Global)
        {
            self.setting_control(
                flow,
                view,
                state,
                At::new((index, info), None, item, setting_key(setting)),
                setting,
            );
        }
        state.pages.body(self, flow, view, &state.owner, index);
        for (item, action) in controls.actions.iter().enumerate().filter(|(_, a)| {
            !a.needs_device && matches!(a.input, ActionInput::None | ActionInput::SecretText)
        }) {
            self.action_control(
                flow,
                view,
                state,
                At::new((index, info), None, item, &action.id),
                action,
            );
        }
        let settings = controls
            .settings
            .iter()
            .enumerate()
            .filter(|(_, s)| s.scope == Scope::Device);
        let actions = controls
            .actions
            .iter()
            .enumerate()
            .filter(|(_, a)| a.needs_device);
        if settings.clone().next().is_none() && actions.clone().next().is_none() {
            return;
        }
        for (_, a) in actions.clone().filter(|(_, a)| a.short_label.is_some()) {
            flow.gap(10.);
            self.words(flow, &a.label, 14., p.text, false);
        }
        for (_, s) in settings.clone() {
            flow.gap(10.);
            self.words(flow, &s.label, 14., p.text, false);
            if let Some(help) = &s.help {
                flow.gap(3.);
                self.words(flow, help, 12., p.muted, false);
            }
        }
        if view
            .devices
            .iter()
            .any(|d| actions.clone().any(|(_, a)| !ready(view, info, a, Some(d))))
        {
            flow.gap(8.);
            self.manager_note(flow,"Start the plugin, select an online device when required, and allow its permissions.");
        }
        if view.devices.is_empty() {
            return;
        }
        // All devices share the same declaration order. Include the four units
        // on either side of a control in its clip for the search highlight.
        let columns: Vec<_> = std::iter::once(DeviceColumn::Identity)
            .chain(settings.map(|(i, s)| DeviceColumn::Setting(i, s)))
            .chain(actions.map(|(i, a)| DeviceColumn::Action(i, a)))
            .collect();
        let mut widths = vec![148. + 8.; columns.len()];
        for (peer, device) in view.devices.iter().enumerate() {
            flow.gap(14.);
            let rule = flow.take(1.);
            if flow.draw {
                self.scene.quad(rule, 0., ink(p.border));
            }
            flow.gap(10.);
            widths[0] = 42. + (self.width(&device.name, 14., true) + 4.).max(90.) + 4.;
            let span = widths.iter().sum::<f32>() + (widths.len() - 1) as f32 * 4.;
            let mut height = 0_f32;
            for (i, &column) in columns.iter().enumerate() {
                let mut cell = Flow {
                    x: 0.,
                    y: flow.y,
                    w: widths[i],
                    draw: false,
                };
                let seeking = state.anchor.seeking;
                self.device_part(
                    &mut cell,
                    view,
                    state,
                    (index, info),
                    (peer, device),
                    column,
                );
                if seeking && !state.anchor.seeking {
                    state.controls.strips.entry((index, peer)).or_default().jump = Some(i);
                }
                height = height.max(cell.y - flow.y);
            }
            let row = flow.take(height + 4.);
            if span > row.w {
                flow.gap(crate::native::scrollbar::LANE);
            }
            if !flow.draw || self.scene.visible(row).h <= 0. {
                continue;
            }
            let mut strip = state
                .controls
                .strips
                .remove(&(index, peer))
                .unwrap_or_default();
            let surface = self.manager_surface();
            let pan = target(Act::DeviceRow(
                Item::plugin(index, info),
                Item::new(peer, &device.id),
            ));
            if span > row.w {
                self.watch_scroll(row, pan);
            }
            Strip::new(pan, &mut strip.state, &widths, 4., WHEEL_STEP)
                .named(&device.name)
                .selected(strip.jump.take())
                .item(|scene, item| {
                    let r = item.bounds;
                    let mut cell = Flow {
                        x: r.x,
                        y: r.y,
                        w: r.w,
                        draw: true,
                    };
                    surface.frame(scene).device_part(
                        &mut cell,
                        view,
                        state,
                        (index, info),
                        (peer, device),
                        columns[item.index],
                    );
                })
                .paint(self.scene, row);
            if strip.state.range().limit() > 0. {
                self.strip_bar(row, &mut strip.state, pan);
                state.controls.strips.insert((index, peer), strip);
            }
        }
    }

    fn device_part(
        &mut self,
        flow: &mut Flow,
        view: &View,
        state: &mut State,
        plugin: (usize, &PluginInfo),
        (peer, device): (usize, &Device),
        column: DeviceColumn<'_>,
    ) {
        let peer = Some((peer, device));
        match column {
            DeviceColumn::Setting(item, setting) => {
                flow.x += 4.;
                flow.w -= 8.;
                flow.y -= 8.;
                let at = At::new(plugin, peer, item, setting_key(setting));
                return self.setting_control(flow, view, state, at, setting);
            }
            DeviceColumn::Action(item, action) => {
                flow.x += 4.;
                flow.w -= 8.;
                flow.y -= 6.;
                let at = At::new(plugin, peer, item, &action.id);
                return self.action_control(flow, view, state, at, action);
            }
            DeviceColumn::Identity => {}
        }
        let p = self.palette;
        let start = flow.y + 4.;
        let mut identity = Flow {
            x: flow.x + 42.,
            y: start,
            w: flow.w - 42. - 4.,
            draw: flow.draw,
        };
        self.words(&mut identity, &device.name, 14., p.text, true);
        let presence = match device.presence {
            Presence::Online => "Online",
            Presence::Sleeping => "Sleeping",
            Presence::Offline => "Offline",
        };
        self.words(&mut identity, self.tr(presence), 12., p.muted, false);
        if view
            .devices
            .iter()
            .any(|other| other.id != device.id && other.name == device.name)
        {
            let now = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_secs();
            self.words(
                &mut identity,
                &view::seen_words_in(self.language, Some(device.paired_at), now),
                11.,
                p.muted,
                false,
            );
        }
        if flow.draw {
            self.avatar(
                Rect::new(flow.x, start, 32., 32.),
                device.picture,
                &device.name,
            );
        }
        flow.y = identity.y.max(start + 32.);
    }

    fn setting_control(
        &mut self,
        flow: &mut Flow,
        view: &View,
        state: &mut State,
        at: At,
        setting: &Setting,
    ) {
        let Some((info, device)) = at.context(view) else {
            return;
        };
        let p = self.palette;
        flow.gap(12.);
        let start = flow.y;
        if !matches!(setting.kind, Kind::Toggle { .. }) {
            self.words(flow, &setting.label, 14., p.text, true);
            flow.gap(6.);
        }
        let value = setting_value(view, &info.id, setting, device);
        if let Value::Toggle(on) = value {
            self.manager_switch(flow, &setting.label, on, Act::Toggle(at), p.text);
        }
        if device.is_none() {
            if let Some(help) = &setting.help {
                self.words(flow, help, 12., p.muted, false);
                flow.gap(6.);
            }
            if let Some(url) = setting
                .public_read
                .as_ref()
                .and_then(|resource| resource.url())
            {
                let words = i18n::format(
                    self.language,
                    "Turn on to allow downloads from {address}. The server sees the requested resources and this device’s network address. No files, saved credentials or cookies are sent.",
                    &[("address", url.as_str())],
                );
                self.words(flow, &words, 12., p.muted, false);
            }
        }
        match (&setting.kind, &value) {
            (Kind::Toggle { .. }, Value::Toggle(_)) => (),
            (Kind::Choice { choices, .. }, Value::Text(selected)) => {
                for (n, choice) in choices.iter().enumerate() {
                    if n > 0 {
                        flow.gap(6.);
                    }
                    self.manager_row(
                        flow,
                        &[(choice, Act::Choice(at, n), true, choice == selected)],
                    );
                }
            }
            (Kind::Text { .. }, Value::Text(_)) | (Kind::Number { .. }, Value::Number(_)) => {
                let draft = state.controls.drafts.entry(at).or_insert_with(|| {
                    let (kind, initial) = match &value {
                        Value::Text(s) => (InputKind::Text, s.clone()),
                        Value::Number(n) => (InputKind::Number, n.to_string()),
                        Value::Toggle(b) => (InputKind::Text, b.to_string()),
                    };
                    Draft {
                        address: Address::new(info, &setting.id, device),
                        saved: value,
                        editor: Editor::new(kind, initial),
                        invalid: false,
                    }
                });
                self.manager_field(
                    flow,
                    Field::Value(at),
                    &mut draft.editor,
                    &setting.label,
                    state.active,
                    true,
                );
                flow.gap(6.);
                self.manager_row(flow, &[(self.tr("Save"), Act::Save(at), true, false)]);
                if draft.invalid {
                    flow.gap(6.);
                    self.words(
                        flow,
                        self.tr("Enter a value within the declared limits."),
                        12.,
                        p.bad,
                        false,
                    );
                }
            }
            _ => self.words(
                flow,
                self.tr("Invalid saved setting. Restore a valid value."),
                13.,
                p.bad,
                false,
            ),
        }
        state.anchor.mark(self, flow, start, |target| {
            matches!(target, Target::Setting { plugin, id, peer }
                if plugin == &info.id && id == &setting.id
                    && peer.as_ref().map(|id| &id.0) == device.map(|d| &d.id))
        });
    }

    fn action_control(
        &mut self,
        flow: &mut Flow,
        view: &View,
        state: &mut State,
        at: At,
        action: &Declared,
    ) {
        let Some((info, device)) = at.context(view) else {
            return;
        };
        let p = self.palette;
        let status = status(view, info, action, device);
        let running = status == Some(ActionState::Running);
        let enabled = ready(view, info, action, device);
        let request = prompt(view, info, status, device);
        flow.gap(10.);
        let start = flow.y;
        if request.is_some() || action.input == ActionInput::SecretText {
            let field = state
                .controls
                .secrets
                .entry(at)
                .or_insert_with(|| Secret::new(info, action, request));
            let enabled = !field.busy() && (request.is_some() || !running && enabled);
            let submit = enabled && !field.editor.text().is_empty();
            let hint = if field.saved && field.editor.text().is_empty() {
                "••••••••"
            } else {
                &action.label
            };
            let mut entry = Flow {
                x: flow.x,
                y: flow.y,
                w: (flow.w - 50.).max(0.),
                draw: flow.draw,
            };
            field.editor.reveal = enabled && state.active == Some(Field::Secret(at));
            self.manager_field(
                &mut entry,
                Field::Secret(at),
                &mut field.editor,
                hint,
                state.active,
                enabled,
            );
            let area = flow.take(42.);
            if flow.draw {
                let button = area.at(area.w - 42., 0., 42., 42.);
                let open = self.near(target(Act::Submit(at)));
                let icon = xen::element(move |scene: &mut xen::Scene<Action>, area: Rect| {
                    crate::native::icons::plain(
                        scene,
                        area.inset(11., 11.),
                        "message-send",
                        if submit {
                            crate::glyph::ink_on(p.send)
                        } else {
                            p.muted
                        },
                        open,
                    );
                });
                let kit = self.kit();
                xen_kit::Button::new(target(Act::Submit(at)), icon, &kit)
                    .enabled(submit)
                    .primary()
                    .named(self.tr("Submit"))
                    .paint(self.scene, button);
            }
            if let Some(error) = field.error {
                flow.gap(4.);
                self.words(flow, self.tr(error), 12., p.bad, false);
            }
        } else {
            let name = if device.is_some() {
                action.short_label.as_ref().unwrap_or(&action.label)
            } else {
                &action.label
            };
            let confirm = state
                .controls
                .confirming
                .get(&at)
                .is_some_and(|a| a.matches(info, &action.id, device));
            let label;
            let caption = if confirm && !running {
                label = i18n::format(self.language, "Confirm {label}", &[("label", name)]);
                &label
            } else {
                name
            };
            self.manager_row(
                flow,
                &[(caption, Act::Invoke(at, confirm), running || enabled, false)],
            );
        }
        if let Some(status) = status {
            let colour = match status {
                ActionState::Done => p.good,
                ActionState::DoneUnshown | ActionState::Blocked => p.warning,
                ActionState::Failed { .. } => p.bad,
                _ => p.muted,
            };
            flow.gap(4.);
            self.words(
                flow,
                self.tr(view::action_words(Some(status))),
                12.,
                colour,
                false,
            );
        }
        state.anchor.mark(self, flow, start, |target| {
            matches!(target, Target::Action { plugin, id, peer }
                if plugin == &info.id && id == &action.id
                    && peer.as_ref().map(|id| &id.0) == device.map(|d| &d.id))
        });
    }
}
