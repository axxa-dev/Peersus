//! Two-way pull selector, adapted from Athena's slime_switch.rs (Apache-2.0, see NOTICE).
//! The selected side stays fixed. On confirmation, a tendril captures the free label,
//! the old label dissolves into bubbles, then reappears on the opposite side.
//! Only the shared control is drawn here; the extension owns the two views.
use std::{
    cell::{Cell, RefCell},
    f32::consts::PI,
    rc::Rc,
};

use freya::engine::prelude::{
    BlurStyle, Canvas, Color as SkColor, Font, FontStyle, MaskFilter, Paint, PaintStyle,
    PathEffect, RRect, Rect as SkRect, SaveLayerRec, color_filters, image_filters,
};
use freya::prelude::*;
use peersus_api::elements::{SwitchOption, SwitchSide as Side};

use super::{elastic, in_out, lerp, use_flow};
use crate::{
    i18n,
    theme::{Palette, contrast_ratio},
};

type Rgb = (u8, u8, u8);
const SWITCH_MS: u64 = 1700;

/// The switch's height, and the space between its edge and the slime.
const HEIGHT: f32 = 58.;
const PAD: f32 = 5.;
const WORD_SIZE: f32 = 17.;
const COUNT_SIZE: f32 = 12.;
/// A finger that travels this far toward the slime chooses the free word, in logical pixels.
const SWIPE: f64 = 24.;

fn inward(side: Side) -> f32 {
    match side {
        Side::Left => -1.,
        Side::Right => 1.,
    }
}

fn on_accent(accent: Rgb) -> Rgb {
    let dark = (24, 24, 24);
    if contrast_ratio(accent, dark) >= 4.5 {
        dark
    } else if contrast_ratio(accent, (0, 0, 0)) >= 4.5 {
        (0, 0, 0)
    } else {
        (255, 255, 255)
    }
}

fn describe(option: &SwitchOption) -> String {
    let mut text = option.label.clone();
    if let Some(count) = option.count {
        text.push_str(&format!(" · {count}"));
    }
    if let Some(badge) = option.badge.filter(|&n| n != 0) {
        text.push_str(&format!(" · {badge}"));
    }
    text
}

#[derive(PartialEq)]
pub(crate) struct PullSwitch {
    pub options: Box<[SwitchOption; 2]>,
    pub chosen: String,
    pub side: Side,
    pub palette: Palette,
    pub reduced_motion: bool,
    /// Called with the id of the free word when it is chosen.
    pub on_select: EventHandler<String>,
}

