//! One line of text that may be wider than the room it is given, and what it does then: the three choices of
//! [`LineOverflow`], the contract's own, which the application's cut texts and an extension's [`Node::Text`] share.
//!
//! * [`LineOverflow::Ellipsis`]: cut with an ellipsis, as any label.
//! * [`LineOverflow::Scroll`]: cut with an ellipsis while nobody looks at it; while the pointer rests on it, it glides to its end
//!   and back, and a wheel scrolls it; a touch glides it once. Nothing is mounted for the glide until then.
//! * [`LineOverflow::Glide`]: never cut; it glides by itself to its end and back while it is on screen (the credits of About).
//!
//! A glide rests at each end with nothing drawn for it; once the person scrolls or touches the line it stays where they leave it.
//! A line that fits does not move, and nothing moves with reduced motion (the window's [`crate::motion::reduced`]), while the
//! line is off screen or while its window is not the one in front. Where the line stands at each moment is [`Glide`], which
//! knows no toolkit and is tested on its own.
//!
//! [`Node::Text`]: peersus_api::elements::Node::Text
use freya::prelude::*;
use peersus_api::elements::LineOverflow;

/// How an overflowing line moves when nobody touches it: a rest at the start, a glide to the end, a rest there and a
/// glide back, again and again.
pub struct Glide;

impl Glide {
    /// How long the line rests at each end, in milliseconds: long enough to read the start, and the end.
    pub const PAUSE_MS: u64 = 1600;
    /// How long a line that is pointed at waits before it first moves, in milliseconds: the rest a tooltip asks for, so that a
    /// pointer passing over a list moves nothing.
    pub const ASKED_MS: u64 = crate::tooltip::REST_MS;
    /// How fast it glides, in pixels a second: slow enough to read while it moves.
    pub const PX_PER_S: f32 = 32.;
    /// Less than this much overflow, in pixels, is a line that fits.
    pub const FITS: f32 = 0.5;

    /// How long one glide over `overflow` pixels takes, in milliseconds. Never zero.
    pub fn travel_ms(overflow: f32) -> u64 {
        ((overflow.max(0.) / Self::PX_PER_S) * 1000.)
            .round()
            .max(1.) as u64
    }

    /// How much wider the line is than its row, from a scroll view's (content, viewport) bounds; nothing before it is laid out.
    pub fn overflow(bounds: Option<(ScrollSize, ScrollSize)>) -> f32 {
        bounds
            .map(|(content, viewport)| (content.width - viewport.width).max(0.) as f32)
            .unwrap_or(0.)
    }

    /// How far the line is scrolled, in pixels from its start, after `glides` glides, the last of them at `progress`
    /// (0 to 1): the odd ones go to the end, the even ones come back, and between two the line rests where the last
    /// one left it.
    pub fn offset(glides: u64, progress: f32, overflow: f32) -> f32 {
        if overflow < Self::FITS || glides == 0 {
            return 0.;
        }
        // Smoothstep: no jolt where a glide meets a rest.
        let t = progress.clamp(0., 1.);
        let eased = t * t * (3. - 2. * t);
        if glides % 2 == 1 {
            overflow * eased
        } else {
            overflow * (1. - eased)
        }
    }

    /// Whether a line asked to glide once has nothing more to show: it has glided to its end and back, or it fits.
    pub fn done(glides: u64, progress: f32, overflow: f32) -> bool {
        overflow < Self::FITS || (glides >= 2 && progress >= 1.)
    }
}

/// One line of the application's own that may be cut (a name, a status, a value a person typed): [`LineOverflow::Scroll`], so that
/// what is cut can be read by resting the pointer on it.
pub fn scroll(words: Label) -> Element {
    line(words, LineOverflow::Scroll)
}

/// `words` drawn on one line, doing with what does not fit what `overflow` says. `words` is the label as it would be drawn alone
/// (its colour, size, face, and the width it is given); only its line count and what it does at its end are decided here.
pub fn line(words: Label, overflow: LineOverflow) -> Element {
    match overflow {
        LineOverflow::Ellipsis => cut(words).into(),
        LineOverflow::Scroll => Pointed {
            words: Words(words),
        }
        .into(),
        LineOverflow::Glide => rect()
            .width(Size::fill())
            .child(Glider {
                words: Words(free(words)),
                first_rest_ms: Glide::PAUSE_MS,
                once: None,
            })
            .into(),
    }
}

