use std::{
    ops::Range,
    time::Duration,
};

use freya_core::prelude::*;
use freya_sdk::timeout::use_timeout;
use torin::{
    node::Node,
    prelude::Direction,
    size::Size,
};

use crate::scrollviews::{
    ScrollBar,
    ScrollBarContext,
    ScrollBarThumbEvents,
    ScrollConfig,
    ScrollController,
    ScrollPoint,
    ScrollPosition,
    ScrollSize,
    shared::{
        Axis,
        get_container_sizes,
        get_corrected_scroll_position,
        get_scroll_position_from_cursor,
        get_scroll_position_from_wheel,
        get_scrollbar_pos_and_size,
        handle_key_event,
        is_at_scroll_end,
        is_scrollbar_visible,
        wheel_movement,
    },
    touch_drag::use_touch_drag,
    use_scroll_controller,
};

/// Defines how each item of a [`VirtualScrollView`] is sized along the scroll axis.
///
/// Build one from a fixed value or from a closure that resolves the size of each
/// item by its index:
///
/// ```rust
/// # use freya::prelude::*;
/// let fixed: ItemSize = 25.0f32.into();
/// let dynamic: ItemSize =
///     (|index: usize| if index.is_multiple_of(2) { 25.0 } else { 50.0 }).into();
/// ```
#[derive(Clone, PartialEq)]
pub enum ItemSize {
    /// Every item shares the same size in pixels.
    Fixed(f32),
    /// Each item is sized individually through a callback that receives its index.
    Dynamic(Callback<usize, f32>),
}

impl ItemSize {
    /// Range of items that fall inside the viewport for the given scroll position,
    /// together with the offset that positions the first visible item correctly.
    fn visible_range(
        &self,
        viewport_size: f64,
        scroll_position: f64,
        length: usize,
    ) -> (Range<usize>, f32) {
        let scroll_distance = scroll_position.max(0.0);
        match self {
            Self::Fixed(size) => {
                if *size <= 0.0 {
                    return (0..0, 0.0);
                }
                let size = *size as f64;
                let start = scroll_distance / size;
                let potentially_visible = (viewport_size / size) + 1.0;
                let start_index = (start as usize).min(length);
                let end_index = ((start + potentially_visible) as usize).min(length);
                (
                    start_index..end_index,
                    (start.floor() * size - scroll_distance) as f32,
                )
            }
            Self::Dynamic(callback) => {
                let mut start = 0;
                let mut cumulative = 0.0;
                while start < length {
                    let item = callback.call(start) as f64;
                    if cumulative + item > scroll_distance {
                        break;
                    }
                    cumulative += item;
                    start += 1;
                }
                let offset = cumulative - scroll_distance;
                let mut end = start;
                while end < length && cumulative < scroll_distance + viewport_size {
                    cumulative += callback.call(end) as f64;
                    end += 1;
                }
                (start..end, offset as f32)
            }
        }
    }

    /// Total content size, estimated from measured items when sizes are dynamic.
    fn total_size(&self, viewport_size: f64, scroll_position: f64, length: usize) -> f64 {
        match self {
            Self::Fixed(size) => *size as f64 * length as f64,
            Self::Dynamic(callback) => {
                if length == 0 {
                    return 0.0;
                }
                let viewport_bottom = scroll_position.max(0.0) + viewport_size;
                let mut measured = callback.call(0) as f64;
                let mut count = 1;
                while count < length && measured < viewport_bottom {
                    measured += callback.call(count) as f64;
                    count += 1;
                }
                (measured / count as f64) * length as f64
            }
        }
    }
}

impl Default for ItemSize {
    fn default() -> Self {
        Self::Fixed(0.)
    }
}

impl From<f32> for ItemSize {
    fn from(size: f32) -> Self {
        Self::Fixed(size)
    }
}

impl<F: Fn(usize) -> f32 + 'static> From<F> for ItemSize {
    fn from(callback: F) -> Self {
        Self::Dynamic(Callback::new(callback))
    }
}

/// Data passed to a [`VirtualScrollView`] builder for each rendered item.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct VirtualItem {
    pub index: usize,
    pub size: f32,
}