impl Component for PullSwitch {
    fn render(&self) -> impl IntoElement {
        let palette = self.palette;
        let chosen = self
            .options
            .iter()
            .position(|option| option.id == self.chosen)
            .unwrap_or(0);
        // A stream of unsolicited trees cannot keep the animation running. One local gesture
        // authorizes one matching change; an external selection simply appears at rest.
        let requested = use_hook(|| Rc::new(Cell::new(None::<String>)));
        let pending = requested.clone();
        let (leaving, t) = use_flow(&self.chosen, self.reduced_motion, SWITCH_MS, move |id| {
            pending.take().as_deref() == Some(id)
        });
        let moving = *leaving.read() == self.options[1 - chosen].id && t < 1.;

        let fonts = use_hook(|| Rc::new(RefCell::new(None::<Fonts>)));
        let scene = Scene {
            inside: self.options[chosen].clone(),
            free: self.options[1 - chosen].clone(),
            side: self.side,
            t,
            moving,
            accent: palette.send,
            ink: on_accent(palette.send),
            text: palette.text,
            attention: palette.warning,
            raised: palette.raised,
        };

        let a11y_id = use_a11y();
        let focus = use_focus(a11y_id);
        let ringed = focus() == Focus::Keyboard;
        let mut down = use_state(|| None::<(f64, f64, f64)>);
        let free_id = self.options[1 - chosen].id.clone();
        let side = self.side;
        let select = {
            let on_select = self.on_select.clone();
            move || {
                // While the slime moves a second change would snap it back to its start: it waits for it to land.
                if !moving {
                    requested.set(Some(free_id.clone()));
                    on_select.call(free_id.clone());
                }
            }
        };
        let key = select.clone();
        let mut width = use_state(|| 0.0_f32);

        rect()
            .width(Size::fill())
            .height(Size::px(HEIGHT))
            .corner_radius(22.)
            .border(
                Border::new()
                    .fill(if ringed { palette.text } else { palette.border })
                    .width(if ringed { 2. } else { 1. })
                    .alignment(BorderAlignment::Inner),
            )
            .a11y_id(a11y_id)
            .a11y_role(AccessibilityRole::Switch)
            .a11y_alt(i18n::format(
                i18n::language(),
                "Showing {current}. Switch to {other}.",
                &[
                    ("current", &describe(&self.options[chosen])),
                    ("other", &describe(&self.options[1 - chosen])),
                ],
            ))
            .a11y_focusable(true)
            .on_sized(move |e: Event<SizedEventData>| width.set_if_modified(e.area.width()))
            .on_pointer_down(move |e: Event<PointerEventData>| {
                // The page under the switch must not turn when the finger swipes the switch.
                e.stop_propagation();
                let (at, on) = (e.global_location(), e.element_location());
                down.set(Some((at.x, at.y, on.x)));
            })
            .on_global_pointer_up(move |e: Event<PointerEventData>| {
                let Some((x, y, local)) = *down.peek() else {
                    return;
                };
                down.set(None);
                let end = e.global_location();
                let (dx, dy) = (end.x - x, end.y - y);
                let half = f64::from(*width.peek()) / 2.;
                if half > 0. && chooses_free(side, local, half, dx, dy) {
                    a11y_id.request_focus();
                    select();
                }
            })
            .on_key_down(move |e: Event<KeyboardEventData>| {
                // The arrows, Enter and Space all choose the free word: there are only two.
                let chooses = match &e.key {
                    Key::Named(NamedKey::ArrowLeft | NamedKey::ArrowRight | NamedKey::Enter) => {
                        true
                    }
                    Key::Character(c) => c == " ",
                    _ => false,
                };
                if chooses {
                    e.stop_propagation();
                    key();
                }
            })
            .background(RenderCallback::new(move |context| {
                let size = (context.size.width, context.size.height);
                let RenderTarget::Background {
                    canvas,
                    font_collection,
                } = &mut context.target
                else {
                    return;
                };
                if size.0 <= 2. * (PAD + 4.) || size.1 <= 2. * PAD {
                    return;
                }
                let mut cached = fonts.borrow_mut();
                if cached.is_none() {
                    let Some(face) = font_collection
                        .find_typefaces(&[crate::font::FAMILY], FontStyle::bold())
                        .into_iter()
                        .next()
                        .or_else(|| font_collection.default_fallback())
                    else {
                        return;
                    };
                    *cached = Some(Fonts {
                        word: Font::from_typeface(face.clone(), WORD_SIZE),
                        count: Font::from_typeface(face, COUNT_SIZE),
                    });
                }
                if let Some(fonts) = cached.as_ref() {
                    draw(canvas, fonts, &scene, size);
                }
            }))
    }
}

// A vertical drag belongs to the page; a tap chooses only the unselected half.
fn chooses_free(side: Side, local: f64, half: f64, dx: f64, dy: f64) -> bool {
    if dy.abs() >= SWIPE && dy.abs() >= dx.abs() {
        return false;
    }
    if dx.abs() >= SWIPE {
        return dx * f64::from(inward(side)) > 0.;
    }
    match side {
        Side::Right => local < half,
        Side::Left => local >= half,
    }
}

/// What one frame of the switch shows.
struct Scene {
    /// The word in the slime: the chosen list.
    inside: SwitchOption,
    /// The word on the free side: the other list.
    free: SwitchOption,
    side: Side,
    t: f32,
    moving: bool,
    accent: Rgb,
    ink: Rgb,
    text: Rgb,
    attention: Rgb,
    raised: Rgb,
}

struct Fonts {
    word: Font,
    count: Font,
}

fn sk((r, g, b): Rgb) -> SkColor {
    SkColor::from_rgb(r, g, b)
}

fn sk_alpha(rgb: Rgb, alpha: f32) -> SkColor {
    sk(rgb).with_a((alpha.clamp(0., 1.) * 255.).round() as u8)
}

fn clamp01(x: f32) -> f32 {
    x.clamp(0., 1.)
}

/// Where `t` is between `a` and `b`, from 0 before `a` to 1 after `b`.
fn seg(t: f32, a: f32, b: f32) -> f32 {
    clamp01((t - a) / (b - a))
}

fn ease_out(t: f32) -> f32 {
    1. - (1. - t).powi(3)
}

/// The same pseudo-random number for the same `i` and `k` at every frame, so that what drifts drifts smoothly.
fn rnd(i: usize, k: u32) -> f32 {
    let x = ((i as f64) * 12.9898 + f64::from(k) * 78.233).sin() * 43_758.545_3;
    (x - x.floor()) as f32
}

