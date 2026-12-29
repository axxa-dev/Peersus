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

/// The signs that are not shut: each opens, stands open or closes.
#[derive(Default)]
pub(crate) struct Near {
    ways: RefCell<Vec<Way>>,
    /// When the last frame with a sign in it began. A sign that was not in it is at rest, whatever it did when it was last seen.
    frame: Cell<Option<Instant>>,
}

/// A sign on its way: whose it is, whether it opens, when it set out, how far open it was then, and the last frame it was in.
#[derive(Clone, Copy)]
struct Way {
    of: Action,
    opens: bool,
    since: Instant,
    from: f32,
    seen: Instant,
}

impl Near {
    /// How far the sign of `action` is open in the frame of `now`, and whether it moves on. It opens while somebody is `here`, and one
    /// that `stands` for what is on show is open at once. Afterwards it closes from where it is, however many others do. With `reduced`
    /// motion it is open or it is not, and so it is when motion returns.
    fn sign(
        &self,
        action: Action,
        here: bool,
        stands: bool,
        reduced: bool,
        now: Instant,
    ) -> (f32, bool) {
        let mut ways = self.ways.borrow_mut();
        if let Some(last) = self.frame.replace(Some(now))
            && last != now
        {
            ways.retain(|way| way.seen == last);
        }
        let opens = here || stands;
        if reduced {
            ways.retain(|way| way.of != action);
            if opens {
                ways.push(Way {
                    of: action,
                    opens,
                    since: now,
                    from: 1.,
                    seen: now,
                });
            }
            return (f32::from(u8::from(opens)), false);
        }
        let at = match ways.iter().position(|way| way.of == action) {
            Some(at) => at,
            None if opens => {
                ways.push(Way {
                    of: action,
                    opens,
                    since: now,
                    from: if stands { 1. } else { 0. },
                    seen: now,
                });
                ways.len() - 1
            }
            None => return (0., false),
        };
        let way = &mut ways[at];
        way.seen = now;
        if way.opens != opens {
            (way.from, way.since, way.opens) = (way.at(now).0, now, opens);
        }
        let (open, moves) = way.at(now);
        if !opens && !moves {
            ways.swap_remove(at);
        }
        (open, moves)
    }
}

impl Way {
    const OPENS: Duration = Duration::from_millis(340);
    const CLOSES: Duration = Duration::from_millis(200);

    /// How far it is open at `now`, and whether it moves on. It goes a little too far and comes back, and closes without that.
    fn at(&self, now: Instant) -> (f32, bool) {
        let (to, whole) = if self.opens {
            (1., Self::OPENS)
        } else {
            (0., Self::CLOSES)
        };
        let part = now.saturating_duration_since(self.since).as_secs_f32() / whole.as_secs_f32();
        if part >= 1. || self.from == to {
            return (to, false);
        }
        let left = part - 1.;
        let past = if self.opens { 1.2 } else { 0. };
        let eased = 1. + (past + 1.) * left.powi(3) + past * left.powi(2);
        (self.from + (to - self.from) * eased, true)
    }
}