/// One-direction scrollable area that dynamically builds and renders items based in their size and current available size,
/// this is intended for apps using large sets of data that need good performance.
///
/// Unlike [`ScrollView`](crate::scrollviews::ScrollView), which lays out every child even when it is
/// off screen, a `VirtualScrollView` takes a builder closure and only calls it for the items that
/// are actually visible, so the cost stays roughly constant no matter how long the list is.
/// The builder can return any type that implements [`IntoElement`].
///
/// It needs two things to know which items fall inside the viewport:
/// [`item_size`](VirtualScrollView::item_size), the fixed size of each item along the scroll axis,
/// and [`length`](VirtualScrollView::length), the total number of items.
///
/// # Example
///
/// ```rust
/// # use freya::prelude::*;
/// fn app() -> impl IntoElement {
///     rect().child(
///         VirtualScrollView::new(|item, _| {
///             rect()
///                 .key(item.index)
///                 .height(Size::px(item.size))
///                 .padding(4.)
///                 .child(format!("Item {}", item.index))
///         })
///         .length(300usize)
///         .item_size(25.),
///     )
/// }
/// ```
///
/// See the [interactive components demo](https://freyaui.dev/demo).
#[derive(Clone)]
pub struct VirtualScrollView<D, B> {
    builder: B,
    builder_data: D,
    item_size: ItemSize,
    length: usize,
    layout: LayoutData,
    show_scrollbar: bool,
    auto_hide_scrollbars: bool,
    scroll_with_arrows: bool,
    scroll_controller: Option<ScrollController>,
    follows_scroll_controller: bool,
    on_sized: Option<EventHandler<Event<SizedEventData>>>,
    invert_scroll_wheel: bool,
    drag_scrolling: bool,
    snap_to_end: bool,
    scrollbar: ElementCallback<ScrollBarContext>,
    key: DiffKey,
}

impl<D: PartialEq, B> LayoutExt for VirtualScrollView<D, B> {
    fn layout_mut(&mut self) -> &mut LayoutData {
        &mut self.layout
    }
}

impl<D: PartialEq, B> DirectionExt for VirtualScrollView<D, B> {
    /// Sets the axis the items flow and scroll in.
    fn direction(mut self, direction: Direction) -> Self {
        self.layout.direction = direction;
        self
    }
}

impl<D: PartialEq, B> ContainerSizeExt for VirtualScrollView<D, B> {}

impl<D: PartialEq, B> KeyExt for VirtualScrollView<D, B> {
    fn key_mut(&mut self) -> &mut DiffKey {
        &mut self.key
    }
}

impl<D: PartialEq, B> PartialEq for VirtualScrollView<D, B> {
    fn eq(&self, other: &Self) -> bool {
        self.builder_data == other.builder_data
            && self.item_size == other.item_size
            && self.length == other.length
            && self.layout == other.layout
            && self.show_scrollbar == other.show_scrollbar
            && self.auto_hide_scrollbars == other.auto_hide_scrollbars
            && self.scroll_with_arrows == other.scroll_with_arrows
            && self.scroll_controller == other.scroll_controller
            && self.follows_scroll_controller == other.follows_scroll_controller
            && self.invert_scroll_wheel == other.invert_scroll_wheel
            && self.snap_to_end == other.snap_to_end
            && self.scrollbar == other.scrollbar
    }
}

impl<E: IntoElement, B: Fn(VirtualItem, &()) -> E> VirtualScrollView<(), B> {
    /// Creates a virtual scroll view that builds each item on demand from its [`VirtualItem`].
    pub fn new(builder: B) -> Self {
        Self {
            builder,
            builder_data: (),
            item_size: ItemSize::default(),
            length: 0,
            layout: {
                let mut l = LayoutData::default();
                l.layout.width = Size::fill();
                l.layout.height = Size::fill();
                l
            },
            show_scrollbar: true,
            auto_hide_scrollbars: true,
            scroll_with_arrows: true,
            scroll_controller: None,
            follows_scroll_controller: false,
            on_sized: None,
            invert_scroll_wheel: false,
            drag_scrolling: true,
            snap_to_end: false,
            scrollbar: ScrollBar::default_renderer(),
            key: DiffKey::None,
        }
    }

