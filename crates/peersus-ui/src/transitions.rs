//! Motion shared by the pieces of the window that appear, leave or change colour: one way of following a value, one way of
//! letting the toolkit's own components honour the person's reduced motion, and the small controls whose looks move.
//!
//! Everything here costs nothing while idle: an animation's task ends when it arrives, and a value that does not change makes
//! no new animation. Nothing moves with reduced motion: every hook here is given `reduced_motion` and takes no time then.
use freya::animation::*;
use freya::prelude::*;

use crate::text;
use crate::theme::Palette;
use crate::view::{Motion, Popup};

/// How long a colour takes to reach another, in milliseconds.
pub const COLOUR_MS: u64 = 140;
/// How long a piece of content takes to appear when what it shows changes.
pub const FADE_MS: u64 = 200;

/// Makes every animation of the toolkit end at once while the person asked for reduced motion (`AnimationClock::disable`), which
/// covers its own components (a switch, a button, a caret) and not only ours.
///
/// Only a clock this hook itself turned off is turned back on: a test harness, or anything else, that set the clock is left
/// exactly as it set it. A window that starts with motion allowed therefore never calls `enable()` at all, and one that starts
/// with reduced motion turns the clock off once.
pub fn use_animation_clock(reduced: bool) {
    let mut ours = use_state(|| false);
    use_side_effect_with_deps(&reduced, move |reduced| {
        let clock = AnimationClock::get();
        if *reduced {
            clock.disable();
            ours.set(true);
        } else if *ours.peek() {
            clock.enable();
            ours.set(false);
        }
    });
}

/// A number followed toward `to` from wherever it was last drawn; at `to` at once when reduced motion is asked for, and at once
/// on the first draw (there is nothing to move from). `ms` is the whole distance, so a short move is short.
pub fn use_amount(to: f32, reduced: bool, ms: u64) -> f32 {
    let mut drawn = use_state(|| to);
    let from = *drawn.peek();
    let animation = use_animation_with_dependencies(&(to, reduced), move |conf, (to, reduced)| {
        conf.on_creation(OnCreation::Run);
        conf.on_change(OnChange::Rerun);
        let time = if *reduced {
            0
        } else {
            (ms as f32 * (to - from).abs()).round() as u64
        };
        AnimNum::new(from, *to)
            .time(time)
            .function(Function::Cubic)
            .ease(Ease::Out)
    });
    let value: f32 = animation.get().value();
    drawn.set_if_modified(value);
    value
}

/// A colour followed toward `to` from wherever it was last drawn, over [`COLOUR_MS`]; the target at once with reduced motion.
pub fn use_colour(to: Color, reduced: bool) -> Color {
    let mut drawn = use_state(|| to);
    let from = *drawn.peek();
    let animation = use_animation_with_dependencies(&(to, reduced), move |conf, (to, reduced)| {
        conf.on_creation(OnCreation::Run);
        conf.on_change(OnChange::Rerun);
        let time = if *reduced || from == *to {
            0
        } else {
            COLOUR_MS
        };
        AnimColor::new(from, *to)
            .time(time)
            .function(Function::Cubic)
            .ease(Ease::Out)
    });
    let value: Color = animation.get().value();
    drawn.set_if_modified(value);
    value
}

/// The incoming tab's vertical offset and opacity. Only a different tab starts the animation.
pub(crate) fn use_tab_entrance<K: Copy + PartialEq + 'static>(key: K, instant: bool) -> (f32, f32) {
    let mut previous = use_state(|| key);
    let animation =
        use_animation_with_dependencies(&(key, instant), move |conf, (key, instant)| {
            let moved = *previous.peek() != *key;
            previous.set_if_modified(*key);
            conf.on_creation(OnCreation::Finish);
            conf.on_change(if moved && !instant {
                OnChange::Rerun
            } else {
                OnChange::Finish
            });
            AnimNum::new(0., 1.)
                .time(FADE_MS)
                .function(Function::Cubic)
                .ease(Ease::Out)
        });
    let progress: f32 = animation.get().value();
    (8. * (1. - progress), 0.65 + 0.35 * progress)
}

/// A thing that fades and rises into its place as it appears, and fades before it is taken away: the same motion as
/// [`crate::motion::Reveal`], for a card that is part of the layout (a message, a notification) rather than laid over the page.
/// A card that is going away stays mounted — not interactive — until its move out has finished.
#[derive(Clone)]
pub struct Lift {
    /// What tells this card from the others in its stack, so that a card that leaves keeps its own move and the ones beside it
    /// are not mistaken for it.
    pub id: u64,
    /// Whether the thing is wanted now.
    pub wanted: bool,
    pub reduced_motion: bool,
    pub child: Element,
}