/// The line as it rests: cut with an ellipsis.
fn cut(words: Label) -> Label {
    words.max_lines(1).text_overflow(TextOverflow::Ellipsis)
}

/// The line as it scrolls: as wide as its words, inside a row that is as wide as the room.
fn free(words: Label) -> Label {
    words
        .max_lines(1)
        .width(Size::auto())
        .max_width(Size::Inner)
        .text_overflow(TextOverflow::Clip)
}

/// A label that can be compared, so that a line is drawn again only when its words or their look change.
#[derive(Clone)]
struct Words(Label);

impl PartialEq for Words {
    fn eq(&self, other: &Self) -> bool {
        Element::from(self.0.clone()) == Element::from(other.0.clone())
    }
}

/// [`LineOverflow::Scroll`]: the cut line, and while the pointer is on it, the same box holding the whole line, which glides.
/// Where nothing may move, a mouse still scrolls the whole line with its wheel, and a finger, which has no wheel, is shown all of
/// it still, wrapped in its own box, for as long as it holds it.
#[derive(PartialEq)]
struct Pointed {
    words: Words,
}

impl Component for Pointed {
    fn render(&self) -> impl IntoElement {
        // Whether the line is shown whole, and to what: a mouse holds it for as long as it rests on it, a touch for one glide.
        let mut pointed = use_state(|| None::<Asked>);
        // The box the cut line takes, measured as it rests: the whole line is shown in exactly that box, so nothing around it
        // moves when it is pointed at.
        let mut rest = use_state(|| None::<Size2D>);
        // A finger on the line, where nothing may move.
        let mut held = use_state(|| false);
        let reduced = crate::motion::reduced();
        match (pointed(), rest()) {
            (Some(asked), Some(size)) => rect()
                .width(Size::px(size.width))
                .height(Size::px(size.height))
                // A finger's lifting is also the pointer leaving: only a mouse ends the glide by going away.
                .on_pointer_out(move |_| {
                    if asked == Asked::Mouse {
                        pointed.set(None);
                    }
                })
                .child(Glider {
                    words: Words(free(self.words.0.clone())),
                    first_rest_ms: Glide::ASKED_MS,
                    // A finger leaves no pointer resting on the line: it is cut again once it is back at its start.
                    once: (asked == Asked::Touch)
                        .then(|| EventHandler::new(move |()| pointed.set(None))),
                })
                .into_element(),
            // Held by a finger where nothing may move: every word, wrapped, until the finger lifts.
            _ if reduced && held() => self
                .words
                .0
                .clone()
                .max_lines(None)
                .on_capture_global_pointer_up(move |_| held.set_if_modified(false))
                .into_element(),
            _ => cut(self.words.0.clone())
                .on_sized(move |e: Event<SizedEventData>| rest.set_if_modified(Some(e.area.size)))
                .on_pointer_over(move |e: Event<PointerEventData>| match &*e {
                    PointerEventData::Mouse(_) => pointed.set_if_modified(Some(Asked::Mouse)),
                    PointerEventData::Touch(_) if !reduced => {
                        pointed.set_if_modified(Some(Asked::Touch))
                    }
                    PointerEventData::Touch(_) => held.set_if_modified(true),
                })
                .into_element(),
        }
    }
}

/// What asked for a cut line to be shown whole.
#[derive(Clone, Copy, PartialEq)]
enum Asked {
    Mouse,
    Touch,
}

/// One line of text in a row as wide as its parent, scrolled inside the row when it does not fit, and gliding while nobody holds it.
#[derive(PartialEq)]
struct Glider {
    words: Words,
    first_rest_ms: u64,
    /// Called once the line has glided to its end and back, or at once when there is nothing to glide: then it glides no more.
    /// Without it the line glides for as long as it is shown.
    once: Option<EventHandler<()>>,
}