    /// Like [`new`](Self::new) but driven by the given [`ScrollController`].
    pub fn new_controlled(builder: B, scroll_controller: ScrollController) -> Self {
        Self {
            builder,
            builder_data: (),
            item_size: ItemSize::default(),
            length: 0,
            layout: {
                let mut l = LayoutData::default();
                l.layout.width = Size::fill();
                l.layout.height = Size::fill();
                l
            },
            show_scrollbar: true,
            auto_hide_scrollbars: true,
            scroll_with_arrows: true,
            scroll_controller: Some(scroll_controller),
            follows_scroll_controller: false,
            on_sized: None,
            invert_scroll_wheel: false,
            drag_scrolling: true,
            snap_to_end: false,
            scrollbar: ScrollBar::default_renderer(),
            key: DiffKey::None,
        }
    }
}

impl<D, E: IntoElement, B: Fn(VirtualItem, &D) -> E> VirtualScrollView<D, B> {
    /// Like [`new`](VirtualScrollView::new) but passes shared `builder_data` to every item build.
    ///
    /// The builder closure cannot be compared across renders, so data captured inside it never
    /// triggers a rebuild. Passing the data here instead makes it part of the view's `PartialEq`,
    /// so the visible items are rebuilt whenever it changes.
    ///
    /// ```rust
    /// # use freya::prelude::*;
    /// fn app() -> impl IntoElement {
    ///     let items = use_state(|| vec!["a".to_string(), "b".to_string(), "c".to_string()]);
    ///
    ///     // The current items are passed as data, so editing `items` rebuilds the visible rows.
    ///     VirtualScrollView::new_with_data(items.read().clone(), |item, items: &Vec<String>| {
    ///         rect()
    ///             .key(item.index)
    ///             .height(Size::px(item.size))
    ///             .child(items[item.index].clone())
    ///     })
    ///     .length(items.read().len())
    ///     .item_size(25.)
    /// }
    /// ```
    pub fn new_with_data(builder_data: D, builder: B) -> Self {
        Self {
            builder,
            builder_data,
            item_size: ItemSize::default(),
            length: 0,
            layout: Node {
                width: Size::fill(),
                height: Size::fill(),
                ..Default::default()
            }
            .into(),
            show_scrollbar: true,
            auto_hide_scrollbars: true,
            scroll_with_arrows: true,
            scroll_controller: None,
            follows_scroll_controller: false,
            on_sized: None,
            invert_scroll_wheel: false,
            drag_scrolling: true,
            snap_to_end: false,
            scrollbar: ScrollBar::default_renderer(),
            key: DiffKey::None,
        }
    }

    /// Like [`new_with_data`](Self::new_with_data) but driven by the given [`ScrollController`].
    pub fn new_with_data_controlled(
        builder_data: D,
        builder: B,
        scroll_controller: ScrollController,
    ) -> Self {
        Self {
            builder,
            builder_data,
            item_size: ItemSize::default(),
            length: 0,

            layout: Node {
                width: Size::fill(),
                height: Size::fill(),
                ..Default::default()
            }
            .into(),
            show_scrollbar: true,
            auto_hide_scrollbars: true,
            scroll_with_arrows: true,
            scroll_controller: Some(scroll_controller),
            follows_scroll_controller: false,
            on_sized: None,
            invert_scroll_wheel: false,
            drag_scrolling: true,
            snap_to_end: false,
            scrollbar: ScrollBar::default_renderer(),
            key: DiffKey::None,
        }
    }

    /// Toggles whether the scrollbar is shown when the content overflows.
    pub fn show_scrollbar(mut self, show_scrollbar: bool) -> Self {
        self.show_scrollbar = show_scrollbar;
        self
    }

    /// Toggles hiding idle scrollbars, enabled by default.
    /// When disabled, scrollbars remain visible while the content overflows.
    pub fn auto_hide_scrollbars(mut self, auto_hide_scrollbars: bool) -> Self {
        self.auto_hide_scrollbars = auto_hide_scrollbars;
        self
    }

