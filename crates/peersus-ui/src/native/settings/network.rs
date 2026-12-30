//! Direct paths come first. Relay edits preserve the preference order and never carry a credential.
use super::{Act as PageAct, Field, Fields, Flow, Frame, Job, State, WHEEL_STEP, action, ink};
use crate::native::scrollbar::Viewport;
use crate::{
    link::{self, Link},
    native::{room::Cx, shell::outer_shadow},
    view::View,
};
use peersus_core::{
    config::{NetworkSettings, SettingsPatch},
    model::{Command, RelayProbe, SecretText},
    relay::{self, PROJECT_RELAY_URL, RelayHealth, RelayOrder, RelayPolicy, RelayTarget},
};
use xen::{Align, Description, DragPhase, Event, Rect, Role};
use xen_kit::motion::Marker;

fn policy_patch(policy: RelayPolicy) -> SettingsPatch {
    let enabled = policy.has_enabled_targets();
    SettingsPatch {
        relay_policy: Some(policy),
        ..crate::view::relay_patch(enabled)
    }
}

/// Move the entry at `from` to position `to`, the others keeping their order; its enabled state goes with it. Out-of-range positions
/// change nothing.
fn move_target(policy: &RelayPolicy, from: usize, to: usize) -> RelayPolicy {
    let mut next = policy.clone();
    if from >= next.targets.len() || to >= next.targets.len() || from == to {
        return next;
    }
    let moved = next.targets.remove(from);
    next.targets.insert(to, moved);
    let (low, high) = (from.min(to), from.max(to));
    next.disabled = policy
        .disabled
        .iter()
        .map(|&position| match position {
            p if p == from => to,
            p if p < low || p > high => p,
            p if from < to => p - 1,
            p => p + 1,
        })
        .collect();
    next
}

/// Change the address of a personal relay in place: it keeps its rank and its enabled state. The built-in relays (the project relay
/// and the public pool) have fixed addresses and are left as they are.
fn edit_target(policy: &RelayPolicy, index: usize, url: String) -> RelayPolicy {
    let mut next = policy.clone();
    if let Some(target @ RelayTarget::Custom(_)) = next.targets.get_mut(index) {
        let old = target.probe_key();
        *target = RelayTarget::Custom(url);
        if let Some(timings) = next.timings.remove(&old) {
            next.timings.insert(target.probe_key(), timings);
        }
    }
    next
}

/// A new personal relay goes to the end of the list, enabled: one more fallback, after the ones already chosen.
fn add_custom(policy: &RelayPolicy, url: String) -> RelayPolicy {
    let mut next = policy.clone();
    next.targets.push(RelayTarget::Custom(url));
    next
}

/// Remove the entry at `index` if it is a personal relay; the project relay and the public pool are only ever disabled. Disabled
/// positions after it move up with their targets.
fn remove_target(policy: &RelayPolicy, index: usize) -> RelayPolicy {
    let mut next = policy.clone();
    if next.targets.get(index).is_some_and(RelayTarget::removable) {
        let removed = next.targets.remove(index);
        next.timings.remove(&removed.probe_key());
        next.disabled = next
            .disabled
            .into_iter()
            .filter(|position| *position != index)
            .map(|position| position - usize::from(position > index))
            .collect();
    }
    next
}

fn order_words(order: RelayOrder) -> (&'static str, &'static str) {
    match order {
        RelayOrder::Automatic => (
            "Automatic",
            "All enabled relays are offered together; the nearest that answers is used.",
        ),
        RelayOrder::Priority => (
            "Priority",
            "The list order is the preference; the first relay is tried again after a fallback.",
        ),
        RelayOrder::Sequential => (
            "Sequential",
            "Down the list in order; a working relay is kept until it fails.",
        ),
    }
}

fn kind_words(target: &RelayTarget) -> &'static str {
    match target {
        RelayTarget::Custom(_) => "My own relay",
        RelayTarget::Project(_) => "Project relay",
        RelayTarget::Public => "Public relays",
    }
}

/// A server may be entered with or without the scheme.
fn relay_address(typed: &str) -> String {
    let server = typed.trim().trim_end_matches('/');
    if server.contains("://") {
        server.to_owned()
    } else {
        format!("https://{server}")
    }
}

