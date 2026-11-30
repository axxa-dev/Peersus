//! One line of text that may be wider than the room it is given. It is never cut, broken or made smaller: the row
//! scrolls. While nobody touches it, it glides by itself to its end and back, with a rest at each end in which nothing
//! is drawn for it; once the person scrolls it (or touches it), it stays where they leave it. A line that fits does not
//! move, and nothing moves with reduced motion, while the line is off screen or while its window is not the one in front.
//!
//! Where the line stands at each moment is [`Glide`], which knows no toolkit and is tested on its own.
use freya::prelude::*;

/// How an overflowing line moves when nobody touches it: a rest at the start, a glide to the end, a rest there and a
/// glide back, again and again.
pub struct Glide;

impl Glide {
    /// How long the line rests at each end, in milliseconds: long enough to read the start, and the end.
    pub const PAUSE_MS: u64 = 1600;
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
}

/// One line of text in a row as wide as its parent, scrolled inside the row when it does not fit.
#[derive(PartialEq)]
pub struct SlidingLine {
    pub text: String,
    pub colour: (u8, u8, u8),
    pub size: f32,
    pub bold: bool,
    pub reduced_motion: bool,
}

impl Component for SlidingLine {
    fn render(&self) -> impl IntoElement {
        let mut controller = use_scroll_controller(ScrollConfig::default);
        // Once the person has touched or scrolled the line it is theirs: it is not moved again while it is shown.
        let mut held = use_state(|| false);
        let mut visible = use_state(|| false);
        let overflow = Glide::overflow(*controller.bounds.read());
        // Every frame of a glide lays the line out and draws it again, so it runs only where somebody can be watching
        // it, and it rests at each end with nothing drawn for it.
        let moving = !self.reduced_motion
            && visible()
            && !held()
            && overflow >= Glide::FITS
            && crate::foreground::active();
        let (glides, progress) =
            crate::motion::use_steps(moving, Glide::PAUSE_MS, Glide::travel_ms(overflow));
        let offset = Glide::offset(glides, progress, overflow).round() as i64;
        // The glide is applied as it runs, never while the person holds the line. The scroll view draws what its
        // controller says, so the person's own scrolling and this one move the same thing.
        use_side_effect_with_deps(&offset, move |offset: &i64| {
            if !*held.peek() {
                controller.scroll_to_x(*offset as f64);
            }
        });
        let mut text = label()
            .text(self.text.clone())
            .color(self.colour)
            .font_size(self.size)
            .max_lines(1)
            .max_width(Size::Inner);
        if self.bold {
            text = text.font_weight(FontWeight::BOLD);
        }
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
                    .child(text),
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
}