    /// Toggles whether the arrow keys scroll the view while it is focused.
    pub fn scroll_with_arrows(mut self, scroll_with_arrows: impl Into<bool>) -> Self {
        self.scroll_with_arrows = scroll_with_arrows.into();
        self
    }

    /// Sets the size of the items along the scroll axis, used to decide which items to render.
    ///
    /// Accepts an [`ItemSize`], so it can be a fixed size for every item or a closure that
    /// resolves the size of each item by its index.
    pub fn item_size(mut self, item_size: impl Into<ItemSize>) -> Self {
        self.item_size = item_size.into();
        self
    }

    /// Sets the total number of items the view can scroll through.
    pub fn length(mut self, length: impl Into<usize>) -> Self {
        self.length = length.into();
        self
    }

    /// Inverts the direction of the mouse wheel relative to the content.
    pub fn invert_scroll_wheel(mut self, invert_scroll_wheel: impl Into<bool>) -> Self {
        self.invert_scroll_wheel = invert_scroll_wheel.into();
        self
    }

    /// Toggles scrolling by dragging the content, useful mainly for touch input.
    pub fn drag_scrolling(mut self, drag_scrolling: bool) -> Self {
        self.drag_scrolling = drag_scrolling;
        self
    }

    /// Follows content growth while at the end or while all items fit. Scroll away to pause.
    /// Ignored for views that follow another controller.
    pub fn snap_to_end(mut self, snap_to_end: bool) -> Self {
        self.snap_to_end = snap_to_end;
        self
    }

    /// Sets the renderer used for each visible scrollbar.
    pub fn scrollbar(mut self, scrollbar: impl Into<ElementCallback<ScrollBarContext>>) -> Self {
        self.scrollbar = scrollbar.into();
        self
    }

    /// Attaches a [`ScrollController`] to drive this view externally.
    pub fn scroll_controller(
        mut self,
        scroll_controller: impl Into<Option<ScrollController>>,
    ) -> Self {
        self.scroll_controller = scroll_controller.into();
        self.follows_scroll_controller = false;
        self
    }

    /// Attaches a controller without updating its bounds from this view's layout.
    pub fn follow_scroll_controller(mut self, scroll_controller: ScrollController) -> Self {
        self.scroll_controller = Some(scroll_controller);
        self.follows_scroll_controller = true;
        self
    }

    /// Runs the handler with the size of the visible area, which excludes the scrollbars.
    pub fn on_sized(mut self, on_sized: impl Into<EventHandler<Event<SizedEventData>>>) -> Self {
        self.on_sized = Some(on_sized.into());
        self
    }

    /// Sets the minimum width the scroll view can shrink to.
    pub fn min_width(mut self, min_width: impl Into<Size>) -> Self {
        self.layout.minimum_width = min_width.into();
        self
    }

    /// Sets the minimum height the scroll view can shrink to.
    pub fn min_height(mut self, min_height: impl Into<Size>) -> Self {
        self.layout.minimum_height = min_height.into();
        self
    }

    /// Caps the width of the scroll view.
    pub fn max_width(mut self, max_width: impl Into<Size>) -> Self {
        self.layout.maximum_width = max_width.into();
        self
    }

    /// Caps the height of the scroll view.
    pub fn max_height(mut self, max_height: impl Into<Size>) -> Self {
        self.layout.maximum_height = max_height.into();
        self
    }
}