const BAD_ADDRESS: &str = "Enter the relay server, for example relay.example.org";
const BAD_TIMING: &str = "Enter valid relay timings";
const STEP: f32 = 66.;
const LIFT_SHADOW: xen::Shadow = outer_shadow(0., 12., 0., 0, 90);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Act {
    Mode(RelayOrder),
    FilterScroll,
    Add,
    Drag(usize),
    Enabled(usize),
    Edit(usize),
    Ping,
    Address,
    Token(bool),
    Timeout,
    Defaults,
    Remove,
    Cancel,
    Confirm,
    Advanced,
}

fn id(act: Act) -> super::Action {
    action(PageAct::Network(act))
}

struct Lift {
    from: usize,
    origin: f32,
    zoom: f32,
    moved: f32,
}

#[derive(Default)]
pub(super) struct Network {
    shown: bool,
    saved: Option<NetworkSettings>,
    policy: RelayPolicy,
    visible: Vec<usize>,
    scroll: Viewport,
    marker: Marker,
    selected: Option<usize>,
    removing: bool,
    drag: Option<Lift>,
    reply: Job<Result<Option<&'static str>, String>>,
    error: Option<String>,
    kept: Option<&'static str>,
}

impl Network {
    pub(super) fn lift_clip(&self, area: Rect) -> Rect {
        if self.drag.is_none() {
            return area;
        }
        let bleed = LIFT_SHADOW.blur;
        area.at(-bleed, 0., area.w + 2. * bleed, area.h)
    }

    pub(super) fn refresh(&mut self, view: &View, fields: &mut Fields) {
        let saved = &view.settings.network;
        if self.saved.as_ref() == Some(saved) {
            return;
        }
        let mut policy = saved.effective_relay_policy();
        for target in [
            RelayTarget::Project(PROJECT_RELAY_URL.to_owned()),
            RelayTarget::Public,
        ] {
            if !policy
                .targets
                .iter()
                .any(|existing| std::mem::discriminant(existing) == std::mem::discriminant(&target))
            {
                policy.disabled.insert(policy.targets.len());
                policy.targets.push(target);
            }
        }
        for (field, old, new) in [
            (
                Field::Direct,
                self.policy.direct_wait_ms,
                policy.direct_wait_ms,
            ),
            (
                Field::Retry,
                self.policy.retry_primary_ms,
                policy.retry_primary_ms,
            ),
        ] {
            if self.saved.is_none() || fields.text(field).parse::<u32>() == Ok(old) {
                fields.get(field).set(new.to_string());
            }
        }
        if let Some(index) = self.selected {
            if let Some(target) = self.policy.targets.get(index) {
                self.selected = policy.targets.iter().position(|t| t == target).or_else(|| {
                    policy
                        .targets
                        .get(index)
                        .filter(|t| t.removable() && target.removable())
                        .map(|_| index)
                });
            }
            if self.selected.and_then(|i| policy.targets.get(i)) != self.policy.targets.get(index)
                || policy.token_target() != self.policy.token_target()
            {
                fields.clear(Field::Token);
                self.removing = false;
            }
            if self.selected.is_none_or(|i| i >= policy.targets.len()) {
                self.selected = None;
            }
        }
        self.saved = Some(saved.clone());
        self.policy = policy;
        self.filter(fields);
    }

    /// The group came into sight: the relays are asked once for each visit.
    pub(super) fn seen(&mut self, link: Option<&Link>) {
        if !self.shown {
            self.shown = true;
            if let Some(link) = link {
                link.send(Command::ProbeRelays { only: None });
            }
        }
    }

    pub(super) fn prepare(&mut self) {
        if let Some(answer) = self.reply.take() {
            match answer {
                Ok(done) => {
                    self.kept = done;
                    self.error = None;
                }
                Err(reason) => self.error = Some(reason),
            }
        }
    }

    pub(super) fn leave(&mut self, fields: &mut Fields) {
        self.shown = false;
        self.drag = None;
        self.removing = false;
        fields.clear(Field::Token);
    }

    pub(super) fn filter(&mut self, fields: &Fields) {
        let filter = fields.text(Field::Filter).trim().to_lowercase();
        self.visible.clear();
        self.visible.extend(
            self.policy
                .targets
                .iter()
                .enumerate()
                .filter_map(|(i, target)| {
                    (filter.is_empty()
                        || target.display_name().to_lowercase().contains(&filter)
                        || target
                            .url()
                            .is_some_and(|url| url.to_lowercase().contains(&filter)))
                    .then_some(i)
                }),
        );
        self.drag = None;
    }

