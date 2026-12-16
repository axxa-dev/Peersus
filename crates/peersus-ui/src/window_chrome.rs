//! The window's own chrome on a desktop: the dots that close, shrink and enlarge it, the zones along its edges that resize it,
//! and the sparks and the fuse drawn around a running code.
use super::*;

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Dot {
    Minimise,
    Maximise,
    Close,
}

/// The diameter of every round control at the right of the header: the menu button and the three
/// window buttons are the same size, so they read as one row, and large enough to hit easily.
pub(crate) const HEADER_ROUND: f32 = 32.;

// Stacking from page to host. Guest boxes stay clipped, even when their relative layers
// compose through the whole tree. Leave room for the toolkit's +999 scrollbar and the
// ordinary child layers of the host and guest widgets before the search dock of Settings.
pub(crate) const GUEST_OVERLAY_RAISE: i16 = (peersus_api::elements::MAX_DEPTH as i16 + 1) * 8;
const GUEST_PAGE_CEILING: i16 = GUEST_OVERLAY_RAISE * (peersus_api::elements::MAX_DEPTH as i16 + 1);
const TOOLKIT_SCROLLBAR_RAISE: i16 = 999;
const CHILD_LAYER_ROOM: i16 = 128;
/// How far the toolkit raises an overlay above its parent (`Layer::Overlay`): what every list, menu and picker that opens over a page is
/// drawn on, whoever made it (a language picker, the toolkit's own `Select`, an extension's popup).
const OVERLAY_RAISE: i16 = i16::MAX / 16;
pub(crate) const GUEST_DRAWING_NOTICE_LAYER: Layer = Layer::Relative(GUEST_PAGE_CEILING);
/// What floats over the page of Settings (the search pill, the hint of the way back) is above what the page draws (its content, the
/// toolkit's scrollbar and the icons of the groups on it, the ordinary child layers) and BELOW what opens over the page. An overlay is
/// raised from its parent by more than this is, so a picker or a list opened in Settings is never drawn under what floats, wherever
/// the two meet. Raised past that, the heading of Settings hid a list that opened where it was.
pub(crate) const SETTINGS_FLOAT_LAYER: Layer =
    Layer::Relative(TOOLKIT_SCROLLBAR_RAISE + CHILD_LAYER_ROOM);
const _: () = assert!(TOOLKIT_SCROLLBAR_RAISE + CHILD_LAYER_ROOM < OVERLAY_RAISE);

// The dock and its chooser stay above page popups. Wide grips then win over both
// the dock and quick menu, while the sheet and agreement stay above the grips.
// A modal page backdrop still claims the first outside press, via the grips.
pub(crate) const PAGE_POPUP_BACKDROP_LAYER: Layer = Layer::OverlayLevel(2);
pub(crate) const PAGE_POPUP_LAYER: Layer = Layer::OverlayLevel(3);
pub(crate) const DESKTOP_BAR_LAYER: Layer = Layer::Relative(7680);
pub(crate) const DESKTOP_MENU_LAYER: Layer = Layer::OverlayLevel(6);
#[cfg(not(target_os = "android"))]
const DESKTOP_RESIZE_LAYER: Layer = Layer::OverlayLevel(7);
pub(crate) const SETTINGS_SHEET_LAYER: Layer = Layer::OverlayLevel(8);
pub(crate) const AGREEMENT_LAYER: Layer = Layer::OverlayLevel(9);
// What the application kept of what it said floats over the page: its list and the button that opens it are above what a page
// opens (2, 3), the notices and the dock, and below the menu of the dock, the grips, the sheet and the agreement. The layer that
// takes a press outside the list is under both. The tutorial, which is shown instead of the notices, uses these numbers too.
pub(crate) const KEPT_BACKDROP_LAYER: Layer = Layer::OverlayLevel(4);
pub(crate) const KEPT_LAYER: Layer = Layer::OverlayLevel(5);

/// How many frames one run of the sparks of the fuse has: a second at sixty frames in the second. The sparks at each frame are a function of its
/// number (see `view::fuse_particles`), and the run goes round again when it ends.
pub(crate) const FUSE_FRAMES: u32 = 60;

