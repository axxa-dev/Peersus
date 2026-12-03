use freya::{
    animation::*,
    engine::prelude::{BlurStyle, ClipOp, MaskFilter, Paint, PaintStyle, RRect, SkRect},
    prelude::*,
};

use crate::{Page, motion, theme::Palette};

use super::Step;

/// A rectangle as `[left, top, right, bottom]`, in window pixels.
pub(super) type Bounds = [f32; 4];

/// Identities of live controls. Repeated controls also carry their model id so a stale
/// approval or another transfer can never be taken for the one the coach asked for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Anchor {
    Navigation(Page),
    SendCircle,
    SendDevices,
    Offer,
    AddDevice,
    Pairing(String),
    Transfer(String),
    /// The Cancel of one transfer, by its id: the one button a step asks for inside the lit card.
    Cancel(String),
    /// The Accept of the offer on show.
    Accept,
    SwitcherButton,
    SwitcherMenu,
    Coach,
    Continue,
}

pub(super) const SCROLL_UP: &str = "Scroll up to find it.";
pub(super) const SCROLL_DOWN: &str = "Scroll down to find it.";

#[derive(Clone, Copy, PartialEq)]
struct Target {
    bounds: Bounds,
    radius: CornerRadius,
}

/// What a test can read of the layout: where the one control to press stands, and where the note beside it was last laid out.
#[cfg(all(test, feature = "headless"))]
#[derive(Clone, Default)]
pub(crate) struct MeasuredSpot {
    pub(crate) target: std::rc::Rc<std::cell::Cell<Option<(Step, Bounds)>>>,
    pub(crate) anchor: std::rc::Rc<std::cell::RefCell<Option<Anchor>>>,
    pub(crate) coach: std::rc::Rc<std::cell::Cell<Option<Bounds>>>,
    /// What of the target was lit: the part that shows of one in the page, the whole of one in a bar.
    pub(crate) lit: std::rc::Rc<std::cell::Cell<Option<Bounds>>>,
    /// Where the practice's own bar (its step, Back and Skip) stood.
    pub(crate) bar: std::rc::Rc<std::cell::Cell<Option<Bounds>>>,
    /// Where the one button to press stood, ringed of its own, when the step names one.
    pub(crate) press: std::rc::Rc<std::cell::Cell<Option<Bounds>>>,
}

/// The real controls report layout whether or not a particular step is pointing at them.
/// Switching steps consequently needs no re-layout, placeholder, or measurement wrapper.
#[derive(Clone, Copy, PartialEq)]
pub(crate) struct Spotlight {
    anchors: State<Vec<(Anchor, Target)>>,
    bar: State<Bounds>,
}

impl Spotlight {
    pub(crate) fn new() -> Self {
        Self {
            anchors: use_state(Vec::new),
            bar: use_state(|| [0.; 4]),
        }
    }

    pub(crate) fn clear(mut self) {
        self.anchors.set(Vec::new());
    }

    fn target(self, anchor: &Anchor) -> Option<Target> {
        self.anchors
            .read()
            .iter()
            .find_map(|(id, target)| (id == anchor).then_some(*target))
    }

    /// Where the practice's bar stands so that it is not over the control to press: at `top` with its right edge at `right` (window
    /// pixels) as it always is, or else under the control when there is room down to `bottom`, or else at its left when there is room
    /// there (a control as tall as the window, as the circle of a phone held sideways). Returns the bar's top and its right edge.
    pub(super) fn controls_place(
        self,
        anchor: &Anchor,
        top: f32,
        right: f32,
        bottom: f32,
    ) -> (f32, f32) {
        let Some(target) = self.target(anchor).map(|target| target.bounds) else {
            return (top, right);
        };
        let [l, t, r, b] = *self.bar.read();
        let (width, height) = (r - l, b - t);
        let preferred = [right - width, top, right, top + height];
        if !(crosses(preferred, target) && preferred[1] < target[3] && preferred[3] > target[1]) {
            return (top, right);
        }
        let below = target[3] + 8.;
        if below + height <= bottom {
            return (below, right);
        }
        let beside = target[0] - 8.;
        if beside - width >= 8. {
            return (top, beside);
        }
        (top, right)
    }