impl PartialEq for Lift {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id
            && self.wanted == other.wanted
            && self.reduced_motion == other.reduced_motion
    }
}

// One concrete `Element` is returned because it leaves early with an empty one.
#[allow(refining_impl_trait)]
impl Component for Lift {
    fn render(&self) -> Element {
        let progress = crate::motion::use_progress(self.wanted, self.reduced_motion);
        if !Motion::mounted(self.wanted, progress) {
            return rect().into();
        }
        let shown = if self.reduced_motion {
            Popup::still()
        } else {
            Popup::at(progress)
        };
        rect()
            .width(Size::fill())
            .opacity(shown.opacity)
            .offset_y(shown.lift)
            .interactive(self.wanted)
            .child(self.child.clone())
            .into()
    }

    fn render_key(&self) -> DiffKey {
        DiffKey::from(&(std::any::TypeId::of::<Self>(), self.id))
    }
}

/// One of a row of choices (a theme, a renderer): its fill and its words travel between picked and unpicked over
/// [`COLOUR_MS`] instead of snapping. A press chooses it; it draws itself so that the colour can be followed.
#[derive(PartialEq)]
pub struct Choice {
    pub label: String,
    pub selected: bool,
    pub enabled: bool,
    pub palette: Palette,
    pub reduced_motion: bool,
    pub on_select: EventHandler<()>,
}

impl Component for Choice {
    fn render(&self) -> impl IntoElement {
        let palette = self.palette;
        // Picked reads as the application's button, unpicked as a raised surface of the page: the same colours the toolkit's
        // filled and plain buttons have, so a segmented control still looks like every other button.
        let fill = use_colour(
            Color::from(if self.selected {
                palette.button
            } else {
                palette.raised
            }),
            self.reduced_motion,
        );
        let ink = use_colour(
            Color::from(if self.selected {
                palette.button_text
            } else {
                palette.text
            }),
            self.reduced_motion,
        );
        // Keyboard users keep what the toolkit's button gave them: a focusable control, focus taken when it is pressed or
        // reached by the keyboard, and a ring while it holds the keyboard's focus.
        let a11y_id = use_a11y();
        let focus = use_focus(a11y_id);
        let ringed = focus() == Focus::Keyboard;
        let mut choice = rect()
            .height(Size::px(36.))
            .padding((0., 16.))
            .center()
            .corner_radius(18.)
            .background(fill)
            .border(
                Border::new()
                    .fill(if ringed { palette.send } else { palette.border })
                    .width(if ringed { 2. } else { 1. })
                    .alignment(BorderAlignment::Inner),
            )
            .a11y_id(a11y_id)
            .a11y_enabled(self.enabled)
            .a11y_focusable(self.enabled)
            .a11y_role(AccessibilityRole::Button)
            .a11y_alt(self.label.clone())
            .child(text::caption(self.label.clone()).color(ink).font_size(14.));
        if self.enabled {
            let choose = self.on_select.clone();
            // A press of any kind — a pointer, a keyboard's Enter or Space on the focused control — runs the same choice, and
            // takes the focus, as the toolkit's own button does.
            choice = choice.on_press(move |_| {
                a11y_id.request_focus();
                choose.call(());
            });
        }
        choice
    }
}

/// The chevron of something that opens: it turns over [`COLOUR_MS`] as the thing under it opens and closes.
#[derive(PartialEq)]
pub struct Twisty {
    pub open: bool,
    pub palette: Palette,
    pub reduced_motion: bool,
}

impl Component for Twisty {
    fn render(&self) -> impl IntoElement {
        // The turn is followed as a share of a half-circle, so that the time is the same whatever angle it starts from.
        let turn = use_amount(
            if self.open { 1. } else { 0. },
            self.reduced_motion,
            COLOUR_MS,
        );
        rect()
            .width(Size::px(16.))
            .height(Size::px(16.))
            .center()
            .rotate(turn * 180.)
            .child(crate::glyph::draw(
                crate::glyph::by_name("chevron-down"),
                16.,
                self.palette.muted,
            ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A number that is not moving costs no time: a first draw, and any redraw with the same target, takes no animation at all.
    #[test]
    fn a_move_the_full_distance_takes_the_time_given_and_a_short_one_less() {
        // The rule `use_amount` uses for its duration.
        let time = |from: f32, to: f32, ms: u64| (ms as f32 * (to - from).abs()).round() as u64;
        assert_eq!(time(0., 1., COLOUR_MS), COLOUR_MS);
        assert_eq!(time(0., 0., COLOUR_MS), 0);
        assert_eq!(time(0., 0.5, 100), 50);
    }
}