/// The sparks of the tip of a fuse: a run of frames that goes round again for as long as `running`, and the frame it is at. Past the longest life
/// of a particle, so that every frame of the run has its sparks in flight and the picture of the run never empties. The picture of each frame is a
/// function of its number (see `view::fuse_particles`), so the flight of the sparks is as long as the run. With reduced motion, or while nothing
/// burns (`running` false), it does not move: no run, no redraw, and the frame stands still.
///
/// One function for every circle that has a fuse, so that the sparks are the same wherever a code burns. It makes its hook on EVERY draw, in the
/// same order, whether or not it runs: a hook made only sometimes would change the order between two draws of the same component.
pub(crate) fn use_sparks(reduced: bool, running: bool) -> u32 {
    let run =
        use_animation_with_dependencies(&(reduced, running), move |conf, (reduced, running)| {
            // Only a burning fuse runs and goes round again: a still one must not restart, or a zero-length run would finish and
            // begin again on every frame and keep the whole window redrawing.
            if !*reduced && *running {
                conf.on_creation(OnCreation::Run);
                conf.on_change(OnChange::Rerun);
                conf.on_finish(OnFinish::restart());
            }
            AnimNum::new(0., 1.).time(900).function(Function::Linear)
        });
    let share: f32 = run.get().value();
    view::FUSE_PARTICLE_FRAMES
        + if reduced || !running {
            0
        } else {
            (share * FUSE_FRAMES as f32) as u32
        }
}

/// The share of the life of a code that is left, from 1 to 0, as a smooth line: from where it is when `code` is first seen (`from`, the share left at
/// that moment) to nothing over the `seconds` the code still has, begun again for each code (`code` is what a new one changes). A fuse that is read
/// from the clock once a second moves its tip a step each second, and the sparks that fly from the tip then shake with it: this one moves with every
/// frame, as the fuse of the Pair page always did, so that the two are the same wherever a code burns. With reduced motion it does not move: it is
/// shown whole, and `running` false (no code on show) holds it still.
///
/// Made on EVERY draw, in the same order, whether or not it runs.
pub(crate) fn use_fuse(code: Option<u64>, from: f32, seconds: u64, reduced: bool) -> f32 {
    let run = use_animation_with_dependencies(&(code, reduced), move |conf, (code, reduced)| {
        conf.on_creation(OnCreation::Run);
        conf.on_change(OnChange::Rerun);
        AnimNum::new(from, 0.)
            .time(if *reduced || code.is_none() {
                0
            } else {
                seconds.saturating_mul(1_000)
            })
            .function(Function::Linear)
    });
    if reduced { 1. } else { run.get().value() }
}

