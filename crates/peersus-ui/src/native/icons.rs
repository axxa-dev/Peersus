//! The application's pictures (`crate::signs`) as shapes of the engine, in the colours the same rules give them everywhere, and how
//! far each is open: at rest until somebody comes to it.
use super::{
    Action,
    shell::{Frame, ink},
};
use crate::{
    glyph,
    signs::{self, Ink},
};
use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    time::{Duration, Instant},
};
use xen::{Rect, Scene, Shape};

type Rgb = (u8, u8, u8);

/// Into how many drawings the way from rest to open is cut: about one for each frame of a 60 Hz screen.
const STEPS: f32 = 18.;
/// The most drawings kept of layers on their way. How a layer is at rest and in the end is kept for good.
const ON_THE_WAY: usize = 96;

/// The shape of one layer of one sign at a step of its way, read the first time it is asked for. One that cannot be read draws
/// nothing.
fn shape(sign: usize, layer: usize, step: i8) -> Option<Shape> {
    type Read = HashMap<(usize, usize, i8), Option<Shape>>;
    thread_local! {
        static STANDS: RefCell<Read> = RefCell::default();
        static MOVES: RefCell<Read> = RefCell::default();
    }
    let stands = step == 0 || f32::from(step) == STEPS;
    let read = if stands { &STANDS } else { &MOVES };
    read.with_borrow_mut(|read| {
        let key = (sign, layer, step);
        if !stands && read.len() >= ON_THE_WAY && !read.contains_key(&key) {
            read.clear();
        }
        read.entry(key)
            .or_insert_with(|| {
                let drawn = signs::ALL[sign].layers[layer].svg(f32::from(step) / STEPS);
                xen_vector::shape(drawn.as_bytes()).ok()
            })
            .clone()
    })
}

/// What the layers of a sign are drawn in. `None` leaves a layer out.
struct Inks {
    line: Rgb,
    seal: Rgb,
    soft: Rgb,
    tone: Option<Rgb>,
    mark: Option<Rgb>,
    /// What the sign lies on, when that is known.
    page: Option<Rgb>,
}

fn paint<A: Copy>(scene: &mut Scene<A>, rect: Rect, name: &str, inks: Inks, open: f32) {
    let Some(sign) = signs::named(name) else {
        return;
    };
    let step = (open * STEPS).round() as i8;
    for (at, layer) in signs::ALL[sign].layers.iter().enumerate() {
        let (colour, under) = match layer.ink {
            Ink::Line => (Some(inks.line), inks.page),
            Ink::Seal => (Some(inks.seal), inks.page),
            Ink::Soft => (Some(inks.soft), inks.page),
            Ink::Tone => (inks.tone, inks.page),
            Ink::Mark => (inks.mark, Some(inks.seal)),
        };
        let shown = layer.shown(open);
        let Some(colour) = colour.filter(|_| shown > 0.) else {
            continue;
        };
        let Some(shape) = shape(sign, at, if layer.moves() { step } else { 0 }) else {
            continue;
        };
        match under {
            // One flat ink on another: what is seen of it is a colour between them.
            Some(under) => scene.shape(rect, &shape, ink(glyph::dim(colour, under, shown))),
            None => scene.opacity(shown, |scene| scene.shape(rect, &shape, ink(colour))),
        }
    }
}

/// One picture in one colour, `open` so far.
pub(super) fn plain<A: Copy>(scene: &mut Scene<A>, rect: Rect, name: &str, colour: Rgb, open: f32) {
    let inks = Inks {
        line: colour,
        seal: colour,
        soft: colour,
        tone: None,
        mark: None,
        page: None,
    };
    paint(scene, rect, name, inks, open);
}

/// A picture on a ground of `page`, `open` so far: its seal in `fill`, the detail on the seal in what can be read there, and its
/// line in `line` or, where that would be lost on the page, in what can be read on it.
pub(super) fn on<A: Copy>(
    scene: &mut Scene<A>,
    rect: Rect,
    name: &str,
    (fill, line, page): (Rgb, Rgb, Rgb),
    open: f32,
) {
    let line = glyph::line_on_page(line, page);
    let inks = Inks {
        line,
        seal: fill,
        soft: glyph::soft_of(fill),
        tone: Some(glyph::dim(fill, page, 0.2)),
        mark: Some(glyph::detail_on(line, fill)),
        page: Some(page),
    };
    paint(scene, rect, name, inks, open);
}

/// The control somebody is at, whose sign opens, and the one that was left last, whose sign closes.
#[derive(Default)]
pub(crate) struct Near {
    here: Cell<Option<Way>>,
    left: Cell<Option<Way>>,
}

