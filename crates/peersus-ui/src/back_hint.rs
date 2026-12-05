//! The hint of the way back out of Settings on a phone. Settings has no heading and no Close: the way out is the system's Back, and the
//! bar of places that is always there. A person who has not learned the Back gesture is shown it, with the one picture that says it: a
//! back arrow that comes in from the left edge as a swipe does, stays a moment and goes the way it came, ringed in the colour of what goes
//! out and haloed in the colour of what comes in.
//!
//! WHEN is [`BackHint`], pure and tested on its own: at each of the first three entries into Settings as it begins, and once more in each
//! of the first ten visits when the person does nothing in it for a while. The count of visits is the owner's own preference
//! (`Settings::settings_visits`), so it outlives the window, and it stops being written when nothing more is to be shown.
//!
//! The hint is made only where the platform has a system Back (see `Platform::back`): a window on a desktop has no gesture to teach.
use std::time::Duration;

use freya::prelude::*;
use peersus_core::{config::SettingsPatch, model::Command};

use crate::{
    glyph,
    link::{self, Link},
    motion,
    portal::monotonic_ms,
    theme::Palette,
    view::{BackHint, HintPhase, HintTimes},
    window_chrome,
};

/// The waits of the hint as this window has them: the usual ones, unless something gave it others (a test, which does not wait twenty
/// seconds), as a global context of the window's own thread.
fn times() -> HintTimes {
    GlobalContexts::try_get()
        .and_then(|contexts| contexts.try_get_context::<HintTimes>())
        .unwrap_or_default()
}

/// One showing: the arrow goes through the parts of [`BackHint::timeline`], and is hidden again after the last. A task of the window; it
/// ends where it is if the window has gone.
async fn show(mut phase: State<HintPhase>, times: HintTimes, reduced: bool) {
    for (step, ms) in BackHint::timeline(times, reduced) {
        phase.set(step);
        if link::after(Duration::from_millis(ms)).await.is_err() {
            return;
        }
    }
    phase.set(HintPhase::Hidden);
}

/// The same Back gesture on the last page of the tutorial, without counting a Settings visit.
#[derive(PartialEq)]
pub(crate) struct Gesture {
    pub(crate) palette: Palette,
    pub(crate) reduced_motion: bool,
}

impl Component for Gesture {
    fn render(&self) -> impl IntoElement {
        let times = times();
        let reduced = self.reduced_motion;
        let phase = use_state(|| {
            if reduced {
                HintPhase::Still
            } else {
                HintPhase::In
            }
        });
        use_hook(move || {
            if !reduced {
                spawn(show(phase, times, false));
            }
        });
        rect()
            .position(Position::new_absolute().top(0.).left(0.))
            .width(Size::percent(100.))
            .height(Size::percent(100.))
            .interactive(false)
            .maybe_child((phase() != HintPhase::Hidden).then(|| Arrow {
                palette: self.palette,
                reduced_motion: reduced,
                phase: phase(),
                times,
            }))
    }
}

/// The visit to Settings that this is: counted, shown at its beginning when it is one of the first, and watched for a person who stays
/// still. It is made where Settings is shown on a phone, once for each time Settings is opened (the sheet is not kept while it is closed).
#[derive(PartialEq)]
pub(crate) struct Host {
    pub(crate) link: Link,
    pub(crate) palette: Palette,
    pub(crate) reduced_motion: bool,
    /// How many visits the owner counted before this one.
    pub(crate) counted: u8,
}