/// One of the application's own window buttons: a disc in the colour of what it does, with the mark of that action on it.
/// The mark is the one colour that can be read on the disc, so it stays readable whatever colour the theme gives the disc.
/// The enlarge button shows Restore while the window is maximised, as Heresia's does.
#[derive(PartialEq)]
pub(crate) struct WindowDot(pub(crate) Dot, pub(crate) Palette, pub(crate) bool);
impl Component for WindowDot {
    fn render(&self) -> impl IntoElement {
        let action = self.0;
        let maximised = use_maximised();
        let (colour, mark, label) = match action {
            Dot::Minimise => (self.1.minimise, "minimise", "Minimise window"),
            Dot::Maximise if maximised() => (self.1.maximise, "restore", "Restore window"),
            Dot::Maximise => (self.1.maximise, "maximise", "Maximise window"),
            Dot::Close => (self.1.close, "close", "Close window"),
        };
        let ink = glyph::ink_on(colour);
        let mut hovered = use_state(|| false);
        // A hovered dot is dimmed slightly so it visibly reacts, and the dimming follows the pointer instead of snapping.
        let fill = use_colour(
            Color::from(if hovered() {
                (colour.0 / 5 * 4, colour.1 / 5 * 4, colour.2 / 5 * 4)
            } else {
                colour
            }),
            self.2,
        );
        #[cfg(not(target_os = "android"))]
        let drawable = crate::foreground::desktop_drawable();
        let dot = rect()
            .width(Size::px(HEADER_ROUND))
            .height(Size::px(HEADER_ROUND))
            .corner_radius(HEADER_ROUND / 2.)
            .center()
            .a11y_role(AccessibilityRole::Button)
            .a11y_alt(i18n::tr(label))
            .background(fill)
            .child(glyph::draw(glyph::by_name(mark), glyph::WINDOW, ink))
            .on_pointer_enter(move |_| hovered.set(true))
            .on_pointer_leave(move |_| hovered.set(false))
            // The press must not start a window drag from under the header.
            .on_pointer_down(|e: Event<PointerEventData>| e.stop_propagation())
            .on_press(move |e: Event<PressEventData>| {
                e.stop_propagation();
                #[cfg(not(target_os = "android"))]
                if matches!(action, Dot::Minimise)
                    && let Some(mut drawable) = drawable
                {
                    drawable.set_if_modified(false);
                }
                let platform = Platform::get();
                platform
                    .clone()
                    .with_window(Platform::window_id(), move |window| match action {
                        Dot::Minimise => window.set_minimized(true),
                        Dot::Maximise => window.set_maximized(!window.is_maximized()),
                        Dot::Close => {
                            platform.close_window(window.id());
                        }
                    });
            });
        // The disc shows a mark, not words: what it does is said beside it when the pointer rests on it.
        crate::tooltip::tip(self.1, i18n::tr(label), crate::tooltip::Side::Below, dot)
    }
}

/// Whether the window is maximised now. Maximising or restoring always resizes the window, so the answer is asked again on each
/// native resize and never by polling; a window manager that maximises to the same size leaves the last answer standing.
fn use_maximised() -> State<bool> {
    let mut maximised = use_state(|| false);
    let size = *Platform::get().current_window().root_size.read();
    use_side_effect_with_deps(&size, move |_| {
        Platform::get().with_window(Platform::window_id(), move |window| {
            maximised.set_if_modified(window.is_maximized());
        });
    });
    maximised
}

/// The three window buttons in a row: minimise, maximise, close at the right end of the bar, as most systems have them; at the left
/// end, close, minimise, maximise, as macOS has them, so the close button is at the window's edge either way.
pub(crate) fn window_dots(palette: Palette, reduced_motion: bool, at_left: bool) -> Rect {
    let order = if at_left {
        [Dot::Close, Dot::Minimise, Dot::Maximise]
    } else {
        [Dot::Minimise, Dot::Maximise, Dot::Close]
    };
    order
        .into_iter()
        .fold(rect().horizontal().spacing(WINDOW_DOT_GAP), |row, dot| {
            row.child(WindowDot(dot, palette, reduced_motion))
        })
}

const WINDOW_DOT_GAP: f32 = 8.;
/// The panel round the buttons that came out, which makes them readable over whatever page is under them.
const BATCH_PADDING: f32 = 4.;
/// How far into the page the buttons that came out begin, past the bar, so that they cover nothing of it. They travel the last
/// `BATCH_TRAVEL` of their way as they come out.
const BATCH_INTO_PAGE: f32 = 6.;
const BATCH_TRAVEL: f32 = 8.;

/// The Window controls button at the end of the bar (`WindowButtons::OnApproach`), and the window buttons it brings out of the bar,
/// toward the page: Settings when there is one, then the three window buttons, in the order they have when always shown (read from
/// the other side at the left end of the bar, the window buttons at its edge). They come out
/// while the pointer is near it, on the way to them or over them, and for as long as the button was pressed. The rules are
/// `view::WindowBatch`. The buttons hang from this button, so the bar it is in must not cut what is outside it.
#[derive(PartialEq)]
pub(crate) struct ApproachButtons {
    pub(crate) palette: Palette,
    pub(crate) reduced_motion: bool,
    /// Whether the bar is at the bottom of the window, so the buttons come out above it.
    pub(crate) opens_up: bool,
    /// How tall the bar is: the button stands in its middle, and the buttons come out past its edge.
    pub(crate) bar_height: f32,
    /// The Settings button, first of those that come out; none until the device has a name.
    pub(crate) settings: Option<Element>,
    /// Whether the button is at the left end of the bar, so the buttons come out aligned to the window's left edge.
    pub(crate) at_left: bool,
}

