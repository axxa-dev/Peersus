//! The finished frames of the extensions' canvases, each shown as one live surface: the pixels stay where the extension's
//! process put them and the window only places them.
use crate::{link::Link, theme::Palette};
use peersus_api::{
    canvas::{CanvasPalette, FrameLayout, MAX_CANVAS_SCALE},
    elements::Event,
};
use peersus_app::ipc::{FrameKey, FramePoll, FrameReader};
use peersus_core::plugins::PluginId;
use std::{
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::Duration,
};
use xen::{Redraw, Surface};

/// Where a canvas stands in the window, in thousandths of a logical pixel: left, top, width, height.
pub(super) type Place = (i32, i32, u32, u32);

/// A canvas is redrawn for a new palette or scale even if no logical dimension changed.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct Metrics {
    scale: u32,
    palette: CanvasPalette,
}

pub(super) fn metrics(scale: f64, p: Palette) -> Metrics {
    let rgba = |(r, g, b)| [r, g, b, 255];
    let (r, g, b) = p.background;
    Metrics {
        scale: ((1000. * scale).round() as u32).clamp(1, MAX_CANVAS_SCALE),
        palette: CanvasPalette {
            dark: 299 * u32::from(r) + 587 * u32::from(g) + 114 * u32::from(b) < 128_000,
            surface: rgba(p.surface),
            raised: rgba(p.raised),
            text: rgba(p.text),
            muted: rgba(p.muted),
            border: rgba(p.border),
            scrim: [0, 0, 0, 180],
            accent: rgba(p.receive),
            success: rgba(p.good),
            danger: rgba(p.bad),
        },
    }
}

impl Metrics {
    pub(super) fn event(self, id: String, (x, y, width, height): Place, padding: u16) -> Event {
        let padding = u32::from(padding) * 1000;
        Event::CanvasSize {
            id,
            x: x.saturating_add(padding as i32),
            y: y.saturating_add(padding as i32),
            width: width.saturating_sub(padding * 2),
            height: height.saturating_sub(padding * 2),
            scale: self.scale,
            palette: self.palette,
        }
    }
}

/// Which canvas: the extension, its page, and the canvas's id on that page.
pub(super) type Address<'a> = (&'a PluginId, &'a str, &'a str);

/// The pixels of one frame and whatever keeps them reserved, released when the window stops showing them.
struct Lent(Box<dyn AsRef<[u8]> + Send + Sync>);

impl AsRef<[u8]> for Lent {
    fn as_ref(&self) -> &[u8] {
        (*self.0).as_ref()
    }
}

/// What the reader left for the window since it last looked.
#[derive(Default)]
enum Next {
    #[default]
    Same,
    Frame(u32, u32, u64, Lent),
    /// The frame shown has to be let go: its extension needs the room, or the canvas is no longer served.
    Gone,
}

#[derive(Default)]
struct Slot {
    /// The canvas is watched, so its extension can be told what to draw for.
    ready: bool,
    has_frame: bool,
    next: Next,
}

#[derive(Clone, Default)]
struct Shared(Arc<Mutex<Slot>>);

impl Shared {
    fn slot(&self) -> MutexGuard<'_, Slot> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn frame(
        &self,
        width: u32,
        height: u32,
        settled: u64,
        pixels: impl AsRef<[u8]> + Send + Sync + 'static,
    ) {
        let next = Next::Frame(width, height, settled, Lent(Box::new(pixels)));
        let previous = {
            let mut slot = self.slot();
            slot.ready = true;
            slot.has_frame = true;
            std::mem::replace(&mut slot.next, next)
        };
        drop(previous);
    }

    /// Returns whether the window has something to do about it.
    fn watched(&self) -> bool {
        !std::mem::replace(&mut self.slot().ready, true)
    }

    fn gone(&self, ready: bool) -> bool {
        let mut slot = self.slot();
        let changed = slot.ready != ready || slot.has_frame;
        slot.ready = ready;
        slot.has_frame = false;
        let previous = std::mem::replace(&mut slot.next, Next::Gone);
        drop(slot);
        drop(previous);
        changed
    }
}

struct Shown {
    key: FrameKey,
    shared: Shared,
    surface: Option<Surface>,
    reader: Option<tokio::task::AbortHandle>,
    settled: u64,
    pass: u64,
}

impl Drop for Shown {
    fn drop(&mut self) {
        // Ending the reader is what tells the owner this canvas is no longer looked at.
        if let Some(reader) = &self.reader {
            reader.abort();
        }
    }
}

