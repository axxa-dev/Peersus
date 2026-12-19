//! One scrolling owner, two targets. The viewport and its control share the fitted list (or strip).
//! Keep the grab and idle timer with that list, never a second position or a table of painted rows.
use super::{
    Action, chrome,
    flow::PageArea,
    manage, peers, receive, send, settings,
    shell::{Frame, ink},
    transfers,
};
use std::{
    ops::{Deref, DerefMut},
    time::{Duration, Instant},
};
use xen::{Element, Event, HoverPhase, ListState, Rect, Scene, ScrollAxis};
use xen_kit::{
    Scrollbar, ScrollbarLook, ScrollbarState, ScrollbarTrack, ScrollbarVisibility, Strip,
    StripState, TrackPress,
};

// The old window overlaid the last 20 units. Only rows of chips and device controls
// left that much room in their own layout. A 54-unit help box needs a proportional thumb.
pub(super) const LANE: f32 = 20.;
const MIN: f32 = 50.;
const MARGIN: f32 = 3.;
const IDLE: Duration = Duration::from_millis(800);

/// The same stable address as the content, but a separate focus/drag identity.
/// A contributed box can have two independent axes behind a single action.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Bar {
    Page,
    Chooser,
    Chrome(chrome::Act),
    Send(send::Act),
    Receive(receive::Act),
    Peers(peers::Act),
    Transfers(transfers::Act),
    Settings(settings::Act),
    Manage(manage::Act),
    Guest(Option<u16>, u16, ScrollAxis),
}

impl Action {
    fn bar(self, axis: ScrollAxis) -> Option<Self> {
        Some(Self::Scrollbar(match self {
            Self::PageScroll => Bar::Page,
            Self::Chooser => Bar::Chooser,
            Self::Chrome(act) => Bar::Chrome(act),
            Self::Send(act) => Bar::Send(act),
            Self::Receive(act) => Bar::Receive(act),
            Self::Peers(act) => Bar::Peers(act),
            Self::Transfers(act) => Bar::Transfers(act),
            Self::Settings(act) => Bar::Settings(act),
            Self::Manage(manage::Act::Guest(instance, index)) => {
                Bar::Guest(Some(instance), index, axis)
            }
            Self::Element(index) => Bar::Guest(None, index, axis),
            Self::Manage(act) => Bar::Manage(act),
            _ => return None,
        }))
    }

    // Route before the modal guard. A scrollbar in a dialog belongs to that dialog.
    pub(super) fn content(self) -> Self {
        let Self::Scrollbar(bar) = self else {
            return self;
        };
        match bar {
            Bar::Page => Self::PageScroll,
            Bar::Chooser => Self::Chooser,
            Bar::Chrome(act) => Self::Chrome(act),
            Bar::Send(act) => Self::Send(act),
            Bar::Receive(act) => Self::Receive(act),
            Bar::Peers(act) => Self::Peers(act),
            Bar::Transfers(act) => Self::Transfers(act),
            Bar::Settings(act) => Self::Settings(act),
            Bar::Manage(act) => Self::Manage(act),
            // Don't feed a thumb drag to a contributed box's own drag/reorder handler.
            Bar::Guest(_, _, _) => self,
        }
    }
}

#[derive(Default)]
pub(super) struct Viewport<T = ListState> {
    list: T,
    bar: ScrollbarState,
    expansion: xen::Progress,
    dragging: bool,
    pointer: Option<(f32, f32)>,
    // Freya also revealed the indicator on a mouse move over the document, not only the lane.
    reveal: bool,
    moved: Option<Instant>,
}

pub(super) type StripViewport = Viewport<StripState>;

impl<T> Deref for Viewport<T> {
    type Target = T;
    fn deref(&self) -> &T {
        &self.list
    }
}
impl<T> DerefMut for Viewport<T> {
    fn deref_mut(&mut self) -> &mut T {
        &mut self.list
    }
}

impl Viewport {
    pub(super) fn input(&mut self, event: Event) -> bool {
        if let Event::Scroll(by) = event {
            let changed = self.list.scroll(by);
            if changed {
                self.resume_auto_hide();
            }
            return changed;
        }
        let mut offset = self.list.offset();
        let consumed = self.control(event, &mut offset);
        if consumed && offset != self.list.offset() {
            self.list.scroll_to(offset);
        }
        consumed
    }
}

impl StripViewport {
    pub(super) fn input(&mut self, event: Event) -> bool {
        if matches!(event, Event::Scroll(_) | Event::Swipe { .. }) {
            let changed = Strip::scrolled(&event, &mut self.list);
            if changed {
                self.resume_auto_hide();
            }
            return changed;
        }
        let mut offset = self.list.range().offset();
        let consumed = self.control(event, &mut offset);
        if consumed && offset != self.list.range().offset() {
            self.list.scroll_to(offset);
        }
        consumed
    }
}

impl<T> Viewport<T> {
    // Let the kit restart its full delay from this movement rather than ending
    // it at an earlier mouse-over deadline.
    fn resume_auto_hide(&mut self) {
        self.moved = None;
        self.reveal = false;
    }

    fn control(&mut self, event: Event, offset: &mut f32) -> bool {
        if let Event::Hover { phase, point } = event {
            self.pointer = (phase != HoverPhase::Leave).then_some(point);
            self.reveal = self.pointer.is_some();
            return true;
        }
        let consumed = self.bar.handle(&event, offset);
        if let Event::Drag(drag) = event {
            if consumed {
                self.resume_auto_hide();
            }
            self.dragging =
                consumed && matches!(drag.phase, xen::DragPhase::Start | xen::DragPhase::Move);
        }
        consumed
    }
}

