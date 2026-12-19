//! The same disc, invitation drawing and camera for Send, Receive, Peers and Settings.
use super::super::{
    Action, icons,
    room::Cx,
    shell::{Frame, Rgb, ink, mixed},
};
use crate::{link, preview, qr, scanner::Scanner, view};
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};
use tokio::sync::{mpsc, watch};
use xen::{Drag, DragPhase, Element, Picture, Rect, Surface};

/// A scanner keeps the disc captured at pointer down even when the page scrolls.
/// Xen's captured drag and the tap slop are in window pixels, not layout pixels.
#[derive(Default)]
pub(in crate::native) struct ScannerTap {
    disc: Rect,
    scale: f32,
    contact: Option<Contact>,
}

struct Contact {
    began: Duration,
    disc: Rect,
    scale: f32,
    touch: view::Touch,
    last_y: f32,
}

impl ScannerTap {
    pub(in crate::native) fn place(&mut self, disc: Rect, scale: f32) {
        self.disc = Rect::new(
            disc.x * scale,
            disc.y * scale,
            disc.w * scale,
            disc.h * scale,
        );
        self.scale = scale;
    }

    /// Return the duration of a completed tap. Only Receive distinguishes a hold.
    pub(in crate::native) fn drag(&mut self, drag: Drag, scroll: impl FnOnce(f32)) -> Option<u64> {
        let point = drag.point;
        let local = |disc: Rect| (point.0 - disc.x, point.1 - disc.y);
        match drag.phase {
            // A disc that was never drawn has no place, and its scale would divide a scroll by zero.
            DragPhase::Start if self.scale > 0. => {
                let mut touch = view::Touch::new(self.disc.w);
                touch.down(local(self.disc), point, 0);
                self.contact = Some(Contact {
                    began: drag.time,
                    disc: self.disc,
                    scale: self.scale,
                    touch,
                    last_y: point.1,
                });
            }
            DragPhase::Start | DragPhase::Cancel => self.contact = None,
            DragPhase::Move | DragPhase::End => {
                let contact = self.contact.as_mut()?;
                contact.touch.moved(point);
                if !contact.touch.is_down() {
                    scroll((contact.last_y - point.1) / contact.scale);
                }
                contact.last_y = point.1;
                if drag.phase == DragPhase::End {
                    let mut contact = self.contact.take()?;
                    let elapsed = drag.time.saturating_sub(contact.began);
                    let ms = u64::try_from(elapsed.as_millis()).unwrap_or(u64::MAX);
                    return contact
                        .touch
                        .up(local(contact.disc), point, ms)
                        .then_some(ms);
                }
            }
        }
        None
    }
}

/// The expensive part of showing a code depends on the code and the physical
/// pixels available. Recompute it on a resize, not on every tick of its fuse.
#[derive(Default)]
pub(crate) struct Drawn(qr::Drawn<Picture>);

impl Drawn {
    /// Codes are already rasterized at module resolution. Averaging neighbours
    /// would introduce new grey pixels when an invitation is shown smaller.
    pub(in crate::native) fn picture(side: u32, rgba: impl Into<Arc<[u8]>>) -> Option<Picture> {
        Picture::rgba(side, side, rgba).map(|p| p.sampling(xen::Sampling::Nearest))
    }

    pub(crate) fn of(&mut self, invitation: &str, diameter: f32) -> Option<&Picture> {
        self.0.of(invitation, diameter, |raster| {
            Self::picture(raster.side, raster.rgba.as_slice())
        })
    }
}

