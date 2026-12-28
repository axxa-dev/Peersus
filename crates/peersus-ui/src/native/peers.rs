//! The Peers page: the devices paired with this one, how each stands, and what was exchanged with them.
mod owner;
mod pairing;

use super::{
    Action,
    flow::{BUTTON, Flow, Overflow, PageArea},
    icons, identity,
    room::Cx,
    send::SendNotice,
    shell::{Frame, Rgb},
};
use crate::native::scrollbar::Viewport;
use crate::{
    Page, i18n,
    link::{self, Link},
    view::{self, Device, View},
};
use owner::{Request, Seek};
use pairing::Pairing;
use peersus_core::{
    model::{Command, LinkTest},
    nearby::Stranger,
    peer::PeerId,
};
use std::{
    cell::RefCell,
    collections::HashMap,
    time::{Duration, Instant},
};
use xen::{Description, Editor, Event, Input, InputKind, Rect, Redraw, Role};
use xen_kit::{GlideState, OverflowLine};

const AVATAR: f32 = 40.;
const BESIDE_AVATAR: f32 = 14.;
const NEARBY_COLUMN: f32 = 300.;
const NEARBY_GAP: f32 = 28.;

fn target(act: Act) -> Action {
    Action::Peers(act)
}

pub(super) fn known(view: &View, key: u64) -> Option<&Device> {
    let mut devices = view
        .devices
        .iter()
        .filter(|device| identity(&device.id) == key);
    let device = devices.next()?;
    devices.next().is_none().then_some(device)
}