async fn read(mut reader: FrameReader, shared: Shared, redraw: Option<Redraw>) {
    let again = || {
        if let Some(redraw) = &redraw {
            redraw.request();
        }
    };
    loop {
        match reader.next().await {
            Ok(FramePoll::Frame(frame)) => {
                shared.frame(frame.width, frame.height, frame.settled, frame.pixels);
                again();
                // FrameReader enforces both per-extension byte and FPS quotas before publishing.
            }
            Ok(FramePoll::Empty) => {
                if shared.watched() {
                    again();
                }
            }
            Ok(FramePoll::Dropped) => {
                if shared.gone(true) {
                    again();
                }
            }
            Ok(FramePoll::Closed | FramePoll::Busy) | Err(_) => {
                if shared.gone(false) {
                    again();
                }
                tokio::time::sleep(Duration::from_millis(250)).await;
            }
        }
    }
}

/// Every canvas the window shows now. One painted in a frame is kept; one that was not is let go with its pixels.
#[derive(Default)]
pub(super) struct Canvases {
    shown: Vec<Shown>,
    redraw: Option<Redraw>,
    pass: u64,
}

impl Canvases {
    /// How a reader asks for the frame that shows what it received.
    pub(super) fn mounted(&mut self, redraw: Redraw) {
        self.redraw = Some(redraw);
    }

    fn of(&mut self, link: Option<&Link>, (plugin, page, canvas): Address<'_>) -> &mut Shown {
        let known = |shown: &Shown| {
            &shown.key.plugin == plugin && shown.key.page == page && shown.key.canvas == canvas
        };
        let index = self.shown.iter().position(known).unwrap_or_else(|| {
            let key = FrameKey {
                plugin: plugin.clone(),
                page: page.to_owned(),
                canvas: canvas.to_owned(),
            };
            let shared = Shared::default();
            let reader = link.and_then(|link| {
                let reader = FrameReader::new(link.client(), key.clone())?;
                let task = read(reader, shared.clone(), self.redraw.clone());
                Some(link.executor().spawn(task).abort_handle())
            });
            self.shown.push(Shown {
                key,
                shared,
                surface: None,
                reader,
                settled: 0,
                pass: self.pass,
            });
            self.shown.len() - 1
        });
        let shown = &mut self.shown[index];
        shown.pass = self.pass;
        shown
    }

    pub(super) fn redraw(&self) -> Option<Redraw> {
        self.redraw.clone()
    }

    /// Pull just the newest frame. Take the slot before touching the surface: dropping a large old raster
    /// never holds the reader's lock. Only an accepted replacement acknowledges the gestures it shows.
    pub(super) fn frame(&mut self, link: Option<&Link>, address: Address<'_>) -> Live<'_> {
        let shown = self.of(link, address);
        let (ready, next) = {
            let mut slot = shown.shared.slot();
            (slot.ready, std::mem::take(&mut slot.next))
        };
        let mut refused = false;
        match next {
            Next::Same => {}
            Next::Gone => {
                shown.surface = None;
                shown.settled = 0;
            }
            Next::Frame(width, height, settled, pixels) => {
                if FrameLayout::tight(width, height)
                    .is_ok_and(|layout| layout.byte_len() == pixels.as_ref().len())
                {
                    match &mut shown.surface {
                        Some(surface) => {
                            let _ = surface.replace(width, height, pixels);
                        }
                        None => shown.surface = Surface::new(width, height, pixels),
                    }
                    shown.settled = settled;
                } else {
                    refused = true;
                }
            }
        }
        Live {
            ready,
            surface: shown.surface.as_ref(),
            settled: shown.settled,
            refused,
        }
    }

    /// The page left the window entirely, including the last frame's leases.
    pub(super) fn clear(&mut self) {
        self.shown.clear();
    }

    /// The frame is composed: a canvas it did not paint is no longer on the page.
    pub(super) fn composed(&mut self) {
        let pass = self.pass;
        self.shown.retain(|shown| shown.pass == pass);
        self.pass = self.pass.wrapping_add(1);
    }

    #[cfg(test)]
    pub(super) fn publish(
        &mut self,
        address: Address<'_>,
        width: u32,
        height: u32,
        pixels: impl AsRef<[u8]> + Send + Sync + 'static,
    ) {
        self.of(None, address)
            .shared
            .frame(width, height, 0, pixels);
    }

    #[cfg(test)]
    pub(super) fn withdraw(&mut self, address: Address<'_>) {
        self.of(None, address).shared.gone(true);
    }

    #[cfg(test)]
    pub(super) fn count(&self) -> usize {
        self.shown.len()
    }
}

pub(super) struct Live<'a> {
    pub(super) ready: bool,
    pub(super) surface: Option<&'a Surface>,
    pub(super) settled: u64,
    pub(super) refused: bool,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::native::{
        App,
        contributed::tests::{
            DESKTOP, PAGE, PHONE, capture, centre, host, node, pixel, plugin, region, replace,
        },
    };
    use peersus_api::elements::{Node, PointerPhase};
    use serde_json::json;
    use xen::{Headless, Pointer, Primitive, Rect, Role, TouchPhase};