impl Frame<'_> {
    /// The two-line introduction and the bold words inside the same portal
    /// keep the same proportions on Send, Receive and the pairing scanner.
    pub(in crate::native) const HEADLINE_STEP: f32 = 1.12;
    pub(in crate::native) const PORTAL_TITLE: f32 = 34.;
    pub(in crate::native) const BESIDE_PORTAL: f32 = 540.;

    /// A desktop portal keeps its full diameter and has no horizontal gap.
    /// At large user zoom, stack rather than allocating a zero-width title.
    pub(in crate::native) fn desktop_split(&self, width: f32) -> bool {
        self.form == view::Form::Wide && width >= qr::PORTAL_OUTER + view::Headline::SMALLEST
    }

    /// The portrait circle is centred across the safe screen, not squeezed
    /// into the text column. Side-by-side layouts keep their allotted column.
    pub(in crate::native) fn portal_extent(&self, column: f32) -> f32 {
        let room = if self.form == view::Form::Compact {
            self.bounds
                .w
                .min(column + 2. * self.form.page_side_margin())
        } else {
            column
        };
        view::Form::portal_extent(qr::PORTAL_OUTER, room)
    }

    /// Both desktop invitations are a centred stack of four naturally sized
    /// labels. The gap belongs between lines, not inside their line boxes.
    pub(in crate::native) fn portal_invitation(
        &mut self,
        disc: Rect,
        lines: [&str; 4],
        colour: Rgb,
    ) {
        const GAP: f32 = 8.;
        let [caption, first, second, hint] = lines;
        let ink = ink(colour);
        let labels = [
            self.faces.mono.label(caption, 12., ink),
            self.faces.bold.label(first, Self::PORTAL_TITLE, ink),
            self.faces.bold.label(second, Self::PORTAL_TITLE, ink),
            self.faces.regular.label(hint, 14., ink),
        ];
        let heights = labels
            .each_ref()
            .map(|label| label.measure_in(self.scene).height * self.scene.text_scale);
        let mut y = (disc.h - heights.iter().sum::<f32>() - 3. * GAP) / 2.;
        for (label, height) in labels.into_iter().zip(heights) {
            let row = disc.band(y, height).inset(disc.w * 0.095, 0.);
            label
                .align(xen::Align::Center)
                .shrink_to_fit(8.)
                .paint(self.scene, row);
            y += height + GAP;
        }
    }

    pub(in crate::native) fn portal_caption(&mut self, rect: Rect, text: &str, colour: Rgb) {
        self.faces
            .mono
            .label(text, 12., ink(colour))
            .align(xen::Align::Center)
            .shrink_to_fit(8.)
            .paint(self.scene, rect);
    }

    /// Paint the rings and give the caller the disc inside. Only a visible,
    /// idle disc with motion enabled gets the two turns of light.
    pub(in crate::native) fn paint_portal(
        &mut self,
        rect: Rect,
        accent: Rgb,
        age: Option<Duration>,
    ) -> Rect {
        let area = rect.fit_aspect(1.);
        let share = area.w / qr::PORTAL_OUTER;
        let inset = share * (qr::PORTAL_OUTER - qr::PORTAL_DISC) / 2.;
        let disc = area.inset(inset, inset);
        if self.scene.visible(area).h <= 0. || self.scene.visible(area).w <= 0. {
            return disc;
        }
        let line =
            view::Form::portal_line(f64::from(self.scene.system_scale * self.scene.ui_scale));
        let rim = area.inset(share, share);
        icons::ring(self.scene, rim, rim.w / 2., self.palette.border);
        self.scene.quad(disc, disc.w / 2., ink(accent));
        let inner = disc.inset(line, line);
        self.scene
            .quad(inner, inner.w / 2., ink(self.palette.portal));
        if self.form == view::Form::Wide {
            icons::ring(self.scene, disc, disc.w / 2., self.palette.border);
        }
        if let Some(age) = age.filter(|age| *age < Duration::from_millis(6400)) {
            // Fade up over 400 ms and away over the final 900 ms. Short,
            // overlapping lights follow the circumference without new shapes.
            let seconds = age.as_secs_f32();
            let opacity = (seconds / 0.4).min((6.4 - seconds) / 0.9).clamp(0., 1.);
            let head = seconds * std::f32::consts::TAU / 3.2;
            let radius = (disc.w - line) / 2.;
            let scale = share.max(0.5);
            let light = ink(mixed((255, 255, 255), accent, 102.));
            let tail = 110_f32.to_radians();
            let count = (radius * tail / (1.5 * scale)).ceil().max(1.) as u32;
            for i in 1..=count {
                let near = i as f32 / count as f32;
                let (x, y) = (head - (1. - near) * tail).sin_cos();
                let (x, y) = (
                    disc.x + disc.w / 2. + x * radius,
                    disc.y + disc.h / 2. - y * radius,
                );
                for (width, colour, power) in [(6., ink(accent), 0.08), (2.4, light, 0.8)] {
                    let size = width * scale;
                    let dot = Rect::new(x - size / 2., y - size / 2., size, size);
                    self.scene
                        .veil(dot, size / 2., colour, opacity * near * near * power);
                }
            }
            self.scene.request_frame_in(Duration::from_millis(33));
        }
        disc
    }
}

/// The scan watcher supplies fully opaque pixels and transparent black corners:
/// the bytes already meet Surface's premultiplied contract. The scene keeps the
/// same frame alive as its marks, without making another copy of a camera image.
#[derive(Clone)]
struct Pixels(Arc<preview::Shown>);

impl AsRef<[u8]> for Pixels {
    fn as_ref(&self) -> &[u8] {
        &self.0.picture.rgba
    }
}

struct Running {
    scanner: Scanner,
    camera: link::CameraControl,
    ticks: mpsc::UnboundedReceiver<view::Tick>,
    frames: watch::Receiver<Option<Arc<preview::Shown>>>,
    preview: Option<(Surface, Pixels)>,
}

impl Drop for Running {
    fn drop(&mut self) {
        self.scanner.stop();
        (self.camera.close)();
    }
}