impl<D: PartialEq + 'static, E: IntoElement, B: Fn(VirtualItem, &D) -> E + 'static> Component
    for VirtualScrollView<D, B>
{
    fn render(&self) -> impl IntoElement {
        let a11y_id = use_a11y();
        let mut timeout = use_timeout(|| Duration::from_millis(800));
        let mut pressing_shift = use_state(|| false);
        let mut clicking_scrollbar = use_state::<Option<(Axis, f64)>>(|| None);
        let mut size = use_state(|| None::<SizedEventData>);
        let mut scroll_controller = self
            .scroll_controller
            .unwrap_or_else(|| use_scroll_controller(ScrollConfig::default));
        let mut touch_drag = use_touch_drag(a11y_id);
        let follows_scroll_controller = self.follows_scroll_controller;
        let target = if follows_scroll_controller {
            *scroll_controller.position().read()
        } else {
            scroll_controller.target()
        };
        let layout = &self.layout.layout;
        let direction = layout.direction;
        let drag_scrolling = self.drag_scrolling;

        let measured_size = size.read().clone();
        let has_layout = measured_size.is_some();
        let measured_size = measured_size.unwrap_or_default();
        let viewport_size = measured_size.area.size.to_f64();
        let viewport_width = viewport_size.width;
        let viewport_height = viewport_size.height;

        let snapped_to_end = self.snap_to_end
            && !follows_scroll_controller
            && scroll_controller
                .bounds
                .peek()
                .is_some_and(|(content, viewport)| {
                    is_at_scroll_end(direction, content, viewport, target)
                });
        let target = if snapped_to_end {
            ScrollPosition::End.target(target, direction)
        } else {
            target
        };

        let (inner_width, inner_height) = match direction {
            Direction::Vertical => (
                measured_size.inner_sizes.width.into(),
                self.item_size
                    .total_size(viewport_height, target.y, self.length),
            ),
            Direction::Horizontal => (
                self.item_size
                    .total_size(viewport_width, target.x, self.length),
                measured_size.inner_sizes.height.into(),
            ),
        };
        let content_size = ScrollSize::new(inner_width, inner_height);

        if has_layout && !follows_scroll_controller {
            scroll_controller.apply_layout_at(content_size, viewport_size, target);
        }

        let corrected_scrolled_x =
            get_corrected_scroll_position(inner_width, viewport_width, target.x);

        let corrected_scrolled_y =
            get_corrected_scroll_position(inner_height, viewport_height, target.y);

        let smooth_position = scroll_controller
            .animated_position(ScrollPoint::new(corrected_scrolled_x, corrected_scrolled_y));
        let rendered_position = ScrollPoint::new(
            if snapped_to_end && direction == Direction::Horizontal {
                corrected_scrolled_x
            } else {
                get_corrected_scroll_position(inner_width, viewport_width, smooth_position.x)
            },
            if snapped_to_end && direction == Direction::Vertical {
                corrected_scrolled_y
            } else {
                get_corrected_scroll_position(inner_height, viewport_height, smooth_position.y)
            },
        );

        let horizontal_scrollbar_is_visible =
            is_scrollbar_visible(self.show_scrollbar, inner_width, viewport_width);
        let vertical_scrollbar_is_visible =
            is_scrollbar_visible(self.show_scrollbar, inner_height, viewport_height);

        let (scrollbar_x, scrollbar_width) =
            get_scrollbar_pos_and_size(inner_width, viewport_width, rendered_position.x);
        let (scrollbar_y, scrollbar_height) =
            get_scrollbar_pos_and_size(inner_height, viewport_height, rendered_position.y);

        let (container_width, content_width) = get_container_sizes(self.layout.width.clone());
        let (container_height, content_height) = get_container_sizes(self.layout.height.clone());

        let scroll_with_arrows = self.scroll_with_arrows;
        let invert_scroll_wheel = self.invert_scroll_wheel;

        let on_capture_global_pointer_up = move |e: Event<PointerEventData>| {
            if clicking_scrollbar.read().is_some() {
                e.prevent_default();
                clicking_scrollbar.set_if_modified(None);
            }

            if let PointerEventData::Touch(touch) = e.data()
                && touch_drag.release(touch.finger_id)
                && drag_scrolling
            {
                e.prevent_default();
                scroll_controller.release_drag(rendered_position, content_size, viewport_size);
            }
        };

        let on_wheel = move |e: Event<WheelEventData>| {
            let (x_movement, y_movement) =
                wheel_movement(e.data(), *pressing_shift.read(), invert_scroll_wheel);

            // TODO(marc2332): Enable and test touchpad smooth scrolling in mac and windows
            let scroll_gesture =
                TargetPlatform::get() == TargetPlatform::Linux && e.delta == WheelDelta::Pixel;
            if scroll_gesture
                && scroll_controller.scroll_gesture_phase(e.phase, (x_movement, y_movement).into())
            {
                return;
            }

            let animate = e.delta == WheelDelta::Line || scroll_gesture;
            if !animate {
                scroll_controller.stop();
            }
            let position = if animate || follows_scroll_controller {
                *scroll_controller.position().read()
            } else {
                rendered_position
            };
            let local_bounds = (content_size, viewport_size);
            let (content, viewport) = if follows_scroll_controller {
                scroll_controller.bounds.read().unwrap_or(local_bounds)
            } else {
                local_bounds
            };

            // Vertical scroll
            let scroll_position_y = get_scroll_position_from_wheel(
                y_movement,
                content.height,
                viewport.height,
                position.y,
            );

            // Horizontal scroll
            let scroll_position_x = get_scroll_position_from_wheel(
                x_movement,
                content.width,
                viewport.width,
                position.x,
            );
            if animate
                && ((x_movement != 0. && scroll_position_x != position.x)
                    || (y_movement != 0. && scroll_position_y != position.y))
            {
                let position =
                    scroll_controller.animated_position(*scroll_controller.position().read());
                scroll_controller.animate_from(position);
            }
            let changed_y = y_movement != 0. && scroll_controller.scroll_to_y(scroll_position_y);
            let changed_x = x_movement != 0. && scroll_controller.scroll_to_x(scroll_position_x);
            if changed_x || changed_y {
                e.stop_propagation();
            }
            timeout.reset();
        };

        let on_mouse_move = move |_| {
            timeout.reset();
        };

        let viewport_area = measured_size.area;
        let on_capture_global_pointer_move = move |e: Event<PointerEventData>| {
            if drag_scrolling
                && let PointerEventData::Touch(touch) = e.data()
                && let Some(delta) = touch_drag.movement(touch.finger_id, touch.global_location)
            {
                scroll_controller.drag(delta);
                scroll_controller.scroll_to_y(rendered_position.y + delta.y);
                scroll_controller.scroll_to_x(rendered_position.x + delta.x);

                e.prevent_default();
                timeout.reset();
                return;
            }

            let clicking_scrollbar = clicking_scrollbar.peek();

            if clicking_scrollbar.is_some() {
                scroll_controller.stop();
            }

            if let Some((Axis::Y, y)) = *clicking_scrollbar {
                let coordinates = e.element_location();
                let cursor_y = coordinates.y - y - viewport_area.min_y() as f64;

                let scroll_position =
                    get_scroll_position_from_cursor(cursor_y, inner_height, viewport_height);

                scroll_controller.scroll_to_y(scroll_position);
            } else if let Some((Axis::X, x)) = *clicking_scrollbar {
                let coordinates = e.element_location();
                let cursor_x = coordinates.x - x - viewport_area.min_x() as f64;

                let scroll_position =
                    get_scroll_position_from_cursor(cursor_x, inner_width, viewport_width);

                scroll_controller.scroll_to_x(scroll_position);
            }

            if clicking_scrollbar.is_some() {
                e.prevent_default();
                timeout.reset();
            }
        };

        let on_key_down = move |e: Event<KeyboardEventData>| {
            let position = ScrollPoint::new(corrected_scrolled_x, corrected_scrolled_y);
            if let Some(target) = handle_key_event(
                &e,
                a11y_id,
                position,
                content_size,
                viewport_size,
                direction,
                scroll_with_arrows,
            ) && target != position
            {
                scroll_controller.animate_from(rendered_position);
                scroll_controller.scroll_to_x(target.x);
                scroll_controller.scroll_to_y(target.y);
                e.stop_propagation();
                timeout.reset();
            }
        };

        let on_global_key_down = move |e: Event<KeyboardEventData>| {
            let data = e;
            if data.key == Key::Named(NamedKey::Shift) {
                pressing_shift.set_if_modified(true);
            }
        };

        let on_global_key_up = move |e: Event<KeyboardEventData>| {
            let data = e;
            if data.key == Key::Named(NamedKey::Shift) {
                pressing_shift.set_if_modified(false);
            }
        };

        let (viewport_extent, scroll_position) = if direction == Direction::vertical() {
            (viewport_height, rendered_position.y)
        } else {
            (viewport_width, rendered_position.x)
        };

        let (render_range, item_offset) =
            self.item_size
                .visible_range(viewport_extent, scroll_position, self.length);

        let children = render_range
            .map(|index| {
                let item = VirtualItem {
                    index,
                    size: match &self.item_size {
                        ItemSize::Fixed(size) => *size,
                        ItemSize::Dynamic(callback) => callback.call(index),
                    },
                };
                (self.builder)(item, &self.builder_data).into_element()
            })
            .collect::<Vec<Element>>();

        let (offset_x, offset_y) = match direction {
            Direction::Vertical => (-rendered_position.x as f32, item_offset),
            Direction::Horizontal => (item_offset, -rendered_position.y as f32),
        };

        let on_pointer_down = move |e: Event<PointerEventData>| {
            if drag_scrolling
                && let PointerEventData::Touch(touch) = e.data()
                && touch_drag.press(
                    touch.finger_id,
                    touch.global_location,
                    rendered_position,
                    (inner_width, inner_height).into(),
                    (viewport_width, viewport_height).into(),
                )
            {
                scroll_controller.begin_drag();
            }
        };

        let on_touch_cancel = move |e: Event<TouchEventData>| touch_drag.cancel(e.finger_id);

        let on_sized = {
            let callback = self.on_sized.clone();
            move |e: Event<SizedEventData>| {
                size.set_if_modified(Some(e.data().clone()));
                if let Some(callback) = &callback {
                    callback.call(e);
                }
            }
        };

        rect()
            .width(layout.width.clone())
            .height(layout.height.clone())
            .min_width(layout.minimum_width.clone())
            .min_height(layout.minimum_height.clone())
            .max_width(layout.maximum_width.clone())
            .max_height(layout.maximum_height.clone())
            .a11y_id(a11y_id)
            .a11y_focusable(true)
            .a11y_role(AccessibilityRole::ScrollView)
            .a11y_builder(move |node| {
                node.set_scroll_x(rendered_position.x);
                node.set_scroll_y(rendered_position.y)
            })
            .scrollable(true)
            .on_wheel(on_wheel)
            .on_capture_global_pointer_up(on_capture_global_pointer_up)
            .on_mouse_move(on_mouse_move)
            .on_capture_global_pointer_move(on_capture_global_pointer_move)
            .on_key_down(on_key_down)
            .on_global_key_up(on_global_key_up)
            .on_global_key_down(on_global_key_down)
            .on_pointer_down(on_pointer_down)
            .on_touch_cancel(on_touch_cancel)
            .child(
                rect()
                    .width(container_width)
                    .height(container_height)
                    .horizontal()
                    .child(
                        rect()
                            .direction(direction)
                            .width(content_width)
                            .height(content_height)
                            .offset_x(offset_x)
                            .offset_y(offset_y)
                            .overflow(Overflow::Clip)
                            .on_sized(on_sized)
                            .children(children),
                    )
                    .maybe_child(vertical_scrollbar_is_visible.then_some({
                        rect().child(self.scrollbar.call(ScrollBarContext {
                            axis: Axis::Y,
                            scroll_position: rendered_position,
                            viewport_size,
                            content_size,
                            scroll_controller,
                            timeout,
                            auto_hide_scrollbars: self.auto_hide_scrollbars,
                            clicking_scrollbar,
                            thumb_events: ScrollBarThumbEvents::new(Axis::Y, clicking_scrollbar),
                            thumb_offset: scrollbar_y,
                            track_size: Size::px(viewport_area.height()),
                            thumb_length: scrollbar_height,
                        }))
                    })),
            )
            .maybe_child(horizontal_scrollbar_is_visible.then_some({
                rect().child(self.scrollbar.call(ScrollBarContext {
                    axis: Axis::X,
                    scroll_position: rendered_position,
                    viewport_size,
                    content_size,
                    scroll_controller,
                    timeout,
                    auto_hide_scrollbars: self.auto_hide_scrollbars,
                    clicking_scrollbar,
                    thumb_events: ScrollBarThumbEvents::new(Axis::X, clicking_scrollbar),
                    thumb_offset: scrollbar_x,
                    track_size: Size::px(viewport_area.width()),
                    thumb_length: scrollbar_width,
                }))
            }))
    }

    fn render_key(&self) -> DiffKey {
        self.key.clone().or(self.default_key())
    }
}