impl Frame<'_> {
    pub(super) fn peers(
        &mut self,
        view: &View,
        mut page: PageArea,
        scroll: &mut Viewport,
        state: &mut State,
    ) -> super::flow::PageRange {
        state.pair.expire(self.scene.now());
        state.pair.apply_scroll(scroll);
        let rect = self.below_questions(view, page.viewport, state.prompt);
        if self.form.header_hides_on_scroll() {
            // Like the header, a fixed prompt reserves space at the start of
            // the document, not a strip cut out of its scrolling viewport.
            page.top = page.top.max(rect.y - page.viewport.y);
            page.viewport.w = rect.w;
        } else {
            page.viewport = rect;
        }
        let language = i18n::Shown {
            language: self.language,
            revision: view.languages.revision,
        };
        if state.history_language != Some(language) {
            state.history = view::histories(&view.transfers)
                .into_iter()
                .map(|(peer, (shown, more))| {
                    let mut lines: Vec<_> = shown
                        .into_iter()
                        .map(|item| view::history_line_in(self.language, item))
                        .collect();
                    if more > 0 {
                        let count = more.to_string();
                        lines.push(i18n::format(
                            self.language,
                            "+ {count} more",
                            &[("count", &count)],
                        ));
                    }
                    (peer.to_owned(), lines)
                })
                .collect();
            state.met = view::unpaired_with_history(&view.devices, &view.transfers)
                .into_iter()
                .map(|(id, name)| (id.to_owned(), name.map(str::to_owned)))
                .collect();
            state.history_language = Some(language);
        }
        let address = view::address_words_in(self.language);
        self.scrolled(page, scroll, Action::PageScroll, |frame, flow| {
            frame.peers_in(view, flow, state, &address);
        });
        state.slides.get_mut().retain(|act, line| {
            line.finish_frame();
            self.scene
                .described()
                .iter()
                .any(|region| region.target == Some(target(*act)))
        });
        if view.settings.reduced_motion
            && let Some(id @ Action::Peers(act @ Act::Nearby(_))) = self.scene.feedback.pressed
            && state.slides.get_mut().contains_key(&act)
        {
            self.held_tip(id);
        }
        (&*scroll).into()
    }

    fn peers_in(
        &mut self,
        view: &View,
        flow: &mut Flow,
        state: &mut State,
        address: &view::AddressWords,
    ) {
        let palette = self.palette;
        let title = self.tr("Peers");
        self.words(flow, title, 44., palette.text, true);
        flow.gap(18.);
        let beside = view.settings.nearby_send
            && self.form.nearby_list_is_beside()
            && (self.form == view::Form::Wide && flow.w > NEARBY_COLUMN + NEARBY_GAP + 2. * AVATAR
                || flow.w >= NEARBY_COLUMN + NEARBY_GAP + 320.);
        let mut bottom = flow.y;
        if beside {
            flow.w -= NEARBY_COLUMN + NEARBY_GAP;
            let mut column = Flow {
                x: flow.x + flow.w + NEARBY_GAP,
                w: NEARBY_COLUMN,
                y: flow.y,
                draw: flow.draw,
            };
            self.nearby(view, &mut column, state);
            bottom = column.y;
        }
        self.pairing(flow, state, view.settings.reduced_motion);
        flow.gap(18.);
        if view.settings.nearby_send && !beside {
            self.nearby(view, flow, state);
            flow.gap(18.);
        }
        // Where devices nearby can be found but the person's switch is off, the page says so and has the button: a list that
        // is not there looks like a list of nobody.
        if !view.settings.nearby_send && cfg!(any(target_os = "linux", target_os = "android")) {
            self.section(flow, "NEARBY");
            flow.gap(10.);
            self.section(flow, "Devices nearby are off. Turn them on to see devices close to you that can be paired.");
            flow.gap(10.);
            self.solid(
                flow,
                "Turn on devices nearby",
                palette.receive,
                Action::NearbyOn,
            );
            flow.gap(18.);
        }
        self.section(flow, "PAIRED PEERS");
        flow.gap(18.);
        for (index, device) in view.devices.iter().enumerate() {
            if index > 0 {
                flow.gap(10.);
            }
            self.card(flow, |frame: &mut Frame<'_>, flow: &mut Flow| {
                frame.device(view, device, flow, state, address)
            });
        }
        if view.devices.is_empty() {
            let none = self.tr("No paired peers yet. Pair a device above.");
            self.words(flow, none, 16., palette.muted, false);
        }
        // Devices met by a code and never paired have no saved entry, but what was exchanged with them is a history too.
        if state.met.is_empty() {
            flow.y = flow.y.max(bottom);
            return;
        }
        flow.gap(18.);
        self.section(flow, "MET BY CODE");
        flow.gap(18.);
        for (index, (peer, name)) in state.met.iter().enumerate() {
            if index > 0 {
                flow.gap(10.);
            }
            self.card(flow, |frame: &mut Frame<'_>, flow: &mut Flow| {
                let name = name
                    .as_deref()
                    .unwrap_or_else(|| frame.tr("Another device"));
                let status = (frame.tr("NOT PAIRED"), frame.palette.muted);
                frame.head(flow, (name, None), status, None, 0.);
                frame.history(state, peer, flow);
            });
        }
        flow.y = flow.y.max(bottom);
    }

    fn nearby(&mut self, view: &View, flow: &mut Flow, state: &State) {
        let palette = self.palette;
        self.section(flow, "NEARBY");
        if let Some(trouble) = view.nearby_trouble {
            flow.gap(12.);
            self.words(
                flow,
                self.tr(owner::nearby_trouble(trouble)),
                14.,
                palette.muted,
                false,
            );
        }
        for stranger in &state.pairable {
            flow.gap(10.);
            let top = flow.y;
            let act = Act::Nearby(identity(&stranger.id.0));
            let action = target(act);
            self.card(flow, |frame, body| {
                let text = frame.tr("Pair");
                let width = frame.button_width(text).min(body.w);
                let left = body.w - width - 8.;
                let mut lines = Flow {
                    x: body.x,
                    w: left.max(0.),
                    y: body.y,
                    draw: body.draw,
                };
                frame.peer_line(&mut lines, &stranger.name, state, act);
                frame.words(
                    &mut lines,
                    frame.tr("NOT PAIRED"),
                    11.,
                    palette.muted,
                    false,
                );
                let row = body.take((lines.y - body.y).max(BUTTON));
                if body.draw {
                    let colour = if frame.scene.feedback.hovered == Some(action) {
                        palette.text
                    } else {
                        palette.send
                    };
                    frame.line(
                        row.at(row.w - width, 0., width, row.h),
                        text,
                        15.,
                        colour,
                        true,
                        xen::Align::Center,
                    );
                }
            });
            if flow.draw {
                let rect = Rect::new(flow.x, top, flow.w, flow.y - top);
                self.scene.describe(
                    Description::new(Role::Button, rect)
                        .name(self.tr("Pair"))
                        .target(action),
                    |scene| scene.control(rect, action),
                );
            }
        }
        if !state.pairable.is_empty() || view.nearby_trouble.is_none() {
            flow.gap(12.);
            let message = if state.pairable.is_empty() {
                "No device nearby yet. Open Peers on the other device, with Devices nearby turned on there too."
            } else {
                "A name here is what that device says of itself. Choosing one begins pairing: both of you then choose the same number."
            };
            self.words(flow, self.tr(message), 14., palette.muted, false);
        }
        if let Request::Failed(reason) = &state.nearby {
            flow.gap(12.);
            self.words(flow, self.tr(reason), 14., palette.send, false);
        }
    }

    /// Short labels cost no scrolling state. Each longer one has its own pointer and wheel target.
    fn peer_line(&mut self, flow: &mut Flow, text: &str, state: &State, act: Act) {
        let nearby = matches!(act, Act::Nearby(_));
        let (size, colour) = if nearby {
            (17., self.palette.text)
        } else {
            (13., self.palette.muted)
        };
        // A held status expands below the presence; a floating label above it would cover both
        // the name and the very ONLINE/OFFLINE distinction the card is meant to preserve.
        if !nearby && state.reduced && self.scene.feedback.pressed == Some(target(act)) {
            let top = flow.y;
            self.words(flow, text, size, colour, false);
            if flow.draw {
                let area = Rect::new(flow.x, top, flow.w, flow.y - top);
                self.scene.describe(
                    Description::new(Role::Text, area)
                        .name(text)
                        .target(target(act)),
                    |scene| scene.control(area, target(act)),
                );
            }
            return;
        }
        let height = self
            .label(text, size, colour, nearby)
            .measure_in(self.scene)
            .height;
        let rect = flow.take(height);
        if !flow.draw || self.scene.visible(rect).h <= 0. {
            return;
        }
        if self.width(text, size, nearby) <= rect.w {
            self.line(rect, text, size, colour, nearby, xen::Align::Start);
            return;
        }
        Overflow {
            text,
            size,
            colour,
            bold: nearby,
            automatic: false,
            reduced: state.reduced,
        }
        .paint(
            self,
            rect,
            target(act),
            state.slides.borrow_mut().entry(act).or_default(),
        );
    }

    /// The picture of a device, its name and how it stands, with `beside` kept free at the right. Gives the row back.
    fn head(
        &mut self,
        flow: &mut Flow,
        (name, picture): (&str, Option<peersus_core::profile::Digest>),
        state: (&str, Rgb),
        statuses: Option<(&Device, &State)>,
        beside: f32,
    ) -> Rect {
        let palette = self.palette;
        let lines = |frame: &mut Self, column: &mut Flow| {
            frame.words(column, name, 17., palette.text, true);
            frame.words(column, state.0, 11., state.1, false);
            if let Some((device, state)) = statuses {
                for (index, status) in device.statuses.iter().enumerate() {
                    let text = status.label.as_str();
                    frame.peer_line(
                        column,
                        text,
                        state,
                        Act::Status(identity((&device.id, index, text))),
                    );
                }
            }
        };
        let (x, w) = (
            flow.x + AVATAR + BESIDE_AVATAR,
            (flow.w - AVATAR - BESIDE_AVATAR - beside).max(0.),
        );
        let mut measured = Flow {
            x,
            w,
            y: 0.,
            draw: false,
        };
        lines(self, &mut measured);
        let row = flow.take(measured.y.max(AVATAR));
        if flow.draw {
            let circle = Rect::new(row.x, row.y + (row.h - AVATAR) / 2., AVATAR, AVATAR);
            self.avatar(circle, picture, name);
            lines(
                self,
                &mut Flow {
                    x,
                    w,
                    y: row.y + (row.h - measured.y) / 2.,
                    draw: true,
                },
            );
        }
        row
    }

    fn device(
        &mut self,
        view: &View,
        device: &Device,
        flow: &mut Flow,
        state: &State,
        address: &view::AddressWords,
    ) {
        let palette = self.palette;
        let key = identity(&device.id);
        let send = self.tr("Send");
        let forget = self.tr("Forget");
        let (send_width, forget_width) = (self.button_width(send), self.button_width(forget));
        let actions = send_width + BESIDE_AVATAR + forget_width;
        let stack = self.form.device_card_buttons_stack() || flow.w < actions + AVATAR + 156.;
        let (word, colour) = palette.of_presence(&device.presence);
        let beside = if stack { 0. } else { actions + BESIDE_AVATAR };
        let row = self.head(
            flow,
            (&device.name, device.picture),
            (self.tr(word), colour),
            Some((device, state)),
            beside,
        );
        let online = state.can_send(device);
        let send_action = target(Act::Send(key));
        if stack {
            flow.gap(10.);
            let first = flow.take(BUTTON);
            flow.gap(8.);
            let second = flow.take(BUTTON);
            if flow.draw {
                self.button(first, send, send_action, online);
                self.button(second, forget, Action::Forget(key), true);
            }
        } else if flow.draw {
            let y = (row.h - BUTTON) / 2.;
            self.button(
                row.at(row.w - actions, y, send_width, BUTTON),
                send,
                send_action,
                online,
            );
            self.button(
                row.at(row.w - forget_width, y, forget_width, BUTTON),
                forget,
                Action::Forget(key),
                true,
            );
        }
        if let Some(sent) = state.sending.get(&device.id) {
            let notice = match sent {
                Request::Ready(Some(notice)) => Some(notice.words(self.language)),
                Request::Failed(reason) => Some(self.tr(reason).to_owned()),
                _ => None,
            };
            if let Some(notice) = notice {
                flow.gap(4.);
                self.words(flow, &notice, 12., palette.bad, false);
            }
        }
        flow.gap(10.);
        self.link_test(view, device, key, flow, state, address);
        self.history(state, &device.id, flow);
    }

    /// Testing the way to a device, and what the test found.
    fn link_test(
        &mut self,
        view: &View,
        device: &Device,
        key: u64,
        flow: &mut Flow,
        state: &State,
        words: &view::AddressWords,
    ) {
        let palette = self.palette;
        let trying = device.link_test == Some(LinkTest::Trying);
        let test = self.tr("Test connection");
        let test_width = self.button_width(test).min(flow.w);
        let panel_width = (self.button_width(&words.title) + 32.).min(flow.w);
        let panel = state.panels.get(&device.id);
        let first = flow.take(BUTTON);
        let second = if self.form != view::Form::Wide && first.w >= test_width + 8. + panel_width {
            first.at(test_width + 8., 0., panel_width, BUTTON)
        } else {
            flow.gap(6.);
            let row = flow.take(BUTTON);
            if self.form == view::Form::Wide {
                row.at(0., 0., panel_width, BUTTON)
            } else {
                row
            }
        };
        if flow.draw {
            self.button(
                first.at(0., 0., test_width, BUTTON),
                test,
                Action::TestLink(key),
                !trying,
            );
            self.button(second, &words.title, target(Act::Toggle(key)), true);
            let mut turn = panel.map_or(0., |panel| {
                let progress = if view.settings.reduced_motion {
                    1.
                } else {
                    self.scene
                        .entrance(panel.changed, Duration::from_millis(140))
                };
                if panel.open { progress } else { 1. - progress }
            });
            turn = turn * 2. - 1.;
            let height = (16. * turn.abs()).max(1.);
            let arrow = second.at(7., (BUTTON - height) / 2., 16., height);
            let near = self.near(target(Act::Toggle(key)));
            icons::plain(
                self.scene,
                arrow,
                if turn > 0. {
                    "chevron-up"
                } else {
                    "chevron-down"
                },
                palette.muted,
                near,
            );
        }
        if let Some(panel) = panel.filter(|panel| panel.open) {
            flow.gap(10.);
            let field = flow.take(42.);
            if flow.draw {
                let active = matches!(&state.focus, Some(Focus::Address(id)) if id == &device.id);
                self.field(
                    field,
                    target(Act::Address(key)),
                    &mut panel.editor.borrow_mut(),
                    &words.placeholder,
                    active,
                );
            }
            if let Request::Failed(reason) = &panel.saved {
                flow.gap(8.);
                self.words(flow, self.tr(reason), 13., palette.bad, false);
            }
            for line in &words.explanation {
                flow.gap(8.);
                self.words(flow, line, 13., palette.muted, false);
            }
            flow.gap(8.);
            self.button_row(flow, &words.save, target(Act::Save(key)), true);
            if device.typed_address.is_some() {
                flow.gap(8.);
                self.button_row(flow, &words.clear, target(Act::Remove(key)), true);
            }
        }
        let Some(found) = device.link_test else {
            return;
        };
        let (title, advice, tone) =
            view::link_test_words_in(self.language, found, view.settings.network.allow_relay);
        flow.gap(6.);
        self.words(flow, &title, 14., palette.of_tone(tone), true);
        flow.gap(4.);
        self.words(flow, &advice, 13., palette.muted, false);
        if !trying {
            flow.gap(4.);
            self.button_row(flow, "Close", Action::CloseTest(key), true);
        }
    }

    /// The last things sent to and received from a device.
    fn history(&mut self, state: &State, peer: &str, flow: &mut Flow) {
        let Some(lines) = state.history.get(peer) else {
            return;
        };
        flow.gap(10.);
        self.words(flow, self.tr("HISTORY"), 11., self.palette.muted, false);
        for line in lines {
            flow.gap(10.);
            self.words(flow, line, 13., self.palette.muted, false);
        }
    }
}