    const CANVAS: &str = "viewport";
    fn canvas() -> Node {
        node(
            json!({"k":"canvas","id":CANVAS,"observe":["size","wheel","pinch","rotate"],
            "style":{"width":{"unit":"px","value":260},"height":{"unit":"px","value":180},"padding":6,"border":true,"clip":true,"background":"surface","follow":{"drag":true,"pinch":true,"wheel_doubling":120}},
            "a11y":[
                {"id":"zoom","role":"button","label":"Zoom","rect":{"x":10000,"y":10000,"width":46000,"height":30000}},
                {"id":"help","role":"link","label":"Help","rect":{"x":70000,"y":10000,"width":42000,"height":30000}},
                {"id":"detail","role":"text","label":"Detail","rect":{"x":6000,"y":50000,"width":80000,"height":30000}},
                {"id":"panel","role":"group","label":"Tools","rect":{"x":-6000,"y":0,"width":16000,"height":20000}},
                {"id":"tile","role":"image","label":"Tile","rect":{"x":238000,"y":10000,"width":20000,"height":29000}},
                {"id":"outside","role":"button","label":"Outside","rect":{"x":270000,"y":0,"width":16000,"height":20000}}
            ]}),
        )
    }
    fn send(h: &mut Headless<App>, settled: u64, rgba: [u8; 4]) {
        h.app_mut()
            .pages
            .canvases
            .of(None, (&plugin(), PAGE, CANVAS))
            .shared
            .frame(1, 1, settled, rgba);
        h.frame();
    }
    fn surface(h: &Headless<App>) -> (Rect, Rect, usize) {
        h.scene()
            .primitives
            .iter()
            .find_map(|p| match p {
                Primitive::Surface {
                    rect,
                    clip,
                    surface,
                    ..
                } => Some((*rect, *clip, surface.id())),
                _ => None,
            })
            .expect("visible frame")
    }
    #[test]
    fn semantics_are_clipped_to_the_padded_frame_and_only_actions_take_a_press() {
        for size in [DESKTOP, PHONE] {
            let mut h = host(canvas(), size);
            let viewport = region(&h, Role::Image, CANVAS);
            assert_eq!(h.app().pages.said(), [Event::Open]);
            assert!(h.find(Role::Button, "Zoom").is_none());
            send(&mut h, 0, [100, 20, 0, 128]);
            let (r, _, _) = surface(&h);
            assert_eq!(r, viewport.inset(6., 6.));
            assert_eq!(region(&h, Role::Group, "Tools").w, 10.);
            assert_eq!(region(&h, Role::Image, "Tile").w, 10.);
            assert!(h.find(Role::Button, "Outside").is_none());
            let (red, green, blue) = h.app().palette().surface;
            let over = |channel: u8| u32::from(channel) * 127 / 255;
            let found = pixel(&mut h, size, r.x + 60., r.y + 64.);
            for (actual, expected) in [
                ((found >> 16) & 255, 100 + over(red)),
                ((found >> 8) & 255, 20 + over(green)),
                (found & 255, over(blue)),
            ] {
                assert!(actual.abs_diff(expected) <= 1, "{actual} vs {expected}");
            }
            assert!(
                matches!(h.app().pages.said(),[Event::Open,Event::CanvasSize{x,y,width:248000,height:168000,scale:1000,palette,..}] if *x==(r.x*1000.)as i32 && *y==(r.y*1000.)as i32 && palette.accent[..3]==[h.app().palette().receive.0,h.app().palette().receive.1,h.app().palette().receive.2])
            );
            capture(&mut h, "canvas", size);
            assert!(h.click_on(Role::Button, "Zoom"));
            assert!(h.click_on(Role::Link, "Help"));
            assert_eq!(
                &h.app().pages.said()[2..],
                &[
                    Event::Press { id: "zoom".into() },
                    Event::Press { id: "help".into() }
                ]
            );
            let (x, y) = centre(region(&h, Role::Text, "Detail"));
            h.click(x, y);
            assert!(
                matches!(&h.app().pages.said()[4..],[Event::Pointer{phase:PointerPhase::Down,id,..},Event::Pointer{phase:PointerPhase::Up,..}] if id==CANVAS)
            );
            h.app_mut()
                .pages
                .canvases
                .withdraw((&plugin(), PAGE, CANVAS));
            h.frame();
            assert!(h.find(Role::Text, "Detail").is_none());
            assert_eq!(h.app().pages.canvases.count(), 1);
            replace(&mut h, Node::Divider);
            assert_eq!(h.app().pages.canvases.count(), 0);
        }
    }

