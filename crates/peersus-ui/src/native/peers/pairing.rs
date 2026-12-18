//! Showing an invitation and taking one are mutually exclusive. Approval is separate: either
//! device can receive a question while the person is looking at any page of the window.
use super::{
    super::{
        flow::{BUTTON, Flow},
        icons, receive,
        room::Cx,
        send,
        shell::{Frame, ink},
    },
    Act, Focus, State,
    owner::Request,
    target,
};
use crate::{
    i18n, link, qr,
    view::{self, Approval, PairMode, View},
};
use peersus_app::runtime::Reply;
use peersus_core::model::Command;
use std::time::{Duration, Instant};
use xen::{
    Align, Description, Drag, DragPhase, Editor, Element, InputKind, ListState, Rect, Role, Scroll,
};

const PROMPT_GAP: f32 = 12.;
const BESIDE_PROMPT: f32 = 540.;

const LIFE: Duration = Duration::from_secs(view::CODE_LIFE_SECONDS);

struct Contact {
    began: Duration,
    disc: Rect,
    touch: view::Touch,
    last_y: f32,
}

#[derive(Default)]
pub(super) struct Pairing {
    pub(super) mode: PairMode,
    pub(super) editor: Option<Editor>,
    pub(super) invitation: Request<(String, Instant)>,
    joined: Request<()>,
    copied: Option<Result<(), &'static str>>,
    refused: bool,
    drawn: receive::Drawn,
    scan: receive::CodeScan,
    scan_side: u32,
    disc: Rect,
    contact: Option<Contact>,
    scroll: f32,
}

impl Pairing {
    /// A press belongs to the round part of the scanner only. A drag over that same area must
    /// keep scrolling the Peers page, even after it has left the circle.
    pub(super) fn scanner_tap(&mut self, drag: Drag) -> bool {
        let point = drag.point;
        let local = |disc: Rect| (point.0 - disc.x, point.1 - disc.y);
        match drag.phase {
            DragPhase::Start => {
                let mut touch = view::Touch::new(self.disc.w);
                touch.down(local(self.disc), point, 0);
                self.contact = Some(Contact {
                    began: drag.time,
                    disc: self.disc,
                    touch,
                    last_y: point.1,
                });
            }
            DragPhase::Cancel => self.contact = None,
            DragPhase::Move | DragPhase::End => {
                let Some(contact) = &mut self.contact else {
                    return false;
                };
                contact.touch.moved(point);
                if !contact.touch.is_down() {
                    self.scroll += contact.last_y - point.1;
                }
                contact.last_y = point.1;
                if drag.phase == DragPhase::End {
                    let elapsed =
                        u64::try_from(drag.time.saturating_sub(contact.began).as_millis())
                            .unwrap_or(u64::MAX);
                    let taken = contact.touch.up(local(contact.disc), point, elapsed);
                    self.contact = None;
                    return taken;
                }
            }
        }
        false
    }

    pub(super) fn apply_scroll(&mut self, scroll: &mut ListState) {
        if self.scroll != 0. {
            scroll.scroll(Scroll::Pixels(std::mem::take(&mut self.scroll)));
        }
    }

    pub(super) fn press(&mut self, act: Act, cx: &Cx<'_>, platform: &link::Platform) -> bool {
        match act {
            Act::Add => {
                let requested = matches!(self.invitation, Request::Waiting(_) | Request::Ready(_));
                let ask = self.mode.pair_asks_for_a_code(requested);
                self.mode = self.mode.after_pair();
                if ask {
                    self.scan.stop();
                    self.editor = None;
                    self.joined = Request::Idle;
                    self.refused = false;
                    self.invitation.ask(cx, |link| async move {
                        match link.client().command(Command::CreateInvitation {}).await {
                            Ok(Reply::Invitation(code)) => Ok((code, Instant::now())),
                            Ok(_) => Err("The owner answered with something else.".to_owned()),
                            Err(reason) => Err(reason.to_owned()),
                        }
                    });
                }
            }
            Act::Connect => {
                let mode = self.mode.after_connect();
                *self = Self {
                    mode,
                    ..Self::default()
                };
            }
            Act::Copy if self.mode.shows_code() => self.copy(cx),
            Act::Scan if self.mode.takes_code() => {
                self.scan.open(cx, platform.camera.as_ref(), self.scan_side)
            }
            Act::Stop if self.scan.active() => self.scan.stop(),
            _ => return false,
        }
        true
    }

    pub(super) fn expire(&mut self, now: Instant) {
        if matches!(&self.invitation, Request::Ready((_, made)) if now.saturating_duration_since(*made) >= LIFE)
        {
            self.invitation = Request::Idle;
            self.copied = None;
            self.drawn = receive::Drawn::default();
        }
    }

