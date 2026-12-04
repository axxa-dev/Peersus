use freya::{
    engine::prelude::{Paint, PaintCap, PaintStyle, SkRect},
    prelude::*,
};

use super::sim::Wrong;
use crate::{i18n, icon, motion, qr, theme::Palette, view};

const SCAN_MS: u64 = 3_800;

#[derive(PartialEq)]
pub(super) struct IntroMark {
    pub(super) palette: Palette,
    pub(super) reduced: bool,
}

impl Component for IntroMark {
    fn render(&self) -> impl IntoElement {
        let palette = self.palette;
        let light = icon::for_light(palette.raised);
        let picture = use_memo(move || icon::picture(light));
        // The application's own pop (`view::Popup`), not a longer one of its own: every frame of it draws the mark's two soft shadows
        // again, and at 950 ms the welcome card alone took more of the first start's processor than the whole window had before.
        let progress = motion::use_progress_over(true, self.reduced, view::Popup::DURATION_MS);
        let rise = view::Popup::at(progress);
        rect()
            .width(Size::px(104.))
            .height(Size::px(104.))
            .center()
            .corner_radius(30.)
            .scale(0.55 + 0.45 * rise.opacity)
            .opacity(0.12 + 0.88 * rise.opacity)
            .background(palette.raised)
            .shadow(
                Shadow::new()
                    .blur(14.)
                    .color(Color::from(palette.send).with_a(130)),
            )
            .shadow(
                Shadow::new()
                    .blur(32.)
                    .spread(5.)
                    .color(Color::from(palette.receive).with_a(115)),
            )
            .maybe_child(picture.read().clone().map(|mark| icon::drawn(mark, 78.)))
    }
}

#[derive(PartialEq)]
pub(super) struct PracticeQr {
    pub(super) side: f32,
    pub(super) code: String,
}