/// A sign on its way: whose it is, when it set out, and how far open it was then.
#[derive(Clone, Copy)]
struct Way {
    of: Action,
    since: Instant,
    from: f32,
}

impl Way {
    const OPENS: Duration = Duration::from_millis(340);
    const CLOSES: Duration = Duration::from_millis(200);

    /// How far it is open at `now`, and whether it moves on. It goes a little too far and comes back, and closes without that.
    fn at(&self, now: Instant, opens: bool) -> (f32, bool) {
        let (to, whole) = if opens {
            (1., Self::OPENS)
        } else {
            (0., Self::CLOSES)
        };
        let part = now.saturating_duration_since(self.since).as_secs_f32() / whole.as_secs_f32();
        if part >= 1. {
            return (to, false);
        }
        let left = part - 1.;
        let past = if opens { 1.2 } else { 0. };
        let eased = 1. + (past + 1.) * left.powi(3) + past * left.powi(2);
        (self.from + (to - self.from) * eased, true)
    }
}

impl Frame<'_> {
    /// How far the sign of `action` is open: nothing at rest, one while somebody is at it, a little more on the way there. Somebody is
    /// at the one control the pointer is over, a finger presses or the keyboard is at, in this order. Frames are asked for only
    /// while the sign moves; with reduced motion it does not move, it is open or it is not.
    pub(super) fn near(&mut self, action: Action) -> f32 {
        let told = &self.scene.feedback;
        let is_here = told.hovered.or(told.pressed).or(told.focused) == Some(action);
        if self.reduced {
            return f32::from(u8::from(is_here));
        }
        let (near, now) = (&self.faces.near, self.scene.now());
        let mine = |way: Option<Way>| way.filter(|way| way.of == action);
        let (here, left) = (mine(near.here.get()), mine(near.left.get()));
        let turned = |from| Way {
            of: action,
            since: now,
            from,
        };
        let (open, moves) = match (is_here, here, left) {
            (true, Some(way), _) => way.at(now, true),
            // Come to: from where it is, if it was still closing.
            (true, None, left) => {
                let from = left.map_or(0., |way| way.at(now, false).0);
                if near.left.get().is_some_and(|way| way.of == action) {
                    near.left.set(None);
                }
                // The one that was here has been left, whether or not it is drawn before this one.
                if let Some(other) = near.here.replace(Some(turned(from))) {
                    let from = other.at(now, true).0;
                    near.left.set(Some(Way {
                        since: now,
                        from,
                        ..other
                    }));
                }
                (from, true)
            }
            (false, Some(way), _) => {
                let from = way.at(now, true).0;
                near.here.set(None);
                near.left.set(Some(turned(from)));
                (from, true)
            }
            (false, None, Some(way)) => {
                let (open, moves) = way.at(now, false);
                if !moves {
                    near.left.set(None);
                }
                (open, moves)
            }
            (false, None, None) => (0., false),
        };
        if moves {
            self.scene.request_frame_in(Duration::from_millis(16));
        }
        open
    }
}

/// A line one unit wide along the inside of `rect`'s edge, over whatever is under it.
pub(super) fn ring<A: Copy>(scene: &mut Scene<A>, rect: Rect, radius: f32, colour: Rgb) {
    scene.ring(rect, radius, 1., ink(colour));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_layer_of_every_sign_can_be_read_at_rest_on_its_way_and_a_little_past_its_end() {
        for (at, sign) in signs::ALL.iter().enumerate() {
            for layer in 0..sign.layers.len() {
                for step in [0, 1, 9, STEPS as i8, STEPS as i8 + 2] {
                    let shape = shape(at, layer, step);
                    let drawn = shape.is_some_and(|shape| !shape.parts().is_empty());
                    assert!(drawn, "{} {layer} at {step}", sign.name);
                }
            }
        }
    }

    #[test]
    fn a_sign_opens_a_little_too_far_and_comes_back_and_closes_from_where_it_is() {
        let since = Instant::now();
        let way = |from| Way {
            of: Action::Chooser,
            since,
            from,
        };
        let after = |part: f32, whole: Duration| since + whole.mul_f32(part);
        let open = |part| way(0.).at(after(part, Way::OPENS), true);
        assert_eq!(open(0.), (0., true));
        assert!(open(0.7).0 > 1. && open(0.7).0 < 1.1, "{:?}", open(0.7));
        assert_eq!(open(1.), (1., false));
        let close = |part| way(0.4).at(after(part, Way::CLOSES), false);
        assert_eq!(close(0.), (0.4, true));
        assert!(close(0.5).0 > 0. && close(0.5).0 < 0.2, "{:?}", close(0.5));
        assert_eq!(close(1.), (0., false));
    }
}