    fn send(&mut self, policy: RelayPolicy, cx: &Cx<'_>) {
        self.error = None;
        if let Some(link) = cx.link {
            let submit = link.patch_settings(policy_patch(policy));
            self.reply
                .start(link, cx.redraw, async move { submit.await.map(|()| None) });
        }
    }

    fn fail(&mut self, message: &'static str) -> bool {
        self.error = Some(message.to_owned());
        true
    }

    fn save_token(&mut self, forget: bool, cx: &Cx<'_>, fields: &mut Fields) -> bool {
        if self.selected.is_none() || self.selected != self.policy.token_target() {
            return false;
        }
        self.kept = None;
        let value = if forget {
            ""
        } else {
            fields.text(Field::Token)
        };
        let Some(token) = SecretText::new(value) else {
            return self.fail("The relay token must be one line of at most 512 characters");
        };
        fields.clear(Field::Token);
        self.error = None;
        if let Some(link) = cx.link {
            let save = link.set_relay_token(token);
            let note = if forget {
                "Token forgotten"
            } else {
                "Token saved"
            };
            self.reply.start(
                link,
                cx.redraw,
                async move { save.await.map(|()| Some(note)) },
            );
        }
        true
    }

    fn drop_at(&self, lift: &Lift) -> usize {
        (lift.from as f32 + (lift.moved / STEP).round())
            .clamp(0., self.visible.len().saturating_sub(1) as f32) as usize
    }

    fn reorder(&mut self, index: usize, drag: xen::Drag, cx: &Cx<'_>) -> bool {
        if drag.phase == DragPhase::Start {
            let Some(from) = self.visible.iter().position(|i| *i == index) else {
                return false;
            };
            self.drag = Some(Lift {
                from,
                origin: drag.point.1,
                zoom: (drag.bounds.w / 28.).max(0.01),
                moved: 0.,
            });
        } else if drag.phase == DragPhase::Cancel {
            self.drag = None;
        } else if let Some(mut lift) = self.drag.take() {
            let limit = self.visible.len().saturating_sub(1) as f32;
            lift.moved = ((drag.point.1 - lift.origin) / lift.zoom).clamp(
                -(lift.from as f32) * STEP,
                (limit - lift.from as f32) * STEP,
            );
            if drag.phase == DragPhase::End {
                if let Some(&to) = self.visible.get(self.drop_at(&lift))
                    && to != index
                {
                    self.send(move_target(&self.policy, index, to), cx);
                }
            } else {
                self.drag = Some(lift);
            }
        }
        true
    }

    pub(super) fn event(
        &mut self,
        act: Act,
        event: Event,
        cx: &Cx<'_>,
        fields: &mut Fields,
    ) -> bool {
        if act == Act::FilterScroll {
            return self.scroll.input(event);
        }
        let read_only = cx.link.is_some_and(Link::read_only);
        if let (Act::Drag(index), Event::Drag(drag)) = (act, event) {
            return !read_only && self.reorder(index, drag, cx);
        }
        if event != Event::Press {
            return false;
        }
        if let Act::Edit(i) = act {
            let Some(target) = self.policy.targets.get(i) else {
                return false;
            };
            self.selected = (self.selected != Some(i)).then_some(i);
            self.removing = false;
            fields.clear(Field::Token);
            fields.clear(Field::Timeout);
            fields
                .get(Field::Address)
                .set(target.url().unwrap_or_default());
            return true;
        }
        let selected = self.selected.filter(|i| *i < self.policy.targets.len());
        if act == Act::Ping
            && let Some(i) = selected
        {
            cx.ask(Command::ProbeRelays {
                only: Some(self.policy.targets[i].probe_key()),
            });
            return true;
        }
        if read_only {
            return self.fail(link::READ_ONLY);
        }
        let policy = &self.policy;
        let next = match act {
            Act::Mode(order) => RelayPolicy {
                order,
                ..policy.clone()
            },
            Act::Enabled(index) if index < policy.targets.len() => {
                let mut next = policy.clone();
                if !next.disabled.remove(&index) {
                    next.disabled.insert(index);
                }
                next
            }
            Act::Add | Act::Address => {
                let field = if act == Act::Add {
                    Field::NewRelay
                } else {
                    Field::Address
                };
                let url = relay_address(fields.text(field));
                if !relay::valid_relay_url(&url) {
                    return self.fail(BAD_ADDRESS);
                }
                fields.clear(field);
                if act == Act::Add {
                    self.selected = Some(policy.targets.len());
                    add_custom(policy, url)
                } else if let Some(i) = selected {
                    edit_target(policy, i, url)
                } else {
                    return false;
                }
            }
            Act::Token(forget) => return self.save_token(forget, cx, fields),
            Act::Timeout | Act::Defaults => {
                let Some(i) = selected else {
                    return false;
                };
                let mut next = policy.clone();
                let key = policy.targets[i].probe_key();
                if act == Act::Timeout {
                    let failover_wait_ms = fields
                        .text(Field::Timeout)
                        .trim()
                        .parse()
                        .unwrap_or_else(|_| policy.timings_of(i).failover_wait_ms);
                    next.timings.insert(
                        key,
                        relay::RelayTimings {
                            failover_wait_ms,
                            retry_primary_ms: policy.retry_primary_ms,
                        },
                    );
                    if !next.is_valid() {
                        return self.fail(BAD_TIMING);
                    }
                } else {
                    next.timings.remove(&key);
                }
                fields.clear(Field::Timeout);
                next
            }
            Act::Advanced => {
                let (Ok(direct_wait_ms), Ok(retry_primary_ms)) = (
                    fields.text(Field::Direct).parse(),
                    fields.text(Field::Retry).parse(),
                ) else {
                    return self.fail(BAD_TIMING);
                };
                let next = RelayPolicy {
                    direct_wait_ms,
                    retry_primary_ms,
                    ..policy.clone()
                };
                if !next.is_valid() {
                    return self.fail(BAD_TIMING);
                }
                next
            }
            Act::Remove | Act::Cancel => {
                self.removing = act == Act::Remove;
                return true;
            }
            Act::Confirm if self.removing => {
                let Some(i) = selected.filter(|i| policy.targets[*i].removable()) else {
                    return false;
                };
                self.removing = false;
                self.selected = None;
                fields.clear(Field::Token);
                remove_target(policy, i)
            }
            _ => return false,
        };
        self.send(next, cx);
        true
    }
}

