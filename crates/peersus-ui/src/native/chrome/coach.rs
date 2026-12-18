//! The coach follows the bounds of real controls after layout, never an assumed page position.
use super::{
    Action, Control, Duration, Event, Frame, Practice, Step, action, i18n, locked, sandbox, send,
    sim, view,
};
use crate::native::{
    flow::Flow,
    icons,
    shell::{ink, outer_shadow},
};
use xen::{Align, Description, Element, Rect, Render, Role, Scroll};
use xen_kit::{PopupPlacement, PopupSide};

/// The bundled postcard uses one solid ink per outline. Keep its original colours:
/// treating the entire SVG as an icon would leave only a solid square.
fn postcard(frame: &mut Frame<'_>, area: Rect) {
    thread_local! {
        static LAYERS: Vec<(xen::Shape, u32)> = {
            let source = include_str!("../../../assets/vacation.svg");
            let (root, shapes) = source.split_once('>').unwrap_or_default();
            shapes.split_inclusive("/>").filter_map(|element| {
                let hex = element.split_once('#')?.1.get(..6)?;
                let ink = u32::from_str_radix(hex, 16).ok()?;
                let svg = format!("{root}>{element}</svg>");
                Some((xen_vector::shape(svg.as_bytes()).ok()?, ink))
            }).collect()
        };
    }
    LAYERS.with(|layers| {
        for (layer, ink) in layers {
            frame.scene.shape(area, layer, *ink);
        }
    });
}