/// How long and how high the body is when `given` of its `rest` volume has gone out into the tendril: all of it is taken
/// from the far end, a full part then a tongue narrowing to the returned far height, `length × mean height` kept at
/// `rest - given`. Returns (length, far height).
fn body_shape(rest_length: f32, height: f32, given: f32) -> (f32, f32) {
    let rest = rest_length * height;
    let left = (rest - given) / rest;
    let far = height * (1. - 0.9 * (1. - left));
    (
        rest_length * left * height / (0.6 * height + 0.2 * (height + far)),
        far,
    )
}

/// A word laid out letter by letter, so that the slime can take it apart.
struct Laid {
    letters: Vec<(char, f32, f32)>,
    /// The count after the word, and where its middle stands.
    count: (String, f32),
    /// Optional attention badge, with its centre and displayed number.
    badge: Option<(f32, f32, String)>,
    /// The middle of the line it stands on.
    cy: f32,
}

fn number(n: u32) -> String {
    if n > 99 {
        String::from("99+")
    } else {
        n.to_string()
    }
}

// Measure each letter once, bounding the work and the drawn width even for long, untrusted labels.
fn lay(fonts: &Fonts, option: &SwitchOption, x: f32, cy: f32, room: f32) -> Laid {
    let count = option
        .count
        .filter(|_| room >= 60.)
        .map(number)
        .unwrap_or_default();
    let count_width = if count.is_empty() {
        0.
    } else {
        fonts.count.measure_str(&count, None).0 + 6.
    };
    let badge = option
        .badge
        .filter(|&n| n > 0 && room >= count_width + 60.)
        .map(number);
    let badge_width = if badge.is_some() { 26. } else { 0. };
    let available = (room - count_width - badge_width - 12.).max(0.);
    let mut width = 0.;
    let mut letters: Vec<(char, f32, f32)> = Vec::new();
    for letter in option.label.chars() {
        let own = fonts
            .word
            .measure_str(letter.encode_utf8(&mut [0; 4]), None)
            .0;
        if width + own > available {
            let dots = fonts.word.measure_str("…", None).0;
            while width + dots > available {
                let Some((_, _, last)) = letters.pop() else {
                    break;
                };
                width -= last;
            }
            if dots <= available {
                letters.push(('…', width + dots / 2., dots));
                width += dots;
            }
            break;
        }
        letters.push((letter, width + own / 2., own));
        width += own;
    }
    let left = x - (width + count_width + badge_width) / 2.;
    for glyph in &mut letters {
        glyph.1 += left;
    }
    let end = left + width;
    Laid {
        letters,
        count: (count, end + 3. + count_width / 2.),
        badge: badge.map(|badge| (end + count_width + 13., cy - 10., badge)),
        cy,
    }
}

/// The baseline of text of `font` whose middle is at `y`.
fn baseline(font: &Font, y: f32) -> f32 {
    let (_, metrics) = font.metrics();
    y - (metrics.ascent + metrics.descent) / 2.
}

/// One letter centred on (`x`, `y`), turned by `turn` degrees, scaled, blurred by `blur` and seen at `alpha`.
#[allow(clippy::too_many_arguments)]
fn letter(
    canvas: &Canvas,
    font: &Font,
    (text, _, width): &(char, f32, f32),
    (x, y): (f32, f32),
    turn: f32,
    scale: f32,
    blur: f32,
    color: SkColor,
) {
    let mut paint = Paint::default();
    paint.set_anti_alias(true);
    paint.set_color(color);
    if blur > 0.05 {
        paint.set_mask_filter(MaskFilter::blur(BlurStyle::Normal, blur, false));
    }
    canvas.save();
    canvas.translate((x, y));
    if turn.abs() > 0.01 {
        canvas.rotate(turn, None);
    }
    if (scale - 1.).abs() > 0.001 {
        canvas.scale((scale, scale));
    }
    canvas.draw_str(
        text.encode_utf8(&mut [0; 4]),
        (-width / 2., baseline(font, 0.)),
        font,
        &paint,
    );
    canvas.restore();
}

/// The count and the badge after a word, seen at `alpha` and moved by (`dx`, `dy`).
fn extras(
    canvas: &Canvas,
    fonts: &Fonts,
    laid: &Laid,
    scene: &Scene,
    ink: Rgb,
    alpha: f32,
    (dx, dy): (f32, f32),
) {
    if alpha <= 0.01 {
        return;
    }
    let cy = laid.cy;
    let mut paint = Paint::default();
    paint.set_anti_alias(true);
    paint.set_color(sk_alpha(ink, alpha * 0.8));
    let (count, x) = &laid.count;
    if !count.is_empty() {
        let width = fonts.count.measure_str(count, None).0;
        canvas.draw_str(
            count,
            (x + dx - width / 2., baseline(&fonts.count, cy + dy)),
            &fonts.count,
            &paint,
        );
    }
    if let Some((bx, by, number)) = &laid.badge {
        paint.set_color(sk_alpha(scene.attention, alpha));
        canvas.draw_circle((bx + dx, by + dy), 12., &paint);
        paint.set_color(sk_alpha(on_accent(scene.attention), alpha));
        let width = fonts.count.measure_str(number, None).0;
        canvas.draw_str(
            number,
            (bx + dx - width / 2., baseline(&fonts.count, by + dy)),
            &fonts.count,
            &paint,
        );
    }
}

