//! A paper bird in the card of each device that is picked. It comes in from the edge of its card, beats its wings for as
//! long as somebody can see it, hurries while the files are held or going, and leaves when they have arrived. It never leaves the
//! card. With reduced motion, or while the window is not in front, it stands still and no frame is asked for.
use super::Frame;
use crate::{
    glyph,
    native::shell::{Rgb, ink, mixed},
};
use std::{
    cell::RefCell,
    f32::consts::{PI, TAU},
    time::{Duration, Instant},
};
use xen::{Fill, Outline, Rect, Scene, Shape};

/// The room a bird takes at the end of a card.
pub(super) const PERCH: f32 = 64.;
/// Drawings of one beat of the wings, enough that the tip moves about a pixel from one to the next, and tones of the paper between shade and light.
const POSES: usize = 128;
const TONES: usize = 6;
/// Two beats.
const ROUND: Duration = Duration::from_millis(2600);
/// How much faster the wings go while the files are held or on their way, and while the bird comes or goes.
const HURRY: f32 = 1.9;
const COMES: Duration = Duration::from_millis(900);
const GOES: Duration = Duration::from_millis(520);
/// The pose with the wings up, for a bird that stands still.
const STILL: usize = 32;

type Point = (f32, f32, f32);

/// The leaves of the folded paper at one moment of the beat, looking left. `x` runs from the beak to the tail, `y` up, `z` to the eye.
fn leaves(turn: f32) -> Vec<Vec<Point>> {
    // Down is quicker than up, the tips follow the roots, and the body answers to both.
    let root = 0.3 + 0.62 * (turn + 0.35 * turn.sin()).sin();
    let tip = root + 0.42 * (turn - 1.25).sin();
    let nod = 0.05 * (turn - 0.9).sin();
    let sway = 0.1 * (turn - 2.6).sin();
    let (beak, crown) = ((-1.02, 0.16 + nod, 0.), (-0.74, 0.4 + nod, 0.));
    let (chest, keel, tail) = (
        (-0.38, -0.12, 0.),
        (0.02, -0.36, 0.),
        (1.05, 0.34 + sway, 0.),
    );
    let mut leaves = Vec::with_capacity(16);
    for side in [1., -1.] {
        let nape = (-0.52, 0.1 + nod * 0.4, 0.05 * side);
        let back = (0.05, 0.1, 0.1 * side);
        let rump = (0.42, -0.1, 0.05 * side);
        leaves.extend([
            vec![beak, crown, nape],
            vec![crown, nape, chest],
            vec![nape, chest, back],
            vec![chest, keel, back],
            vec![keel, rump, back],
            vec![rump, tail, back],
        ]);
        let wing = |x: f32, inner: f32, outer: f32| {
            (
                x,
                0.08 + inner * root.sin() + outer * tip.sin(),
                side * (0.08 + inner * root.cos() + outer * tip.cos()),
            )
        };
        let (front, rear) = (wing(-0.2, 0.62, 0.), wing(0.42, 0.58, 0.));
        leaves.push(vec![wing(-0.3, 0., 0.), wing(0.36, 0., 0.), rear, front]);
        leaves.push(vec![front, rear, wing(0.3, 0.62, 0.78)]);
    }
    let lift = 0.14 * (turn - 2.2).sin();
    for point in leaves.iter_mut().flatten() {
        point.1 += lift;
    }
    leaves
}

/// A leaf as the eye sees it: how near it is, its tone and its corners.
type Flat = (f32, usize, Vec<(f32, f32)>);

/// A part of a drawing: its shape, where it stands in the bird's square in pixels of the screen, and its tone.
type Part = (Shape, Rect, usize);

