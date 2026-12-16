//! The application's one tooltip: a few words shown beside a control after the pointer rests on it, or at once while the control
//! holds the keyboard's focus, for what a picture or a mark means (the round Settings button, the window's buttons, a cross). A
//! control whose words are already on it has none. An extension asks for the same tooltip with [`peersus_api::elements::Node::Tip`].
//!
//! Where it goes is [`place`], which knows no toolkit and is tested on its own: on the side asked for while it fits there, else on
//! the side with more room, and never outside the window.
use std::time::Duration;

use freya::prelude::*;

use crate::theme::Palette;

/// How long the pointer rests on a thing before it answers, in milliseconds: a tooltip appears, a cut line starts to glide. A
/// pointer passing over a list on its way elsewhere shows nothing.
pub(crate) const REST_MS: u64 = 450;

/// [`REST_MS`]; short in tests so they can wait for it.
const DELAY: Duration = if cfg!(test) {
    Duration::from_millis(40)
} else {
    Duration::from_millis(REST_MS)
};

/// How far a tooltip keeps from the window's edge: the outer pixels belong to the resize border.
const EDGE: f32 = 8.;

/// Words longer than this, in characters, are wrapped to a share of the window instead of kept on one line.
const ONE_LINE: usize = 40;

/// Where the tooltip sits relative to its control; a side without room gives way to the opposite.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Side {
    Below,
    Above,
    Left,
    Right,
}

impl Side {
    fn opposite(self) -> Self {
        match self {
            Self::Below => Self::Above,
            Self::Above => Self::Below,
            Self::Left => Self::Right,
            Self::Right => Self::Left,
        }
    }
}

/// Where a tooltip of size `tip` hangs from `control` (measured in window coordinates) so that it lies inside a window of size
/// `window`: on the side asked for while it fits there, else on the side with more room, and centred on the control unless that
/// crosses the window's edge, which it slides back from. Returns the side used and the tooltip's top left corner in the window.
fn place(side: Side, control: Area, tip: Size2D, window: Size2D) -> (Side, f32, f32) {
    let room = |side: Side| match side {
        Side::Below => window.height - EDGE - control.max_y(),
        Side::Above => control.min_y() - EDGE,
        Side::Left => control.min_x() - EDGE,
        Side::Right => window.width - EDGE - control.max_x(),
    };
    let need = match side {
        Side::Below | Side::Above => tip.height,
        Side::Left | Side::Right => tip.width,
    };
    let side = if room(side) >= need || room(side) >= room(side.opposite()) {
        side
    } else {
        side.opposite()
    };
    let center = control.center();
    let (x, y) = match side {
        Side::Below => (center.x - tip.width / 2., control.max_y()),
        Side::Above => (center.x - tip.width / 2., control.min_y() - tip.height),
        Side::Left => (control.min_x() - tip.width, center.y - tip.height / 2.),
        Side::Right => (control.max_x(), center.y - tip.height / 2.),
    };
    let x = x.clamp(EDGE, (window.width - EDGE - tip.width).max(EDGE));
    let y = y.clamp(EDGE, (window.height - EDGE - tip.height).max(EDGE));
    (side, x, y)
}

/// `control` with `words` shown beside it on `side` after a short rest of the pointer, or at once while the control holds the
/// keyboard's focus. The control's accessible name should be the same words, which is how its focus is recognised.
pub(crate) fn tip(
    palette: Palette,
    words: impl Into<String>,
    side: Side,
    control: impl IntoElement,
) -> Element {
    tip_unless(false, palette, words, side, control)
}

/// [`tip`] that shows nothing while `quiet`: the control has opened what its tip would cover (the list under the bell).
pub(crate) fn tip_unless(
    quiet: bool,
    palette: Palette,
    words: impl Into<String>,
    side: Side,
    control: impl IntoElement,
) -> Element {
    let words = words.into();
    Tip {
        palette,
        focus_name: words.clone(),
        words,
        side,
        quiet,
        control: control.into_element(),
    }
    .into_element()
}