/// What a press, a key or a wheel on this part of the window is addressed to, besides the ones [`super::Action`] names.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Act {
    Add,
    Connect,
    Code,
    Copy,
    Join,
    Scan,
    Stop,
    Answer(u64, Option<u8>),
    Nearby(u64),
    Status(u64),
    Approvals,
    Send(u64),
    Toggle(u64),
    Address(u64),
    Save(u64),
    Remove(u64),
}

enum Focus {
    Code,
    Address(String),
}

struct Panel {
    open: bool,
    changed: Instant,
    editor: RefCell<Editor>,
    saved: Request<()>,
}

#[derive(Default)]
pub(crate) struct State {
    platform: link::Platform,
    pair: Pairing,
    focus: Option<Focus>,
    panels: HashMap<String, Panel>,
    /// The history lines and the devices met by a code, made once per owner reading and language, not in every layout pass.
    history_language: Option<i18n::Shown>,
    history: HashMap<String, Vec<String>>,
    met: Vec<(String, Option<String>)>,
    sending: HashMap<String, Request<Option<SendNotice>>>,
    pairable: Vec<Stranger>,
    nearby: Request<()>,
    nearby_on: bool,
    seeking: Option<tokio::sync::watch::Sender<Seek>>,
    lease: Seek,
    open: bool,
    approvals: Viewport,
    pub(super) prompt: Option<Rect>,
    reduced: bool,
    slides: RefCell<HashMap<Act, GlideState>>,
}