/// One pose as flat shapes from the far side to the near one, for a bird of `side` pixels. Each is cut to its own whole pixels: the
/// engine keeps every one it has drawn, and most of the square is empty.
fn fold(pose: usize, side: f32) -> Vec<Part> {
    let (yaw, pitch) = (38_f32.to_radians(), 24_f32.to_radians());
    const LIGHT: Point = (-0.348, 0.795, 0.497);
    let mut flat: Vec<Flat> = leaves(pose as f32 / POSES as f32 * TAU)
        .into_iter()
        .map(|leaf| {
            let to = |a: usize| {
                (
                    leaf[a].0 - leaf[0].0,
                    leaf[a].1 - leaf[0].1,
                    leaf[a].2 - leaf[0].2,
                )
            };
            let (u, v) = (to(1), to(2));
            let normal = (
                u.1 * v.2 - u.2 * v.1,
                u.2 * v.0 - u.0 * v.2,
                u.0 * v.1 - u.1 * v.0,
            );
            let size = (normal.0.powi(2) + normal.1.powi(2) + normal.2.powi(2)).sqrt();
            let lit = (normal.0 * LIGHT.0 + normal.1 * LIGHT.1 + normal.2 * LIGHT.2).abs()
                / size.max(f32::EPSILON);
            let mut depth = 0.;
            let mut points: Vec<_> = leaf
                .iter()
                .map(|&(x, y, z)| {
                    let near = z * yaw.cos() - x * yaw.sin();
                    depth += (y * pitch.sin() + near * pitch.cos()) / leaf.len() as f32;
                    (
                        side * (0.5 + 0.36 * (x * yaw.cos() + z * yaw.sin())),
                        side * (0.56 - 0.36 * (y * pitch.cos() - near * pitch.sin())),
                    )
                })
                .collect();
            // All leaves run the same way round, so that two in one shape never cancel each other.
            let round: f32 = (0..points.len())
                .map(|at| {
                    let (a, b) = (points[at], points[(at + 1) % points.len()]);
                    a.0 * b.1 - b.0 * a.1
                })
                .sum();
            if round < 0. {
                points.reverse();
            }
            (depth, (lit * (TONES - 1) as f32).round() as usize, points)
        })
        .collect();
    flat.sort_by(|a, b| a.0.total_cmp(&b.0));
    flat.chunk_by(|a, b| a.1 == b.1)
        .map(|leaves| {
            let mut outline = Outline::new();
            for (_, _, points) in leaves {
                for (at, &(x, y)) in points.iter().enumerate() {
                    outline = if at == 0 {
                        outline.move_to(x, y)
                    } else {
                        outline.line_to(x, y)
                    };
                }
                outline = outline.close();
            }
            let corners = || leaves.iter().flat_map(|leaf| &leaf.2);
            let (mut left, mut top) = (f32::INFINITY, f32::INFINITY);
            let (mut right, mut foot) = (f32::NEG_INFINITY, f32::NEG_INFINITY);
            for &(x, y) in corners() {
                (left, top) = (left.min(x.floor()), top.min(y.floor()));
                (right, foot) = (right.max(x.ceil()), foot.max(y.ceil()));
            }
            let bounds = Rect::new(left, top, right - left, foot - top);
            let shape = Shape::builder(bounds).fill(&outline, Fill::NonZero).build();
            (shape, bounds, leaves[0].1)
        })
        .collect()
}

/// Paint a pose with its square at `place`; `pixels` are what one unit is on the screen.
fn paint<A: Copy>(
    scene: &mut Scene<A>,
    place: Rect,
    pixels: f32,
    pose: usize,
    tones: &[Rgb; TONES],
) {
    thread_local! {
        static FOLDED: RefCell<(f32, Vec<Vec<Part>>)> = const { RefCell::new((0., Vec::new())) };
    }
    let side = (place.w * pixels).round();
    FOLDED.with_borrow_mut(|(drawn_for, folded)| {
        if *drawn_for != side {
            (*drawn_for, *folded) = (side, vec![Vec::new(); POSES]);
        }
        let drawn = &mut folded[pose];
        if drawn.is_empty() {
            *drawn = fold(pose, side);
        }
        // The parts share one corner on a whole pixel, so that they always meet.
        let corner = ((place.x * pixels).round(), (place.y * pixels).round());
        for (shape, part, tone) in drawn {
            let place = Rect::new(
                (corner.0 + part.x) / pixels,
                (corner.1 + part.y) / pixels,
                part.w / pixels,
                part.h / pixels,
            );
            scene.shape(place, shape, ink(tones[*tone]));
        }
    });
}