fn probe(frame: &Frame<'_>, probe: Option<&RelayProbe>) -> String {
    match probe {
        None => String::new(),
        Some(RelayProbe::Trying) => "…".into(),
        Some(RelayProbe::Answered { ms }) => format!("{ms} ms"),
        Some(RelayProbe::Unreachable) => frame.tr("No answer").to_owned(),
    }
}

impl Frame<'_> {
    pub(super) fn settings_network(&mut self, view: &View, flow: &mut Flow, state: &mut State) {
        let p = self.palette;
        let network = &mut state.network;
        let policy = &network.policy;
        let enabled = !state.link.as_ref().is_some_and(Link::read_only);
        self.section(flow, "CONNECTIONS");
        let wide = self.form == crate::view::Form::Wide;
        flow.gap(if wide { 14. } else { 12. });
        let message = |frame: &mut Self, body: &mut Flow| {
            frame.words(
                body,
                frame.tr("Direct connection is always tried first."),
                15.,
                p.good,
                true,
            );
        };
        if wide {
            self.words(flow, self.tr("Relay"), 15., p.text, true);
            flow.gap(10.);
            let start = flow.y;
            let mut inside = Flow {
                x: flow.x + 16.,
                y: start + 16.,
                w: (flow.w - 32.).max(0.),
                draw: false,
            };
            message(self, &mut inside);
            let area = flow.take(inside.y + 16. - start);
            if flow.draw {
                self.scene.quad(area, 12., ink(p.raised));
                inside.y = start + 16.;
                inside.draw = true;
                message(self, &mut inside);
            }
        } else {
            self.setting_title(flow, "Relay");
            message(self, flow);
        }
        if let Some(status) = view.relay {
            let title = self.tr(match status.health {
                RelayHealth::Disabled => "No relay",
                RelayHealth::Connecting => "Connecting to home relay",
                RelayHealth::Connected => "Home relay connected",
                RelayHealth::Unavailable => "Home relay unavailable",
                RelayHealth::Refused => "Home relay refused access",
            });
            let line = status
                .active_target
                .and_then(|i| policy.targets.get(i))
                .map(|target| format!("{title} · {}", target.display_name()));
            flow.gap(6.);
            self.words(
                flow,
                line.as_deref().unwrap_or(title),
                13.,
                if matches!(
                    status.health,
                    RelayHealth::Refused | RelayHealth::Unavailable
                ) {
                    p.warning
                } else {
                    p.muted
                },
                false,
            );
        }
        flow.gap(14.);
        self.setting_note(flow, "Order");
        flow.gap(6.);
        let rect = flow.take(if wide { 47. } else { 44. });
        if flow.draw {
            let choices = RelayOrder::ALL
                .map(|order| (order_words(order).0, PageAct::Network(Act::Mode(order))));
            let selected = RelayOrder::ALL
                .iter()
                .position(|order| *order == policy.order)
                .unwrap_or_default();
            self.setting_choices(
                rect,
                choices,
                selected,
                &mut network.marker,
                view.settings.reduced_motion,
                enabled,
            );
        }
        flow.gap(6.);
        self.setting_note(flow, order_words(policy.order).1);
        flow.gap(16.);
        let count = policy.targets.len();
        let summary = format!(
            "{} · {} / {}",
            self.tr("Relays"),
            count.saturating_sub(policy.disabled.len()),
            count
        );
        let mut list = |frame: &mut Frame<'_>, body: &mut Flow| {
            frame.words(body, &summary, 16., p.text, true);
            body.gap(8.);
            frame.setting_input(body, &mut state.fields, Field::Filter, "Search relays");
            body.gap(8.);
            frame.relay_list(body, view, network, &mut state.fields, enabled);
        };
        if wide {
            self.padded_card(flow, 10., list);
        } else {
            list(self, flow);
        }
        if !network.policy.has_enabled_targets() && view.relay.is_none() {
            self.setting_note(flow, "No relay");
        }
        flow.gap(12.);
        self.words(flow,self.tr("Application traffic waits for a direct path before using relay fallbacks in this order. Relay signalling may begin earlier. Fallback traffic is end-to-end encrypted, but connection metadata is visible. No application telemetry is sent."),12.,p.warning,false);
        flow.gap(18.);
        self.setting_title(flow, "Advanced relay options");
        for (field, title, detail) in [
            (
                Field::Direct,
                "Direct wait (ms)",
                "How long a direct connection is given before data may go through a relay.",
            ),
            (
                Field::Retry,
                "Retry preferred relay (ms)",
                "In Priority order, how long a fallback is used before the first relay is tried again.",
            ),
        ] {
            self.setting_note(flow, title);
            flow.gap(4.);
            self.setting_input(flow, &mut state.fields, field, title);
            flow.gap(4.);
            self.setting_note(flow, detail);
            flow.gap(12.);
        }
        self.button_row(flow, "Save", id(Act::Advanced), enabled);
        if let Some(note) = network.kept {
            flow.gap(8.);
            self.words(flow, self.tr(note), 13., p.good, false);
        }
        if let Some(error) = &network.error {
            flow.gap(8.);
            self.words(flow, self.tr(error), 13., p.bad, false);
        }
        flow.gap(18.);
        self.card(flow,|frame,flow| {
            frame.fact(flow,"Listening port",&view.listening_port.map_or_else(|| "—".to_owned(),|port| port.to_string()));
            frame.setting_note(flow,"Another device writes this port after the address of this one to find it. It changes each time the program starts.");
        });
    }

    fn relay_list(
        &mut self,
        flow: &mut Flow,
        view: &View,
        network: &mut Network,
        fields: &mut Fields,
        enabled: bool,
    ) {
        let open = network
            .visible
            .iter()
            .enumerate()
            .find(|(_, index)| Some(**index) == network.selected)
            .map(|(position, &index)| (position, index));
        let mut detail = Flow {
            x: flow.x + 12.,
            w: (flow.w - 24.).max(0.),
            y: 0.,
            draw: false,
        };
        if let Some((_, index)) = open {
            self.relay_detail(view, &mut detail, network, fields, index, enabled);
        }
        let count = network.visible.len();
        let total = STEP * (count.max(1) + 1) as f32 + detail.y;
        let area = flow.take(if count > 8 { 420. } else { total });
        if !flow.draw || self.scene.visible(area).h <= 0. {
            return;
        }
        network.scroll.fit(area.h, total, WHEEL_STEP);
        let offset = network.scroll.offset();
        let clip = if count > 8 {
            self.watch_scroll(area, id(Act::FilterScroll));
            self.scene.on_scroll(area, id(Act::FilterScroll));
            network.lift_clip(area)
        } else if network.drag.is_some() {
            // A short list has no viewport of its own to cut off the lifted row's shade.
            self.bounds
        } else {
            area
        };
        self.clipped(clip, |frame| {
            let top = area.y - offset;
            let add = Rect::new(area.x, top, area.w, STEP - 4.);
            let save = frame.tr("Save");
            let w = frame.button_width(save).min(add.w * 0.4);
            frame.scene.quad(add, 10., ink(frame.palette.surface));
            frame.line(
                add.at(0., 0., 26., add.h),
                "+",
                20.,
                frame.palette.good,
                true,
                Align::Center,
            );
            frame.settings_field(
                add.at(26., 10., (add.w - w - 44.).max(0.), 42.),
                fields,
                Field::NewRelay,
                "New relay: relay.example.org",
            );
            frame.button(
                add.at(add.w - w - 8., 16., w, 30.),
                save,
                id(Act::Add),
                enabled && !fields.text(Field::NewRelay).trim().is_empty(),
            );
            if count == 0 {
                frame.line(
                    Rect::new(area.x, top + STEP, area.w, STEP),
                    frame.tr("No relay"),
                    14.,
                    frame.palette.muted,
                    false,
                    Align::Start,
                );
            }
            let row = |pos: usize| {
                Rect::new(
                    area.x,
                    top + STEP * (pos + 1) as f32
                        + if open.is_some_and(|(at, _)| pos > at) {
                            detail.y
                        } else {
                            0.
                        },
                    area.w,
                    STEP - 4.,
                )
            };
            let lifted = network
                .drag
                .as_ref()
                .map(|lift| (lift.from, network.drop_at(lift), lift.moved));
            if let Some((pos, index)) = open {
                let rect = row(pos);
                let card = Rect::new(rect.x, rect.y + STEP, rect.w, detail.y - 4.);
                if frame.scene.visible(card).h > 0. {
                    frame.scene.quad(card, 12., ink(frame.palette.surface));
                    frame.relay_detail(
                        view,
                        &mut Flow {
                            x: card.x + 12.,
                            w: detail.w,
                            y: card.y,
                            draw: true,
                        },
                        network,
                        fields,
                        index,
                        enabled,
                    );
                }
            }
            let first = ((offset - detail.y) / STEP).floor().max(0.) as usize;
            let last = ((offset + area.h) / STEP).ceil() as usize + 1;
            for pos in first..last.min(count) {
                let mut r = row(pos);
                if let Some((from, to, _)) = lifted {
                    if pos == from {
                        continue;
                    }
                    if from < pos && pos <= to {
                        r.y -= STEP;
                    }
                    if to <= pos && pos < from {
                        r.y += STEP;
                    }
                }
                if frame.scene.visible(r).h > 0. {
                    frame.relay_row(view, r, network, network.visible[pos], enabled, false);
                }
            }
            if let Some((from, _, moved)) = lifted
                && let Some(index) = network.visible.get(from)
            {
                let mut r = row(from);
                r.y += moved;
                frame.relay_row(view, r, network, *index, enabled, true);
            }
        });
        self.scrollbar(area, &mut network.scroll, id(Act::FilterScroll));
    }

    fn relay_row(
        &mut self,
        view: &View,
        row: Rect,
        network: &Network,
        index: usize,
        enabled: bool,
        lifted: bool,
    ) {
        let Some(target) = network.policy.targets.get(index) else {
            return;
        };
        let active = !network.policy.disabled.contains(&index);
        let editing = network.selected == Some(index);
        let name = format!("{}. {}", index + 1, target.display_name());
        let p = self.palette;
        if lifted {
            self.scene.shadow(row, 10., LIFT_SHADOW);
        }
        let fill = if editing || lifted {
            p.raised
        } else {
            p.surface
        };
        self.scene.quad(row, 10., ink(fill));
        let handle = row.at(0., 0., 28., row.h);
        let drag = id(Act::Drag(index));
        self.scene.describe(
            Description::new(Role::Button, handle)
                .target(drag)
                .name(&name),
            |s| {
                if enabled {
                    s.hit(handle, drag);
                }
            },
        );
        for offset in [-5., 0., 5.] {
            self.scene.quad(
                handle.at(7., handle.h / 2. + offset - 1., 14., 2.),
                1.,
                ink(p.muted),
            );
        }
        let edit = self.tr(if editing { "Close" } else { "Edit" });
        let w = self.button_width(edit).min(row.w * 0.3);
        let room = (row.w - w - 96.).max(0.);
        self.cut_line(
            row.at(30., 6., room, 24.),
            &name,
            15.,
            if active { p.text } else { p.muted },
        );
        let latency = probe(self, view.relay_probes.get(&target.probe_key()));
        let mut detail = self.tr(kind_words(target)).to_owned();
        for words in [latency.as_str(), if active { "" } else { self.tr("off") }] {
            if !words.is_empty() {
                detail.push_str(" · ");
                detail.push_str(words);
            }
        }
        self.cut_line(row.at(30., 30., room, 22.), &detail, 12., p.muted);
        self.setting_track(
            row.at(row.w - w - 58., 20., 42., 22.),
            &name,
            active,
            PageAct::Network(Act::Enabled(index)),
            enabled,
        );
        self.button(
            row.at(row.w - w - 8., 16., w, 30.),
            edit,
            id(Act::Edit(index)),
            true,
        );
    }

    fn relay_detail(
        &mut self,
        view: &View,
        flow: &mut Flow,
        network: &Network,
        fields: &mut Fields,
        index: usize,
        enabled: bool,
    ) {
        let policy = &network.policy;
        let Some(target) = policy.targets.get(index) else {
            return;
        };
        let key = target.probe_key();
        flow.gap(12.);
        if let Some(url) = target.url() {
            self.words(flow, url, 12., self.palette.muted, false);
            flow.gap(8.);
        }
        let row = flow.take(30.);
        if flow.draw {
            let ping = self.tr("Ping");
            let w = self.button_width(ping);
            self.button(row.at(0., 0., w, 30.), ping, id(Act::Ping), true);
            self.cut_line(
                row.at(w + 10., 0., row.w - w - 10., 30.),
                &probe(self, view.relay_probes.get(&key)),
                13.,
                self.palette.muted,
            );
        }
        if target.removable() {
            flow.gap(10.);
            self.setting_input(flow, fields, Field::Address, "relay.example.org");
            flow.gap(8.);
            self.button_row(flow, "Change address", id(Act::Address), enabled);
        }
        if policy.token_target() == Some(index) {
            flow.gap(12.);
            self.setting_input(
                flow,
                fields,
                Field::Token,
                "Access token (kept on this device only)",
            );
            for (forget, title) in [(false, "Save token"), (true, "Forget token")] {
                flow.gap(8.);
                self.button_row(flow, title, id(Act::Token(forget)), enabled);
            }
            flow.gap(6.);
            self.setting_note(
                flow,
                "The token is sent only to this relay, never to the others.",
            );
        }
        let own = policy.timings.contains_key(&key);
        flow.gap(12.);
        self.setting_note(
            flow,
            if own {
                "This relay's own timings"
            } else {
                "Uses the list-wide timings"
            },
        );
        let wait = policy.timings_of(index).failover_wait_ms;
        self.words(
            flow,
            &format!("{} ({wait})", self.tr("Relay timeout (ms)")),
            12.,
            self.palette.muted,
            false,
        );
        flow.gap(6.);
        self.setting_input(flow, fields, Field::Timeout, "Relay timeout (ms)");
        flow.gap(8.);
        self.button_row(flow, "Save", id(Act::Timeout), enabled);
        if own {
            flow.gap(8.);
            self.button_row(flow, "Use list-wide timings", id(Act::Defaults), enabled);
        }
        if target.removable() {
            flow.gap(10.);
            if network.removing {
                self.words(
                    flow,
                    self.tr("Remove this relay?"),
                    13.,
                    self.palette.bad,
                    false,
                );
                flow.gap(8.);
                self.button_row(flow, "Remove", id(Act::Confirm), enabled);
                flow.gap(8.);
                self.button_row(flow, "Cancel", id(Act::Cancel), true);
            } else {
                self.button_row(flow, "Remove", id(Act::Remove), enabled);
            }
        }
        flow.gap(16.);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use peersus_core::Settings;

    #[test]
    fn reordering_preserves_every_target_and_timing_and_applies_to_saved_settings() {
        let policy = RelayPolicy {
            targets: vec![
                RelayTarget::Custom("https://custom.example".into()),
                RelayTarget::Project(PROJECT_RELAY_URL.into()),
                RelayTarget::Public,
            ],
            direct_wait_ms: 1500,
            ..RelayPolicy::default()
        };
        let reordered = move_target(&policy, 2, 0);
        assert_eq!(
            reordered.targets,
            vec![
                RelayTarget::Public,
                RelayTarget::Custom("https://custom.example".into()),
                RelayTarget::Project(PROJECT_RELAY_URL.into()),
            ]
        );
        assert_eq!(reordered.direct_wait_ms, 1500);
        let saved = policy_patch(reordered.clone())
            .apply(&Settings::default())
            .unwrap();
        assert_eq!(saved.network.effective_relay_policy(), reordered);
        assert_eq!(
            policy.targets[0],
            RelayTarget::Custom("https://custom.example".into())
        );
        assert_eq!(move_target(&policy, 0, usize::MAX), policy);
    }

    #[test]
    fn moving_a_relay_carries_its_switch_and_shifts_the_ones_between() {
        let target = |n: usize| RelayTarget::Custom(format!("https://r{n}.example"));
        let policy = RelayPolicy {
            targets: (0..4).map(target).collect(),
            disabled: [0, 2].into_iter().collect(),
            ..RelayPolicy::default()
        };
        let down = move_target(&policy, 0, 2);
        assert_eq!(
            down.targets,
            vec![target(1), target(2), target(0), target(3)]
        );
        assert_eq!(down.disabled, [1, 2].into_iter().collect());
        let up = move_target(&policy, 3, 0);
        assert_eq!(up.targets, vec![target(3), target(0), target(1), target(2)]);
        assert_eq!(up.disabled, [1, 3].into_iter().collect());
        for (from, to) in [(0, 3), (2, 1), (1, 1)] {
            let moved = move_target(&policy, from, to);
            for (index, relay) in policy.targets.iter().enumerate() {
                let at = moved
                    .targets
                    .iter()
                    .position(|other| other == relay)
                    .unwrap();
                assert_eq!(
                    policy.disabled.contains(&index),
                    moved.disabled.contains(&at),
                    "{from}->{to} {index}"
                );
            }
        }
    }

    #[test]
    fn only_personal_addresses_change_in_place_and_a_new_relay_goes_last() {
        let policy = RelayPolicy::default();
        // The project relay and the public pool keep their fixed addresses.
        assert_eq!(
            edit_target(&policy, 0, "https://other.example".into()),
            policy
        );
        assert_eq!(
            edit_target(&policy, 1, "https://other.example".into()),
            policy
        );
        let one = add_custom(&policy, "https://one.example".into());
        let two = add_custom(&one, "https://two.example".into());
        assert_eq!(two.targets.len(), 4);
        assert_eq!(
            two.targets[3],
            RelayTarget::Custom("https://two.example".into())
        );
        let edited = edit_target(&two, 2, "https://moved.example".into());
        assert_eq!(
            edited.targets[2],
            RelayTarget::Custom("https://moved.example".into())
        );
        assert_eq!(edited.targets[..2], policy.targets[..]);
        assert!(edited.is_valid());
        assert!(
            policy_patch(add_custom(&policy, "http://bad.example".into()))
                .apply(&Settings::default())
                .is_err()
        );
    }

    #[test]
    fn only_personal_relays_are_removed_and_disabled_ranks_follow_their_targets() {
        let policy = RelayPolicy {
            targets: vec![
                RelayTarget::Public,
                RelayTarget::Custom("https://custom.example".into()),
                RelayTarget::Project(PROJECT_RELAY_URL.into()),
            ],
            disabled: [1, 2].into_iter().collect(),
            ..RelayPolicy::default()
        };
        let removed = remove_target(&policy, 1);
        assert_eq!(
            removed.targets,
            vec![
                RelayTarget::Public,
                RelayTarget::Project(PROJECT_RELAY_URL.into())
            ]
        );
        assert_eq!(removed.disabled, [1].into_iter().collect());
        assert!(removed.is_valid());
        // The project relay and the public pool can be disabled, never removed.
        assert_eq!(remove_target(&removed, 0), removed);
        assert_eq!(remove_target(&removed, 1), removed);
        assert_eq!(remove_target(&removed, 9), removed);
    }

    #[test]
    fn direct_only_and_enabling_fallbacks_respect_fixed_bind_validation() {
        let mut held = Settings::default();
        held.network.bind = Some("127.0.0.1".parse().unwrap());
        held.network.allow_relay = false;
        let enabled = policy_patch(RelayPolicy::default()).apply(&held).unwrap();
        assert_eq!(enabled.network.bind, None);
        assert_eq!(
            enabled.network.effective_relay_policy(),
            RelayPolicy::default()
        );
        let direct = policy_patch(RelayPolicy {
            targets: vec![],
            ..RelayPolicy::default()
        })
        .apply(&enabled)
        .unwrap();
        assert!(!direct.network.allow_relay);
        assert!(direct.network.effective_relay_policy().targets.is_empty());
    }
}