impl Frame<'_> {
    /// How far the sign of `action` is open: nothing at rest, one while somebody is at it, a little more on the way there. Somebody is
    /// at the one control the pointer is over, a finger presses or the keyboard is at, in this order. Frames are asked for only
    /// while the sign moves; with reduced motion it does not move, it is open or it is not.
    pub(super) fn near(&mut self, action: Action) -> f32 {
        self.near_or(action, false)
    }

    /// The same of a control whose sign stays open while it `stands` for what is on show.
    pub(super) fn near_or(&mut self, action: Action, stands: bool) -> f32 {
        let told = &self.scene.feedback;
        let here = told.hovered.or(told.pressed).or(told.focused) == Some(action);
        let near = &self.faces.near;
        let (open, moves) = near.sign(action, here, stands, self.reduced, self.scene.now());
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
        let way = |from, opens| Way {
            of: Action::Chooser,
            opens,
            since,
            from,
            seen: since,
        };
        let after = |part: f32, whole: Duration| since + whole.mul_f32(part);
        let open = |part| way(0., true).at(after(part, Way::OPENS));
        assert_eq!(open(0.), (0., true));
        assert!(open(0.7).0 > 1. && open(0.7).0 < 1.1, "{:?}", open(0.7));
        assert_eq!(open(1.), (1., false));
        let close = |part| way(0.4, false).at(after(part, Way::CLOSES));
        assert_eq!(close(0.), (0.4, true));
        assert!(close(0.5).0 > 0. && close(0.5).0 < 0.2, "{:?}", close(0.5));
        assert_eq!(close(1.), (0., false));
    }

    /// Signs of a window as its frames go by: which are painted, at which one somebody is, and which one stands for what is on show.
    struct Row {
        near: Near,
        now: Instant,
    }

    impl Row {
        fn frame<const N: usize>(
            &mut self,
            after_ms: u64,
            painted: [u16; N],
            at: Option<u16>,
            stands: Option<u16>,
        ) -> [f32; N] {
            self.now += Duration::from_millis(after_ms);
            painted.map(|one| {
                let (here, stands) = (at == Some(one), stands == Some(one));
                self.near
                    .sign(Action::Choose(one), here, stands, false, self.now)
                    .0
            })
        }
    }

    fn row() -> Row {
        Row {
            near: Near::default(),
            now: Instant::now(),
        }
    }

    #[test]
    fn every_sign_that_was_left_closes_from_where_it_is_however_fast_the_next_are_come_to() {
        let mut row = row();
        row.frame(0, [0, 1, 2], Some(0), None);
        let [first, ..] = row.frame(100, [0, 1, 2], Some(1), None);
        assert!(first > 0.5, "{first}");
        let [first_later, second, _] = row.frame(40, [0, 1, 2], Some(2), None);
        assert!(
            first_later > 0.1 && first_later < first,
            "{first_later} after {first}"
        );
        let [first_last, second_later, third] = row.frame(16, [0, 1, 2], Some(2), None);
        assert!(first_last > 0. && first_last < first_later);
        assert!(second_later > 0. && second_later < second);
        assert!(third > 0.);
        assert_eq!(row.frame(400, [0, 1, 2], Some(2), None), [0., 0., 1.]);
        assert_eq!(row.near.ways.borrow().len(), 1);
    }

    #[test]
    fn a_sign_that_was_not_painted_for_a_while_comes_back_at_rest() {
        let mut row = row();
        row.frame(0, [0, 1], Some(0), None);
        assert_eq!(row.frame(400, [0, 1], Some(0), None), [1., 0.]);
        // Scrolled away with the pointer over it, which then leaves for a place where nothing is.
        row.frame(16, [1], Some(0), None);
        row.frame(16, [1], None, None);
        assert_eq!(row.frame(1000, [0, 1], None, None), [0., 0.]);
    }

    #[test]
    fn a_sign_that_stood_for_what_is_on_show_closes_from_open_however_it_was_opened() {
        let mut row = row();
        assert_eq!(row.frame(0, [0, 1], None, Some(0)), [1., 0.]);
        let [left, come] = row.frame(16, [0, 1], Some(1), Some(1));
        assert_eq!((left, come), (1., 1.));
        let [left, _] = row.frame(100, [0, 1], Some(1), Some(1));
        assert!(left > 0. && left < 0.5, "{left}");
        // Come to, chosen halfway and given up at once: no frame shows it further open than the next one closes it from.
        let mut row = self::row();
        row.frame(0, [0, 1], Some(0), None);
        let [chosen, _] = row.frame(100, [0, 1], Some(0), Some(0));
        let [given_up, _] = row.frame(1, [0, 1], None, Some(1));
        assert!((chosen - given_up).abs() < 0.05, "{chosen} {given_up}");
    }
}