impl Practice {
    fn target(&self, frame: &Frame<'_>) -> Option<Rect> {
        let step = self.step;
        let scene = &frame.scene;
        // A whole group can be chosen from: leave every visible choice in the opening.
        if matches!(step, Step::SavedPeer | Step::SwitchChoice) {
            return scene
                .described()
                .iter()
                .filter(|r| {
                    !r.blocked
                        && matches!(
                            (step, r.target),
                            (Step::SavedPeer, Some(Action::Send(send::Act::Device(_))))
                                | (Step::SwitchChoice, Some(Action::Choose(_)))
                        )
                })
                .map(|r| r.bounds)
                .reduce(|a, b| {
                    let (x, y) = (a.x.min(b.x), a.y.min(b.y));
                    Rect::new(
                        x,
                        y,
                        (a.x + a.w).max(b.x + b.w) - x,
                        (a.y + a.h).max(b.y + b.h) - y,
                    )
                });
        }
        let found = scene.described().iter().find(|r| {
            if r.blocked {
                return false;
            }
            match step {
                Step::ChooseFile | Step::MakeCode | Step::HoldCircle => {
                    r.target == Some(Action::Send(send::Act::Portal))
                }
                Step::Switcher => r.target == Some(Action::Chooser),
                Step::AddPeer => r.role == Role::Button && scene.name(r) == frame.tr("Add device"),
                Step::Offer => r.role == Role::Button && scene.name(r) == frame.tr("Accept"),
                Step::Transfers => r.role == Role::Button && scene.name(r) == frame.tr("Cancel"),
                Step::PairNumber => {
                    r.role == Role::Group
                        && r.target.is_none()
                        && self.round.is_some()
                        && self
                            .page
                            .view
                            .as_ref()
                            .and_then(|v| v.approvals.first())
                            .is_some_and(|approval| scene.name(r).contains(&approval.name))
                }
                _ => step
                    .next_place()
                    .is_some_and(|page| r.target == Some(Action::Open(page))),
            }
        })?;
        if matches!(step, Step::Offer | Step::Transfers) {
            if let Some(group) = found.parent.and_then(|id| scene.described().get(id))
                && group.bounds.h <= frame.bounds.h * 0.52
            {
                return Some(group.bounds);
            }
            let r = found.bounds;
            return Some(
                Rect::new(
                    frame.bounds.x + 10.,
                    r.y - 38.,
                    frame.bounds.w - 20.,
                    r.h + 54.,
                )
                .intersect(frame.bounds),
            );
        }
        Some(found.bounds)
    }
    fn reveal(&mut self, frame: &mut Frame<'_>, room: Rect, target: Option<Rect>) {
        // A clipped device card can be a single pixel high. The device group is the
        // final section, so reveal the whole group, not just that first visible pixel.
        if self.attempts == 0 && self.step == Step::SavedPeer {
            self.attempts += 1;
            if self
                .page
                .event(Action::Send(send::Act::Scroll), Event::Scroll(Scroll::End))
            {
                frame.scene.request_frame_in(Duration::ZERO);
            }
            return;
        }
        let Some(scroll) = frame
            .scene
            .scroll_target(room.x + room.w * 0.5, room.y + room.h * 0.5)
        else {
            return;
        };
        if self.attempts >= 16 {
            return;
        }
        let by = match target {
            Some(r) if r.y < room.y + 8. => r.y - room.y - 12.,
            Some(r) if r.y + r.h > room.y + room.h - 8. && r.h < room.h - 24. => {
                r.y + r.h - room.y - room.h + 12.
            }
            Some(_) => return,
            None if matches!(
                self.step,
                Step::HoldCircle | Step::MakeCode | Step::ChooseFile
            ) =>
            {
                -room.h * 0.45
            }
            None => room.h * 0.45,
        };
        if self.page.event(scroll, Event::Scroll(Scroll::Pixels(by))) {
            self.attempts += 1;
            frame.scene.request_frame_in(Duration::ZERO);
        }
    }
    pub(super) fn coach(&mut self, frame: &mut Frame<'_>, dock: view::WindowBar, held: bool) {
        let bounds = frame.bounds;
        let p = frame.palette;
        let compact = frame.form == view::Form::Compact;
        let (top, bottom) = dock.clearance();
        let mut room = bounds.band(
            top,
            (bounds.h
                - top
                - bottom
                - if compact {
                    super::super::bar::MOBILE
                } else {
                    0.
                })
            .max(0.),
        );
        let mut target = self.target(frame);
        if matches!(
            self.step,
            Step::ChooseFile
                | Step::MakeCode
                | Step::HoldCircle
                | Step::SavedPeer
                | Step::Transfers
                | Step::AddPeer
        ) {
            self.reveal(frame, room, target);
        }
        // On a sideways phone the circle can be taller than the viewport. Put the
        // instructions beside it, in the space between the navigation and the circle.
        if frame.form.places_are_at_the_side()
            && let Some(r) = target
        {
            let left = bounds.x + super::super::bar::SIDE;
            if r.h > room.h / 2. && r.x - left >= 280. {
                room.x = left;
                room.w = r.x - left - 12.;
            }
        }
        let count = i18n::format(
            frame.language,
            "Step {number} of {total}",
            &[("number", &self.step.number().to_string()), ("total", "9")],
        );
        let width = (room.w - 24.).clamp(100., 450.);
        let stacked = width < 390. || frame.scene.text_scale > 1.15;
        let h = if stacked { 88. } else { 52. };
        let mut bar = bounds.at(
            room.x - bounds.x + room.w - width - 12.,
            if self.step.covers_page() {
                12.
            } else {
                top + 8.
            },
            width,
            h,
        );
        if frame.form == view::Form::Wide
            && matches!(
                self.step,
                Step::ShowCode | Step::ScanCode | Step::Sending | Step::Offer | Step::Receiving
            )
        {
            bar.x = bounds.x + 12.;
        }
        if compact && self.step == Step::SavedPeer && target.is_some_and(|r| r.h > room.h * 0.6) {
            bar.y = bounds.y + 8.;
        }
        if self.step.page() == Some(crate::Page::Extensions) && compact {
            bar.y = room.y + room.h * 0.52;
        }
        if target.is_some_and(|t| t.intersect(bar).h > 0. && t.intersect(bar).w > 0.) {
            bar.y = room.y + room.h - h - 8.;
        }
        if self.step.covers_page() {
            frame.scene.modal(|_| {});
            let area = bounds.band(h + 30., bounds.h - h - 44.);
            self.modal(frame, area, held);
        } else {
            if matches!(
                self.step,
                Step::SentDirect | Step::SentByCode | Step::Switched
            ) {
                target = Some(bar.at(width - 146., bar.h + 6., 146., 34.));
            }
            if let Some(r) = target {
                let hole = r.at(-5., -5., r.w + 10., r.h + 10.).intersect(bounds);
                for part in [
                    bounds.band(0., hole.y - bounds.y),
                    Rect::new(bounds.x, hole.y, hole.x - bounds.x, hole.h),
                    Rect::new(
                        hole.x + hole.w,
                        hole.y,
                        bounds.x + bounds.w - hole.x - hole.w,
                        hole.h,
                    ),
                    bounds.band(
                        hole.y + hole.h - bounds.y,
                        bounds.y + bounds.h - hole.y - hole.h,
                    ),
                ] {
                    frame.scene.veil(part, 0., 0, 0.50);
                }
                icons::ring(frame.scene, hole, 12., p.send);
                if matches!(
                    self.step,
                    Step::SentDirect | Step::SentByCode | Step::Switched
                ) {
                    frame.button(r, frame.tr("Continue"), action(Control::Continue), true);
                }
            }
            if self.step == Step::ScanCode {
                self.scan(frame, room);
            }
            if let Some(note) = self.note.as_deref() {
                let mut area = room.inset(12., 8.);
                if bar.y < room.y + room.h * 0.5 {
                    let start = bar.y + bar.h + 8. - area.y;
                    area = area.band(start, (area.h - start).max(0.));
                } else {
                    area.h = (bar.y - 8. - area.y).max(0.);
                }
                self.spot(frame, area, target, note);
            }
        }
        frame
            .scene
            .describe(Description::new(Role::Group, bar).name(&count), |_| {});
        frame.scene.quad(bar, 12., ink(p.raised));
        frame.scene.inert(bar, |_| {});
        let line = bar.inset(8., 6.);
        let text_w = if stacked { line.w } else { line.w - 220. };
        frame.mono(
            line.at(0., 0., text_w, 18.),
            &count,
            11.,
            p.text,
            Align::Start,
        );
        frame.mono(
            line.at(0., 18., text_w, 18.),
            frame.tr("Practice · nothing is sent"),
            10.,
            p.muted,
            Align::Start,
        );
        let buttons = line.at(
            (line.w - 214.).max(0.),
            if stacked { 40. } else { 4. },
            214_f32.min(line.w),
            32.,
        );
        let skip = frame.tr("Skip tutorial");
        let back = frame.tr("Back");
        let w = frame.button_width(back).min(buttons.w * 0.4);
        frame.button(
            buttons.at(0., 0., w, 32.),
            back,
            action(Control::Back),
            locked(&self.running).tour.can_go_back() && self.saving.is_none(),
        );
        frame.button(
            buttons.at(w + 6., 0., buttons.w - w - 6., 32.),
            skip,
            action(Control::Skip),
            self.saving.is_none(),
        );
        if let Some(error) = self.error {
            frame.line(
                bar.band(h + 4., 24.),
                frame.tr(error),
                13.,
                p.bad,
                false,
                Align::Center,
            );
        }
    }

