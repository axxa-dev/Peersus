//! The application bar, its separate places on hand-held displays and the Settings layers.
use super::{Act, State};
use crate::native::scrollbar::Viewport;
use crate::{
    Page, glyph,
    native::{
        Action,
        contributed::Switcher,
        flow::PageArea,
        icons,
        shell::{Frame, Rgb, Tab, ink, mixed, outer_shadow},
    },
    view::{self, Form, Sidebar, View, WindowBatch},
};
use peersus_core::config::WindowButtons;
use std::time::{Duration, Instant};
use xen::{Align, Description, Element, Progress, Rect, Role, Scene, Value, WindowCommand};
use xen_kit::{PopupPlacement, PopupSide};

const DOT: f32 = 32.;
const GAP: f32 = 8.;
pub(super) const MOBILE: f32 = 64.;
pub(super) const SIDE: f32 = 76.;
const EDGE: f32 = 12.;

pub(super) struct Bar {
    pub(super) hide: view::HeaderHide,
    pub(super) page_offset: f32,
    dot_hover: [Progress; 3],
    reading: Option<(Action, Instant)>,
    /// Xen offers raw contacts to the window before hit testing. Keep the
    /// left, right and middle pieces so an extension cannot claim a contact on the bar.
    pub(super) pieces: [Rect; 3],
    pub(super) menu_scroll: Viewport,
    pub(super) rail_scroll: Viewport,
    pub(super) first: usize,
    pub(super) last: usize,
    pub(super) awake: bool,
    pub(super) asked: bool,
    asked_at_down: bool,
    refresh_idle: bool,
    batch_bounds: Option<(Rect, Rect)>,
    pub(super) batch: Option<Instant>,
    pub(super) pinned: bool,
    pub(super) armed: bool,
    pub(super) hovered: bool,
    closing: Option<Instant>,
    pub(super) menu: Progress,
    batch_motion: Progress,
    hidden: Progress,
    name: Progress,
    icons: Progress,
    idle: Instant,
    seed: u64,
    round: u32,
    previous: Option<Action>,
    changed: Option<Instant>,
    pub(super) gear: Option<Rect>,
    reveal: bool,
}
impl Bar {
    pub(super) fn new(now: Instant) -> Self {
        Self {
            hide: Default::default(),
            page_offset: 0.,
            dot_hover: Default::default(),
            reading: None,
            pieces: Default::default(),
            menu_scroll: Default::default(),
            rail_scroll: Default::default(),
            first: 0,
            last: 0,
            awake: false,
            asked: false,
            asked_at_down: false,
            refresh_idle: false,
            batch_bounds: None,
            batch: None,
            pinned: false,
            armed: false,
            hovered: false,
            closing: None,
            menu: Default::default(),
            batch_motion: Default::default(),
            hidden: Default::default(),
            name: Default::default(),
            icons: Default::default(),
            idle: now,
            seed: super::startup::unix_now(),
            round: 0,
            previous: None,
            changed: None,
            gear: None,
            reveal: true,
        }
    }
    pub(super) fn reset(&mut self) {
        self.page_offset = 0.;
        self.hide = Default::default();
        self.close_batch();
        self.reveal = true;
    }
    pub(super) fn enter(&mut self, old: Option<Page>, _new: Page, now: Instant) {
        self.previous = old.map(Action::Open);
        self.changed = old.map(|_| now);
    }
    pub(super) fn observe_press(&mut self, (x, y): (f32, f32)) {
        // Freya's Brand remembered the request at down, cleared it anywhere,
        // and toggled that remembered value only on a completed brand press.
        self.asked_at_down = std::mem::take(&mut self.asked);
        self.refresh_idle = true;
        if self.batch.is_some()
            && !self.batch_bounds.is_some_and(|(trigger, panel)| {
                let bounds = |r: Rect| [r.x, r.y, r.w, r.h];
                WindowBatch::near(bounds(trigger), x, y)
                    || WindowBatch::keeps(bounds(trigger), bounds(panel), x, y)
            })
        {
            self.close_batch();
        }
    }