/// The pose at a part of the round, from 0 to 1: two beats, one a little quicker than the other. The wings never come near a stop: moved
/// slowly, they would go from drawing to drawing for the eye to count.
fn pose(round: f32) -> usize {
    let part = round.rem_euclid(1.);
    let beats = 2. * (part - 0.3 * (TAU * part).sin() / TAU);
    ((beats.fract() * POSES as f32) as usize).min(POSES - 1)
}

/// One bird, and the device in whose card it is.
struct Bird {
    of: u64,
    /// When it set out from the edge of the card, until it is at its place.
    came: Option<Instant>,
    /// When it set out to leave.
    left: Option<Instant>,
    /// How far its wings are in their round. It goes on from there, however fast they go.
    round: f32,
}

#[derive(Default)]
pub(super) struct Birds {
    /// Whether the page was drawn before: a device picked earlier has its bird when the page opens.
    open: bool,
    here: Vec<Bird>,
    last: Option<Instant>,
    /// The window is not in front.
    away: bool,
}

impl Birds {
    pub(super) fn focus(&mut self, focused: bool) {
        self.away = !focused;
    }

    /// Follow what is picked, and let the wings go on by the time since the last frame.
    fn follow(&mut self, picked: &[u64], arrived: bool, hurry: bool, still: bool, now: Instant) {
        let since = self
            .last
            .replace(now)
            .map_or(Duration::ZERO, |last| now.saturating_duration_since(last))
            // A bird nobody looked at does not make up for it.
            .min(Duration::from_millis(100));
        for (at, &of) in picked.iter().enumerate().filter(|_| !arrived) {
            match self.here.iter_mut().find(|bird| bird.of == of) {
                Some(bird) if bird.left.is_some() => {
                    (bird.came, bird.left) = (Some(now), None);
                }
                Some(_) => {}
                None => self.here.push(Bird {
                    of,
                    came: self.open.then_some(now),
                    left: None,
                    // No two beat together.
                    round: at as f32 * 0.37,
                }),
            }
        }
        for bird in &mut self.here {
            if arrived || !picked.contains(&bird.of) {
                bird.left.get_or_insert(now);
            }
            let fast = hurry || bird.came.is_some() || bird.left.is_some();
            let speed = if fast { HURRY } else { 1. };
            bird.round += speed * since.as_secs_f32() / ROUND.as_secs_f32();
        }
        self.here.retain(|bird| {
            bird.left
                .is_none_or(|left| !still && now.saturating_duration_since(left) < GOES)
        });
        self.open = true;
    }
}

/// What the birds are drawn over in this frame.
pub(super) struct Ground<'a> {
    /// Every device's card, and whether the device can be reached.
    pub cards: &'a [(u64, Rect, bool)],
    pub picked: &'a [u64],
    /// The circle is held to send, or the files are going.
    pub hurry: bool,
    /// Everything arrived, and the circle still says so.
    pub arrived: bool,
}

/// A bird's place in its card.
fn perch(card: Rect) -> Rect {
    card.at(card.w - PERCH - 6., (card.h - PERCH) / 2., PERCH, PERCH)
}