/// Everything drawn into the goo: shapes near each other melt into one and pull threads as they part.
fn goo(
    canvas: &Canvas,
    accent: SkColor,
    shapes: impl FnOnce(&dyn Fn(f32, f32, f32), &dyn Fn(f32, f32, f32, f32)),
) {
    let threshold = color_filters::matrix_row_major(
        &[
            1., 0., 0., 0., 0., //
            0., 1., 0., 0., 0., //
            0., 0., 1., 0., 0., //
            0., 0., 0., 22., -9.,
        ],
        None,
    );
    let filter = image_filters::color_filter(
        threshold,
        image_filters::blur((5., 5.), None, None, None),
        None,
    );
    let glow = filter.and_then(|goo| {
        image_filters::drop_shadow(
            (0., 0.),
            (4., 4.),
            accent.with_a(115),
            None,
            Some(goo),
            None,
        )
    });
    let mut layer = Paint::default();
    layer.set_image_filter(glow);
    canvas.save_layer(&SaveLayerRec::default().paint(&layer));
    let mut ink = Paint::default();
    ink.set_anti_alias(true);
    ink.set_style(PaintStyle::Fill);
    ink.set_color(accent);
    let blob = |x: f32, y: f32, r: f32| {
        if r > 0.3 {
            canvas.draw_circle((x, y), r, &ink);
        }
    };
    // A rounded bar from `a` to `b` around `cy`, `high` tall, with ends no rounder than `round`.
    let bar = |a: f32, b: f32, cy: f32, high: f32| {
        let (left, right) = (a.min(b), a.max(b));
        let width = right - left;
        if width > 0.5 && high > 0.5 {
            let radius = (high / 2.).min(width / 2.).min(18.);
            canvas.draw_rrect(
                RRect::new_rect_xy(
                    SkRect::from_xywh(left, cy - high / 2., width, high),
                    radius,
                    radius,
                ),
                &ink,
            );
        }
    };
    shapes(&blob, &bar);
    canvas.restore();
}

/// One of the slime's twelve drops, two rows of six riding in the body, each late by its own share.
struct Drop {
    index: usize,
    across: f32,
    down: f32,
    /// One of the far half, which leaves for the tendril; the near half stays in the body.
    out: bool,
    /// How far it has gone to the tip, and how far it has come back home.
    go: f32,
    back: f32,
}

fn drops(side: Side, t: f32) -> [Drop; 12] {
    std::array::from_fn(|index| {
        let column = index % 6;
        let late = ((index * 37) % 11) as f32 / 11.;
        // 0 is the farthest from the free side.
        let order = match side {
            Side::Right => 5 - column,
            Side::Left => column,
        } as f32;
        let out = order <= 2.;
        // The ones nearest the body leave first; the farthest are left behind where the body was.
        let leave = 0.05 + (2. - order) * 0.05 + late * 0.05;
        Drop {
            index,
            across: (column as f32 + 0.5) / 6.,
            down: if index < 6 { 0.3 } else { 0.7 },
            out,
            go: if out {
                in_out(seg(t, leave, leave + 0.24))
            } else {
                0.
            },
            back: if out {
                elastic(seg(t, 0.56 + (1. - order / 2.) * 0.06 + late * 0.05, 1.))
            } else {
                0.
            },
        }
    })
}