/// [`tip`] for a control whose accessible name is not its tooltip's words (a captioned button an extension explains further).
pub(crate) fn tip_named(
    palette: Palette,
    words: String,
    focus_name: String,
    side: Side,
    control: impl IntoElement,
) -> Element {
    Tip {
        palette,
        words,
        focus_name,
        side,
        quiet: false,
        control: control.into_element(),
    }
    .into_element()
}

#[derive(PartialEq)]
struct Tip {
    palette: Palette,
    words: String,
    /// The accessible name of the control: while the node with it holds the keyboard's focus, the tip shows.
    focus_name: String,
    side: Side,
    /// Nothing is shown while it is set.
    quiet: bool,
    control: Element,
}

impl Component for Tip {
    fn render(&self) -> impl IntoElement {
        let mut hovered = use_state(|| false);
        let mut pending = use_state::<Option<TaskHandle>>(|| None);
        let mut control_area = use_state(|| None::<Area>);
        let mut tip_size = use_state(|| None::<Size2D>);
        let window = Platform::get().current_window();
        // Tab navigation reveals the name of the focused control, mouse focus does not. The name alone could be any of several
        // controls of a list ("Remove"): the focused node is this control only if it lies inside it.
        let keyboard = *window.navigation_mode.read() == NavigationMode::Keyboard && {
            let focused = window.focused_accessibility_node.read();
            focused.label() == Some(self.focus_name.as_str())
                && focused
                    .bounds()
                    .zip(*control_area.peek())
                    .is_some_and(|(at, area)| {
                        let (x, y) = ((at.x0 + at.x1) / 2., (at.y0 + at.y1) / 2.);
                        area.contains((x as f32, y as f32).into())
                    })
        };
        let palette = self.palette;
        let show = !self.quiet && (hovered() || keyboard);
        let wrap = self.words.chars().count() > ONE_LINE;
        // Measured, the tip goes where it lies inside the window; until then it is laid out but invisible, so it is never seen on
        // its way. Reading the measures only while shown keeps the many tips of a list from drawing again whenever a row moves.
        let placed = if show {
            (*control_area.read())
                .zip(*tip_size.read())
                .map(|(control, tip)| {
                    let (side, x, y) = place(self.side, control, tip, *window.root_size.read());
                    (side, x - control.min_x(), y - control.min_y())
                })
        } else {
            None
        };
        let (side, left, top) = placed.unwrap_or((self.side, 0., 0.));
        let mut cancel = move || {
            if let Some(task) = pending.write().take() {
                task.cancel();
            }
            hovered.set_if_modified(false);
        };
        rect()
            .on_pointer_over(move |e: Event<PointerEventData>| {
                // A finger has no resting pointer: a touch is a press, and the tip would stay with nothing to take it away.
                if !matches!(&*e, PointerEventData::Mouse(_)) {
                    return;
                }
                if let Some(task) = pending.write().take() {
                    task.cancel();
                }
                // The interface has no timer: a thread keeps the time, and this only waits on it.
                pending.set(Some(spawn(async move {
                    if crate::link::after(DELAY).await.is_ok() {
                        hovered.set_if_modified(true);
                    }
                })));
            })
            .on_pointer_out(move |_| cancel())
            // A press is the answer to the question the tooltip asks. It is taken as it ends, anywhere: a control that keeps its
            // press from going further (the window's buttons do) stops the press itself, and with it every later handler.
            .on_capture_global_pointer_up(move |_| cancel())
            .child(
                rect()
                    .on_sized(move |event: Event<SizedEventData>| {
                        control_area.set_if_modified(Some(event.area));
                    })
                    .child(self.control.clone())
                    .maybe_child(show.then(|| {
                        rect()
                            .on_sized(move |event: Event<SizedEventData>| {
                                tip_size.set_if_modified(Some(event.area.size));
                            })
                            .position(Position::new_absolute().left(left).top(top))
                            // Above everything, and out of every clip of the control's ancestors (a bar that cuts what it is too
                            // narrow for, a scrolled list).
                            .layer(Layer::Overlay)
                            .opacity(if placed.is_some() { 1. } else { 0. })
                            .interactive(false)
                            .padding(match side {
                                Side::Below => (5., 0., 0., 0.),
                                Side::Above => (0., 0., 5., 0.),
                                Side::Left => (0., 5., 0., 0.),
                                Side::Right => (0., 0., 0., 5.),
                            })
                            // An attached box is otherwise only as wide as its control, so wrapped words under a small icon would
                            // break after every letter.
                            .maybe(wrap, |tip| {
                                tip.width(Size::window_percent(34.))
                                    .cross_align(match side {
                                        Side::Left => Alignment::End,
                                        Side::Right => Alignment::Start,
                                        Side::Below | Side::Above => Alignment::Center,
                                    })
                            })
                            .child(
                                rect()
                                    .interactive(false)
                                    .padding((4., 9.))
                                    .corner_radius(7.)
                                    .background(palette.raised)
                                    .border(
                                        Border::new()
                                            .width(1.)
                                            .alignment(BorderAlignment::Inner)
                                            .fill(palette.border),
                                    )
                                    .a11y_role(AccessibilityRole::Tooltip)
                                    .child(
                                        label()
                                            .text(self.words.clone())
                                            .font_size(12.)
                                            .color(palette.text)
                                            .maybe(wrap, |words| {
                                                words.max_width(Size::window_percent(34.))
                                            })
                                            // A one-line name keeps its own width: the box it hangs from is often a small icon,
                                            // and the label would otherwise be held to that width.
                                            .maybe(!wrap, |words| {
                                                words.max_lines(1).max_width(Size::Inner)
                                            }),
                                    ),
                            )
                    })),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn area(x: f32, y: f32, w: f32, h: f32) -> Area {
        Area::new((x, y).into(), (w, h).into())
    }

    #[test]
    fn a_tip_goes_where_asked_while_it_fits_and_is_centred_on_its_control() {
        let window = Size2D::new(800., 600.);
        let (side, x, y) = place(
            Side::Below,
            area(380., 100., 40., 20.),
            Size2D::new(100., 24.),
            window,
        );
        assert_eq!(side, Side::Below);
        assert_eq!((x, y), (350., 120.));
    }

    #[test]
    fn a_side_without_room_gives_way_to_the_opposite_one() {
        let window = Size2D::new(800., 600.);
        // A control at the foot of the window: below it there is no room for the tip, above there is.
        let (side, _, y) = place(
            Side::Below,
            area(380., 570., 40., 20.),
            Size2D::new(100., 24.),
            window,
        );
        assert_eq!(side, Side::Above);
        assert_eq!(y, 546.);
        // At the right edge, a tip asked for on the right goes to the left.
        let (side, x, _) = place(
            Side::Right,
            area(770., 100., 20., 20.),
            Size2D::new(120., 24.),
            window,
        );
        assert_eq!(side, Side::Left);
        assert_eq!(x, 650.);
    }

    #[test]
    fn a_tip_never_leaves_the_window_or_covers_its_resize_border() {
        let window = Size2D::new(800., 600.);
        for control in [
            area(0., 0., 20., 20.),
            area(780., 580., 20., 20.),
            area(395., 0., 10., 10.),
        ] {
            for side in [Side::Below, Side::Above, Side::Left, Side::Right] {
                let tip = Size2D::new(160., 30.);
                let (_, x, y) = place(side, control, tip, window);
                assert!(
                    x >= EDGE && x + tip.width <= window.width - EDGE,
                    "{control:?} {side:?} {x}"
                );
                assert!(
                    y >= EDGE && y + tip.height <= window.height - EDGE,
                    "{control:?} {side:?} {y}"
                );
            }
        }
    }
}

#[cfg(all(test, feature = "headless", not(target_os = "android")))]
mod headless_tests {
    use super::*;
    use freya_testing::TestingRunner;
    use std::cell::RefCell;

    const NAME: &str = "Remove";

    /// Two small controls with the same name and the same tip, side by side.
    fn window() -> TestingRunner {
        let control = || {
            rect()
                .width(Size::px(30.))
                .height(Size::px(30.))
                .a11y_focusable(true)
                .a11y_role(AccessibilityRole::Button)
                .a11y_alt(NAME)
        };
        let (mut window, ()) = TestingRunner::new(
            move || {
                rect()
                    .padding(40.)
                    .horizontal()
                    .spacing(60.)
                    .child(tip(crate::theme::DARK, NAME, Side::Below, control()))
                    .child(tip(crate::theme::DARK, NAME, Side::Below, control()))
            },
            (400., 200.).into(),
            |_| {},
            1.,
        );
        window.set_fonts(std::collections::HashMap::from([(
            crate::font::FAMILY,
            crate::font::BYTES,
        )]));
        window.set_default_fonts(&[std::borrow::Cow::Borrowed(crate::font::FAMILY)]);
        window.sync_and_update();
        window
    }

    /// Where each tip that is shown is centred, across the window.
    fn tips(window: &TestingRunner) -> Vec<f32> {
        let found = RefCell::new(Vec::new());
        let _: Option<()> = window.find(|node, element| {
            if Label::try_downcast(element).is_some_and(|label| label.text == NAME) {
                found.borrow_mut().push(node.layout().area.center().x);
            }
            None
        });
        found.into_inner()
    }

    fn wait(window: &mut TestingRunner) {
        window.poll(Duration::from_millis(10), Duration::from_millis(150));
        window.sync_and_update();
    }

    // The controls' centres: 40 of padding, 30 wide, 60 apart.
    const FIRST: f32 = 55.;
    const SECOND: f32 = 145.;

    #[test]
    fn a_tip_appears_beside_the_control_the_pointer_rests_on_and_goes_with_a_press() {
        let mut window = window();
        assert!(
            tips(&window).is_empty(),
            "nothing is shown before the pointer comes"
        );
        window.move_cursor_to((f64::from(SECOND), 55.));
        wait(&mut window);
        let shown = tips(&window);
        assert_eq!(shown.len(), 1, "one tip: {shown:?}");
        assert!(
            (shown[0] - SECOND).abs() < 2.,
            "centred under its control: {shown:?}"
        );
        window.press_at((f64::from(SECOND), 55.));
        window.release_at((f64::from(SECOND), 55.));
        wait(&mut window);
        assert!(tips(&window).is_empty(), "a press takes it away");
    }

    #[test]
    fn a_finger_shows_no_tip() {
        let mut window = window();
        window.press_touch_at((f64::from(FIRST), 55.));
        wait(&mut window);
        assert!(
            tips(&window).is_empty(),
            "a finger is a press, not a resting pointer"
        );
        window.release_touch_at((f64::from(FIRST), 55.));
    }

    #[test]
    fn the_keyboard_shows_the_tip_of_the_one_control_it_holds_among_controls_of_the_same_name() {
        let mut window = window();
        for expected in [FIRST, SECOND] {
            window.press_key(Key::Named(NamedKey::Tab));
            // The window's renderer says the keyboard is navigating when Tab moves the focus; the test runner has no renderer.
            window.run_in(|| {
                Platform::get()
                    .current_window()
                    .navigation_mode
                    .set_if_modified(NavigationMode::Keyboard)
            });
            wait(&mut window);
            let shown = tips(&window);
            assert_eq!(shown.len(), 1, "only the focused control's tip: {shown:?}");
            assert!(
                (shown[0] - expected).abs() < 2.,
                "{shown:?} under {expected}"
            );
        }
    }
}