impl State {
    pub(super) fn platform(&mut self, platform: &link::Platform) {
        self.platform = platform.clone();
    }

    pub(super) fn mounted(&mut self, _redraw: Redraw, link: Option<&Link>) {
        self.seeking = link.map(Seek::follow);
    }

    pub(super) fn refreshed(&mut self, view: &View, _link: Option<&Link>) {
        self.history_language = None;
        self.reduced = view.settings.reduced_motion;
        self.nearby_on = view.settings.nearby_send;
        if self.nearby_on {
            self.pairable = view.pairable();
        } else {
            self.pairable.clear();
            self.nearby = Request::Idle;
        }
        let remembered = |id: &str| view.devices.iter().position(|device| device.id == id);
        self.panels.retain(|id, _| remembered(id).is_some());
        self.sending.retain(|id, _| remembered(id).is_some());
        if let Some(Focus::Address(id)) = &self.focus
            && remembered(id).is_none()
        {
            self.focus = None;
        }
    }

    pub(super) fn page(&mut self, open: Page) {
        let lease = Seek::for_page(self.nearby_on, open);
        if lease != self.lease {
            self.lease = lease;
            if let Some(seeking) = &self.seeking {
                seeking.send_replace(lease);
            }
        }
        if self.open && open != Page::Peers {
            self.pair = Pairing::default();
            self.panels.clear();
            // A picker can return after the person has changed pages. The pending handoff still
            // belongs to its original peer, including a refusal that has not been shown yet.
            self.sending
                .retain(|_, sent| matches!(sent, Request::Waiting(_)));
            self.slides.get_mut().clear();
            self.nearby = Request::Idle;
            self.focus = None;
        }
        self.open = open == Page::Peers;
    }