    pub(super) fn measure_bar(self) -> EventHandler<Event<SizedEventData>> {
        let mut bar = self.bar;
        EventHandler::new(move |event: Event<SizedEventData>| {
            let a = event.area;
            bar.set_if_modified([a.min_x(), a.min_y(), a.max_x(), a.max_y()]);
        })
    }
}

impl Anchor {
    pub(crate) fn mark(self, mut element: Rect) -> Rect {
        let measure = self.measure(element.style_mut().corner_radius);
        self.tag(element)
            .map(measure, |element, measure| element.on_sized(measure))
    }

    /// Whether the control stands in a page that scrolls, and so can be under a bar or out of view: not the switcher beside the logo,
    /// which is in the header.
    fn scrolls(&self) -> bool {
        matches!(
            self,
            Self::SendCircle
                | Self::SendDevices
                | Self::Offer
                | Self::AddDevice
                | Self::Pairing(_)
                | Self::Transfer(_)
        )
    }

    /// Also used by a node that already observes its size (the chooser's button).
    pub(crate) fn measure(
        &self,
        radius: CornerRadius,
    ) -> Option<EventHandler<Event<SizedEventData>>> {
        let Spotlight { mut anchors, .. } = try_consume_context::<Option<Spotlight>>()??;
        let id = self.clone();
        Some(EventHandler::new(move |event: Event<SizedEventData>| {
            let a = event.area;
            let target = Target {
                bounds: [a.min_x(), a.min_y(), a.max_x(), a.max_y()],
                radius,
            };
            let update = {
                let known = anchors.peek();
                match known.iter().position(|(key, _)| *key == id) {
                    Some(index) if known[index].1 != target => Some(Some(index)),
                    Some(_) => None,
                    None => Some(None),
                }
            };
            match update {
                Some(Some(index)) => anchors.write()[index].1 = target,
                Some(None) => {
                    let mut known = anchors.write();
                    if known.len() == 48 {
                        known.remove(0);
                    }
                    known.push((id.clone(), target));
                }
                None => {}
            }
        }))
    }

    pub(crate) fn tag(&self, element: Rect) -> Rect {
        #[cfg(all(test, feature = "headless"))]
        return element.a11y_alt(self.test_label());
        #[cfg(not(all(test, feature = "headless")))]
        element
    }

    #[cfg(all(test, feature = "headless"))]
    pub(crate) fn test_label(&self) -> String {
        format!("layout anchor: {self:?}")
    }
}

/// What stays above the shade: the bar with Skip, which is never dimmed.
pub(super) const COACH_LAYER: Layer = Layer::OverlayLevel(5);

const GAP: f32 = 14.;
const MARGIN: f32 = 12.;
/// How wide the note is, at most.
const NOTE_WIDTH: f32 = 380.;

/// Where a note of `note` size (width, height) stands: next to `target`, inside a window of `window` size, between the bar at the
/// top and what the window keeps at its foot (`clear`: pixels from the top and from the bottom), and never over the target. Below
/// the target for one in the upper half of what is left, above it for one in the lower half, so that the thumb that presses it
/// does not cover the words; at its side when neither has room.
pub(super) fn coach_place(
    target: Bounds,
    window: (f32, f32),
    note: (f32, f32),
    clear: (f32, f32),
) -> (f32, f32) {
    let (width, height) = window;
    let (note_width, note_height) = note;
    let (top, bottom) = (clear.0, height - clear.1);
    let across = ((target[0] + target[2]) / 2. - note_width / 2.)
        .clamp(MARGIN, (width - MARGIN - note_width).max(MARGIN));
    let above = (target[1] - GAP - note_height).min(bottom - note_height);
    let below = (target[3] + GAP).max(top);
    let room_above = target[1] - GAP - top;
    let room_below = bottom - below;
    let low = (target[1] + target[3]) / 2. > (top + bottom) / 2.;
    match (room_above >= note_height, room_below >= note_height) {
        (true, true) => return (across, if low { above } else { below }),
        (true, false) => return (across, above),
        (false, true) => return (across, below),
        (false, false) => {}
    }
    let level = ((target[1] + target[3]) / 2. - note_height / 2.)
        .clamp(top, (bottom - note_height).max(top));
    if target[0] - GAP - note_width >= MARGIN {
        (target[0] - GAP - note_width, level)
    } else if target[2] + GAP + note_width <= width - MARGIN {
        (target[2] + GAP, level)
    } else if room_above >= room_below {
        (across, above)
    } else {
        (across, below)
    }
}