impl Component for ApproachButtons {
    fn render(&self) -> impl IntoElement {
        let (palette, reduced, opens_up) = (self.palette, self.reduced_motion, self.opens_up);
        let mut open = use_state(|| false);
        let mut pinned = use_state(|| false);
        // Whether a press on the buttons acts yet: not right after they came out, when it was aimed at what was there before them.
        let mut armed = use_state(|| false);
        let mut trigger = use_state(|| None::<[f32; 4]>);
        let mut batch = use_state(|| None::<[f32; 4]>);
        // Which wait to close is the current one: a newer one, or the pointer coming back, leaves an older one with nothing to do.
        let mut closing = use_state(|| 0_u64);
        // Which coming out is the current one, so that the wait of an earlier one does not let presses through early.
        let mut shows = use_state(|| 0_u64);
        let mut hovered = use_state(|| false);
        let mut set_open = move |value: bool| {
            if *open.peek() == value {
                return;
            }
            open.set(value);
            armed.set(false);
            *closing.write() += 1;
            if value {
                let mine = {
                    let mut current = shows.write();
                    *current += 1;
                    *current
                };
                spawn(async move {
                    let guard = std::time::Duration::from_millis(view::WindowBatch::PRESS_GUARD_MS);
                    if link::after(guard).await.is_ok() && *open.peek() && *shows.peek() == mine {
                        armed.set(true);
                    }
                });
            } else {
                pinned.set(false);
                batch.set(None);
            }
        };
        let progress = motion::use_progress(open(), reduced);
        let pointer_moved = move |e: Event<PointerEventData>| {
            let Some(area) = *trigger.peek() else {
                return;
            };
            let at = e.global_location();
            let (x, y) = (at.x as f32, at.y as f32);
            if view::WindowBatch::near(area, x, y) {
                *closing.write() += 1;
                set_open(true);
                return;
            }
            if !*open.peek() || *pinned.peek() {
                return;
            }
            if batch
                .peek()
                .is_some_and(|shown| view::WindowBatch::keeps(area, shown, x, y))
            {
                *closing.write() += 1;
                return;
            }
            // Leaving: they go a moment later, unless the pointer is back by then (that makes this wait old).
            let wait = {
                let mut current = closing.write();
                *current += 1;
                *current
            };
            spawn(async move {
                if link::after(std::time::Duration::from_millis(
                    view::WindowBatch::GRACE_MS,
                ))
                .await
                .is_ok()
                    && *closing.peek() == wait
                {
                    set_open(false);
                }
            });
        };
        // A press anywhere but on the button or the buttons puts them away, pressed out or not.
        let pressed_elsewhere = move |e: Event<PointerEventData>| {
            if !*open.peek() {
                return;
            }
            let at = e.global_location();
            let (x, y) = (at.x as f32, at.y as f32);
            let on_them = trigger.peek().is_some_and(|area| {
                view::WindowBatch::near(area, x, y)
                    || batch
                        .peek()
                        .is_some_and(|shown| view::WindowBatch::keeps(area, shown, x, y))
            });
            if !on_them {
                set_open(false);
            }
        };
        let fill = if hovered() {
            glyph::dim(palette.raised, palette.background, 0.85)
        } else {
            palette.raised
        };
        let button = rect()
            .width(Size::px(HEADER_ROUND))
            .height(Size::px(HEADER_ROUND))
            .corner_radius(HEADER_ROUND / 2.)
            .center()
            .background(fill)
            .border(
                Border::new()
                    .fill(if pinned() {
                        palette.send
                    } else {
                        palette.border
                    })
                    .width(if pinned() { 2. } else { 1. })
                    .alignment(BorderAlignment::Inner),
            )
            .a11y_role(AccessibilityRole::Button)
            .a11y_alt(i18n::tr(WINDOW_CONTROLS))
            .on_sized(move |e: Event<SizedEventData>| {
                let area = e.area;
                trigger.set_if_modified(Some([
                    area.min_x(),
                    area.min_y(),
                    area.width(),
                    area.height(),
                ]));
            })
            .on_pointer_enter(move |_| hovered.set(true))
            .on_pointer_leave(move |_| hovered.set(false))
            // The bar drags the window from any pointer-down: this button is not a handle.
            .on_pointer_down(|e: Event<PointerEventData>| e.stop_propagation())
            // A press keeps them out until it is pressed again (or a press elsewhere).
            .on_press(move |e: Event<PressEventData>| {
                e.stop_propagation();
                if *open.peek() && *pinned.peek() {
                    set_open(false);
                } else {
                    set_open(true);
                    pinned.set(true);
                    *closing.write() += 1;
                }
            })
            .child(glyph::draw(
                glyph::by_name("window"),
                glyph::WINDOW,
                palette.text,
            ));
        let count = 3. + f32::from(u8::from(self.settings.is_some()));
        let width = count * HEADER_ROUND + (count - 1.) * WINDOW_DOT_GAP + 2. * BATCH_PADDING;
        // From this button's edge past the rest of the bar, into the page.
        let past_bar = (self.bar_height - HEADER_ROUND) / 2. + BATCH_INTO_PAGE;
        let outside = HEADER_ROUND + past_bar - (1. - progress) * BATCH_TRAVEL;
        let corner = if self.at_left {
            Position::new_absolute().left(-BATCH_PADDING)
        } else {
            Position::new_absolute().right(-BATCH_PADDING)
        };
        let mut buttons = rect()
            .position(if opens_up {
                corner.bottom(outside)
            } else {
                corner.top(outside)
            })
            .layer(Layer::Overlay)
            .width(Size::px(if progress > 0. { width } else { 0. }))
            .height(Size::px(HEADER_ROUND + 2. * BATCH_PADDING));
        if progress > 0. {
            buttons = buttons
                .opacity(progress)
                .padding(BATCH_PADDING)
                .corner_radius(HEADER_ROUND / 2. + BATCH_PADDING)
                // Opaque: the buttons are over the page here, and a press between two of them is not meant for what is under them.
                .background(palette.header)
                .border(
                    Border::new()
                        .fill(palette.border)
                        .width(1.)
                        .alignment(BorderAlignment::Inner),
                )
                .on_sized(move |e: Event<SizedEventData>| {
                    let area = e.area;
                    batch.set_if_modified(Some([
                        area.min_x(),
                        area.min_y(),
                        area.width(),
                        area.height(),
                    ]));
                })
                .on_pointer_down(|e: Event<PointerEventData>| e.stop_propagation())
                .interactive(armed())
                .child(if self.at_left {
                    rect()
                        .horizontal()
                        .spacing(WINDOW_DOT_GAP)
                        .child(window_dots(palette, reduced, true))
                        .maybe_child(self.settings.clone())
                } else {
                    rect()
                        .horizontal()
                        .spacing(WINDOW_DOT_GAP)
                        .maybe_child(self.settings.clone())
                        .child(window_dots(palette, reduced, false))
                });
        }
        rect()
            .width(Size::px(HEADER_ROUND))
            .height(Size::px(HEADER_ROUND))
            .on_global_pointer_move(pointer_moved)
            .on_global_pointer_down(pressed_elsewhere)
            .child(button)
            .child(buttons)
    }
}