impl Frame<'_> {
    pub(super) fn send_birds(&mut self, birds: &mut Birds, ground: &Ground<'_>, reduced: bool) {
        let now = self.scene.now();
        let still = reduced || birds.away;
        birds.follow(ground.picked, ground.arrived, ground.hurry, still, now);
        let p = self.palette;
        let pixels = self.scene.system_scale * self.scene.ui_scale;
        let tones: [Rgb; TONES] = std::array::from_fn(|at| {
            let lit = at as f32 / (TONES - 1) as f32;
            if lit < 0.75 {
                glyph::dim(p.send, p.background, 0.45 + 0.73 * lit)
            } else {
                mixed((255, 255, 255), p.send, 300. * (lit - 0.7))
            }
        });
        let part = |since: Instant, whole: Duration| {
            now.saturating_duration_since(since).as_secs_f32() / whole.as_secs_f32()
        };
        let mut flies = false;
        for bird in &mut birds.here {
            let Some(&(_, card, reached)) = ground.cards.iter().find(|(of, ..)| *of == bird.of)
            else {
                continue;
            };
            bird.came = bird.came.filter(|came| !still && part(*came, COMES) < 1.);
            if self.scene.visible(card).h <= 0. {
                continue;
            }
            let place = perch(card);
            if !reached {
                let faded = tones.map(|tone| glyph::dim(tone, p.surface, 0.45));
                paint(self.scene, place, pixels, STILL, &faded);
                continue;
            }
            let (mut x, mut y) = (0., 0.);
            if let Some(came) = bird.came {
                // From beyond the edge, slower as it nears its place, on a shallow bow.
                let left = 1. - part(came, COMES);
                x = (PERCH + 14.) * left.powi(3);
                y = -10. * (PI * left).sin() * left;
            }
            if let Some(left) = bird.left {
                let gone = part(left, GOES).min(1.);
                x = -16. * gone;
                y = -(card.h + PERCH) / 2. * gone * gone;
            }
            let shown = if still { STILL } else { pose(bird.round) };
            let inside = card.inset(2., 2.);
            self.scene.clip(inside, |scene| {
                paint(scene, place.at(x, y, PERCH, PERCH), pixels, shown, &tones);
            });
            if !still {
                flies = true;
            }
        }
        if ground.arrived {
            for (of, card, _) in ground.cards {
                if ground.picked.contains(of) && birds.here.iter().all(|bird| bird.of != *of) {
                    let mark = perch(*card).inset(21., 21.);
                    super::super::icons::plain(self.scene, mark, "sent", p.good, 1.);
                }
            }
        }
        if flies {
            self.scene.request_frame_in(Duration::from_millis(8));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_bird_comes_only_on_the_open_page_goes_when_the_files_arrive_and_comes_back_after() {
        let start = Instant::now();
        let later = |ms| start + Duration::from_millis(ms);
        let mut birds = Birds::default();
        birds.follow(&[1], false, false, false, start);
        assert!(
            birds.here[0].came.is_none(),
            "picked before the page opened"
        );
        birds.follow(&[1, 2], false, false, false, later(10));
        assert_eq!(birds.here[1].came, Some(later(10)));
        birds.follow(&[2], false, false, false, later(20));
        assert_eq!(birds.here[0].left, Some(later(20)));
        birds.follow(&[2], true, false, false, later(30));
        birds.follow(&[2], true, false, false, later(1000));
        assert!(birds.here.is_empty());
        birds.follow(&[2], false, false, false, later(5000));
        assert_eq!(birds.here[0].came, Some(later(5000)));
        // Without motion it is gone at once, so that the mark of what arrived can stand in its place.
        birds.follow(&[2], true, false, true, later(5010));
        assert!(birds.here.is_empty());
    }

    #[test]
    fn every_frame_of_a_round_shows_another_pose_and_a_hurry_is_faster() {
        let frame = 1. / 60. / ROUND.as_secs_f32();
        for at in 0..(1. / frame) as usize {
            let (now, next) = (pose(at as f32 * frame), pose((at + 1) as f32 * frame));
            assert_ne!(now, next, "the wings stand still at {at}");
        }
        let start = Instant::now();
        let after = |hurry| {
            let mut birds = Birds::default();
            for at in 0..10 {
                birds.follow(
                    &[1],
                    false,
                    hurry,
                    false,
                    start + Duration::from_millis(16 * at),
                );
            }
            birds.here[0].round
        };
        assert!(after(true) > 1.8 * after(false));
        for pose in 0..POSES {
            assert!(!fold(pose, 64.).is_empty());
        }
    }
}