impl Component for PracticeQr {
    fn render(&self) -> impl IntoElement {
        let code = use_hook(|| {
            qr::raster(&qr::for_code(&self.code)).and_then(|raster| qr::portal_handle(&raster))
        });
        rect()
            .width(Size::px(self.side))
            .height(Size::px(self.side))
            .a11y_alt(i18n::tr("Practice QR code"))
            .maybe_child(code.map(|image_handle| {
                image(image_handle)
                    .width(Size::fill())
                    .height(Size::fill())
                    .sampling_mode(SamplingMode::Nearest)
            }))
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct ScanFrame {
    entry: f32,
    beam: f32,
    read: bool,
}

impl ScanFrame {
    pub(super) fn at(progress: f32, reduced: bool) -> Self {
        let progress = if reduced { 1. } else { progress };
        let entry = ((progress - 0.16) / 0.5).clamp(0., 1.);
        let sweep = (progress * 3.2).fract();
        Self {
            entry: view::Popup::at(entry).opacity,
            beam: 1. - (2. * sweep - 1.).abs(),
            read: progress >= 0.82,
        }
    }
}

/// The illustrated phone faces the viewer: the moving QR goes into the scanner’s own viewport.
#[derive(PartialEq)]
pub(super) struct ScanScene {
    pub(super) palette: Palette,
    pub(super) reduced: bool,
    pub(super) width: f32,
    pub(super) height: f32,
    pub(super) code: String,
}

impl Component for ScanScene {
    fn render(&self) -> impl IntoElement {
        let palette = self.palette;
        let progress = motion::use_progress_over(true, self.reduced, SCAN_MS);
        let frame = ScanFrame::at(progress, self.reduced);
        let s = (self.width / 336.).min(self.height / 236.).clamp(0.5, 1.15);
        let ink = Color::from(palette.receive);
        let width = 136. * s;
        let height = 220. * s;
        let view_width = 108. * s;
        let view_height = 128. * s;
        let code = 72. * s;
        let phone = |accent: (u8, u8, u8)| {
            rect()
                .width(Size::px(width))
                .height(Size::px(height))
                .corner_radius(19. * s)
                .background(palette.portal)
                .border(
                    Border::new()
                        .fill(accent)
                        .width(2.)
                        .alignment(BorderAlignment::Inner),
                )
                .cross_align(Alignment::center())
        };
        let camera_bounds =
            SkRect::from_xywh(10. * s, 9. * s, view_width - 20. * s, view_height - 18. * s);
        let overlay = RenderCallback::new(move |ctx| {
            let RenderTarget::Background { canvas, .. } = &ctx.target else {
                return;
            };
            let mut paint = Paint::default();
            paint.set_anti_alias(true);
            paint.set_stroke_cap(PaintCap::Round);
            paint.set_stroke_width(2. * s);
            paint.set_color(ink);
            let c = camera_bounds;
            for (x, y, dx, dy) in [
                (c.left, c.top, 1., 1.),
                (c.right, c.top, -1., 1.),
                (c.left, c.bottom, 1., -1.),
                (c.right, c.bottom, -1., -1.),
            ] {
                canvas.draw_line((x, y), (x + dx * 14. * s, y), &paint);
                canvas.draw_line((x, y), (x, y + dy * 14. * s), &paint);
            }
            if frame.read {
                let (x, y) = (c.right - 10. * s, c.bottom - 10. * s);
                paint.set_color(Color::from(palette.good));
                canvas.draw_circle((x, y), 13. * s, &paint);
                paint.set_color(Color::BLACK);
                canvas.draw_line((x - 5. * s, y), (x - 1. * s, y + 4. * s), &paint);
                canvas.draw_line((x - 1. * s, y + 4. * s), (x + 6. * s, y - 5. * s), &paint);
            } else {
                let y = c.top + c.height() * frame.beam;
                paint.set_stroke_width(7. * s);
                paint.set_color(ink.with_a(75));
                canvas.draw_line((c.left, y), (c.right, y), &paint);
                paint.set_stroke_width(2. * s);
                paint.set_color(ink);
                canvas.draw_line((c.left, y), (c.right, y), &paint);
            }
        });
        let scanner = rect()
            .width(Size::px(view_width))
            .height(Size::px(view_height))
            .corner_radius(9. * s)
            .background(palette.raised)
            .overflow(Overflow::Clip)
            .child(
                rect()
                    .position(
                        Position::new_absolute()
                            .left((view_width - code) / 2. - (1. - frame.entry) * view_width)
                            .top((view_height - code) / 2.),
                    )
                    .opacity(0.28 + frame.entry * 0.72)
                    .child(PracticeQr {
                        side: code,
                        code: self.code.clone(),
                    }),
            )
            .child(
                rect()
                    .position(Position::new_absolute().top(0.).left(0.))
                    .width(Size::fill())
                    .height(Size::fill())
                    .background(overlay)
                    .interactive(false),
            );
        rect()
            .width(Size::fill())
            .spacing(11.)
            .cross_align(Alignment::center())
            .child(
                rect()
                    .horizontal()
                    .cross_align(Alignment::center())
                    .spacing(16. * s)
                    // The sending device is the real Send page behind this scene.
                    .child(phone(palette.receive).main_align(Alignment::center()).spacing(8. * s)
                        .child(crate::mono(i18n::tr("RECEIVE › SCAN"), palette.receive, 9. * s))
                        .child(scanner)
                        .child(crate::mono(i18n::tr(if frame.read { "Code read" } else { "Aim at the code" }), palette.text, 10. * s))),
            )
            .child(label().width(Size::fill()).text_align(TextAlign::Center).font_size(14.).color(palette.text).text(
                i18n::tr("On the other phone, open Receive › Scan and aim at your QR code. Once it’s read, the file goes directly between the devices."),
            ))
    }
}

/// The other device, its screen toward the viewer: its name, the three numbers it shows in its own order, and a finger on the one
/// it chose. Drawn, not photographed: the circle where the finger touches spreads once and rests.
#[derive(PartialEq)]
pub(super) struct PairScene {
    pub(super) palette: Palette,
    pub(super) reduced: bool,
    pub(super) name: String,
    pub(super) numbers: [u8; 3],
    pub(super) chose: usize,
    pub(super) width: f32,
    pub(super) wrong: Option<Wrong>,
}

impl Component for PairScene {
    fn render(&self) -> impl IntoElement {
        let palette = self.palette;
        let tap = motion::use_progress_over(true, self.reduced, 1_400);
        let s = (self.width / 330.).clamp(0.72, 1.1);
        let (width, height) = (136. * s, 150. * s);
        let (chip, gap) = (34. * s, 7. * s);
        let left = (width - (3. * chip + 2. * gap)) / 2.;
        let top = 92. * s;
        let (cx, cy) = (
            left + self.chose as f32 * (chip + gap) + chip / 2.,
            top + chip / 2.,
        );
        let ink = Color::from(palette.text);
        let overlay = RenderCallback::new(move |ctx| {
            let RenderTarget::Background { canvas, .. } = &ctx.target else {
                return;
            };
            let mut paint = Paint::default();
            paint.set_anti_alias(true);
            paint.set_stroke_cap(PaintCap::Round);
            // Where the finger touches: a ring that spreads once, and the dot where it rests.
            paint.set_style(PaintStyle::Stroke);
            paint.set_stroke_width(2. * s);
            paint.set_color(ink.with_a((220. - 150. * tap) as u8));
            canvas.draw_circle((cx, cy), (11. + 9. * tap) * s, &paint);
            paint.set_style(PaintStyle::Fill);
            paint.set_color(ink.with_a(120));
            canvas.draw_circle((cx, cy), 7. * s, &paint);
            // The arrow that comes up to it from below.
            paint.set_style(PaintStyle::Stroke);
            paint.set_stroke_width(2.4 * s);
            paint.set_color(ink);
            let tip = (cx + 9. * s, cy + 15. * s);
            canvas.draw_line((cx + 26. * s, cy + 40. * s), tip, &paint);
            canvas.draw_line(tip, (tip.0 + 1.7 * s, tip.1 + 10.9 * s), &paint);
            canvas.draw_line(tip, (tip.0 + 9.5 * s, tip.1 + 5.6 * s), &paint);
        });
        let chips = (0..3).map(|place| {
            let chosen = place == self.chose;
            rect()
                .position(
                    Position::new_absolute()
                        .left(left + place as f32 * (chip + gap))
                        .top(top),
                )
                .width(Size::px(chip))
                .height(Size::px(chip))
                .center()
                .corner_radius(9. * s)
                .background(if chosen {
                    palette.receive
                } else {
                    palette.raised
                })
                .child(
                    label()
                        .text(self.numbers[place].to_string())
                        .font_size(15. * s)
                        .font_weight(FontWeight::BOLD)
                        .color(if chosen { (0, 0, 0) } else { palette.text }),
                )
        });
        let phone = rect()
            .width(Size::px(width))
            .height(Size::px(height))
            .corner_radius(19. * s)
            .background(palette.portal)
            .border(
                Border::new()
                    .fill(palette.receive)
                    .width(2.)
                    .alignment(BorderAlignment::Inner),
            )
            .overflow(Overflow::Clip)
            .child(
                rect()
                    .position(Position::new_absolute().top(11. * s).left(0.))
                    .width(Size::fill())
                    .center()
                    .child(crate::mono(self.name.clone(), palette.receive, 11. * s)),
            )
            .child(
                rect()
                    .position(Position::new_absolute().top(34. * s).left(0.))
                    .width(Size::fill())
                    .padding((0., 10. * s))
                    .child(
                        label()
                            .width(Size::fill())
                            .text_align(TextAlign::Center)
                            .font_size(10. * s)
                            .color(palette.text)
                            .text(i18n::tr("PICK THE SAME NUMBER ON BOTH DEVICES")),
                    ),
            )
            .children(chips)
            .child(
                rect()
                    .position(Position::new_absolute().top(0.).left(0.))
                    .width(Size::fill())
                    .height(Size::fill())
                    .background(overlay)
                    .interactive(false),
            );
        let issue = self.wrong.map(|wrong| match wrong {
            Wrong::Number(number) => (
                i18n::tr("Not the same number"),
                i18n::format(
                    i18n::language(),
                    "You chose {number}, but {name} chose another. Pairing with a different number is refused, so it starts again with new numbers.",
                    &[("number", &number.to_string()), ("name", &self.name)],
                ),
            ),
            Wrong::Refused => (
                i18n::tr("Refused"),
                i18n::tr("In practice the pairing starts again, with new numbers.").to_owned(),
            ),
        });
        let illustration = rect()
            .width(Size::fill())
            .horizontal()
            .content(Content::flex())
            .cross_align(Alignment::center())
            .spacing(14. * s)
            .child(phone)
            .child(
                rect()
                    .width(Size::flex(1.))
                    .spacing(6.)
                    .child(
                        label()
                            .width(Size::fill())
                            .text(i18n::format(
                                i18n::language(),
                                "{name} shows the same three numbers and chose one.",
                                &[("name", &self.name)],
                            ))
                            .font_size(14.)
                            .color(palette.text),
                    )
                    .child(
                        label()
                            .width(Size::fill())
                            .text(i18n::tr(
                                "The numbers are the same on both devices, but not in the same places. Match the number, not the place.",
                            ))
                            .font_size(13.)
                            .color(palette.muted),
                    ),
            );
        rect()
            .width(Size::fill())
            .spacing(6.)
            .maybe_child(issue.map(|(title, explanation)| {
                rect()
                    .width(Size::fill())
                    .spacing(3.)
                    .child(label().text(title).color(palette.bad).font_size(14.))
                    .child(label().text(explanation).color(palette.text).font_size(13.))
            }))
            .child(illustration)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reduced_motion_shows_the_read_code_whole_at_every_moment_of_the_scene() {
        let end = ScanFrame::at(1., true);
        assert!(end.read && end.entry == 1.);
        for moment in [0., 0.1, 0.5, 0.81, 1.] {
            assert_eq!(ScanFrame::at(moment, true), end, "{moment}");
        }
    }

    #[test]
    fn with_motion_the_code_enters_the_frame_and_is_read_only_near_the_end() {
        let start = ScanFrame::at(0., false);
        assert!(!start.read && start.entry == 0.);
        let mut last = 0.;
        for step in 0..=20 {
            let frame = ScanFrame::at(step as f32 / 20., false);
            assert!(frame.entry >= last, "the code only comes closer");
            assert!((0. ..=1.).contains(&frame.beam));
            assert_eq!(frame.read, step as f32 / 20. >= 0.82);
            last = frame.entry;
        }
        assert_eq!(last, 1.);
    }
}