/// Two rectangles cross the same columns of the window.
fn crosses(a: Bounds, b: Bounds) -> bool {
    a[0] < b[2] && b[0] < a[2]
}

/// What of `target` can be seen in `room` (its top and bottom, window pixels): a list taller than its room goes on under the bar of
/// places or the bar with Skip, and the light, its ring and the note go by the part that shows, so that nothing is drawn over a bar.
/// A target that stands in a bar (a place to go to) is kept whole.
pub(super) fn seen_part(target: Bounds, room: (f32, f32)) -> Bounds {
    let [left, top, right, bottom] = target;
    let (room_top, room_bottom) = room;
    let in_room = room_bottom > room_top && top < room_bottom && bottom > room_top;
    if !in_room {
        return target;
    }
    // The ring is drawn 2 px outside the target: it stays inside the room too.
    [
        left,
        top.max(room_top + 2.),
        right,
        bottom.min(room_bottom - 2.),
    ]
}

/// How far the page has to scroll (down for more than zero) for `target` to stand wholly inside `room` (its top and bottom, window
/// pixels) with a margin, or `None` when it already does. A target taller than the room is brought to its top: the rest is under it.
pub(super) fn into_view(target: Bounds, room: (f32, f32)) -> Option<f32> {
    const MARGIN: f32 = 24.;
    let (first, last) = (room.0 + MARGIN, room.1 - MARGIN);
    if last <= first {
        return None;
    }
    let [_, top, _, bottom] = target;
    let by = if top < first {
        top - first
    } else if bottom > last {
        (bottom - last).min(top - first)
    } else {
        return None;
    };
    (by.abs() >= 1.).then_some(by)
}

/// How long after a step's control is first known the page may still be scrolled to it, in milliseconds: the few frames a page takes
/// to be laid out, and well under the time a person takes to start scrolling.
const SETTLE_MS: u64 = 600;

/// For which step the control was brought into view: whether it was seen whole (or the page came as near as it can), how many times
/// the page was asked to scroll to it, where it stood when last asked, and when the step's control was first known (window clock,
/// milliseconds).
#[derive(Clone, Copy, Default, PartialEq)]
struct Focus {
    step: Option<Step>,
    seen: bool,
    asked: u8,
    last: Option<Bounds>,
    since: u64,
}

/// The dimmed window with the one control to press left bright, ringed in the two accents (the first sharp, the second a soft
/// halo), and the short note beside it. Only paint and a note: it takes no press.
#[derive(PartialEq)]
pub(crate) struct Shade {
    pub(crate) spotlight: Spotlight,
    pub(super) anchor: Anchor,
    pub(crate) step: Step,
    pub(crate) palette: Palette,
    pub(crate) reduced: bool,
    /// What the window keeps at its top, in pixels: the system's bar and the window's own header, which the page passes under.
    pub(crate) head: f32,
    /// What the window keeps at its foot, in pixels: a desktop's bar along the bottom.
    pub(crate) foot: f32,
    /// The words of the note beside the control, already in the person's language and naming the devices they met: empty for none.
    pub(crate) note: String,
    /// The one button to press inside the lit control, when the control holds more than one (the Cancel of a moving transfer, the
    /// Accept of an offer): it pulses with a ring of its own, so that it is seen before any word is read.
    pub(super) press: Option<Anchor>,
    pub(super) scene: Option<Element>,
}