fn draw(canvas: &Canvas, fonts: &Fonts, scene: &Scene, (width, height): (f32, f32)) {
    canvas.draw_color(sk(scene.raised), None);
    let side = scene.side;
    let (slime, free) = match side {
        Side::Right => ((width / 2., width - PAD), (PAD, width / 2.)),
        Side::Left => ((PAD, width / 2.), (width / 2., width - PAD)),
    };
    let centre = |(a, b): (f32, f32)| (a + b) / 2.;
    let cy = height / 2.;
    let h = height - 2. * PAD;
    let inward = inward(side);
    let accent = sk(scene.accent);
    let ink = scene.ink;
    let rest_seat = |across: f32, down: f32| {
        (
            lerp(slime.0 + 10., slime.1 - 10., across),
            cy + (down - 0.5) * h * 0.5,
        )
    };

    if !scene.moving {
        goo(canvas, accent, |blob, bar| {
            bar(slime.0 + 2., slime.1 - 2., cy, h);
            for drop in drops(side, 1.) {
                let (x, y) = rest_seat(drop.across, drop.down);
                blob(x, y, h * 0.3);
            }
        });
        let inside = lay(fonts, &scene.inside, centre(slime), cy, width / 2. - PAD);
        for glyph in &inside.letters {
            letter(
                canvas,
                &fonts.word,
                glyph,
                (glyph.1, cy),
                0.,
                1.,
                0.,
                sk(ink),
            );
        }
        extras(canvas, fonts, &inside, scene, ink, 1., (0., 0.));
        let outside = lay(fonts, &scene.free, centre(free), cy, width / 2. - PAD);
        for glyph in &outside.letters {
            letter(
                canvas,
                &fonts.word,
                glyph,
                (glyph.1, cy),
                0.,
                1.,
                0.,
                sk(scene.text),
            );
        }
        extras(canvas, fonts, &outside, scene, scene.text, 1., (0., 0.));
        return;
    }

    let t = scene.t;
    // Where the slime's body meets the free side, and where the word goes from and to.
    let edge = match side {
        Side::Right => slime.0 + 2.,
        Side::Left => slime.1 - 2.,
    };
    let (home, start) = (centre(slime), centre(free));

    // The pull: the word first gives a little against it, as if heavy, then comes faster and faster.
    let pull = seg(t, 0.18, 0.62);
    let dragged = if pull < 0.2 {
        -0.07 * (PI * pull / 0.2).sin()
    } else {
        in_out((pull - 0.2) / 0.8)
    };
    let word_x = lerp(start, home, dragged.clamp(-0.2, 1.));
    let stretch = 1. + 0.22 * (PI * pull).sin();

    // The tendril, out to the word and then shortening with it; its tip swells around the word, then is the body.
    let shoot = ease_out(seg(t, 0., 0.2));
    let tip_x = if pull > 0. {
        word_x
    } else {
        lerp(edge, start, shoot)
    };
    let grip = (PI * seg(t, 0.1, 0.66)).sin();
    let recoil = elastic(seg(t, 0.58, 1.));

    // The volume: what is out of the body is taken from it.
    let rest_length = slime.1 - slime.0 - 4.;
    let rest = rest_length * h;
    let thick = lerp(6., 16., grip) * if t < 0.62 { 1. } else { 0. };
    let tip_r = lerp(4., 22., grip) * if t < 0.7 { 1. } else { 0. };
    let outside = (inward * (edge - tip_x)).max(0.);
    let tip_out = if tip_r > 0. {
        PI * tip_r * tip_r * clamp01((outside + tip_r) / (2. * tip_r))
    } else {
        0.
    };
    let drops = drops(side, t);
    let drops_out: f32 = drops
        .iter()
        .filter(|drop| drop.out)
        .map(|drop| {
            let r = lerp(h * 0.3, 7., drop.go);
            PI * r * r * clamp01((drop.go - 0.15) / 0.25) * (1. - clamp01(drop.back))
        })
        .sum();
    let given = (rest * 0.6).min(outside * thick + tip_out + drops_out);
    let drain = given / rest;
    let (mut body_length, far_h) = body_shape(rest_length, h, given);
    let mut body_h = h;
    // As it swallows it wobbles, taller and shorter, then lower and longer, the same volume.
    let settle_t = seg(t, 0.58, 1.);
    let wobble = 0.16 * (PI * 3. * settle_t).sin() * (1. - settle_t).powi(2);
    body_h *= 1. + wobble;
    body_length /= 1. + wobble;
    // Drawn back from the far end; centred again once it has swallowed.
    let near = edge + inward * (rest_length - body_length) / 2. * seg(t, 0.62, 0.7);
    let far = near + inward * body_length;
    let neck = near + inward * body_length * 0.6;
    // Inside, everything is carried with the body as it draws back.
    let in_body = |x: f32, y: f32| {
        (
            near + (x - edge) * (body_length / rest_length),
            cy + (y - cy) * (body_h / h),
        )
    };
    let thin = (body_h / h).min(1.);
    let alive = (PI * clamp01(t)).sin();

    goo(canvas, accent, |blob, bar| {
        bar(near, neck + inward * body_h / 2., cy, body_h);
        // The tongue is not a clean shape: each lump swells and sags on its own, the more the more it drains.
        let tongue_h = far_h * (1. + wobble) * (body_h / h);
        for k in 0..=6 {
            let share = k as f32 / 6.;
            let r = lerp(body_h / 2., tongue_h / 2., share)
                * (1. + 0.14 * drain * (t * 23. + k as f32 * 2.7).sin() * share);
            let lag = inward * 6. * drain * (t * 9. + k as f32 * 1.3).sin() * share;
            blob(
                lerp(neck, far - inward * r, share) + lag,
                cy + (t * 15. + k as f32 * 1.9).sin() * 3.5 * drain * share,
                r,
            );
        }
        bar(edge, tip_x, cy, thick);
        // What flows in the tendril: lumps running out while it reaches, and back into the body while it pulls.
        let flow = if pull > 0. { -1. } else { 1. };
        for k in 0..4 {
            let f = ((k as f32 / 4. + flow * t * 3.2) % 1. + 1.) % 1.;
            blob(
                lerp(edge, tip_x, f),
                cy + (t * 19. + k as f32 * 2.1).sin() * 2.,
                thick * (0.62 + 0.22 * (t * 13. + k as f32 * 1.7).sin()) * (PI * f).sin(),
            );
        }
        blob(tip_x, cy, tip_r);
        for drop in &drops {
            let i = drop.index as f32;
            let (rest_x, rest_y) = rest_seat(drop.across, drop.down);
            let (hx, hy) = in_body(rest_x, rest_y);
            // Each drop stirs on its own: a slow sway, different for every drop.
            let (sx, sy) = (
                (t * 17. + i * 1.7).sin() * 2.2 * alive,
                (t * 13. + i * 2.3).cos() * 2. * alive,
            );
            let r_rest = h * 0.3;
            if !drop.out {
                blob(hx + sx, hy + sy, r_rest * thin);
                continue;
            }
            // An outgoing drop is not carried back with the body: it waits where it rested.
            if drop.go <= 0. {
                blob(
                    rest_x + sx * 0.5,
                    rest_y + sy * 0.5,
                    r_rest * 0.8 + 1.5 * (t * 21. + i).sin(),
                );
                continue;
            }
            // Its seat in the tip, around the word, turning slowly while the tip holds it.
            let angle = i * 2.1 + t * 5.;
            let (tx, ty) = (
                tip_x + angle.cos() * tip_r * 0.55,
                cy + angle.sin() * tip_r * 0.4,
            );
            let sway = (PI * drop.go).sin() * (drop.down - 0.5) * h * 0.6;
            let mut x = lerp(rest_x, tx, drop.go);
            let mut y = lerp(rest_y, ty, drop.go) + sway;
            let mut r = lerp(r_rest * 0.8, 7., (PI * drop.go).sin() * 0.7 + drop.go * 0.3);
            if drop.back > 0. {
                // Thrown home from where the tip let it go, in an arc, landing soft.
                let settled = clamp01(drop.back);
                x = lerp(tx, hx, drop.back);
                y = lerp(ty, hy, settled) + (PI * settled).sin() * (drop.down - 0.5) * h * 0.8;
                r = lerp(r, r_rest * thin, settled);
            }
            blob(x + sx, y + sy, r);
        }
    });

    // The old word, digested: letters loosen and tremble, are pushed away from the word coming in, tumble, shrink and blur;
    // each becomes a dark bubble that rises and bursts.
    let digest = seg(t, 0.16, 0.78);
    let darker = {
        let (r, g, b) = scene.accent;
        let dim = |c: u8| (f32::from(c) * 0.72) as u8;
        (dim(r), dim(g), dim(b))
    };
    let old = lay(fonts, &scene.free, home, cy, width / 2. - PAD);
    let (count_x, count_y) = in_body(old.count.1, cy);
    extras(
        canvas,
        fonts,
        &old,
        scene,
        ink,
        1. - seg(digest, 0., 0.3),
        (count_x - old.count.1, count_y - cy),
    );
    let mut bubble = Paint::default();
    bubble.set_anti_alias(true);
    for (i, glyph) in old.letters.iter().enumerate() {
        let n = i as f32;
        let loose = seg(digest, n * 0.025, 0.42 + n * 0.025);
        let tremble = (t * 90. + n * 2.).sin() * 1.4 * seg(t, 0.18, 0.3) * (1. - loose);
        // Pushed away from the word coming in, toward the far end of the body, and down into it.
        let dx = inward * (14. + rnd(i, 1) * 46.) * loose;
        let dy = (rnd(i, 2) - 0.5) * 18. * loose + 10. * loose * loose;
        let turn = (rnd(i, 3) - 0.5) * 220. * loose;
        let (x, y) = in_body(glyph.1 + dx + tremble, cy + dy);
        letter(
            canvas,
            &fonts.word,
            glyph,
            (x, y),
            turn,
            1. - 0.85 * loose,
            loose * 2.2,
            sk_alpha(ink, 1. - seg(loose, 0.6, 1.)),
        );
        // The bubble it turns into, rising and bursting.
        let rise = seg(digest, 0.45 + n * 0.025, 0.95 + n * 0.005);
        if rise > 0. && rise < 1. {
            let by = y - 22. * rise;
            let r = 3.5 * (PI * (rise * 1.3).min(1.)).sin();
            bubble.set_style(PaintStyle::Fill);
            bubble.set_color(sk_alpha(darker, 1. - seg(rise, 0.8, 1.)));
            canvas.draw_circle((x, by), r.max(0.), &bubble);
            if rise > 0.82 {
                bubble.set_style(PaintStyle::Stroke);
                bubble.set_stroke_width(0.8);
                bubble.set_color(sk_alpha(darker, 1. - seg(rise, 0.82, 1.)));
                canvas.draw_circle((x, by), r.max(0.) * 1.8 * seg(rise, 0.82, 1.), &bubble);
            }
        }
    }

    // The new word, gripped and dragged: stretched while it is pulled hardest, its far letters trailing; it takes the slime's
    // ink as the slime covers it, and settles with the body.
    let covered = seg(t, 0.4, 0.6) > 0.5;
    let color = if covered { ink } else { scene.text };
    let new = lay(fonts, &scene.inside, word_x, cy, width / 2. - PAD);
    let (sx, sy) = if t > 0.6 {
        let settle = 1. + 0.07 * (PI * seg(t, 0.58, 0.85)).sin() * (1. - recoil * 0.4);
        (settle, settle)
    } else {
        (stretch, 1. / stretch.sqrt())
    };
    canvas.save();
    canvas.translate((word_x, cy));
    canvas.scale((sx, sy));
    canvas.translate((-word_x, -cy));
    for glyph in &new.letters {
        let lag = (glyph.1 - word_x) * inward * -0.25 * (PI * pull).sin();
        letter(
            canvas,
            &fonts.word,
            glyph,
            (glyph.1 + lag, cy),
            0.,
            1.,
            0.,
            sk(color),
        );
    }
    extras(canvas, fonts, &new, scene, color, 1., (0., 0.));
    canvas.restore();

    // The old word, written back by hand where the new one stood: a stroke drawn along each letter, then filled.
    let write = seg(t, 0.66, 1.);
    if write > 0. {
        let hand = lay(fonts, &scene.free, start, cy, width / 2. - PAD);
        for (i, glyph) in hand.letters.iter().enumerate() {
            let delay = i as f32 * (0.45 / hand.letters.len().saturating_sub(1).max(9) as f32);
            let own = seg(write, delay, 0.55 + delay);
            handwrite(canvas, &fonts.word, glyph, cy, ease_out(own), scene.text);
            letter(
                canvas,
                &fonts.word,
                glyph,
                (glyph.1, cy),
                0.,
                1.,
                0.,
                sk_alpha(scene.text, seg(own, 0.55, 1.)),
            );
        }
        extras(
            canvas,
            fonts,
            &hand,
            scene,
            scene.text,
            seg(write, 0.75, 1.),
            (0., 0.),
        );
    }
}