    pub(super) fn toggle_brand(&mut self) {
        self.asked = !(std::mem::take(&mut self.asked_at_down) || self.asked);
    }

    pub(super) fn activity(&mut self, now: Instant, target: Option<Action>) {
        self.idle = now;
        self.awake = true;
        if target != Some(Action::Chrome(Act::Brand)) {
            self.asked_at_down = false;
        }
        if let Some(target) = target {
            if target != Action::Chrome(Act::Brand) {
                self.asked = false;
            }
            if !matches!(
                target,
                Action::Chrome(Act::Gear | Act::Approach | Act::Block) | Action::Window(_)
            ) {
                self.close_batch();
            }
        }
    }
    pub(super) fn close_batch(&mut self) {
        self.pinned = false;
        self.batch = None;
        self.batch_bounds = None;
        self.closing = None;
        self.armed = false;
    }
    fn name(&mut self, scene: &mut Scene<Action>, reduced: bool, active: bool) -> f32 {
        let now = scene.now();
        if std::mem::take(&mut self.refresh_idle) {
            // The input can arrive long after the previous frame's clock.
            self.idle = now;
        }
        let mut wanted = !self.awake || self.asked;
        if active && !reduced && !wanted {
            let wait = Duration::from_millis(view::idle_name_after(self.seed, self.round));
            let hold = Duration::from_millis(view::IDLE_NAME_HELD_MS);
            let elapsed = now.saturating_duration_since(self.idle);
            if elapsed >= wait + hold {
                self.round = self.round.wrapping_add(1);
                self.idle = now;
                scene.request_frame_in(Duration::from_millis(view::idle_name_after(
                    self.seed, self.round,
                )));
            } else if elapsed >= wait {
                wanted = true;
                scene.request_frame_in(wait + hold - elapsed);
            } else {
                scene.request_frame_in(wait - elapsed);
            }
        }
        let duration =
            view::Motion::duration_over(view::NAME_WRITTEN_MS, 0., 1., reduced || !active);
        self.name.update(
            scene,
            wanted,
            Duration::from_millis(duration),
            Some(Duration::from_millis(16)),
        )
    }
}

pub(in crate::native) struct Slot {
    pub(in crate::native) page: PageArea,
    pub(in crate::native) body: Rect,
    pub(super) header: Rect,
    places: Option<Rect>,
    controls: WindowButtons,
    mirrored: bool,
}