impl Component for Shade {
    fn render(&self) -> impl IntoElement {
        let (step, palette) = (self.step, self.palette);
        let target = self.spotlight.target(&self.anchor);
        let progress = motion::use_progress_over(true, self.reduced, 1_600);
        let soft = Color::from(palette.receive);
        let sharp = Color::from(palette.send);
        let button = self
            .press
            .as_ref()
            .and_then(|anchor| self.spotlight.target(anchor));
        // The ring of the button goes round and round while there is one; still in reduced motion, and no animation runs at all then
        // or when there is no button, so that nothing keeps the window redrawing for it.
        let pulsing = button.is_some() && !self.reduced;
        let pulse = use_animation_with_dependencies(&pulsing, move |conf, pulsing| {
            if *pulsing {
                conf.on_creation(OnCreation::Run);
                conf.on_change(OnChange::Rerun);
                conf.on_finish(OnFinish::reverse());
            }
            AnimNum::new(0., 1.).time(700).function(Function::Quad)
        });
        let beat: f32 = if pulsing { pulse.get().value() } else { 1. };
        // Where this layer is and how large: the window's own, in window pixels.
        let mut frame = use_state(|| (0_f32, 0_f32, 0_f32, 0_f32));
        // How large the note was laid out, kept from the last time: it is placed once it is known.
        let mut measured: State<Option<(f32, f32)>> = use_state(|| None);
        let mut focus: State<Focus> = use_state(Focus::default);
        #[cfg(all(test, feature = "headless"))]
        let report = GlobalContexts::try_get()
            .and_then(|contexts| contexts.try_get_context::<MeasuredSpot>());
        #[cfg(all(test, feature = "headless"))]
        if let Some(report) = &report {
            report
                .target
                .set(target.map(|target| (step, target.bounds)));
            report.anchor.replace(target.map(|_| self.anchor.clone()));
        }
        let (left, top, width, height) = *frame.read();
        let bar = *self.spotlight.bar.read();
        let bottom_bar = try_consume_context::<crate::BottomBarTop>().and_then(|bar| *bar.0.read());
        let top_clear = (bar[3] - top + 8.).max(0.);
        let foot = bottom_bar.map_or(self.foot, |bar_top| {
            (height - (bar_top - top)).max(self.foot)
        });
        let note_width = (width - 2. * MARGIN).clamp(120., NOTE_WIDTH);
        // Only a bar across the target's own columns, and over it (not moved under it), can hide part of it; the header always can.
        let room_top = target
            .filter(|target| crosses(target.bounds, bar) && bar[1] < target.bounds[3])
            .map_or(top, |_| bar[3].max(top))
            .max(top + self.head);
        let room = (room_top, top + height - foot);
        // What of the target is lit: the part that shows of one in the page, which may go on under a bar; one in a bar (a place to go to)
        // whole, as it never goes under anything.
        let scrolls = self.anchor.scrolls();
        let lit = move |bounds: Bounds| {
            if scrolls {
                seen_part(bounds, room)
            } else {
                bounds
            }
        };
        #[cfg(all(test, feature = "headless"))]
        if let Some(report) = &report {
            report.lit.set(target.map(|target| lit(target.bounds)));
            report.bar.set(Some(bar));
            report.press.set(button.map(|button| button.bounds));
        }
        // A control in the page that is not wholly in view is brought into view by the page's own scroll as its step begins, while the
        // page is still being laid out (a page drawn again measures its controls anew): not after that, nor after it was seen or the page
        // could come no nearer (a request that moved nothing: a page too short for the control, a phone held sideways), so that a page the
        // person then scrolls on purpose is never pulled back; and never twice for the same layout.
        if scrolls
            && height > 0.
            && let Some(target) = target
            && let Some(crate::PageNudge {
                asked: mut page_asked,
                moved: mut page_moved,
            }) = try_consume_context::<crate::PageNudge>()
        {
            let now = crate::portal::monotonic_ms();
            let mut next = match *focus.peek() {
                kept if kept.step == Some(step) => kept,
                _ => Focus {
                    step: Some(step),
                    since: now,
                    ..Focus::default()
                },
            };
            // The last request moved the page nowhere: it is as near as it comes.
            if next.asked > 0 && page_moved.peek().is_some_and(|moved| moved.abs() < 1.) {
                next.seen = true;
            }
            match into_view(target.bounds, room) {
                None => next.seen = true,
                Some(by)
                    if !next.seen
                        && now.saturating_sub(next.since) <= SETTLE_MS
                        && next.asked < 3
                        && next.last != Some(target.bounds) =>
                {
                    page_moved.set(None);
                    page_asked.set(Some(by));
                    next.asked += 1;
                    next.last = Some(target.bounds);
                }
                Some(_) => {}
            }
            if next != *focus.peek() {
                focus.set(next);
            }
        }
        // What the page cannot scroll to (a viewport too small, a page that is not a scrolled one): the direction is pointed out instead.
        let reveal = target
            .filter(|_| height > 0. && self.anchor.scrolls())
            .and_then(|target| {
                let [_, first, _, last] = target.bounds;
                if first >= room.1 {
                    Some((SCROLL_DOWN, room.1))
                } else if last <= room.0 {
                    Some((SCROLL_UP, top + top_clear))
                } else {
                    None
                }
            });
        let at = target
            .filter(|_| width > 0.)
            .zip(*measured.read())
            .map(|(target, note)| {
                let [l, t, r, b] = reveal.map_or_else(
                    || lit(target.bounds),
                    |(_, edge)| [target.bounds[0], edge, target.bounds[2], edge],
                );
                coach_place(
                    [l - left, t - top, r - left, b - top],
                    (width, height),
                    note,
                    (top_clear, foot),
                )
            });
        let note = (!self.note.is_empty()).then(|| {
            let (x, y) = at.unwrap_or_default();
            rect()
                .interactive(false)
                .position(Position::new_absolute().left(x).top(y))
                .width(Size::px(note_width))
                .opacity(if at.is_some() { 1. } else { 0. })
                .corner_radius(12.)
                .padding((12., 14.))
                .background(palette.raised)
                .border(
                    Border::new()
                        .fill(palette.send)
                        .width(BorderWidth {
                            top: 0.,
                            right: 0.,
                            bottom: 0.,
                            left: 3.,
                        })
                        .alignment(BorderAlignment::Inner),
                )
                .shadow(Shadow::new().blur(14.).y(5.).color((0, 0, 0, 140)))
                .on_sized(move |event: Event<SizedEventData>| {
                    let area = event.area;
                    measured.set_if_modified(Some((area.width(), area.height())));
                    #[cfg(all(test, feature = "headless"))]
                    if let Some(report) = &report {
                        report.coach.set(Some([
                            area.min_x(),
                            area.min_y(),
                            area.max_x(),
                            area.max_y(),
                        ]));
                    }
                })
                .child(
                    // This is the other device only. The real approval card, including
                    // all its answer buttons, stays on the window under the spotlight.
                    rect()
                        .spacing(4.)
                        .maybe_child(if reveal.is_none() {
                            self.scene.clone()
                        } else {
                            None
                        })
                        .child(
                            label()
                                .width(Size::fill())
                                .text(self.note.clone())
                                .color(palette.text)
                                .font_size(15.),
                        )
                        .maybe_child(reveal.map(|(hint, _)| {
                            label()
                                .width(Size::fill())
                                .text(crate::i18n::tr(hint))
                                .color(palette.muted)
                                .font_size(14.)
                        })),
                )
        });
        rect()
            .key(step as u8)
            .position(Position::new_absolute().top(0.).left(0.))
            .layer(Layer::OverlayLevel(4))
            .width(Size::percent(100.))
            .height(Size::percent(100.))
            .interactive(false)
            .on_sized(move |event: Event<SizedEventData>| {
                let area = event.area;
                frame.set_if_modified((area.min_x(), area.min_y(), area.width(), area.height()));
            })
            .maybe(target.is_some() && reveal.is_none(), |el| {
                el.background(RenderCallback::new(move |ctx| {
                    let (RenderTarget::Background { canvas, .. }, Some(target)) =
                        (&ctx.target, target)
                    else {
                        return;
                    };
                    let [left, top, right, bottom] = lit(target.bounds);
                    let bounds = SkRect::from_ltrb(
                        left - ctx.origin.x - 2.,
                        top - ctx.origin.y - 2.,
                        right - ctx.origin.x + 2.,
                        bottom - ctx.origin.y + 2.,
                    );
                    let r = target.radius;
                    let radii = [
                        r.top_left(),
                        r.top_right(),
                        r.bottom_right(),
                        r.bottom_left(),
                    ]
                    .map(|r| (r + 2., r + 2.).into());
                    let hole = RRect::new_rect_radii(bounds, &radii);
                    let saved = canvas.save();
                    canvas.clip_rrect(hole, ClipOp::Difference, true);
                    let mut paint = Paint::default();
                    paint.set_color(Color::BLACK.with_a(157));
                    canvas.draw_paint(&paint);
                    paint.set_anti_alias(true);
                    paint.set_style(PaintStyle::Stroke);
                    paint.set_stroke_width(10.);
                    paint.set_color(
                        soft.with_a((150. + 55. * (progress * std::f32::consts::PI).sin()) as u8),
                    );
                    paint.set_mask_filter(MaskFilter::blur(BlurStyle::Normal, 9., None));
                    canvas.draw_rrect(hole, &paint);
                    canvas.restore_to_count(saved);
                    paint.set_mask_filter(None);
                    paint.set_color(sharp);
                    paint.set_stroke_width(2.);
                    canvas.draw_rrect(hole, &paint);
                    // The one button to press: a ring of its own that swells and fades, the halo in the second accent and the edge in
                    // the first, a little outside the button so that its words stay clear.
                    if let Some(button) = button {
                        let grow = 3. + 4. * beat;
                        let [l, t, r, b] = button.bounds;
                        let ring = RRect::new_rect_xy(
                            SkRect::from_ltrb(
                                l - ctx.origin.x - grow,
                                t - ctx.origin.y - grow,
                                r - ctx.origin.x + grow,
                                b - ctx.origin.y + grow,
                            ),
                            12. + grow,
                            12. + grow,
                        );
                        paint.set_stroke_width(8. + 6. * beat);
                        paint.set_color(soft.with_a((110. + 120. * beat) as u8));
                        paint.set_mask_filter(MaskFilter::blur(BlurStyle::Normal, 7., None));
                        canvas.draw_rrect(ring, &paint);
                        paint.set_mask_filter(None);
                        paint.set_stroke_width(3.);
                        paint.set_color(sharp.with_a((170. + 85. * beat) as u8));
                        canvas.draw_rrect(ring, &paint);
                    }
                }))
            })
            .maybe_child(note)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOTE: (f32, f32) = (360., 64.);

    fn apart(a: Bounds, b: Bounds) -> bool {
        a[2] <= b[0] || a[0] >= b[2] || a[3] <= b[1] || a[1] >= b[3]
    }

    fn note_at(place: (f32, f32), note: (f32, f32)) -> Bounds {
        [place.0, place.1, place.0 + note.0, place.1 + note.1]
    }

    #[test]
    fn a_list_taller_than_its_room_is_lit_only_where_it_shows_and_a_place_in_a_bar_stays_whole() {
        let room = (120., 900.);
        // A list that goes on under the bar of places: lit down to the bar, not over it.
        assert_eq!(
            seen_part([20., 300., 400., 1_200.], room),
            [20., 300., 400., 898.]
        );
        // One scrolled up under the bar with Skip.
        assert_eq!(
            seen_part([20., 40., 400., 500.], room),
            [20., 122., 400., 500.]
        );
        // Inside the room: as it is.
        assert_eq!(
            seen_part([20., 300., 400., 500.], room),
            [20., 300., 400., 500.]
        );
        // A place in the bar of places, below the room: whole.
        assert_eq!(
            seen_part([0., 920., 90., 980.], room),
            [0., 920., 90., 980.]
        );
    }

    #[test]
    fn a_control_out_of_view_is_scrolled_to_and_one_in_view_is_left_where_it_is() {
        let room = (100., 900.);
        // In view, with the margin: nothing.
        assert_eq!(into_view([0., 200., 300., 700.], room), None);
        // Below the room: down until its bottom is 24 px over the room's bottom.
        assert_eq!(into_view([0., 800., 300., 1_000.], room), Some(124.));
        // Above the room: up until its top is 24 px under the room's top.
        assert_eq!(into_view([0., 40., 300., 200.], room), Some(-84.));
        // Taller than the room and starting low: brought to the top, never past it.
        assert_eq!(into_view([0., 600., 300., 2_000.], room), Some(476.));
        // A room too small to hold anything: nothing asked.
        assert_eq!(into_view([0., 600., 300., 700.], (100., 140.)), None);
    }

    #[test]
    fn the_note_goes_under_a_control_high_on_the_page_and_over_one_low_on_it() {
        let window = (335., 744.);
        let clear = (60., 64.);
        // The circle at the top of a phone's Send: nothing above it, room below.
        let circle = [21., 70., 314., 363.];
        let place = coach_place(circle, window, NOTE, clear);
        assert_eq!(place.1, circle[3] + GAP);
        // A place in the bar along the bottom: only above it.
        let tab = [200., 690., 270., 744.];
        let place = coach_place(tab, window, NOTE, clear);
        assert_eq!(place.1, tab[1] - GAP - NOTE.1);
        // The same control, low on the page, with room on both sides: over it.
        let low = [20., 520., 300., 580.];
        let place = coach_place(low, window, NOTE, clear);
        assert_eq!(place.1, low[1] - GAP - NOTE.1);
    }

    #[test]
    fn a_control_as_tall_as_the_window_has_the_note_at_its_side() {
        let window = (1200., 780.);
        let tall = [420., 70., 780., 760.];
        let place = coach_place(tall, window, NOTE, (60., 0.));
        let note = note_at(place, NOTE);
        assert!(apart(note, tall), "{note:?} over {tall:?}");
        assert!(
            note[0] >= MARGIN && note[2] <= window.0 - MARGIN,
            "{note:?}"
        );
    }

    #[test]
    fn the_note_is_never_over_the_control_and_stays_in_the_window_wherever_it_has_room() {
        for window in [
            (1200_f32, 780_f32),
            (412., 915.),
            (335., 744.),
            (915., 412.),
        ] {
            for foot in [0., 50., 64.] {
                let clear = (60., foot);
                for note in [(360_f32, 52_f32), (300., 64.), (360., 112.)] {
                    let note = (note.0.min(window.0 - 2. * MARGIN), note.1);
                    for left in (0..8).map(|i| i as f32 * window.0 / 8.) {
                        for top in (0..8).map(|i| i as f32 * window.1 / 8.) {
                            for (w, h) in [(60., 40.), (150., 54.), (window.0 / 2., 120.)] {
                                let target =
                                    [left, top, (left + w).min(window.0), (top + h).min(window.1)];
                                let placed =
                                    note_at(coach_place(target, window, note, clear), note);
                                let case = format!("{window:?} {note:?} {target:?} -> {placed:?}");
                                assert!(apart(placed, target), "{case}");
                                assert!(placed[0] >= 0. && placed[2] <= window.0, "{case}");
                                // A window as tall as a phone held upright always has room above or below a control this small.
                                if window.1 >= 700. {
                                    assert!(
                                        placed[1] >= clear.0 - 0.5
                                            && placed[3] <= window.1 - foot + 0.5,
                                        "{case}"
                                    );
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}
