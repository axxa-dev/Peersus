//! The invitation is taken here, never made here. The owner decides if it still works.
use super::super::{flow::Flow, icons};
use super::{
    Act, Action, CodeScan, Cx, Frame, PageArea, Platform, ReceiveJump, Replies, View, transfers,
    view,
};
use crate::native::scrollbar::Viewport;
use crate::{link, qr};
use std::time::{Duration, Instant};
use xen::{
    Align, Description, Drag, DragPhase, Editor, Element, Event, Input, InputKind, Rect, Role,
    Scroll,
};

/// A contact is measured in system logical pixels, the coordinates of a
/// captured Xen drag. Keep the original disc even if the page scrolls.
struct Contact {
    began: Duration,
    disc: Rect,
    touch: view::CircleTouch,
    last_y: f32,
}

pub(super) struct Receive {
    pub(super) shown: bool,
    pub(super) code: Editor,
    pub(super) active: bool,
    pub(super) here: transfers::Here,
    pub(super) items_changed: bool,
    items: Vec<view::Progress>,
    scroll: Viewport,
    joined: Replies<Result<(), String>>,
    owner_said: Option<String>,
    scan: CodeScan,
    disc: Rect,
    contact: Option<Contact>,
    pixels: u32,
    visible_since: Option<Instant>,
}

impl Default for Receive {
    fn default() -> Self {
        Self {
            shown: false,
            code: Editor::new(InputKind::Address, ""),
            active: false,
            here: transfers::Here::default(),
            items_changed: true,
            items: Vec::new(),
            scroll: Viewport::default(),
            joined: Replies::default(),
            owner_said: None,
            scan: CodeScan::default(),
            disc: Rect::default(),
            contact: None,
            pixels: 0,
            visible_since: None,
        }
    }
}

impl Receive {
    fn join(&mut self, invitation: String, cx: &Cx<'_>) {
        self.owner_said = None;
        let Some(link) = cx.link else {
            self.owner_said = Some(link::READ_ONLY.to_owned());
            return;
        };
        let done = self.joined.start(cx.redraw);
        let join = link.join(invitation);
        link.executor().spawn(async move { done(join.await) });
    }

    pub(super) fn settled(&mut self, cx: &Cx<'_>) -> bool {
        let mut changed = false;
        if let Some(result) = self.joined.take() {
            self.owner_said = result.err();
            changed = true;
        }
        if self.scan.active() {
            let before = (self.scan.looking(), self.scan.serial());
            if let Some(invitation) = self.scan.update() {
                self.join(invitation, cx);
            }
            changed |= (self.scan.looking(), self.scan.serial()) != before;
        }
        changed
    }

    fn scan_tap(&mut self, drag: Drag) -> bool {
        let point = drag.point;
        let local = |disc: Rect| (point.0 - disc.x, point.1 - disc.y);
        match drag.phase {
            DragPhase::Start => {
                let mut touch = view::CircleTouch::new(self.disc.w);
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
                    self.scroll.scroll(Scroll::Pixels(contact.last_y - point.1));
                }
                contact.last_y = point.1;
                if drag.phase == DragPhase::End {
                    let elapsed = drag.time.saturating_sub(contact.began);
                    let ms = u64::try_from(elapsed.as_millis()).unwrap_or(u64::MAX);
                    let act = contact.touch.up(
                        local(contact.disc),
                        point,
                        ms,
                        view::CircleDoes::ChooseFiles,
                    );
                    self.contact = None;
                    return act == view::CircleAct::Choose;
                }
            }
        }
        false
    }

    pub(super) fn event(
        &mut self,
        act: Act,
        event: Event,
        cx: &mut Cx<'_>,
        platform: Option<&Platform>,
    ) -> bool {
        let event = if let (Act::Scan, Event::Drag(drag)) = (act, event) {
            if !self.scan_tap(drag) {
                return true;
            }
            Event::Press
        } else {
            event
        };
        match (act, event) {
            (Act::Scroll, event) => return self.scroll.input(event),
            (Act::Here(row), event) => return self.here.event(row, event, cx),
            (Act::Code, Event::Press) => self.active = true,
            (
                Act::Code,
                Event::Input(
                    Input::Blur | Input::Cancel | Input::Dismiss | Input::Next | Input::Previous,
                ),
            ) => self.active = false,
            (Act::Code, Event::Input(Input::Type)) => return true,
            (Act::Code, Event::Input(Input::Submit)) | (Act::Join, Event::Press) => {
                // Leave an unrecognised value in place to be corrected. Nothing
                // other than an actual invitation is ever handed to the owner.
                let Some(invitation) = qr::invitation_to_join(self.code.text()) else {
                    return false;
                };
                self.code.set("");
                self.join(invitation, cx);
            }
            (Act::Scan, Event::Press) if !self.scan.active() => {
                let Some(camera) = platform.and_then(|p| p.camera.as_ref()) else {
                    return false;
                };
                self.scan.open(cx, Some(camera), self.pixels);
            }
            (Act::Stop, Event::Press) => self.scan.stop(),
            _ => return false,
        }
        true
    }
}