    pub(super) fn settled(&mut self, cx: &mut Cx<'_>) -> bool {
        let mut changed = self.pair.update(cx) | self.nearby.update();
        for panel in self.panels.values_mut() {
            changed |= panel.saved.update();
        }
        for sent in self.sending.values_mut() {
            changed |= sent.update();
        }
        changed
    }

    fn can_send(&self, device: &Device) -> bool {
        device.presence.reachable()
            && !self.sending.iter().any(|(id, sent)| {
                matches!(sent, Request::Waiting(_))
                    && (self.platform.file_picker.is_some() || id == &device.id)
            })
    }

    pub(super) fn event(&mut self, act: Act, event: Event, cx: &mut Cx<'_>) -> bool {
        let Some(view) = cx.view else { return false };
        match (act, event) {
            (Act::Approvals, event) => return self.approvals.input(event),
            (Act::Answer(question, number), Event::Press) => {
                let Some(command) = pairing::answer(view, question, number) else {
                    return false;
                };
                cx.ask(command);
            }
            _ if *cx.page != Page::Peers => return false,
            (Act::Scan, Event::Drag(drag)) if self.pair.mode.takes_code() => {
                if self.pair.scanner_tap(drag) {
                    self.focus = None;
                    self.pair.press(Act::Scan, cx, &self.platform);
                }
            }
            (Act::Status(_), event)
            | (
                Act::Nearby(_),
                event @ (Event::Scroll(_) | Event::Swipe { .. } | Event::Hover { .. }),
            ) => {
                return self
                    .slides
                    .get_mut()
                    .get_mut(&act)
                    .is_some_and(|line| OverflowLine::changed(&event, line));
            }
            (Act::Nearby(index), Event::Press) if view.settings.nearby_send => {
                let mut matching = self
                    .pairable
                    .iter()
                    .filter(|peer| identity(&peer.id.0) == index);
                let Some(stranger) = matching.next() else {
                    return false;
                };
                if matching.next().is_some() {
                    return false;
                }
                if let Some(line) = self.slides.get_mut().get_mut(&act) {
                    OverflowLine::changed(&event, line);
                }
                let peer = stranger.id.clone();
                self.nearby.ask(cx, move |link| async move {
                    link.client()
                        .command(Command::PairNearby { peer })
                        .await
                        .map(|_| ())
                        .map_err(str::to_owned)
                });
            }
            (Act::Send(index), Event::Press) => {
                let Some(device) = known(view, index).filter(|device| self.can_send(device)) else {
                    return false;
                };
                let sent = owner::choose_and_send(
                    cx,
                    self.platform.file_picker.as_ref(),
                    PeerId(device.id.clone()),
                );
                self.sending.insert(device.id.clone(), sent);
            }
            (Act::Toggle(index), Event::Press) => {
                let Some(device) = known(view, index) else {
                    return false;
                };
                let panel = self
                    .panels
                    .entry(device.id.clone())
                    .or_insert_with(|| Panel {
                        open: false,
                        changed: Instant::now(),
                        editor: RefCell::new(Editor::new(
                            InputKind::Text,
                            device.typed_address.clone().unwrap_or_default(),
                        )),
                        saved: Request::Idle,
                    });
                panel.open = !panel.open;
                panel.changed = Instant::now();
                panel.saved = Request::Idle;
                self.focus = None;
            }
            (Act::Address(index), Event::Press) => {
                let Some(device) = known(view, index) else {
                    return false;
                };
                if !self.panels.get(&device.id).is_some_and(|panel| panel.open) {
                    return false;
                }
                self.focus = Some(Focus::Address(device.id.clone()));
            }
            (Act::Save(index) | Act::Remove(index), Event::Press)
            | (Act::Address(index), Event::Input(Input::Submit)) => {
                let Some(device) = known(view, index) else {
                    return false;
                };
                let Some(panel) = self.panels.get_mut(&device.id).filter(|panel| panel.open) else {
                    return false;
                };
                self.focus = None;
                let remove = matches!(act, Act::Remove(_));
                if remove {
                    panel.editor.get_mut().set("");
                }
                let typed = panel.editor.get_mut().text().trim();
                let address = (!typed.is_empty()).then(|| typed.to_owned());
                let peer = PeerId(device.id.clone());
                panel.saved.ask(cx, move |link| async move {
                    link.set_address(peer.clone(), address).await?;
                    if !remove {
                        link.send(Command::TestLink { peer });
                    }
                    Ok(())
                });
            }
            (
                Act::Address(_) | Act::Code,
                Event::Input(Input::Cancel | Input::Blur | Input::Dismiss),
            ) => self.focus = None,
            (Act::Address(_) | Act::Code, Event::Input(Input::Type)) => {}
            (Act::Code, Event::Press) if self.pair.mode.takes_code() => {
                self.focus = Some(Focus::Code)
            }
            (Act::Code, Event::Input(Input::Submit)) | (Act::Join, Event::Press)
                if self.pair.mode.takes_code() =>
            {
                self.focus = None;
                self.pair.join(cx);
            }
            (Act::Add | Act::Connect | Act::Copy | Act::Scan | Act::Stop, Event::Press) => {
                self.focus = None;
                return self.pair.press(act, cx, &self.platform);
            }
            _ => return false,
        }
        true
    }

    pub(super) fn editor(&mut self) -> Option<(Act, &mut Editor)> {
        match self.focus.as_ref()? {
            Focus::Code => Some((Act::Code, self.pair.editor.as_mut()?)),
            Focus::Address(id) => Some((
                Act::Address(identity(id)),
                self.panels.get_mut(id)?.editor.get_mut(),
            )),
        }
    }
}

#[cfg(test)]
pub(super) mod tests;