    fn modal(&mut self, frame: &mut Frame<'_>, area: Rect, held: bool) {
        let p = frame.palette;
        let w = (area.w - 24.).clamp(100., 450.);
        let mut scroll = std::mem::take(&mut self.scroll);
        let mut content = |frame: &mut Frame<'_>, flow: &mut Flow| {
            let step = self.step;
            let title = match step {
                Step::Intro => "Make files fly.",
                Step::Name => "Name this device",
                Step::SamplePicker => "Choose the example file",
                _ => "You’re all set.",
            };
            let words = match step {
                Step::Intro => {
                    "Send between your devices, directly, without an account or a cloud folder."
                }
                Step::Name => {
                    "Your other devices will list it by this name, so pick one you will recognise."
                }
                Step::SamplePicker => "Choose the bundled postcard. It stays on this device.",
                _ => "You can show the tutorial again in Settings › About.",
            };
            if step == Step::Intro {
                let box_ = flow.take(110.);
                if flow.draw
                    && frame.scene.visible(box_).h > 0.
                    && let Some(mark) = crate::native::mark(crate::icon::for_light(p.raised))
                {
                    let duration = Duration::from_millis(view::Popup::DURATION_MS);
                    let rise = if self.reduced {
                        1.
                    } else {
                        frame.scene.entrance(self.entered, duration)
                    };
                    let center = (box_.x + box_.w / 2., box_.y + box_.h / 2.);
                    let tile = Rect::new(center.0 - 52., center.1 - 52., 104., 104.);
                    frame.scene.scale_about(center, 0.55 + 0.45 * rise, |s| {
                        s.opacity(0.12 + 0.88 * rise, |s| {
                            s.shadow(tile, 30., outer_shadow(0., 14., 0., ink(p.send), 130));
                            s.shadow(tile, 30., outer_shadow(0., 32., 5., ink(p.receive), 115));
                            s.quad(tile, 30., ink(p.raised));
                            (&mark).paint(s, tile.inset(13., 13.));
                        });
                    });
                }
            }
            frame.words(flow, frame.tr(title), 28., p.text, true);
            flow.gap(12.);
            frame.words(flow, frame.tr(words), 15., p.muted, false);
            flow.gap(16.);
            if step == Step::Done && held {
                frame.words(flow,frame.tr("Swipe inward from the edge to go back one step, here and in Settings. You can try it now."),15.,p.muted,false);
                flow.gap(10.);
            }
            if step == Step::Name {
                let field = flow.take((40. * frame.scene.text_scale).max(44.));
                if flow.draw {
                    frame.field(
                        field,
                        action(Control::Name),
                        &mut self.name,
                        frame.tr("Device name"),
                        self.editing,
                    );
                }
                flow.gap(12.);
            }
            let (button, title) = match step {
                Step::Intro => (Control::Start, "Start"),
                Step::Name => (Control::Submit, "Show the tutorial"),
                Step::SamplePicker => (Control::Sample, sandbox::FILE),
                _ => (Control::Finish, "Done"),
            };
            let row = flow.take(42.);
            if flow.draw {
                frame.button(row, frame.tr(title), action(button), self.saving.is_none());
                if button == Control::Sample {
                    postcard(frame, row.at(10., 4., 34., 34.));
                }
            }
            if step == Step::Name {
                flow.gap(8.);
                let row = flow.take(38.);
                if flow.draw {
                    frame.button(
                        row,
                        frame.tr("Skip"),
                        action(Control::Skip),
                        self.saving.is_none(),
                    );
                }
                if let Some(note) = &self.note {
                    flow.gap(10.);
                    frame.words(flow, note, 13., p.muted, false);
                }
            }
        };
        let mut measured = Flow {
            x: 0.,
            w: w - 36.,
            y: 18.,
            draw: false,
        };
        content(frame, &mut measured);
        let h = (measured.y + 18.).min(area.h);
        let panel = area.at((area.w - w) / 2., (area.h - h) / 2., w, h);
        frame.scene.quad(panel, 16., ink(p.surface));
        icons::ring(frame.scene, panel, 16., p.border);
        frame.scene.describe(
            Description::new(Role::Dialog, panel).name(frame.tr("Tutorial")),
            |_| {},
        );
        frame.clip_rounded(panel, 16., |frame| {
            frame.scrolled_by(
                panel,
                (18., 18.),
                &mut scroll,
                action(Control::Scroll),
                &mut content,
            );
        });
        self.scroll = scroll;
        if self.step == Step::Done && held {
            self.back_hint(frame);
        }
    }
    fn back_hint(&self, frame: &mut Frame<'_>) {
        let elapsed = frame
            .scene
            .now()
            .saturating_duration_since(self.entered)
            .as_millis() as u64;
        let times = view::HintTimes::NORMAL;
        let hint = if self.reduced {
            if elapsed >= times.still_ms {
                return;
            }
            frame
                .scene
                .request_frame_in(Duration::from_millis(times.still_ms - elapsed));
            view::BackHint::still()
        } else {
            let total = times.come_ms + times.hold_ms + times.go_ms;
            if elapsed >= total {
                return;
            }
            frame.scene.request_frame_in(Duration::from_millis(16));
            view::BackHint::at(
                (elapsed as f32 / times.come_ms as f32)
                    .min((total - elapsed) as f32 / times.go_ms as f32),
            )
        };
        let size = view::BackHint::SIZE;
        let r = frame
            .bounds
            .at(hint.left, (frame.bounds.h - size) / 2., size, size);
        frame.back_hint(r, hint.opacity);
    }
    fn scan(&self, frame: &mut Frame<'_>, area: Rect) {
        let p = frame.palette;
        let progress = if self.reduced {
            1.
        } else {
            (frame
                .scene
                .now()
                .saturating_duration_since(self.entered)
                .as_secs_f32()
                / 3.8)
                .min(1.)
        };
        let panel = area.at(12., (area.h - 194.).max(0.), (area.w - 24.).min(240.), 180.);
        frame.scene.quad(panel, 16., ink(p.surface));
        icons::ring(frame.scene, panel, 16., p.receive);
        frame.mono(
            panel.band(6., 22.),
            frame.tr(if progress >= 0.82 {
                "Code read"
            } else {
                "RECEIVE › SCAN"
            }),
            12.,
            p.text,
            Align::Center,
        );
        let viewport = panel.at((panel.w - 128.) / 2., 34., 128., 128.);
        let entry = view::Popup::at((progress - 0.16) / 0.5).opacity;
        frame.scene.clip(viewport, |s| {
            if let Some(code) = &self.code {
                code.paint(s, viewport.at((1. - entry) * 140., 0., 128., 128.));
            }
            if progress < 1. {
                let beam = 1. - (2. * (progress * 3.2).fract() - 1.).abs();
                s.quad(viewport.band(beam * 124., 3.), 1., ink(p.receive));
                s.request_frame_in(Duration::from_millis(16));
            }
        });
    }
    fn spot(&self, frame: &mut Frame<'_>, room: Rect, target: Option<Rect>, note: &str) {
        let p = frame.palette;
        let w = room.w.min(380.);
        let round = if self.step == Step::PairNumber {
            self.round.as_ref()
        } else {
            None
        };
        let write = |frame: &mut Frame<'_>, flow: &mut Flow, size: f32| {
            if let Some(round) = &round {
                if let Some(wrong) = round.wrong {
                    let text = match wrong {
                        sim::Wrong::Refused => frame
                            .tr("In practice the pairing starts again, with new numbers.")
                            .to_owned(),
                        sim::Wrong::Number(n) => i18n::format(
                            frame.language,
                            "You chose {number}, but {name} chose another. Pairing with a different number is refused, so it starts again with new numbers.",
                            &[
                                ("number", &n.to_string()),
                                ("name", frame.tr(sim::NEWCOMER)),
                            ],
                        ),
                    };
                    frame.words(flow, &text, 13., p.bad, false);
                    flow.gap(8.);
                }
                let chips = flow.take(38.).columns::<3>(6.);
                if flow.draw {
                    for (i, (r, n)) in chips.into_iter().zip(round.theirs).enumerate() {
                        let chosen = round.chose == i;
                        let fill = if chosen { p.receive } else { p.surface };
                        frame.scene.quad(r, 8., ink(fill));
                        frame.mono(
                            r,
                            &n.to_string(),
                            17.,
                            if chosen {
                                crate::glyph::ink_on(fill)
                            } else {
                                p.text
                            },
                            Align::Center,
                        );
                    }
                }
                flow.gap(8.);
                frame.words(flow,frame.tr("The numbers are the same on both devices, but not in the same places. Match the number, not the place."),13.,p.muted,false);
                flow.gap(8.);
            }
            frame.words(flow, note, size, p.text, true);
        };
        let mut flow = Flow {
            x: 0.,
            w: (w - 24.).max(1.),
            y: 0.,
            draw: false,
        };
        let rect = target.unwrap_or(room.band(0., 0.));
        let mut size = 14.;
        write(frame, &mut flow, size);
        // Three tall cards can leave only a narrow opening above the list. Fit the
        // message there instead of drawing over the last device's name and button.
        let above_space = rect.y - room.y - 14.;
        if self.step == Step::SavedPeer && above_space > 24. && flow.y + 24. > above_space {
            size = (size * (above_space - 24.) / flow.y).max(10. / frame.scene.text_scale);
            flow.y = 0.;
            write(frame, &mut flow, size);
        }
        let h = flow.y + 24.;
        let above = rect.y + rect.h / 2. > room.y + room.h / 2.;
        let placement = PopupPlacement {
            side: if above {
                PopupSide::Above
            } else {
                PopupSide::Below
            },
            align: Align::Center,
            gap: 14.,
        };
        let mut panel = placement.place(rect, (w, h), room);
        if panel.h < h {
            // A spotlight may cover the whole screen. Keep the instructions
            // readable at the opposite edge rather than clipping the message.
            let edge = if above { room.y } else { room.y + room.h };
            panel = PopupPlacement {
                gap: 0.,
                ..placement
            }
            .place(Rect::new(rect.x, edge, rect.w, 0.), (w, h), room);
        }
        frame
            .scene
            .describe(Description::new(Role::Text, panel).name(note), |_| {});
        frame
            .scene
            .shadow(panel, 12., outer_shadow(5., 14., 0., 0, 140));
        frame.scene.quad(panel, 12., ink(p.raised));
        icons::ring(frame.scene, panel, 12., p.border);
        flow.x = panel.x + 12.;
        flow.y = panel.y + 12.;
        flow.draw = true;
        write(frame, &mut flow, size);
    }
}