/// The name of the button that brings the window buttons out.
pub(crate) const WINDOW_CONTROLS: &str = "Window controls";

/// The modal page popup that would otherwise get an outside press at the window edge.
#[cfg(not(target_os = "android"))]
#[derive(Clone, Copy)]
pub(crate) struct PageBackdropDismissal(pub(crate) State<Option<EventHandler<()>>>);

#[cfg(not(target_os = "android"))]
pub(crate) fn use_page_backdrop_dismissal(visible: bool, close: EventHandler<()>) {
    let dismissal = try_consume_context::<PageBackdropDismissal>();
    if let Some(PageBackdropDismissal(mut registered)) = dismissal {
        registered.set_if_modified(visible.then_some(close));
    }
    use_drop(move || {
        if let Some(PageBackdropDismissal(mut registered)) = dismissal {
            registered.set_if_modified(None);
        }
    });
}

/// Edge and corner zones that start a native resize, since there is no OS frame to grab.
#[cfg(not(target_os = "android"))]
pub(crate) fn resize_zones(
    width: f32,
    height: f32,
    quick_menu: Option<State<bool>>,
) -> impl IntoElement {
    const EDGE: f32 = 6.;
    // A generous diagonal grip, separate from the thinner straight edge handles.
    const CORNER: f32 = 16.;
    let page_backdrop = try_consume_context::<PageBackdropDismissal>();
    let zone = |direction: ResizeDirection,
                cursor: CursorIcon,
                position: Position,
                w: f32,
                h: f32|
     -> Element {
        rect()
            .position(position)
            .width(Size::px(w.max(0.)))
            .height(Size::px(h.max(0.)))
            .cursor(cursor)
            // Freya lets events pass through exactly transparent backgrounds to non-ancestor
            // listeners too. A minimal solid hit surface prevents the header starting a window
            // move on the same press that starts a resize.
            .background(Color::from_rgb(0, 0, 0).with_a(1))
            .on_pointer_down(move |e: Event<PointerEventData>| {
                if !matches!(&*e, PointerEventData::Mouse(mouse) if mouse.button == Some(MouseButton::Left)) {
                    return;
                }
                e.stop_propagation();
                if let Some(mut open) = quick_menu {
                    if *open.peek() {
                        open.set(false);
                    } else if let Some(dismiss) = page_backdrop.and_then(|backdrop| backdrop.0.peek().clone()) {
                        // The grips now cover the edge even when the dock does.
                        // Keep the popup's outside dismissal, without starting a resize.
                        dismiss.call(());
                        return;
                    }
                }
                Platform::get().with_window(Platform::window_id(), move |window| {
                    if window.is_resizable() && !window.is_maximized() && window.fullscreen().is_none() {
                        let _ = window.drag_resize_window(direction);
                    }
                });
            })
            .into()
    };
    let at = || Position::new_absolute();
    // Absolute positioning changes the origin, not Fill's available-space calculation: after the
    // stacked body fills the root there is no height left. Use the measured window size for both
    // the overlay and its strips, and reserve the corners rather than overlapping their hit areas.
    rect()
        .position(at().top(0.).left(0.))
        .width(Size::px(width))
        .height(Size::px(height))
        // Window grips must also receive presses outside the rounded content's clipping path.
        .layer(if quick_menu.is_some() {
            DESKTOP_RESIZE_LAYER
        } else {
            Layer::Overlay
        })
        .child(zone(
            ResizeDirection::North,
            CursorIcon::NResize,
            at().top(0.).left(CORNER),
            width - CORNER * 2.,
            EDGE,
        ))
        .child(zone(
            ResizeDirection::South,
            CursorIcon::SResize,
            at().bottom(0.).left(CORNER),
            width - CORNER * 2.,
            EDGE,
        ))
        .child(zone(
            ResizeDirection::West,
            CursorIcon::WResize,
            at().top(CORNER).left(0.),
            EDGE,
            height - CORNER * 2.,
        ))
        .child(zone(
            ResizeDirection::East,
            CursorIcon::EResize,
            at().top(CORNER).right(0.),
            EDGE,
            height - CORNER * 2.,
        ))
        .child(zone(
            ResizeDirection::NorthWest,
            CursorIcon::NwResize,
            at().top(0.).left(0.),
            CORNER,
            CORNER,
        ))
        .child(zone(
            ResizeDirection::NorthEast,
            CursorIcon::NeResize,
            at().top(0.).right(0.),
            CORNER,
            CORNER,
        ))
        .child(zone(
            ResizeDirection::SouthWest,
            CursorIcon::SwResize,
            at().bottom(0.).left(0.),
            CORNER,
            CORNER,
        ))
        .child(zone(
            ResizeDirection::SouthEast,
            CursorIcon::SeResize,
            at().bottom(0.).right(0.),
            CORNER,
            CORNER,
        ))
}