    #[test]
    fn a_drag_moves_only_the_bitmap_and_settled_receipts_remove_exactly_acknowledged_steps() {
        let mut h = host(canvas(), DESKTOP);
        send(&mut h, 0, [120, 88, 22, 255]);
        let (r, clip, identity) = surface(&h);
        let zoom = region(&h, Role::Button, "Zoom");
        let (x, y) = centre(r);
        h.press(Pointer::Mouse, x, y);
        h.move_to(Pointer::Mouse, x + 24., y + 6.);
        h.frame();
        let first = match h.app().pages.said().last().unwrap() {
            Event::Pointer {
                phase: PointerPhase::Move,
                at,
                ..
            } => *at,
            event => panic!("unexpected {event:?}"),
        };
        let (moved, visible, _) = surface(&h);
        assert_eq!((moved.x, moved.y), (r.x + 24., r.y + 6.));
        assert_eq!(visible, clip.intersect(moved));
        assert_eq!(region(&h, Role::Button, "Zoom"), zoom);
        h.move_to(Pointer::Mouse, x + 34., y + 8.);
        h.release(Pointer::Mouse, x + 34., y + 8.);
        h.frame();
        let last = match h.app().pages.said().last().unwrap() {
            Event::Pointer {
                phase: PointerPhase::Up,
                at,
                ..
            } => *at,
            _ => panic!("release missing"),
        };
        assert!(last > first);
        send(&mut h, first, [42, 105, 87, 255]);
        let (partial, _, same) = surface(&h);
        assert_eq!((partial.x, partial.y), (r.x + 10., r.y + 2.));
        assert_eq!(same, identity);
        send(&mut h, last, [42, 105, 87, 255]);
        assert_eq!(surface(&h), (r, clip, identity));
        send(&mut h, first, [42, 105, 87, 255]);
        assert_eq!(surface(&h), (r, clip, identity));
    }

    #[test]
    fn observed_wheel_preview_uses_the_actual_anchor_and_ignores_invalid_samples() {
        let mut h = host(canvas(), DESKTOP);
        send(&mut h, 0, [71, 108, 173, 255]);
        let (r, _, _) = surface(&h);
        let (x, y) = centre(r);
        let before = h.app().pages.said().len();
        assert!(!h.wheel_by(x, y, (f32::NAN, 0.), true));
        assert!(!h.wheel_by(f32::NAN, y, (0., -120.), true));
        assert_eq!(h.app().pages.said().len(), before);
        assert!(h.wheel_by(x, y, (2., -120.), true));
        h.frame();
        let event = h.app().pages.said().last().unwrap();
        let Event::Wheel {
            at,
            x: ax,
            y: ay,
            dx: 2000,
            dy: -120000,
            ..
        } = event
        else {
            panic!("missing wheel {event:?}")
        };
        assert_eq!((*ax, *ay), ((x * 1000.) as i32, (y * 1000.) as i32));
        let (zoomed, visible, _) = surface(&h);
        assert_eq!(zoomed.w, 2. * r.w);
        assert_eq!(centre(zoomed), (x, y));
        assert_eq!(visible, r);
        let at = *at;
        send(&mut h, at, [71, 108, 173, 255]);
        assert_eq!(surface(&h).0, r);
        assert!(h.wheel_by(x, y, (-1., 1.), false));
        assert!(matches!(
            h.app().pages.said().last(),
            Some(Event::Wheel {
                dx: -53000,
                dy: 53000,
                ..
            })
        ));
    }