/// One scan at a time. Dropping the page withdraws even an invitation a worker
/// found after Stop was pressed. The watcher owns the timeout and rotation.
#[derive(Default)]
pub(crate) struct CodeScan {
    looking: view::Looking,
    running: Option<Running>,
}

impl CodeScan {
    pub(crate) fn open(&mut self, cx: &Cx<'_>, camera: Option<&link::CameraControl>, side: u32) {
        if self.active() {
            return;
        }
        let Some(mut camera) = camera.cloned() else {
            self.looking = view::Looking::Refused;
            return;
        };
        // Stop, a terminal result and leaving the page can race. Whichever
        // closes this scan first must not later close a replacement scan.
        let closed = Arc::new(AtomicBool::new(false));
        let refused = camera.refused.clone();
        let stopped = closed.clone();
        camera.refused = Arc::new(move || !stopped.load(Ordering::Acquire) && refused());
        let close = camera.close.clone();
        camera.close = Arc::new(move || {
            if !closed.swap(true, Ordering::AcqRel) {
                close();
            }
        });
        let scanner = Scanner::new();
        (camera.open)(scanner.clone());
        let (ticks, frames) = link::await_scan_shown(
            scanner.clone(),
            camera.clone(),
            link::LOOK_EVERY,
            link::CAMERA_PATIENCE,
            side,
        );
        if let (Some(link), Some(redraw)) = (cx.link, cx.redraw.cloned()) {
            let mut wake = frames.clone();
            link.executor().spawn(async move {
                while wake.changed().await.is_ok() {
                    redraw.request();
                }
                // The watcher sends its terminal tick before closing the picture channel.
                redraw.request();
            });
        }
        self.looking = view::Looking::Scanning;
        self.running = Some(Running {
            scanner,
            camera,
            ticks,
            frames,
            preview: None,
        });
    }

    pub(crate) fn stop(&mut self) {
        self.looking = view::stop(self.looking).looking;
        self.running = None;
    }

    pub(crate) fn looking(&self) -> view::Looking {
        self.looking
    }

    pub(crate) fn active(&self) -> bool {
        self.running.is_some()
    }

    pub(super) fn serial(&self) -> Option<u64> {
        let (_, Pixels(frame)) = self.running.as_ref()?.preview.as_ref()?;
        Some(frame.serial)
    }

    pub(crate) fn has_picture(&self) -> bool {
        self.serial().is_some()
    }

    /// Take one terminal result or replace the preview with the newest frame.
    pub(crate) fn update(&mut self) -> Option<String> {
        let run = self.running.as_mut()?;
        match run.ticks.try_recv() {
            Ok(tick) => {
                self.looking = tick.looking;
                self.running = None;
                return tick.join;
            }
            Err(mpsc::error::TryRecvError::Disconnected) => {
                self.stop();
                return None;
            }
            Err(mpsc::error::TryRecvError::Empty) => {}
        }
        if run.frames.has_changed().unwrap_or(false)
            && let Some(shown) = run.frames.borrow_and_update().clone()
        {
            let side = shown.picture.side;
            let pixels = Pixels(shown);
            if let Some((surface, previous)) = &mut run.preview {
                if surface.replace(side, side, pixels.clone()) {
                    *previous = pixels;
                }
            } else if let Some(surface) = Surface::new(side, side, pixels.clone()) {
                run.preview = Some((surface, pixels));
            }
        }
        None
    }

    /// Draw the live disc and its only control. A code is marked as a whole,
    /// never as a handful of points apparently belonging to another code.
    pub(crate) fn draw(&self, frame: &mut Frame<'_>, disc: Rect, stop: Action) -> bool {
        let Some((surface, Pixels(shown))) =
            self.running.as_ref().and_then(|run| run.preview.as_ref())
        else {
            return false;
        };
        surface.paint(frame.scene, disc);
        const DOT: f32 = 12.;
        let side = shown.picture.side;
        for corners in &shown.codes {
            let radius = side as f32 / 2.;
            if corners
                .iter()
                .any(|&(x, y)| (x - radius).hypot(y - radius) > radius)
            {
                continue;
            }
            for &point in corners {
                let (x, y) = preview::dot_origin(point, side, disc.w, DOT);
                let dot = disc.at(x, y, DOT, DOT);
                frame
                    .scene
                    .quad(dot, DOT / 2., ink(frame.palette.scanner_outline));
                frame
                    .scene
                    .quad(dot.inset(2., 2.), DOT / 2. - 2., ink(frame.palette.good));
            }
        }
        let text = frame.tr("Stop");
        let w = frame.button_width(text).max(88.).min(disc.w);
        frame.button(
            disc.at((disc.w - w) / 2., (disc.h - 68.).max(0.), w, 38.),
            text,
            stop,
            true,
        );
        true
    }
}