impl Frame<'_> {
    /// Register before painting children: their own hover handlers have precedence.
    pub(super) fn watch_scroll(&mut self, view: Rect, action: Action) {
        if self.form == crate::view::Form::Wide
            && let Some(id) = action.bar(ScrollAxis::Vertical)
        {
            self.scene.on_hover(view, id);
        }
    }

    pub(super) fn scrollbar(
        &mut self,
        area: impl Into<PageArea>,
        list: &mut Viewport,
        action: Action,
    ) -> Option<ScrollbarTrack> {
        self.paint_bar(area.into(), list, action, ScrollAxis::Vertical, |list| list)
    }

    pub(super) fn strip_bar(&mut self, row: Rect, strip: &mut StripViewport, action: Action) {
        self.paint_bar(
            row.band(row.h, LANE).into(),
            strip,
            action,
            ScrollAxis::Horizontal,
            StripState::range,
        );
    }

    pub(super) fn box_bar(
        &mut self,
        view: Rect,
        list: &mut Viewport,
        action: Action,
        axis: ScrollAxis,
    ) {
        self.paint_bar(view.into(), list, action, axis, |list| list);
    }

    fn paint_bar<T>(
        &mut self,
        area: PageArea,
        state: &mut Viewport<T>,
        action: Action,
        axis: ScrollAxis,
        range: fn(&T) -> &ListState,
    ) -> Option<ScrollbarTrack> {
        let list = range(&state.list);
        let viewport = axis.coordinate((area.viewport.w, area.viewport.h));
        let view = area.clear();
        let length = axis.coordinate((view.w, view.h));
        let limit = list.limit();
        if limit <= 0. || length <= MIN {
            state.bar = ScrollbarState::default();
            state.dragging = false;
            state.expansion = xen::Progress::default();
            state.pointer = None;
            state.moved = None;
            state.reveal = false;
            return None;
        }
        let id = action.bar(axis)?;
        let lane = match axis {
            ScrollAxis::Vertical => view.at((view.w - LANE).max(0.), 0., view.w.min(LANE), view.h),
            ScrollAxis::Horizontal => view.band((view.h - LANE).max(0.), view.h.min(LANE)),
        };
        let visible = self.scene.visible(lane);
        if visible.h <= 0. || visible.w <= 0. {
            return None;
        }
        let scene = &mut *self.scene;
        if std::mem::take(&mut state.reveal) {
            state.moved = Some(scene.now());
        }
        let visibility = if area.pinned || state.moved.is_some_and(|at| recently_moved(scene, at)) {
            ScrollbarVisibility::Scrollable
        } else {
            ScrollbarVisibility::AutoHide(IDLE)
        };
        let theme = self.kit();
        let p = self.palette;
        let hovered = self.scene.feedback.hovered == Some(id);
        let expanded = state.dragging || hovered;
        let t = state.expansion.update(
            self.scene,
            expanded,
            Duration::from_millis(if self.reduced { 0 } else { 207 }),
            Some(Duration::from_millis(16)),
        );
        let t = if t >= 1. {
            1.
        } else {
            1. - 2_f32.powf(-10. * t)
        };
        let thickness = 5. + 3. * t;
        let coverage = t * 220. / 255.;
        // Inverse-surface roles are independent of the custom accent.
        let (idle, hover, pressed) = if crate::icon::for_light(p.background) {
            (125, 110, 90)
        } else {
            (135, 150, 170)
        };
        let grey = |v| ink((v, v, v));
        let look = ScrollbarLook {
            thickness,
            hover_thickness: thickness,
            drag_thickness: thickness,
            minimum_thumb: if length - 2. * MARGIN > MIN { MIN } else { 0. },
            end_margin: MARGIN,
            side_margin: MARGIN * t,
            track_radius: 8.,
            thumb_radius: 8.,
            track: theme.border,
            track_opacity: coverage,
            hover_track_opacity: coverage,
            drag_track_opacity: coverage,
            thumb: grey(idle),
            hover: grey(hover),
            pressed: grey(pressed),
            ..ScrollbarLook::from(&theme)
        };
        let content = viewport + limit;
        let control = Scrollbar::new(id, &mut state.bar, viewport, content, list.offset(), &theme)
            .axis(axis)
            .named(self.tr("Position"))
            .look(look)
            .visibility(visibility)
            .track_press(TrackPress::Page)
            .touch(false)
            // The former bar disappeared at the deadline, without a second fade interval.
            .reduced_motion(true);
        // The group buttons outlive the fading ink and are wider than its lane.
        let track = if hovered || action == Action::Settings(settings::Act::Scroll) {
            control.track(lane)
        } else {
            None
        };
        // The entire lane expands the track, but only the thumb itself changes
        // colour. Its hit extends across the lane, including the transparent gap.
        self.scene.on_hover(lane, id);
        let over_thumb = hovered
            && track
                .and_then(|bar| bar.thumb)
                .zip(state.pointer)
                .is_some_and(|(thumb, point)| {
                    let thumb = self.scene.current_transform().rect(thumb);
                    let along = axis.coordinate(point) - axis.coordinate((thumb.x, thumb.y));
                    (0. ..axis.coordinate((thumb.w, thumb.h))).contains(&along)
                });
        let hover = if over_thumb { look.hover } else { look.thumb };
        control
            .look(ScrollbarLook { hover, ..look })
            .paint(self.scene, lane);
        track
    }
}

fn recently_moved(scene: &mut Scene<Action>, at: Instant) -> bool {
    let left = IDLE.saturating_sub(scene.now().saturating_duration_since(at));
    if left.is_zero() {
        return false;
    }
    scene.request_frame_in(left);
    true
}