impl Component for Host {
    fn render(&self) -> impl IntoElement {
        let (palette, reduced) = (self.palette, self.reduced_motion);
        let times = times();
        let phase = use_state(HintPhase::default);
        let mut last_input = use_state(monotonic_ms);
        // Whether motion is reduced as a showing begins: read by the tasks below, and drawn again for neither.
        let mut still = use_state(move || reduced);
        still.set_if_modified(reduced);
        let (owner, counted) = (self.link.clone(), self.counted);
        use_hook(move || {
            let visit = BackHint::visit(counted);
            if let Some(count) = BackHint::counted_after(visit) {
                owner.send(Command::PatchSettings {
                    patch: Box::new(SettingsPatch {
                        settings_visits: Some(count),
                        ..SettingsPatch::default()
                    }),
                });
            }
            if BackHint::at_entry(visit) {
                spawn(show(phase, times, *still.peek()));
            }
            if BackHint::when_idle(visit) {
                // Once for the visit, when nothing was touched for as long as it takes: a touch, a pointer or a key puts the moment off.
                spawn(async move {
                    loop {
                        let idle = monotonic_ms().saturating_sub(*last_input.peek());
                        if idle >= times.idle_ms {
                            if *phase.peek() == HintPhase::Hidden {
                                show(phase, times, *still.peek()).await;
                            }
                            return;
                        }
                        let wait = Duration::from_millis(times.idle_ms - idle);
                        if link::after(wait).await.is_err() {
                            return;
                        }
                    }
                });
            }
        });
        // Heard wherever it happens, and never taking part: what a person does anywhere is what makes them not idle.
        let activity = rect()
            .position(Position::new_absolute().top(0.).left(0.))
            .width(Size::px(1.))
            .height(Size::px(1.))
            .on_global_pointer_down(move |_| last_input.set(monotonic_ms()))
            .on_global_pointer_move(move |_| last_input.set(monotonic_ms()))
            .on_global_key_down(move |_| last_input.set(monotonic_ms()));
        // The whole page, so that the arrow is placed against its left edge and the middle of its height; with nothing on it that takes
        // a press, so that the page under it is touched as if it were not there.
        rect()
            .position(Position::new_absolute().top(0.).left(0.))
            .width(Size::percent(100.))
            .height(Size::percent(100.))
            .child(activity)
            .maybe_child((phase() != HintPhase::Hidden).then(|| Arrow {
                palette,
                reduced_motion: reduced,
                phase: phase(),
                times,
            }))
    }
}

/// The arrow while a showing lasts: where it is follows the part of the showing that it is in.
#[derive(PartialEq)]
struct Arrow {
    palette: Palette,
    reduced_motion: bool,
    phase: HintPhase,
    times: HintTimes,
}

impl Component for Arrow {
    fn render(&self) -> impl IntoElement {
        let palette = self.palette;
        let inwards = self.phase != HintPhase::Out;
        // A showing begins with the arrow out of sight at the edge, comes in over `come_ms` and leaves over `go_ms`; with reduced motion
        // it is in its place from the first moment.
        let progress = motion::use_progress_over(
            inwards,
            self.reduced_motion,
            if inwards {
                self.times.come_ms
            } else {
                self.times.go_ms
            },
        );
        let frame = if self.reduced_motion {
            BackHint::still()
        } else {
            BackHint::at(progress)
        };
        let ring = Color::from(palette.send);
        let halo = Color::from(palette.receive);
        // Two colours, two weights: the first accent is the sharp ring a person sees at once, the second a softer halo round it.
        let disc = rect()
            .width(Size::px(BackHint::SIZE))
            .height(Size::px(BackHint::SIZE))
            .corner_radius(BackHint::SIZE / 2.)
            .center()
            .background(palette.raised)
            .border(
                Border::new()
                    .fill(ring)
                    .width(3.)
                    .alignment(BorderAlignment::Inner),
            )
            .shadow(Shadow::new().blur(0.).spread(2.).color(ring.with_a(200)))
            .shadow(Shadow::new().blur(28.).spread(6.).color(halo.with_a(150)))
            .opacity(frame.opacity)
            .child(glyph::draw(
                glyph::by_name("back"),
                glyph::HINT,
                palette.text,
            ));
        // Never takes a touch: it is a picture laid over the page for a moment.
        rect()
            .position(Position::new_absolute().top(0.).left(frame.left))
            .layer(window_chrome::SETTINGS_FLOAT_LAYER)
            .width(Size::px(BackHint::SIZE))
            .height(Size::percent(100.))
            .main_align(Alignment::Center)
            .interactive(false)
            .child(disc)
    }
}