impl Frame<'_> {
    pub(super) fn receive_page(
        &mut self,
        view: &View,
        area: PageArea,
        page: &mut Receive,
        jump: &mut ReceiveJump,
        camera: bool,
    ) -> super::super::flow::PageRange {
        page.shown = true;
        if std::mem::take(&mut page.items_changed) {
            page.items = view::of_this_run(&view.transfers, &view.transfers_at_start);
        }
        let padding = self.form.page_vertical_padding();
        let mut list_top = None;
        let mut scroll = std::mem::take(&mut page.scroll);
        self.scrolled(
            area,
            &mut scroll,
            Action::Receive(Act::Scroll),
            |frame, flow| {
                frame.intro(flow, page, camera, view.settings.reduced_motion);
                flow.gap(frame.form.page_section_gap());
                frame.section(flow, "HAVE A CODE FROM ANOTHER DEVICE?");
                flow.gap(10.);
                frame.join_row(flow, page);
                if let Some(reason) = &page.owner_said {
                    flow.gap(8.);
                    frame.words(flow, frame.tr(reason), 14., frame.palette.bad, false);
                }
                if !page.items.is_empty() {
                    flow.gap(frame.form.page_section_gap());
                    if !flow.draw {
                        list_top = Some((flow.y - padding).max(0.));
                    }
                    frame.transfers_here(view, flow, &page.here, &page.items, |row| {
                        Action::Receive(Act::Here(row))
                    });
                }
            },
        );
        // Fit establishes the end of the document. An acceptance from a
        // notification or a panel takes this same path, exactly once.
        if *jump == ReceiveJump::ToList
            && area.viewport.h > 0.
            && let Some(top) = list_top
        {
            *jump = ReceiveJump::Nowhere;
            if scroll.scroll_to(top) {
                self.scene.request_frame_in(Duration::ZERO);
            }
        }
        page.scroll = scroll;
        (&page.scroll).into()
    }

    fn join_row(&mut self, flow: &mut Flow, page: &mut Receive) {
        let text = self.tr("Join");
        let wide = self.form == view::Form::Wide;
        let button = if wide {
            self.button_width(text)
        } else {
            self.button_width(text).max(92.)
        };
        let beside = self.form.page_puts_portal_beside_text() && flow.w >= button + 180.;
        let field = if wide { 34. } else { 46. };
        let row = flow.take(if beside { field } else { 100. });
        if !flow.draw {
            return;
        }
        let width = if beside {
            (row.w - button - 10.).min(520.)
        } else {
            row.w
        };
        self.field(
            row.at(0., 0., width, field),
            Action::Receive(Act::Code),
            &mut page.code,
            self.tr("Paste the code"),
            page.active,
        );
        let place = if beside {
            row.at(width + 10., 0., button, if wide { 30. } else { field })
        } else {
            row.band(56., 44.)
        };
        self.button(place, text, Action::Receive(Act::Join), true);
    }

    fn intro(&mut self, flow: &mut Flow, page: &mut Receive, camera: bool, reduced: bool) {
        let gap = self.form.page_section_gap();
        let wide = self.form == view::Form::Wide;
        let beside = self.desktop_split(flow.w)
            || (!wide && self.form.page_puts_portal_beside_text() && flow.w >= Self::BESIDE_PORTAL);
        let side = self.portal_extent(flow.w);
        let hero_width = if wide && beside {
            (flow.w - side).max(0.)
        } else if beside {
            flow.w - gap - side
        } else {
            flow.w
        };
        let mut hero = Flow {
            x: flow.x,
            y: 0.,
            w: hero_width,
            draw: false,
        };
        self.receive_hero(&mut hero, beside);
        let height = hero.y;
        let row = flow.take(if beside {
            height.max(side)
        } else {
            height + gap + side
        });
        if !flow.draw {
            return;
        }
        hero.y = if beside {
            row.y + (row.h - height) / 2.
        } else {
            row.y
        };
        hero.draw = true;
        self.receive_hero(&mut hero, beside);
        let portal = if beside {
            row.at(row.w - side, (row.h - side) / 2., side, side)
        } else {
            row.at((row.w - side) / 2., height + gap, side, side)
        };
        page.pixels = qr::disc_physical(
            side,
            f64::from(self.scene.system_scale * self.scene.ui_scale),
        )
        .round() as u32;
        if self.scene.visible(portal).h <= 0. {
            page.visible_since = None;
            return;
        }
        let age = if reduced {
            page.visible_since = None;
            None
        } else {
            let now = self.scene.now();
            Some(now.saturating_duration_since(*page.visible_since.get_or_insert(now)))
        };
        let disc = self.paint_portal(portal, self.palette.receive, age);
        let scale = self.scene.ui_scale;
        page.disc = Rect::new(
            disc.x * scale,
            disc.y * scale,
            disc.w * scale,
            disc.h * scale,
        );
        self.receiver_disc(disc, &page.scan, camera);
    }

    fn receive_hero(&mut self, flow: &mut Flow, beside: bool) {
        self.headline(
            flow,
            self.tr("Ready when"),
            self.tr("you are."),
            self.palette.receive,
        );
        flow.gap(if beside { 16. } else { 8. });
        self.words(flow, self.tr("Choose what you accept. Keep everything on your terms. Nothing arrives until you say so."), if beside {20.} else {15.}, self.palette.muted, false);
    }

    fn receiver_disc(&mut self, disc: Rect, scan: &CodeScan, camera: bool) {
        let ink = self.palette.portal_text;
        if !camera && self.form == view::Form::Wide {
            self.portal_invitation(
                disc,
                [
                    "READY TO RECEIVE",
                    "PASTE",
                    "THE CODE",
                    "from the other device",
                ]
                .map(|s| self.tr(s)),
                ink,
            );
            return;
        }
        let line = |frame: &mut Frame<'_>, offset: f32, english: &str, size: f32, bold: bool| {
            let words = frame.tr(english);
            let width = disc.w * 0.82;
            let label = frame
                .label(words, size, ink, bold)
                .shrink_to_fit(11.)
                .align(Align::Center);
            let h = (size * 1.4).max(18.);
            label.paint(
                frame.scene,
                disc.at(
                    (disc.w - width) / 2.,
                    disc.h / 2. + offset - h / 2.,
                    width,
                    h,
                ),
            );
        };
        let caption = |frame: &mut Frame<'_>, offset| {
            let band = disc
                .band(disc.h / 2. + offset - 9., 18.)
                .inset(disc.w * 0.09, 0.);
            frame.portal_caption(band, frame.tr("READY TO RECEIVE"), ink);
        };
        if !camera {
            caption(self, -68.);
            line(self, -26., "PASTE", Self::PORTAL_TITLE, true);
            line(self, 13., "THE CODE", Self::PORTAL_TITLE, true);
            line(self, 51., "from the other device", 14., false);
            line(self, 83., "NO CAMERA", 11., false);
            return;
        }
        match view::circle_for(scan.looking(), scan.has_picture()) {
            view::Circle::Camera => {
                scan.draw(self, disc, Action::Receive(Act::Stop));
            }
            view::Circle::Starting(line_text) => line(self, 0., line_text, 14., false),
            view::Circle::Words(headline, hint) => {
                caption(self, -46.);
                line(self, -3., headline, Self::PORTAL_TITLE, true);
                let hint = self.tr(hint);
                let width = disc.w * 0.8;
                let words = self.faces.regular.wrap(hint, 14., width);
                self.line(
                    disc.at((disc.w - width) / 2., disc.h / 2. + 24., width, 44.),
                    &words,
                    14.,
                    ink,
                    false,
                    Align::Center,
                );
                let target = Action::Receive(Act::Scan);
                if self.scene.feedback.focused == Some(target)
                    || self.scene.feedback.hovered == Some(target)
                {
                    icons::ring(
                        self.scene,
                        disc.inset(4., 4.),
                        disc.w / 2. - 4.,
                        self.palette.receive,
                    );
                }
                self.scene.describe(
                    Description::new(Role::Button, disc)
                        .target(target)
                        .name(self.tr("SCAN")),
                    |scene| scene.control(disc, target),
                );
            }
        }
    }
}