    /// Only the person's explicit Copy may put the displayed invitation on the clipboard.
    fn copy(&mut self, cx: &Cx<'_>) {
        self.expire(Instant::now());
        let Request::Ready((code, _)) = &self.invitation else {
            return;
        };
        self.copied = Some(
            if let Some(reason) = cx.link.and_then(link::Link::external_input_error) {
                Err(reason)
            } else if xen::clipboard::write(code) {
                Ok(())
            } else {
                Err("Could not write to the clipboard")
            },
        );
    }

    pub(super) fn join(&mut self, cx: &Cx<'_>) {
        let Some(editor) = &mut self.editor else {
            return;
        };
        let Some(code) = qr::invitation_to_join(editor.text()) else {
            self.refused = true;
            return;
        };
        editor.set("");
        self.connect(cx, code);
    }

    fn connect(&mut self, cx: &Cx<'_>, code: String) {
        self.refused = false;
        self.scan.stop();
        self.joined
            .ask(cx, |link| async move { link.join(code).await });
    }

    pub(super) fn update(&mut self, cx: &Cx<'_>) -> bool {
        let changed = self.invitation.update() | self.joined.update();
        if self.mode.takes_code()
            && let Some(code) = self.scan.update()
        {
            self.connect(cx, code);
            return true;
        }
        changed
    }
}

/// A new question in the same place must never take the release of a finger pressed on its
/// predecessor. The time left changes each second and is not part of this identity.
pub(super) fn key(approval: &Approval) -> u64 {
    super::identity((&approval.request, &approval.name, approval.options))
}

/// The owner has already rotated one side's choices. Never send a position or reorder a choice.
pub(super) fn answer(view: &View, identity: u64, number: Option<u8>) -> Option<Command> {
    let mut matching = view
        .approvals
        .iter()
        .filter(|question| !question.answered && key(question) == identity);
    let question = matching.next()?;
    if matching.next().is_some() {
        return None;
    }
    let request = question.request.clone();
    Some(match number {
        Some(number) if question.options.contains(&number) => {
            Command::ChoosePairing { request, number }
        }
        Some(_) => return None,
        None => Command::RejectPairing { request },
    })
}