/// A letter's outline drawn as by a pen, `drawn` of each of its strokes so far.
fn handwrite(
    canvas: &Canvas,
    font: &Font,
    (text, x, width): &(char, f32, f32),
    cy: f32,
    drawn: f32,
    color: Rgb,
) {
    if drawn <= 0. {
        return;
    }
    let Some(glyph) = font
        .str_to_glyphs_vec(text.encode_utf8(&mut [0; 4]))
        .first()
        .copied()
    else {
        return;
    };
    let Some(path) = font.get_path(glyph) else {
        return;
    };
    let bounds = path.bounds();
    // A stroke of a letter is never longer than this, so a dash this long draws each stroke from its start.
    let length = 2.6 * (bounds.width() + bounds.height());
    let mut pen = Paint::default();
    pen.set_anti_alias(true);
    pen.set_style(PaintStyle::Stroke);
    pen.set_stroke_width(0.9);
    pen.set_color(sk(color));
    pen.set_path_effect(PathEffect::dash(&[length * drawn + 0.01, length * 2.], 0.));
    canvas.save();
    canvas.translate((x - width / 2., baseline(font, cy)));
    canvas.draw_path(&path, &pen);
    canvas.restore();
}

#[cfg(all(test, feature = "headless", not(target_os = "android")))]
mod headless {
    use super::*;
    use freya_testing::TestingRunner;