impl Component for Glider {
    fn render(&self) -> impl IntoElement {
        let mut controller = use_scroll_controller(ScrollConfig::default);
        // Once the person has touched or scrolled the line it is theirs: it is not moved again while it is shown.
        let mut held = use_state(|| false);
        let mut visible = use_state(|| false);
        let overflow = Glide::overflow(*controller.bounds.read());
        // Every frame of a glide lays the line out and draws it again, so it runs only where somebody can be watching
        // it, and it rests at each end with nothing drawn for it.
        let reduced = crate::motion::reduced();
        let moving = !reduced
            && visible()
            && !held()
            && overflow >= Glide::FITS
            && crate::foreground::active();
        let (glides, progress) = crate::motion::use_steps(
            moving,
            self.first_rest_ms,
            Glide::PAUSE_MS,
            Glide::travel_ms(overflow),
        );
        let done = self.once.is_some()
            && controller.bounds.read().is_some()
            && Glide::done(glides, progress, overflow);
        let finished = self.once.clone();
        use_side_effect_with_deps(&done, move |done: &bool| {
            if *done && let Some(finished) = &finished {
                finished.call(());
            }
        });
        let offset = Glide::offset(glides, progress, overflow).round() as i64;
        // The glide is applied as it runs, never while the person holds the line. The scroll view draws what its
        // controller says, so the person's own scrolling and this one move the same thing.
        use_side_effect_with_deps(&offset, move |offset: &i64| {
            if !*held.peek() {
                controller.scroll_to_x(*offset as f64);
            }
        });
        rect()
            .width(Size::fill())
            .on_visible(move |_| visible.set(true))
            .on_hidden(move |_| visible.set(false))
            // Any touch, press or wheel on the line hands it to the person.
            .on_pointer_down(move |_| held.set_if_modified(true))
            .on_wheel(move |_| held.set_if_modified(true))
            .child(
                ScrollView::new()
                    .scroll_controller(controller)
                    .direction(Direction::Horizontal)
                    .width(Size::fill())
                    .height(Size::auto())
                    .show_scrollbar(false)
                    .child(self.words.0.clone()),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_that_fits_never_moves() {
        for glides in [0, 1, 2, 7] {
            for progress in [0., 0.3, 0.6, 1.] {
                assert_eq!(Glide::offset(glides, progress, 0.), 0.);
                assert_eq!(Glide::offset(glides, progress, 0.4), 0.);
            }
        }
    }

    #[test]
    fn an_overflowing_line_rests_glides_out_rests_and_glides_back() {
        let overflow = 96.;
        // Three seconds of travel for 96 px at 32 px a second.
        assert_eq!(Glide::travel_ms(overflow), 3000);
        // At rest at the start before the first glide.
        assert_eq!(Glide::offset(0, 0.8, overflow), 0.);
        // Out: from the start to the end, half way at half the time.
        assert_eq!(Glide::offset(1, 0., overflow), 0.);
        assert!((Glide::offset(1, 0.5, overflow) - overflow / 2.).abs() < 0.01);
        assert_eq!(Glide::offset(1, 1., overflow), overflow);
        // Back: it starts where the last glide left it, and ends at the start.
        assert_eq!(Glide::offset(2, 0., overflow), overflow);
        assert_eq!(Glide::offset(2, 1., overflow), 0.);
        assert_eq!(
            Glide::offset(3, 0., overflow),
            Glide::offset(2, 1., overflow)
        );
        // Never past either end.
        for glides in 1..=4 {
            for step in 0..=100 {
                let offset = Glide::offset(glides, step as f32 / 100., overflow);
                assert!((0. ..=overflow).contains(&offset), "{offset}");
            }
        }
    }

    #[test]
    fn a_glide_is_never_empty() {
        assert!(Glide::travel_ms(0.) > 0);
        assert!(Glide::travel_ms(-5.) > 0);
    }

    #[test]
    fn a_line_asked_once_is_done_back_at_its_start_and_never_before() {
        let overflow = 96.;
        assert!(!Glide::done(0, 0., overflow), "before the first glide");
        assert!(!Glide::done(1, 1., overflow), "at the end, not yet back");
        assert!(!Glide::done(2, 0.5, overflow), "on its way back");
        assert!(Glide::done(2, 1., overflow), "back at the start");
        // Nothing to show: a line that fits.
        assert!(Glide::done(0, 0., 0.2));
    }
}

#[cfg(all(test, feature = "headless", not(target_os = "android")))]
mod headless_tests {
    use super::*;
    use freya_testing::TestingRunner;
    use std::time::{Duration, Instant};

    const WORDS: &str = "Twenty six characters long";
    const ROOM: f32 = 120.;

    type Awake = tokio::sync::watch::Sender<crate::link::Activity>;

    /// One line in a box `ROOM` wide, in a window whose focus and lifecycle the test holds awake.
    fn window(overflow: LineOverflow) -> (TestingRunner, Awake) {
        window_reduced(overflow, false)
    }

    /// [`window`], where the person asked for reduced motion or not.
    fn window_reduced(overflow: LineOverflow, reduced: bool) -> (TestingRunner, Awake) {
        let (activity, source) = tokio::sync::watch::channel(crate::link::Activity {
            resumed: true,
            screen_on: true,
        });
        let (mut window, ()) = TestingRunner::new(
            move || {
                let focus = use_state(|| true);
                let drawable = use_state(|| true);
                crate::foreground::fixture(focus, drawable, source.clone());
                provide_context(crate::motion::ReducedMotion(use_state(|| reduced)));
                rect().padding(20.).child(
                    rect()
                        .width(Size::px(ROOM))
                        .child(line(label().text(WORDS).font_size(14.), overflow)),
                )
            },
            (400., 120.).into(),
            |_| {},
            1.,
        );
        window.set_fonts(std::collections::HashMap::from([(
            crate::font::FAMILY,
            crate::font::BYTES,
        )]));
        window.set_default_fonts(&[std::borrow::Cow::Borrowed(crate::font::FAMILY)]);
        window.animation_clock().enable();
        run_for(&mut window, 30);
        (window, activity)
    }

    /// The words' box, and whether they are cut with an ellipsis there.
    fn words(window: &TestingRunner) -> (Area, bool) {
        window
            .find(|node, element| {
                Label::try_downcast(element)
                    .filter(|label| label.text == WORDS)
                    .map(|label| {
                        (
                            node.layout().area,
                            label.text_style_data.text_overflow == Some(TextOverflow::Ellipsis),
                        )
                    })
            })
            .expect("the line is shown")
    }

    fn run_for(window: &mut TestingRunner, ms: u64) {
        let end = Instant::now() + Duration::from_millis(ms);
        while Instant::now() < end {
            window.poll_n(Duration::from_millis(10), 2);
        }
    }

    /// A point inside the line's box, near its start.
    fn on(area: Area) -> (f64, f64) {
        (f64::from(area.min_x() + 10.), f64::from(area.center().y))
    }

    #[test]
    fn a_cut_line_rests_cut_glides_whole_while_pointed_at_and_is_cut_again_when_the_pointer_leaves()
    {
        let (mut window, _activity) = window(LineOverflow::Scroll);
        let (rest, cut) = words(&window);
        assert!(
            cut && rest.width() <= ROOM + 0.5,
            "at rest it is cut to its room: {rest:?}"
        );
        let start = rest.min_x();
        window.move_cursor_to(on(rest));
        run_for(&mut window, 60);
        let (whole, cut) = words(&window);
        assert!(
            !cut && whole.width() > ROOM,
            "pointed at, the whole line is laid out: {whole:?}"
        );
        // It waits the tooltip's rest, then glides toward its end.
        run_for(&mut window, Glide::ASKED_MS + 1200);
        let (moved, _) = words(&window);
        assert!(
            moved.min_x() < start - 5.,
            "it glides: {} from {start}",
            moved.min_x()
        );
        // The box it stands in never changed: nothing beside it moved.
        window.move_cursor_to((390., 110.));
        run_for(&mut window, 60);
        let (again, cut) = words(&window);
        assert!(
            cut && again.width() <= ROOM + 0.5 && (again.min_x() - start).abs() < 0.5,
            "cut again: {again:?}"
        );
    }

    #[test]
    fn a_glide_passes_through_the_places_between_its_start_and_its_end() {
        let (mut window, _activity) = window(LineOverflow::Scroll);
        let (rest, _) = words(&window);
        window.move_cursor_to(on(rest));
        run_for(&mut window, 60);
        let (whole, _) = words(&window);
        let overflow = whole.width() - ROOM;
        let start = whole.min_x();
        // Sampled through the rest and the first glide: a line that stood still and then jumped to its end would be seen at
        // its two ends only.
        let mut places = Vec::new();
        for _ in 0..(Glide::ASKED_MS + Glide::travel_ms(overflow)) / 50 {
            run_for(&mut window, 50);
            places.push((start - words(&window).0.min_x()).round() as i32);
        }
        let between = places
            .iter()
            .filter(|&&place| place > 2 && place < overflow as i32 - 2)
            .collect::<std::collections::BTreeSet<_>>()
            .len();
        assert!(
            between >= 8,
            "the line was seen at {between} places between its ends: {places:?}"
        );
        assert!(
            places
                .windows(2)
                .all(|pair| pair[1] - pair[0] <= overflow as i32 / 3),
            "it jumped: {places:?}"
        );
    }

    #[test]
    fn a_touch_glides_a_cut_line_once_and_leaves_it_cut() {
        let (mut window, _activity) = window(LineOverflow::Scroll);
        let (rest, _) = words(&window);
        let at = on(rest);
        window.press_touch_at(at);
        window.release_touch_at(at);
        run_for(&mut window, 60);
        assert!(!words(&window).1, "the touch shows the whole line");
        // Out and back: the rest before it, two glides and the rest between them; then it is cut again, with nothing to take it away.
        let travel = Glide::travel_ms(words(&window).0.width() - ROOM);
        run_for(
            &mut window,
            Glide::ASKED_MS + 2 * travel + Glide::PAUSE_MS + 600,
        );
        let (after, cut) = words(&window);
        assert!(
            cut && after.width() <= ROOM + 0.5,
            "cut again after one glide: {after:?}"
        );
    }

    #[test]
    fn an_ellipsis_line_is_a_plain_cut_label_that_nothing_moves() {
        let (mut window, _activity) = window(LineOverflow::Ellipsis);
        let (rest, cut) = words(&window);
        window.move_cursor_to(on(rest));
        run_for(&mut window, Glide::ASKED_MS + 400);
        assert!(cut);
        assert_eq!(words(&window).0, rest);
    }

    #[test]
    fn where_nothing_may_move_a_finger_is_shown_every_word_still_until_it_lifts() {
        let (mut window, _activity) = window_reduced(LineOverflow::Scroll, true);
        let (rest, _) = words(&window);
        window.press_touch_at(on(rest));
        run_for(&mut window, 60);
        let (held, _) = words(&window);
        assert!(
            held.height() > rest.height() + 1.,
            "more than one line: {held:?} from {rest:?}"
        );
        assert!((held.min_x() - rest.min_x()).abs() < 0.5, "nothing glides");
        window.release_touch_at(on(rest));
        run_for(&mut window, 60);
        assert_eq!(words(&window).0, rest, "lifted, the line is cut again");
    }

    /// A `Scroll` line as the caption of a button `ROOM` wide, and how many times the button was pressed.
    fn in_button() -> (TestingRunner, Awake, std::rc::Rc<std::cell::Cell<u32>>) {
        let (activity, source) = tokio::sync::watch::channel(crate::link::Activity {
            resumed: true,
            screen_on: true,
        });
        let presses = std::rc::Rc::new(std::cell::Cell::new(0));
        let counted = presses.clone();
        let (mut window, ()) = TestingRunner::new(
            move || {
                let focus = use_state(|| true);
                let drawable = use_state(|| true);
                crate::foreground::fixture(focus, drawable, source.clone());
                provide_context(crate::motion::ReducedMotion(use_state(|| false)));
                let counted = counted.clone();
                rect().padding(20.).child(
                    Button::new()
                        .width(Size::px(ROOM))
                        .on_press(move |_| counted.set(counted.get() + 1))
                        .child(line(
                            label().text(WORDS).font_size(14.),
                            LineOverflow::Scroll,
                        )),
                )
            },
            (400., 120.).into(),
            |_| {},
            1.,
        );
        window.set_fonts(std::collections::HashMap::from([(
            crate::font::FAMILY,
            crate::font::BYTES,
        )]));
        window.set_default_fonts(&[std::borrow::Cow::Borrowed(crate::font::FAMILY)]);
        window.animation_clock().enable();
        run_for(&mut window, 30);
        (window, activity, presses)
    }

    #[test]
    fn a_press_on_a_scrolling_caption_presses_its_button_whether_it_glides_or_not() {
        let (mut window, _activity, presses) = in_button();
        let at = on(words(&window).0);
        // A mouse resting on the caption first, so that it is gliding when it is clicked.
        window.move_cursor_to(at);
        run_for(&mut window, Glide::ASKED_MS + 600);
        window.click_at(at);
        run_for(&mut window, 60);
        assert_eq!(presses.get(), 1, "a click on the gliding caption");
        // A finger, which turns the caption into its glide as it lands.
        window.move_cursor_to((390., 110.));
        run_for(&mut window, 60);
        window.press_touch_at(at);
        run_for(&mut window, 30);
        window.release_touch_at(at);
        run_for(&mut window, 60);
        assert_eq!(presses.get(), 2, "a tap on the caption");
    }
}