impl Frame<'_> {
    /// Reborrow the frame inside a Xen composition scope (mask, transform or layer).
    pub(in crate::native) fn with_scene(
        &mut self,
        apply: impl FnOnce(&mut Scene<Action>, &mut dyn FnMut(&mut Scene<Action>)),
        mut paint: impl FnMut(&mut Frame<'_>),
    ) {
        let Self {
            scene,
            palette,
            language,
            form,
            reduced,
            bounds,
            faces,
            pictures,
        } = self;
        apply(scene, &mut |scene| {
            paint(&mut Frame {
                scene,
                palette: *palette,
                language: *language,
                form: *form,
                reduced: *reduced,
                bounds: *bounds,
                faces,
                pictures,
            })
        });
    }

    pub(in crate::native) fn clip_rounded(
        &mut self,
        rect: Rect,
        radii: impl Into<xen::Radii>,
        paint: impl FnMut(&mut Frame<'_>),
    ) {
        self.with_scene(|scene, draw| scene.clip_rounded(rect, radii, draw), paint);
    }

    /// A frame inside a clip borrows the exact same typefaces, words and pictures.
    pub(in crate::native) fn clipped(&mut self, rect: Rect, paint: impl FnMut(&mut Frame<'_>)) {
        self.with_scene(|scene, draw| scene.clip(rect, draw), paint);
    }

    /// A page, notice, or popover fades as one picture, preserving its internal contrast.
    pub(in crate::native) fn opacity(&mut self, opacity: f32, paint: impl FnMut(&mut Frame<'_>)) {
        self.with_scene(|scene, draw| scene.opacity(opacity, draw), paint);
    }
    pub(in crate::native) fn window_layout(
        &mut self,
        open: Page,
        view: Option<&View>,
        state: &mut State,
    ) -> Slot {
        let bounds = self.bounds;
        let phone = self.form.header_hides_on_scroll();
        let side = self.form.places_are_at_the_side();
        let places = match self.form {
            Form::Side if view.is_some() => Some(bounds.at(0., 0., SIDE, bounds.h)),
            Form::Compact if view.is_some() => Some(bounds.band(bounds.h - MOBILE, MOBILE)),
            _ => None,
        };
        let left = if side && places.is_some() { SIDE } else { 0. };
        let foot = if !side && places.is_some() {
            MOBILE
        } else {
            0.
        };
        let body = bounds.at(left, 0., bounds.w - left, bounds.h - foot);
        let dock = state.dock;
        let (top, bottom) = dock.clearance();
        let header = body.band(
            if dock.opens_up() {
                body.h - dock.height
            } else {
                0.
            },
            dock.height,
        );
        let icons = view.is_some_and(|v| {
            open != Page::Settings && !phone && !state.practice && v.settings.collapse_to_icons
        });
        let wide = Sidebar::NARROW
            * state.bar.icons.update(
                self.scene,
                icons,
                Duration::from_millis(Sidebar::duration_ms(
                    0.,
                    Sidebar::NARROW,
                    state.reduced || state.open.is_none(),
                )),
                Some(Duration::from_millis(16)),
            );
        if wide > 0.
            && let Some(view) = view
        {
            // Only the fixed icon rail stops at the dock. The page below
            // has the full viewport and clears the dock in its document.
            self.rail(body.at(0., top, wide, body.h - top - bottom), view, state);
        }
        let page = PageArea {
            viewport: body.at(wide, 0., body.w - wide, body.h),
            top,
            bottom,
            pinned: false,
        };
        let controls = view.map(|v| v.settings.window_buttons).unwrap_or_default();
        let mirrored = !phone
            && view.is_some_and(|v| {
                v.settings
                    .window_buttons_side
                    .at_left(cfg!(target_os = "macos"))
            });
        Slot {
            page,
            body,
            header,
            places,
            controls,
            mirrored,
        }
    }
    pub(in crate::native) fn page_entrance(&mut self, state: &mut State) -> f32 {
        let Some(changed) = state.bar.changed else {
            return 1.;
        };
        if state.reduced {
            state.bar.changed = None;
            return 1.;
        }
        let amount = self.scene.entrance(changed, Duration::from_millis(200));
        if self.scene.now().saturating_duration_since(changed) >= Duration::from_millis(240) {
            state.bar.changed = None;
        }
        amount
    }

    pub(in crate::native) fn header(
        &mut self,
        slot: &Slot,
        active: Page,
        connected: bool,
        state: &mut State,
        switcher: Option<&Switcher<'_>>,
    ) -> Option<Rect> {
        let mut top = slot.header;
        if self.form.header_hides_on_scroll() {
            // Only the pieces move; the document and its scroll limit stay fixed.
            let hidden = self.motion(
                &mut state.bar.hidden,
                !state.practice && state.bar.hide.hidden(),
                state.reduced,
            );
            top.y -= top.h * view::Popup::at(hidden).opacity;
        }
        let wide = self.form == Form::Wide;
        let p = self.palette;
        let dense = wide && top.w < 420. + state.entries.len() as f32 * 160.;
        let padding = if dense {
            14.
        } else {
            self.form.header_side_padding()
        };
        let approach = wide && slot.controls == WindowButtons::OnApproach;
        let gear = connected && !state.practice;
        let progress = state
            .bar
            .name(self.scene, state.reduced, state.focused && state.visible);
        let word = view::name_shown(view::name_part(progress));
        let status = self.tr(if connected {
            "CONNECTED"
        } else {
            "NOT RUNNING"
        });
        let words = if !dense && self.form.header_says_connected_in_words() {
            self.faces
                .mono
                .label(status, 11. * self.scene.text_scale, 0)
                .measure_in(self.scene)
                .width
                + 8.
        } else {
            0.
        };
        let count = if approach {
            1
        } else {
            usize::from(gear) + if wide { 3 } else { 0 }
        };
        let between = if wide {
            if dense { 6. } else { 10. }
        } else {
            GAP
        };
        let group = count as f32 * (DOT + GAP) + if wide { between - GAP } else { 0. };
        let status_width = 8. + words;
        let end = top.h * 0.375;
        let controls_w = padding + group + status_width + end;
        let caption = self.width(word, 26., true);
        // The mark is the name's first letter: the rest begins where its bowl ends.
        let word_start = view::MARK - 6.5;
        let max_mark = (top.w - controls_w - if wide { 144. } else { 12. }).max(view::MARK + 6.);
        let mark_w = (padding + word_start + caption + end).min(max_mark);
        let right = top.x + top.w;
        let mark = Rect::new(
            if slot.mirrored { right - mark_w } else { top.x },
            top.y,
            mark_w,
            top.h,
        );
        let controls = Rect::new(
            if slot.mirrored {
                top.x
            } else {
                right - controls_w
            },
            top.y,
            controls_w,
            top.h,
        );
        state.bar.gear = None;
        state.bar.batch_bounds = None;
        let visible = top.y + top.h > slot.body.y + 0.5;
        state.bar.pieces = if !visible || state.sheet() {
            Default::default()
        } else {
            let ends = [mark.intersect(slot.body), controls.intersect(slot.body)];
            let [left, right] = if slot.mirrored {
                [ends[1], ends[0]]
            } else {
                ends
            };
            [left, right, Rect::default()]
        };
        if visible {
            self.clipped(slot.body, |frame| {
                frame.piece(mark, !slot.mirrored, slot.mirrored);
                frame.piece(controls, slot.mirrored, !slot.mirrored);
                let size = 0.75 * view::MARK * (1. - 0.16 * view::mark_nod(progress));
                let x = if slot.mirrored { end } else { padding };
                let logo = mark.at(
                    x + (view::MARK - size) / 2.,
                    (mark.h - size) / 2. - 2.,
                    size,
                    size,
                );
                let action = Action::Chrome(Act::Brand);
                frame.scene.describe(
                    Description::new(Role::Image, mark)
                        .name("Peersus")
                        .target(action),
                    |s| {
                        if let Some(picture) = crate::native::mark() {
                            (&picture).paint(s, logo);
                        } else {
                            s.quad(logo, 12., ink(p.send));
                        }
                        let hit = if wide {
                            mark.at(
                                x,
                                (mark.h - view::MARK - 4.) / 2.,
                                mark.w - padding - end,
                                view::MARK + 4.,
                            )
                        } else {
                            mark.inset(5., 6.)
                        };
                        s.cursor(hit, xen::Cursor::Pointer);
                        s.control(hit, action);
                    },
                );
                if !word.is_empty() {
                    let text = mark.at(x + word_start, 0., mark.w - x - word_start - 6., mark.h);
                    let size = (26. * text.w / caption.max(1.)).min(26.);
                    frame.line(text, word, size, p.text, true, Align::Start);
                }
                let sx = controls.x + if slot.mirrored { padding + group } else { end };
                let dot = Rect::new(
                    sx + if slot.mirrored { words } else { 0. },
                    controls.y + (top.h - 8.) / 2.,
                    8.,
                    8.,
                );
                frame
                    .scene
                    .describe(Description::new(Role::Text, dot).name(status), |s| {
                        s.quad(dot, 4., ink(if connected { p.good } else { p.bad }))
                    });
                if words > 0. {
                    frame.mono(
                        Rect::new(
                            sx + if slot.mirrored { 0. } else { 16. },
                            top.y,
                            words - 6.,
                            top.h,
                        ),
                        status,
                        11.,
                        p.muted,
                        Align::Start,
                    );
                }
                let x = if slot.mirrored {
                    controls.x + padding
                } else {
                    sx + status_width + if approach || !gear { between } else { GAP }
                };
                let first = Rect::new(x, top.y + (top.h - DOT) / 2., DOT, DOT);
                if approach {
                    frame.approach(slot, state, first, gear);
                } else {
                    frame.dots(state, first, wide, gear, slot.mirrored, between);
                }
            });
        }
        if !connected || state.entries.is_empty() {
            return None;
        }
        let strip = if let Some(places) = slot.places {
            if state.sheet() {
                // Discard the covered page and its corner controls, including
                // keyboard stops, before registering the still-live places.
                self.scene.modal(|_| {});
            }
            self.scene.quad(places, 0., ink(p.background));
            let line = if self.form.places_are_at_the_side() {
                places.at(places.w - 1., 0., 1., places.h)
            } else {
                places.band(0., 1.)
            };
            self.scene.quad(line, 0., ink(p.border));
            places
        } else {
            let row = top.at(
                if slot.mirrored { controls_w } else { mark_w } + EDGE,
                0.,
                top.w - controls_w - mark_w - 2. * EDGE,
                top.h,
            );
            state.bar.pieces[2] = row;
            self.piece(row, false, false);
            row.inset(end, 0.)
        };
        let progress = state.bar.changed.map_or(1., |start| {
            self.scene.entrance(start, Duration::from_millis(240))
        });
        self.faces.selection.set((state.bar.previous, progress));
        let side = self.form.places_are_at_the_side();
        let along = if side { strip.h } else { strip.w };
        let size = if wide { 56. } else { 46. };
        let overflow = along < state.entries.len() as f32 * size;
        let nav = if overflow {
            let button = 24.;
            let n = (((along - 2. * button) / size).floor() as usize).max(1);
            state.bar.last = state.entries.len().saturating_sub(n);
            if state.bar.reveal
                && let Some(i) = state.entries.iter().position(|e| e.page == active)
            {
                state.bar.first = state.bar.first.min(i).max((i + 1).saturating_sub(n));
            }
            state.bar.first = state.bar.first.min(state.bar.last);
            let mut arrow = |at: f32, act, icon, name| {
                let r = if side {
                    strip.band(at, button)
                } else {
                    strip.at(at, 0., button, strip.h)
                };
                self.round_button(r, act, icon, name, p.raised, p.text);
            };
            if state.bar.first > 0 {
                arrow(0., Act::Previous, "chevron-up", "Back");
            }
            if state.bar.first < state.bar.last {
                arrow(along - button, Act::Next, "chevron-down", "Next");
            }
            let room = if side {
                strip.inset(0., button)
            } else {
                strip.inset(button, 0.)
            };
            (
                room,
                &state.entries[state.bar.first..(state.bar.first + n).min(state.entries.len())],
            )
        } else {
            state.bar.first = 0;
            state.bar.last = 0;
            (strip, state.entries.as_slice())
        };
        state.bar.reveal = false;
        // A clipped caption slides within its own tab; the tab remains the
        // sole pointer and keyboard target throughout the trip.
        let pointed = self.scene.feedback.hovered.or(self.scene.feedback.focused);
        state.bar.reading = pointed.filter(|_| wide && !state.reduced).map(|id| {
            state
                .bar
                .reading
                .filter(|(was, _)| *was == id)
                .unwrap_or((id, self.scene.now()))
        });
        self.bar(nav.0, active, nav.1, switcher, state.bar.reading)
    }

    fn dots(
        &mut self,
        state: &mut State,
        first: Rect,
        buttons: bool,
        gear: bool,
        left: bool,
        between: f32,
    ) {
        let p = self.palette;
        let mut x = first.x;
        let mut next = |gap: f32| {
            let r = Rect::new(x, first.y, DOT, DOT);
            x += DOT + gap;
            r
        };
        if gear && !left {
            self.gear(next(between), state);
        }
        if buttons {
            let close = (WindowCommand::Close, p.close, "close", "Close window");
            let min = (
                WindowCommand::Minimize,
                p.minimise,
                "minimise",
                "Minimise window",
            );
            let max = if state.maximised {
                (
                    WindowCommand::ToggleMaximize,
                    p.maximise,
                    "restore",
                    "Restore window",
                )
            } else {
                (
                    WindowCommand::ToggleMaximize,
                    p.maximise,
                    "maximise",
                    "Maximise window",
                )
            };
            let dots = if left {
                [close, min, max]
            } else {
                [min, max, close]
            };
            for (index, (command, colour, icon, title)) in dots.into_iter().enumerate() {
                let hovered = self.scene.feedback.hovered == Some(Action::Window(command));
                let t = state.bar.dot_hover[index].update(
                    self.scene,
                    hovered,
                    Duration::from_millis(if state.reduced { 0 } else { 140 }),
                    Some(Duration::from_millis(16)),
                );
                let amount = if hovered {
                    view::Popup::at(t).opacity
                } else {
                    1. - view::Popup::at(1. - t).opacity
                };
                let gap = if left && index == 2 { between } else { GAP };
                self.window_dot(next(gap), command, colour, icon, title, amount);
            }
        }
        if gear && left {
            self.gear(next(GAP), state);
        }
    }
    fn gear(&mut self, r: Rect, state: &mut State) {
        state.bar.gear = Some(r);
        self.round_button(
            r,
            Act::Gear,
            "settings",
            "Settings",
            self.palette.send,
            glyph::ink_on(self.palette.send),
        );
    }
    pub(super) fn round_button(
        &mut self,
        r: Rect,
        act: Act,
        icon: &str,
        name: &str,
        fill: Rgb,
        colour: Rgb,
    ) {
        let action = Action::Chrome(act);
        let text = self.tr(name);
        let side = r.w.min(r.h).min(DOT);
        let circle = r.at((r.w - side) / 2., (r.h - side) / 2., side, side);
        let hovered = self.scene.feedback.hovered == Some(action);
        let ground = if hovered {
            let strength = if act == Act::Approach {
                0.85
            } else if self.form == Form::Wide {
                0.8
            } else {
                205. / 255.
            };
            mixed(fill, self.palette.background, 255. * strength)
        } else {
            fill
        };
        self.scene.describe(
            Description::new(Role::Button, r).name(text).target(action),
            |s| {
                s.quad(circle, side / 2., ink(ground));
                if act == Act::Gear {
                    icons::gear(s, circle, ground);
                } else {
                    let inset = if act == Act::Approach {
                        (side - glyph::WINDOW) / 2.
                    } else {
                        6.
                    };
                    icons::plain(s, circle.inset(inset, inset), icon, colour);
                }
                let area = if act == Act::Approach {
                    let near = WindowBatch::APPROACH;
                    r.at(-near, -near, r.w + 2. * near, r.h + 2. * near)
                } else {
                    r
                };
                s.cursor(area, xen::Cursor::Pointer);
                if act == Act::Gear {
                    s.on_hold(area, action);
                }
                s.control(area, action);
            },
        );
        if act != Act::Approach {
            self.tip(action, r, text);
        }
    }
    fn approach(&mut self, slot: &Slot, state: &mut State, trigger: Rect, gear: bool) {
        let target = Action::Chrome(Act::Approach);
        let now = self.scene.now();
        let hover = self.scene.feedback.hovered;
        let near = hover == Some(target);
        let kept = matches!(
            hover,
            Some(Action::Window(_) | Action::Chrome(Act::Gear | Act::Block))
        );
        let bar = &mut state.bar;
        if near && !bar.hovered {
            bar.batch = Some(now);
        }
        bar.hovered = near;
        if bar.pinned || near || kept {
            bar.closing = None;
        } else if bar.batch.is_some() {
            let deadline = *bar
                .closing
                .get_or_insert(now + Duration::from_millis(WindowBatch::GRACE_MS));
            if now >= deadline {
                bar.close_batch();
            } else {
                self.scene.request_frame_in(deadline - now);
            }
        }
        self.round_button(
            trigger,
            Act::Approach,
            "window",
            "Window controls",
            self.palette.raised,
            self.palette.text,
        );
        icons::ring(
            self.scene,
            trigger,
            DOT / 2.,
            if bar.pinned {
                self.palette.send
            } else {
                self.palette.border
            },
        );
        if bar.pinned {
            icons::ring(
                self.scene,
                trigger.inset(1., 1.),
                DOT / 2. - 1.,
                self.palette.send,
            );
        }
        let progress = self.motion(&mut bar.batch_motion, bar.batch.is_some(), state.reduced);
        if let Some(start) = bar.batch {
            let guard = start + Duration::from_millis(WindowBatch::PRESS_GUARD_MS);
            bar.armed = now >= guard;
            if !bar.armed {
                self.scene.request_frame_in(guard - now);
            }
        }
        if bar.batch.is_none() && progress <= 0. {
            return;
        }
        let w = if gear { 160. } else { 120. };
        let up = state.dock.opens_up();
        let anchor = Rect::new(trigger.x - 4., slot.header.y, DOT + 8., slot.header.h);
        let mut panel = PopupPlacement {
            side: if up {
                PopupSide::Above
            } else {
                PopupSide::Below
            },
            align: if slot.mirrored {
                Align::Start
            } else {
                Align::End
            },
            gap: 6.,
        }
        .place(anchor, (w, 40.), self.bounds);
        panel.y += (if up { 8. } else { -8. }) * (1. - progress);
        bar.batch_bounds = Some((trigger, panel));
        self.opacity(progress, |frame| {
            frame.scene.quad(panel, 20., ink(frame.palette.header));
            icons::ring(frame.scene, panel, 20., frame.palette.border);
            frame.scene.hit(panel, Action::Chrome(Act::Block));
            frame.dots(
                state,
                panel.at(4., 4., DOT, DOT),
                true,
                gear,
                slot.mirrored,
                GAP,
            );
        });
        if !state.bar.armed {
            self.scene.inert(panel, |_| {});
        }
    }

    pub(in crate::native) fn navigation_place(
        &mut self,
        cell: Rect,
        tab: Tab<'_>,
        dense: bool,
        reading: Option<(Action, Instant)>,
    ) -> Rect {
        let Tab {
            action,
            icon,
            caption,
            accent,
            active,
            more,
        } = tab;
        let p = self.palette;
        let phone = self.form != Form::Wide;
        let hovered = self.scene.feedback.hovered == Some(action);
        let colour = if active && phone {
            accent
        } else if active || hovered {
            p.text
        } else {
            p.muted
        };
        let lit = mixed(accent, p.header, 40.);
        let mark = if more { 16. } else { 0. };
        let size = 14.;
        let width = self
            .faces
            .mono
            .label(caption, size * self.scene.text_scale, 0)
            .measure_in(self.scene)
            .width;
        let inset = if dense { 6. } else { 12. };
        let needed = width + glyph::BAR + 8. + mark + 2. * inset;
        let pill = if phone {
            cell
        } else {
            cell.inset(3_f32.max((cell.w - needed) / 2.), cell.h * 0.08)
        };
        // The desktop places stay in one row. Preserve the two-line accessibility
        // layout only for separately enlarged text that would otherwise be lost.
        let stacked = phone || (self.scene.text_scale > 1. && needed > pill.w + 0.5);
        let (picture, words, size) = if phone {
            // Both edges use one centred stack: icon, four units of air, caption.
            let scale = self.scene.text_scale;
            let size = view::Fit::CAPTION.size_in(pill.w / scale, caption.chars().count());
            let height = self
                .faces
                .mono
                .label(caption, size * scale, 0)
                .measure_in(self.scene)
                .height;
            let side = glyph::BAR.min((pill.h - height - 4.).min(pill.w - mark).max(0.));
            let top = (pill.h - side - 4. - height) / 2.;
            let picture = pill.at((pill.w - side - mark) / 2., top, side, side);
            (picture, pill.band(top + side + 4., height), size)
        } else if stacked {
            let side = glyph::BAR.min((pill.h * 0.46).min((pill.w - mark).max(0.)));
            let picture = pill.at(
                (pill.w - side - mark) / 2.,
                (pill.h * 0.56 - side) / 2.,
                side,
                side,
            );
            let words = pill.band(pill.h * 0.53, pill.h * 0.4).inset(2., 0.);
            (
                picture,
                words,
                view::Fit::CAPTION.size_in(words.w, caption.chars().count()),
            )
        } else {
            let width = width.min((pill.w - glyph::BAR - 8. - 2. * inset - mark).max(0.));
            let both = width + glyph::BAR + 8. + mark;
            let picture = pill.at(
                (pill.w - both) / 2.,
                (pill.h - glyph::BAR) / 2.,
                glyph::BAR,
                glyph::BAR,
            );
            (
                picture,
                Rect::new(picture.x + glyph::BAR + 8., pill.y, width + 2., pill.h),
                size,
            )
        };
        let line = if active || hovered {
            p.text
        } else {
            glyph::resting_ink(&p)
        };
        let more_x = if stacked {
            picture.x + picture.w + 4.
        } else {
            words.x + words.w + 2.
        };
        let side = self.form.places_are_at_the_side();
        let bottom = cell.y > self.bounds.y + self.bounds.h / 2.;
        let selected = self.faces.selection.get();
        let amount = if active {
            selected.1
        } else if Some(action) == selected.0 {
            1. - selected.1
        } else {
            0.
        };
        self.scene.describe(
            Description::new(Role::Tab, pill)
                .target(action)
                .name(caption)
                .value(Value::Selected(active)),
            |s| {
                if phone && active {
                    let edge = if side {
                        pill.at(pill.w - 3., 0., 3., pill.h)
                    } else {
                        pill.band(0., 3.)
                    };
                    s.quad(edge, 0., ink(accent));
                } else if !phone && amount > 0. {
                    s.opacity(amount, |s| {
                        s.quad(pill, 12., ink(lit));
                        let mark = pill.at(
                            (pill.w - 24.) / 2.,
                            if bottom { 3. } else { pill.h - 6. },
                            24.,
                            3.,
                        );
                        s.shadow(mark, 1.5, outer_shadow(0., 5., 0., ink(accent), 95));
                        s.quad(mark, 1.5, ink(accent));
                    });
                }
                icons::on(
                    s,
                    picture,
                    icon,
                    accent,
                    line,
                    if phone {
                        p.background
                    } else if active {
                        lit
                    } else {
                        p.header
                    },
                );
                if more {
                    icons::plain(
                        s,
                        Rect::new(more_x, picture.y + (picture.h - 12.) / 2., 12., 12.),
                        "chevron-down",
                        p.muted,
                    );
                }
                s.cursor(cell, xen::Cursor::Pointer);
                s.control(cell, action);
            },
        );
        let measured = self
            .faces
            .mono
            .label(caption, size * self.scene.text_scale, 0)
            .measure_in(self.scene);
        let fit = ((words.w - 1.) / measured.width.max(1.))
            .min(words.h / measured.height.max(1.))
            .min(1.);
        let size = if stacked {
            (size * fit).max(8. / self.scene.text_scale)
        } else {
            size
        };
        if let Some((_, start)) = reading.filter(|(id, _)| *id == action)
            && let Some(offset) = crate::native::flow::glide(false).sample(
                self.scene,
                start,
                measured.width - words.w,
                false,
            )
        {
            self.clipped(words, |frame| {
                frame.mono(
                    words.at(-offset, 0., measured.width, words.h),
                    caption,
                    size,
                    colour,
                    Align::Start,
                );
            });
            return pill;
        }
        let shown = self
            .faces
            .mono
            .clamp(caption, size * self.scene.text_scale, words.w, 1);
        self.mono(words, &shown, size, colour, Align::Center);
        if shown != caption {
            self.tip(action, pill, caption);
        }
        pill
    }
    pub(crate) fn mono(&mut self, rect: Rect, text: &str, size: f32, colour: Rgb, align: Align) {
        let label = self.faces.mono.label(text, size, ink(colour)).align(align);
        label.paint(self.scene, rect);
    }
}