    #[test]
    fn raw_contacts_cancel_the_drag_once_and_report_independent_pinch_and_unwrapped_clockwise_rotation()
     {
        let mut h = host(canvas(), DESKTOP);
        send(&mut h, 0, [20, 84, 108, 255]);
        let (r, _, _) = surface(&h);
        let (x, y) = centre(r);
        let (ax, ay) = centre(region(&h, Role::Button, "Zoom"));
        assert!(!h.touch(9, TouchPhase::Start, ax, ay));
        h.touch(9, TouchPhase::Cancel, ax, ay);
        assert!(h.touch(1, TouchPhase::Start, x, y));
        assert!(h.touch(2, TouchPhase::Start, x + 30., y));
        assert!(matches!(
            &h.app().pages.said()[2..],
            [
                Event::Pointer {
                    phase: PointerPhase::Down,
                    ..
                },
                Event::Pointer {
                    phase: PointerPhase::Cancel,
                    ..
                },
                Event::Pinch {
                    begin: true,
                    scale: 10000,
                    ..
                },
                Event::Rotate {
                    begin: true,
                    turn: 0,
                    ..
                }
            ]
        ));
        for (dx, dy, turn) in [
            (0., 60., 9000),
            (-60., 0., 18000),
            (0., -60., 27000),
            (60., 0., 36000),
        ] {
            assert!(h.touch(2, TouchPhase::Move, x + dx, y + dy));
            let events = h.app().pages.said();
            assert!(
                matches!(&events[events.len()-2..],[Event::Pinch{begin:false,scale:20000,at,..},Event::Rotate{begin:false,turn:angle,at:later,..}] if *angle==turn && later>at)
            );
        }
        h.frame();
        assert_eq!(surface(&h).0.w, r.w * 2.);
        let previous = h.app().pages.said().len();
        assert!(h.touch(2, TouchPhase::End, x + 60., y));
        assert!(h.touch(1, TouchPhase::Cancel, x, y));
        assert_eq!(h.app().pages.said().len(), previous);
        assert!(!h.touch(55, TouchPhase::Move, x, y));
    }

    #[test]
    fn malformed_frames_cannot_replace_the_last_surface_or_acknowledge_unpainted_motion() {
        let mut set = Canvases::default();
        let p = plugin();
        let key = (&p, PAGE, CANVAS);
        let shared = set.of(None, key).shared.clone();
        shared.frame(1, 1, 5, [30, 60, 90, 255]);
        let first = set.frame(None, key);
        let identity = first.surface.unwrap().id();
        for (w, h) in [(0, 1), (u32::MAX, 1), (1, 2), (4097, 4097)] {
            shared.frame(w, h, 17, [0, 0, 0, 0]);
            let live = set.frame(None, key);
            assert!(live.refused);
            assert_eq!(live.settled, 5);
            let surface = live.surface.unwrap();
            assert_eq!(surface.id(), identity);
            assert_eq!(surface.bytes(), [30, 60, 90, 255]);
        }
        assert!(shared.gone(false));
        assert!(!shared.gone(false));
        let gone = set.frame(None, key);
        assert!(!gone.ready && gone.surface.is_none());
        assert!(
            !shared.gone(false),
            "a repeated closed-stream signal cannot keep waking the window"
        );
    }

    #[test]
    fn a_newest_only_frame_slot_and_surface_lease_release_pixels_only_after_last_draw() {
        struct Pixels(Arc<[u8; 4]>);
        impl AsRef<[u8]> for Pixels {
            fn as_ref(&self) -> &[u8] {
                &self.0[..]
            }
        }
        let mut set = Canvases::default();
        let p = plugin();
        let key = (&p, PAGE, CANVAS);
        let old = Arc::new([1, 2, 3, 255]);
        let next = Arc::new([4, 5, 6, 255]);
        set.publish(key, 1, 1, Pixels(old.clone()));
        set.publish(key, 1, 1, Pixels(next.clone()));
        assert_eq!(Arc::strong_count(&old), 1);
        let frame = set.frame(None, key).surface.unwrap().clone();
        assert_eq!(frame.bytes().as_ptr(), next.as_ptr());
        set.clear();
        assert_eq!(Arc::strong_count(&next), 2);
        drop(frame);
        assert_eq!(Arc::strong_count(&next), 1);
    }
}