    #[test]
    fn pull_switch_reduced_motion_and_unsolicited_changes_land_at_rest() {
        let (mut runner, mut selection) = TestingRunner::new(
            || {
                let mut selection = use_consume::<State<(bool, bool)>>();
                let (second, reduced_motion) = selection();
                let option = |id: &str, label: &str| SwitchOption {
                    id: id.into(),
                    label: label.into(),
                    count: Some(12),
                    badge: Some(1),
                };
                PullSwitch {
                    options: Box::new([option("one", "First"), option("two", "Second")]),
                    chosen: if second { "two" } else { "one" }.into(),
                    side: Side::Right,
                    palette: crate::theme::DARK,
                    reduced_motion,
                    on_select: EventHandler::new(move |id: String| {
                        selection.set((id == "two", reduced_motion))
                    }),
                }
            },
            (300., HEIGHT).into(),
            |runner| runner.provide_root_context(|| State::create((false, true))),
            1.,
        );
        runner.set_fonts(std::collections::HashMap::from([(
            crate::font::FAMILY,
            crate::font::BYTES,
        )]));
        runner.set_default_fonts(&[std::borrow::Cow::Borrowed(crate::font::FAMILY)]);
        runner.animation_clock().enable();
        runner.sync_and_update();
        let first = runner.render().as_bytes().to_vec();
        runner.click_at((60., 28.));
        runner.sync_and_update();
        assert_eq!(selection(), (true, true));
        let second = runner.render().as_bytes().to_vec();
        assert_ne!(first, second);
        // Even with motion enabled, a stream of owner updates cannot start the pull animation.
        for n in 0..12 {
            let other = n % 2 == 1;
            selection.set((other, false));
            runner.sync_and_update();
            assert_eq!(
                runner.render().as_bytes(),
                if other { &second } else { &first }
            );
        }
        // A confirmed local gesture, unlike the same external change, starts a pull.
        // Do not advance the animation ticker: another gesture cannot interrupt this frame.
        runner.click_at((60., 28.));
        runner.sync_and_update();
        assert_eq!(selection(), (false, false));
        assert!(runner.render().as_bytes() != first.as_slice());
        runner.click_at((60., 28.));
        runner.sync_and_update();
        assert_eq!(selection(), (false, false));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The slime keeps its volume: what goes out into the tendril is what the body loses, all of it from the far end, which
    /// narrows as it drains.
    #[test]
    fn the_body_loses_what_the_tendril_takes() {
        let (length, height) = (170., 48.);
        let (same, far) = body_shape(length, height, 0.);
        assert!((same - length).abs() < 0.01 && (far - height).abs() < 0.01);
        for given in [500., 1500., 3000.] {
            let (shorter, narrower) = body_shape(length, height, given);
            let kept = shorter * (0.6 * height + 0.2 * (height + narrower));
            assert!(
                (kept - (length * height - given)).abs() < 0.5,
                "{given}: {kept}"
            );
            assert!(shorter < length && narrower < height);
        }
    }

    #[test]
    fn only_a_free_tap_or_inward_swipe_selects() {
        for (side, free, selected, dx) in
            [(Side::Right, 40., 160., 50.), (Side::Left, 160., 40., -50.)]
        {
            assert!(chooses_free(side, free, 100., 1., 0.));
            assert!(!chooses_free(side, selected, 100., 1., 0.));
            assert!(chooses_free(side, free, 100., dx, 3.));
            assert!(!chooses_free(side, free, 100., -dx, 3.));
            assert!(!chooses_free(side, free, 100., 2., 80.));
        }
    }

    /// The far half of the drops leaves for the tendril, the farthest last; all of them are home when the move ends.
    #[test]
    fn the_far_drops_leave_and_come_home() {
        for side in [Side::Left, Side::Right] {
            let early = drops(side, 0.12);
            assert_eq!(early.iter().filter(|drop| drop.out).count(), 6);
            let (far_column, near_column) = match side {
                Side::Right => (5, 3),
                Side::Left => (0, 2),
            };
            let gone = |column: usize| {
                early
                    .iter()
                    .filter(move |drop| drop.index % 6 == column)
                    .map(|drop| drop.go)
            };
            let far_most = gone(far_column).fold(0., f32::max);
            let near_least = gone(near_column).fold(1., f32::min);
            assert!(far_most < near_least, "{side:?}: {far_most} {near_least}");
            assert!(
                drops(side, 1.)
                    .iter()
                    .all(|drop| !drop.out || drop.back >= 1.)
            );
        }
    }
}