impl Frame<'_> {
    pub(super) fn pairing(&mut self, flow: &mut Flow, state: &mut State, reduced: bool) {
        let palette = self.palette;
        let half = (flow.w - 12.) / 2.;
        let needs = |words| self.width(self.tr(words), 17., true) + 52.;
        if self.form == view::Form::Wide || half >= needs("Add device").max(needs("Connect")) {
            let row = flow.take(48.);
            let mut cell = Flow {
                x: row.x,
                y: row.y,
                w: half,
                draw: flow.draw,
            };
            self.solid(&mut cell, "Add device", palette.send, target(Act::Add));
            cell.x += half + 12.;
            cell.y = row.y;
            self.solid(&mut cell, "Connect", palette.receive, target(Act::Connect));
        } else {
            self.solid(flow, "Add device", palette.send, target(Act::Add));
            flow.gap(8.);
            self.solid(flow, "Connect", palette.receive, target(Act::Connect));
        }
        for text in [view::PAIR_EXPLAINS, view::PAIR_WARNS] {
            flow.gap(12.);
            self.section(flow, text);
        }
        let pair = &mut state.pair;
        if let Request::Failed(reason) = &pair.invitation {
            flow.gap(12.);
            self.words(flow, self.tr(reason), 14., palette.bad, false);
        }
        if pair.mode.shows_code() {
            self.invitation(flow, pair, reduced);
        } else if pair.mode.takes_code() {
            flow.gap(12.);
            self.section(flow, "CONNECT TO THE OTHER DEVICE");
            if state.platform.camera.is_some() {
                self.scanner(flow, pair);
            }
            flow.gap(12.);
            self.section(flow, "OR PASTE THE CODE FROM THE OTHER DEVICE");
            flow.gap(10.);
            let join = self.tr("Join");
            let width = self.button_width(join);
            let mut field = flow.take(42.);
            let button = if self.form.page_puts_portal_beside_text() && field.w > width + 160. {
                field.w = (field.w - width - 10.).min(520.);
                field.at(field.w + 10., (field.h - BUTTON) / 2., width, BUTTON)
            } else {
                flow.gap(8.);
                flow.take(BUTTON)
            };
            if flow.draw {
                let editor = pair
                    .editor
                    .get_or_insert_with(|| Editor::new(InputKind::Address, ""));
                self.field(
                    field,
                    target(Act::Code),
                    editor,
                    self.tr("Paste the code"),
                    matches!(state.focus, Some(Focus::Code)),
                );
                self.button(button, join, target(Act::Join), true);
            }
            if pair.refused {
                flow.gap(10.);
                self.words(
                    flow,
                    self.tr("That is not a code from another device."),
                    14.,
                    palette.muted,
                    false,
                );
            }
            if let Request::Failed(reason) = &pair.joined {
                flow.gap(10.);
                self.words(flow, self.tr(reason), 14., palette.bad, false);
            }
        }
    }

    fn invitation(&mut self, flow: &mut Flow, pair: &mut Pairing, reduced: bool) {
        let Request::Ready((code, made)) = &pair.invitation else {
            return;
        };
        let scale = f64::from(self.scene.system_scale * self.scene.ui_scale);
        let side = self.portal_extent(flow.w);
        let age = self.scene.now().saturating_duration_since(*made);
        let remaining = LIFE.saturating_sub(age);
        if flow.draw {
            self.scene.request_frame_in(remaining);
        }
        if let Some(picture) = pair.drawn.of(code, qr::disc_physical(side, scale)) {
            flow.gap(12.);
            let row = flow.take(side);
            let rect = row.at((row.w - side) / 2., 0., side, side);
            if flow.draw && self.scene.visible(rect).h > 0. {
                let accent = self.palette.send;
                let disc = self.paint_portal(rect, accent, None);
                let left = if reduced {
                    1.
                } else {
                    remaining.as_secs_f32() / LIFE.as_secs_f32()
                };
                self.portal_fuse(rect, accent, left, send::spark_frame(age, reduced));
                if !reduced {
                    self.scene.request_frame_in(Duration::from_millis(33));
                }
                self.scene.describe(
                    Description::new(Role::Image, disc).name(self.tr("Invitation code")),
                    |scene| picture.paint(scene, disc),
                );
            }
        }
        flow.gap(12.);
        self.section(flow, "OR PASTE THIS CODE ON THE OTHER DEVICE");
        flow.gap(12.);
        self.card(flow, |frame, body| {
            frame.words(body, code, 11., frame.palette.text, false);
            body.gap(8.);
            frame.button_row(body, "Copy", target(Act::Copy), true);
            if let Some(result) = pair.copied {
                let (words, colour) = match result {
                    Ok(()) => (frame.tr("Text copied."), frame.palette.good),
                    Err(reason) => (frame.tr(reason), frame.palette.bad),
                };
                body.gap(6.);
                frame.words(body, words, 13., colour, false);
            }
        });
    }

    fn scanner(&mut self, flow: &mut Flow, pair: &mut Pairing) {
        let side = self.portal_extent(flow.w);
        flow.gap(10.);
        let row = flow.take(side);
        if !flow.draw {
            return;
        }
        let rect = row.at((row.w - side) / 2., 0., side, side);
        pair.scan_side = qr::disc_physical(
            side,
            f64::from(self.scene.system_scale * self.scene.ui_scale),
        )
        .round() as u32;
        let disc = self.paint_portal(rect, self.palette.receive, None);
        pair.disc = disc;
        let text = self.palette.portal_text;
        match view::circle_for(pair.scan.looking(), pair.scan.has_picture()) {
            view::Circle::Camera => {
                pair.scan.draw(self, disc, target(Act::Stop));
            }
            view::Circle::Starting(line) => {
                self.line(disc, self.tr(line), 14., text, false, Align::Center)
            }
            view::Circle::Words(headline, line) => {
                let action = target(Act::Scan);
                let label = self.tr(headline);
                self.scene.describe(
                    Description::new(Role::Button, disc)
                        .name(label)
                        .target(action),
                    |scene| scene.control(disc, action),
                );
                self.portal_caption(disc.band(disc.h / 2. - 50., 18.), self.tr("CONNECT"), text);
                self.line(
                    disc.band(disc.h / 2. - 28., 44.),
                    label,
                    Self::PORTAL_TITLE,
                    text,
                    true,
                    Align::Center,
                );
                let line = self.faces.regular.wrap(self.tr(line), 14., disc.w * 0.77);
                let area = disc.inset(disc.w * 0.115, 0.);
                self.line(
                    area.band(area.h / 2. + 16., 40.),
                    &line,
                    14.,
                    text,
                    false,
                    Align::Center,
                );
            }
        }
    }

    /// Keep a pairing prompt clear of the invitation and the device controls that led to it.
    /// A wide page can stand beside the prompt. A narrow page starts below it.
    pub(super) fn below_questions(&self, view: &View, page: Rect, stack: Option<Rect>) -> Rect {
        let Some(stack) = stack else {
            return page;
        };
        let width = stack.x - page.x - PROMPT_GAP;
        if width >= BESIDE_PROMPT {
            return Rect::new(page.x, page.y, width, page.h);
        }
        if self
            .form
            .window_bar(view.settings.desktop_bar_position)
            .opens_up()
        {
            page.band(0., (stack.y - page.y - PROMPT_GAP).max(0.))
        } else {
            let start = (stack.y + stack.h + PROMPT_GAP - page.y).max(0.);
            page.band(start, (page.h - start).max(0.))
        }
    }

    pub(in crate::native) fn question_stack(&mut self, view: &View, body: Rect) -> Option<Rect> {
        if view.approvals.is_empty() {
            return None;
        }
        let bar = self.form.window_bar(view.settings.desktop_bar_position);
        let (top, bottom) = view::KeptList::clearance(bar, !view.kept.is_empty());
        let width = (body.w - 2. * PROMPT_GAP).min(380.);
        let room = body.h - top - bottom - 2. * PROMPT_GAP;
        if width <= 0. || room <= 0. {
            return None;
        }
        let mut measured = Flow {
            x: 0.,
            y: 0.,
            w: width,
            draw: false,
        };
        self.questions(&mut measured, &view.approvals);
        let limited = body.w - width - 2. * PROMPT_GAP < BESIDE_PROMPT
            || view::incoming_offer(&view.transfers).is_some();
        let height = measured.y.min(if limited { room * 0.5 } else { room });
        let y = if bar.opens_up() {
            body.h - bottom - PROMPT_GAP - height
        } else {
            top + PROMPT_GAP
        };
        Some(body.at(body.w - width - PROMPT_GAP, y, width, height))
    }

    pub(in crate::native) fn peers_over(&mut self, view: &View, state: &mut State) {
        let Some(rect) = state.prompt else {
            state.approvals = Default::default();
            return;
        };
        self.scene.inert(rect, |_| {});
        self.floating_stack(
            rect,
            &mut state.approvals,
            target(Act::Approvals),
            |frame, flow| frame.questions(flow, &view.approvals),
        );
    }

    fn questions(&mut self, flow: &mut Flow, questions: &[Approval]) {
        for (index, question) in questions.iter().enumerate() {
            if index > 0 {
                flow.gap(8.);
            }
            let name = i18n::format(
                self.language,
                "{name} wants to pair",
                &[("name", &question.name)],
            );
            let message = self.tr(if question.answered {
                "ANSWERED, WAITING FOR THE OTHER DEVICE"
            } else {
                "PICK THE SAME NUMBER ON BOTH DEVICES"
            });
            let message = format!("{message} · {}s", question.seconds_left);
            let top = flow.y;
            self.notice_card(flow, |frame, body| {
                frame.words(body, &name, 20., frame.palette.text, true);
                body.gap(10.);
                frame.words(body, &message, 11., frame.palette.muted, false);
                if question.answered {
                    return;
                }
                body.gap(12.);
                let refuse = frame.tr("Refuse");
                let width = frame.button_width(refuse);
                let beside = body.w >= 3. * 54. + 3. * 8. + width;
                let row = body.take(44.);
                let end = if beside {
                    row.at(row.w - width, 0., width, row.h)
                } else {
                    body.gap(8.);
                    body.take(BUTTON)
                };
                if !body.draw {
                    return;
                }
                let space = if beside { row.w - width - 8. } else { row.w };
                let identity = key(question);
                let size = (space - 16.) / 3.;
                for (place, number) in question.options.iter().copied().enumerate() {
                    let rect = row.at(place as f32 * (size + 8.), 0., size, row.h);
                    let label = number.to_string();
                    let action = target(Act::Answer(identity, Some(number)));
                    let fill = if frame.scene.feedback.hovered == Some(action) {
                        frame.palette.receive
                    } else {
                        frame.palette.send
                    };
                    frame.scene.describe(
                        Description::new(Role::Button, rect)
                            .name(&label)
                            .target(action),
                        |scene| {
                            scene.quad(rect, 9., ink(fill));
                            scene.control(rect, action);
                        },
                    );
                    frame.line(
                        rect,
                        &label,
                        24.,
                        crate::glyph::ink_on(fill),
                        true,
                        Align::Center,
                    );
                }
                frame.button(end, refuse, target(Act::Answer(identity, None)), true);
            });
            if flow.draw {
                let rect = Rect::new(flow.x, top, flow.w, flow.y - top);
                self.scene
                    .describe(Description::new(Role::Group, rect).name(&name), |scene| {
                        icons::ring(scene, rect, 12., self.palette.receive)
                    });
            }
        }
    }
}
