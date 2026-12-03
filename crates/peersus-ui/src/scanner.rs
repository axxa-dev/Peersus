//! What becomes of the frames of a camera, until an invitation is read in one of them.
//!
//! The platform gives us camera frames at its own pace. The latest one is immediately available to
//! the preview, and a single worker per scan takes that same frame when a look is due. There is no
//! FIFO to catch up with: frames that arrive while the worker is busy replace the pending frame.
//! The first invitation ends the scan; stopping discards it if it has not been taken and prevents
//! any decode still in flight from publishing a result.

use crate::qr;
use std::{
    sync::{Arc, Condvar, Mutex},
    time::{Duration, Instant},
};

/// Minimum time between the timestamps of frames selected for decoding.
pub const LOOK_EVERY: Duration = Duration::from_millis(100);

/// A scan in progress. Clones share both the camera's latest frame and its decode worker.
#[derive(Clone)]
pub struct Scanner(Arc<Scan>);

struct Scan {
    shared: Arc<Shared>,
}

impl Drop for Scan {
    fn drop(&mut self) {
        // The worker holds only Shared, not a Scanner. Losing the last camera/UI handle wakes
        // it even if nobody called stop explicitly.
        self.shared.stop();
    }
}

#[derive(Default)]
struct Shared {
    state: Mutex<State>,
    ready: Condvar,
}

#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) enum ScanResult {
    #[default]
    Scanning,
    Found(String),
    Stopped,
    Unavailable,
}

#[derive(Default)]
struct State {
    result: ScanResult,
    last_look: Option<Instant>,
    /// Timestamp of `frame` if it is waiting to be decoded; never a second frame.
    pending: Option<Instant>,
    frame: Option<Arc<Frame>>,
    corners: Vec<qr::Corners>,
    serial: u64,
}

impl State {
    fn clear_preview(&mut self) {
        self.pending = None;
        self.frame = None;
        self.corners.clear();
    }
}

impl Shared {
    fn work(&self, mut decode: impl FnMut(&Frame) -> qr::Seen) {
        loop {
            let frame = {
                let Ok(state) = self.state.lock() else { return };
                let Ok(mut state) = self.ready.wait_while(state, |state| {
                    state.result == ScanResult::Scanning && state.pending.is_none()
                }) else {
                    return;
                };
                if state.result != ScanResult::Scanning {
                    return;
                }
                state.last_look = state.pending.take();
                let Some(frame) = state.frame.clone() else {
                    return;
                };
                frame
            };
            // Neither the producer nor the preview has to wait on the decoder.
            let seen = decode(&frame);
            let Ok(mut state) = self.state.lock() else {
                return;
            };
            if state.result != ScanResult::Scanning {
                return;
            }
            if let Some(invitation) = seen.invitation {
                state.result = ScanResult::Found(invitation);
                state.clear_preview();
                return;
            }
            // A newer frame may have arrived while decoding. Keep it; only publish new points,
            // and never use points from a different-sized frame.
            if state
                .frame
                .as_ref()
                .is_some_and(|latest| (latest.width, latest.height) == (frame.width, frame.height))
                && state.corners != seen.corners
            {
                state.corners = seen.corners;
                state.serial = state.serial.wrapping_add(1);
            }
        }
    }

    fn stop(&self) {
        if let Ok(mut state) = self.state.lock() {
            state.result = ScanResult::Stopped;
            state.clear_preview();
        }
        self.ready.notify_one();
    }

    fn unavailable(&self) {
        if let Ok(mut state) = self.state.lock()
            && state.result == ScanResult::Scanning
        {
            state.result = ScanResult::Unavailable;
            state.clear_preview();
        }
    }
}

impl Default for Scanner {
    fn default() -> Self {
        Self::new()
    }
}

impl Scanner {
    pub fn new() -> Self {
        Self::with_decoder(|frame| qr::look_in_frame(&frame.luma, frame.width, frame.height))
    }

    pub(crate) fn with_decoder(decode: impl FnMut(&Frame) -> qr::Seen + Send + 'static) -> Self {
        let shared = Arc::new(Shared::default());
        let scanner = Self(Arc::new(Scan {
            shared: shared.clone(),
        }));
        if let Err(error) = std::thread::Builder::new()
            .name("qr-decode".to_owned())
            .spawn(move || {
                if std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| shared.work(decode)))
                    .is_err()
                {
                    shared.unavailable();
                }
            })
        {
            tracing::warn!(%error, "could not start the QR decode worker");
            scanner.0.shared.unavailable();
        }
        scanner
    }

    /// Transfer the platform's frame buffer to the preview and make it eligible for the next look.
    /// The caller never decodes pixels or waits for a decode.
    pub fn submit(&self, frame: Frame, now: Instant) {
        if frame.width == 0
            || frame.height == 0
            || frame.width.checked_mul(frame.height) != Some(frame.luma.len())
        {
            return;
        }
        let frame = Arc::new(frame);
        let shared = &self.0.shared;
        let Ok(mut state) = shared.state.lock() else {
            return;
        };
        if state.result != ScanResult::Scanning {
            return;
        }
        if state
            .frame
            .as_ref()
            .is_some_and(|last| (last.width, last.height) != (frame.width, frame.height))
        {
            state.corners.clear();
        }
        let due = state
            .last_look
            .is_none_or(|last| now.saturating_duration_since(last) >= LOOK_EVERY);
        let notify = due && state.pending.is_none();
        state.pending = due.then_some(now);
        state.serial = state.serial.wrapping_add(1);
        // Release the old buffer after dropping the lock, not while the preview is waiting for it.
        let retired = state.frame.replace(frame);
        drop(state);
        if notify {
            shared.ready.notify_one();
        }
        drop(retired);
    }

    #[cfg(test)]
    pub(crate) fn frame(&self, luma: &[u8], width: usize, height: usize, now: Instant) {
        self.submit(
            Frame {
                luma: luma.to_vec(),
                width,
                height,
                colour: None,
            },
            now,
        );
    }

    /// Observe the end of the scan and take its invitation atomically. Reading those separately
    /// could miss a worker that finished between the two observations.
    pub(crate) fn take(&self) -> ScanResult {
        let Ok(mut state) = self.0.shared.state.lock() else {
            return ScanResult::Stopped;
        };
        match state.result {
            ScanResult::Scanning => ScanResult::Scanning,
            _ => std::mem::replace(&mut state.result, ScanResult::Stopped),
        }
    }

    /// Whether this scan is over, because an invitation was read or the person stopped it.
    pub fn is_over(&self) -> bool {
        self.0
            .shared
            .state
            .lock()
            .map_or(true, |state| state.result != ScanResult::Scanning)
    }

    /// Stop accepting frames and withdraw any result. An in-flight decode is discarded on return.
    pub fn stop(&self) {
        self.0.shared.stop();
    }

    /// Get the latest preview, only when either its frame or its code markers have changed.
    pub fn view_after(&self, after: u64) -> Option<View> {
        let state = self.0.shared.state.lock().ok()?;
        if state.result != ScanResult::Scanning || state.serial == after {
            return None;
        }
        Some(View {
            frame: state.frame.clone()?,
            corners: state.corners.clone(),
            serial: state.serial,
        })
    }
}

/// One frame of the camera as it came: its brightness plane, one byte to a pixel, `width` bytes to a row, and, when the
/// camera gave them, the colour of its centre square.
#[derive(Debug)]
pub struct Frame {
    pub luma: Vec<u8>,
    pub width: usize,
    pub height: usize,
    pub colour: Option<Colour>,
}

/// The two colour planes (blue and red difference, 128 for none) of the centre square of a frame, a quarter of its pixels:
/// `side` is half the side of that square, and each plane has `side` bytes to a row and `side` rows. Only the centre square
/// is carried because it is all the circle shows, and a camera's colour planes already are at half the resolution of its
/// brightness one, so that this is a quarter of a quarter of the frame to copy thirty times a second.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Colour {
    pub side: usize,
    pub u: Vec<u8>,
    pub v: Vec<u8>,
}

impl Colour {
    /// Whether these planes are those of a centre square `edge` pixels across: anything else is not used, so that a
    /// plane that does not fit shows grey and never a smeared colour.
    pub fn fits(&self, edge: usize) -> bool {
        let needed = self.side.checked_mul(self.side);
        self.side > 0
            && self.side == edge / 2
            && needed.is_some_and(|needed| self.u.len() >= needed && self.v.len() >= needed)
    }

    /// The colour (BT.601, full range, as a camera's own conversion) of brightness `y` at `column`, `row` of the centre
    /// square, which this must [`fit`](Self::fit).
    pub fn pixel(&self, y: u8, column: usize, row: usize) -> [u8; 3] {
        let at = (row / 2).min(self.side - 1) * self.side + (column / 2).min(self.side - 1);
        let (u, v) = (i32::from(self.u[at]) - 128, i32::from(self.v[at]) - 128);
        let y = i32::from(y);
        let channel = |value: i32| value.clamp(0, 255) as u8;
        [
            channel(y + (1436 * v) / 1024),
            channel(y - (352 * u + 731 * v) / 1024),
            channel(y + (1815 * u) / 1024),
        ]
    }
}

/// What the person is shown of the scan: the latest frame, where codes were seen in it, and which one it is.
#[derive(Debug, Clone)]
pub struct View {
    pub frame: Arc<Frame>,
    pub corners: Vec<qr::Corners>,
    pub serial: u64,
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{sync::mpsc, thread};

    const WAIT: Duration = Duration::from_secs(5);

    fn wait_for<T>(mut observe: impl FnMut() -> Option<T>) -> T {
        let end = Instant::now() + WAIT;
        loop {
            if let Some(value) = observe() {
                return value;
            }
            assert!(
                Instant::now() < end,
                "the worker did not publish its result"
            );
            thread::sleep(Duration::from_millis(1));
        }
    }

    /// The brightness plane of the code of `text`, as a camera would give it.
    fn frame_of(text: &str) -> (Vec<u8>, usize) {
        let raster = qr::raster(&qr::for_code(text)).expect("a code that can be drawn");
        let side = raster.side as usize;
        (
            (0..side * side)
                .map(|index| raster.rgba[index * 4])
                .collect(),
            side,
        )
    }

    fn invitation() -> String {
        format!("peersus:1:{}", "7b226164647265737322".repeat(28))
    }

    #[test]
    fn the_first_invitation_ends_the_shared_scan_and_is_taken_only_once() {
        let camera = Scanner::new();
        let interface = camera.clone();
        let (frame, side) = frame_of(&invitation());
        let start = Instant::now();
        assert_eq!(interface.take(), ScanResult::Scanning);
        camera.frame(&frame, side, side, start);
        wait_for(|| interface.is_over().then_some(()));

        let (other, side) = frame_of("peersus:1:ff");
        camera.frame(&other, side, side, start + LOOK_EVERY);
        assert_eq!(interface.take(), ScanResult::Found(invitation()));
        assert_eq!(interface.take(), ScanResult::Stopped);
        assert!(camera.view_after(0).is_none());
    }

    #[test]
    fn preview_takes_every_frame_but_the_decoder_obeys_its_pace() {
        let (sender, received) = mpsc::channel();
        let scanner = Scanner::with_decoder(move |frame| {
            sender.send(frame.luma[0]).unwrap();
            qr::Seen::default()
        });
        let start = Instant::now();
        scanner.frame(&[1; 16], 4, 4, start);
        assert_eq!(received.recv_timeout(WAIT).unwrap(), 1);
        for (marker, offset) in [(2, 33), (3, 66), (4, 0)] {
            let before = scanner.view_after(0).unwrap();
            scanner.frame(&[marker; 16], 4, 4, start + Duration::from_millis(offset));
            let after = scanner.view_after(before.serial).unwrap();
            assert_eq!(after.frame.luma[0], marker);
            assert!(scanner.view_after(after.serial).is_none());
        }
        assert_eq!(
            received.recv_timeout(Duration::from_millis(100)),
            Err(mpsc::RecvTimeoutError::Timeout),
            "a too-soon or earlier frame was decoded"
        );
        scanner.frame(&[5; 16], 4, 4, start + LOOK_EVERY);
        assert_eq!(received.recv_timeout(WAIT).unwrap(), 5);
    }

    #[test]
    fn a_busy_worker_never_blocks_preview_and_decodes_only_the_latest_waiting_frame() {
        let (sender, entered) = mpsc::channel();
        let (release, proceed) = mpsc::channel();
        let scanner = Scanner::with_decoder(move |frame| {
            let marker = frame.luma[0];
            sender.send((marker, thread::current().id())).unwrap();
            if marker == 1 {
                proceed.recv_timeout(WAIT).unwrap();
            }
            qr::Seen::default()
        });
        let start = Instant::now();
        scanner.frame(&[1; 16], 4, 4, start);
        let (first, worker) = entered.recv_timeout(WAIT).unwrap();
        assert_eq!(first, 1);
        assert_ne!(worker, thread::current().id());
        for marker in 2..=4 {
            scanner.frame(&[marker; 16], 4, 4, start + LOOK_EVERY * u32::from(marker));
            assert_eq!(scanner.view_after(0).unwrap().frame.luma[0], marker);
        }
        assert_eq!(entered.try_recv(), Err(mpsc::TryRecvError::Empty));
        release.send(()).unwrap();
        assert_eq!(entered.recv_timeout(WAIT).unwrap(), (4, worker));
        scanner.stop();
        assert_eq!(
            entered.recv_timeout(WAIT),
            Err(mpsc::RecvTimeoutError::Disconnected)
        );
    }

    #[test]
    fn a_non_invitation_is_marked_but_passed_over_then_a_real_invitation_is_found() {
        let scanner = Scanner::new();
        let start = Instant::now();
        let (link, side) = frame_of("https://example.com/a/page");
        scanner.frame(&link, side, side, start);
        wait_for(|| scanner.view_after(0).filter(|view| view.corners.len() == 1));
        assert_eq!(
            scanner.take(),
            ScanResult::Scanning,
            "a link ended the scan"
        );

        let (frame, side) = frame_of(&invitation());
        scanner.frame(&frame, side, side, start + LOOK_EVERY);
        wait_for(|| scanner.is_over().then_some(()));
        assert_eq!(scanner.take(), ScanResult::Found(invitation()));
    }

    #[test]
    fn stopping_after_a_decode_withdraws_the_untaken_invitation() {
        let scanner = Scanner::new();
        let (frame, side) = frame_of(&invitation());
        scanner.frame(&frame, side, side, Instant::now());
        wait_for(|| scanner.is_over().then_some(()));
        scanner.stop();
        assert_eq!(scanner.take(), ScanResult::Stopped);
    }

    #[test]
    fn stopping_during_decode_drops_its_result_and_the_waiting_frame() {
        let (started, entered) = mpsc::channel();
        let (release, proceed) = mpsc::channel();
        let scanner = Scanner::with_decoder(move |frame| {
            started.send(frame.luma[0]).unwrap();
            proceed.recv_timeout(WAIT).unwrap();
            qr::Seen {
                invitation: Some(invitation()),
                ..qr::Seen::default()
            }
        });
        let start = Instant::now();
        scanner.frame(&[1; 16], 4, 4, start);
        assert_eq!(entered.recv_timeout(WAIT).unwrap(), 1);
        scanner.frame(&[2; 16], 4, 4, start + LOOK_EVERY);
        scanner.stop();
        assert!(scanner.view_after(0).is_none());
        release.send(()).unwrap();
        // The channel is owned by the worker closure: disconnection proves it exited without
        // starting the waiting decode, not merely that the result was absent at a lucky instant.
        assert_eq!(
            entered.recv_timeout(WAIT),
            Err(mpsc::RecvTimeoutError::Disconnected)
        );
        assert_eq!(scanner.take(), ScanResult::Stopped);
    }

    #[test]
    fn a_flood_of_due_frames_never_overlaps_two_decodes_and_only_newer_frames_are_decoded() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        let (active, most) = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicUsize::new(0)));
        let decoded = Arc::new(Mutex::new(Vec::new()));
        let scanner = Scanner::with_decoder({
            let (active, most, decoded) = (active.clone(), most.clone(), decoded.clone());
            move |frame| {
                most.fetch_max(active.fetch_add(1, Ordering::SeqCst) + 1, Ordering::SeqCst);
                decoded.lock().unwrap().push(frame.luma[0]);
                thread::sleep(Duration::from_millis(20));
                active.fetch_sub(1, Ordering::SeqCst);
                qr::Seen::default()
            }
        });
        let start = Instant::now();
        // Every frame is due by its own time stamp, and none of these calls waits for a decode.
        for marker in 1..=100_u8 {
            scanner.frame(&[marker; 16], 4, 4, start + LOOK_EVERY * u32::from(marker));
        }
        wait_for(|| (decoded.lock().unwrap().last() == Some(&100)).then_some(()));
        scanner.stop();
        assert_eq!(most.load(Ordering::SeqCst), 1, "two decodes overlapped");
        let decoded = decoded.lock().unwrap();
        assert!(
            decoded.len() < 100,
            "no frame was dropped while the decoder was busy: {decoded:?}"
        );
        assert!(
            decoded.windows(2).all(|pair| pair[0] < pair[1]),
            "an older frame was decoded after a newer one: {decoded:?}"
        );
    }

    #[test]
    fn a_decoder_that_panics_ends_the_scan_as_unavailable_and_publishes_nothing() {
        let scanner = Scanner::with_decoder(|_| panic!("a decoder that fails"));
        scanner.frame(&[1; 16], 4, 4, Instant::now());
        wait_for(|| scanner.is_over().then_some(()));
        assert!(scanner.view_after(0).is_none());
        assert_eq!(scanner.take(), ScanResult::Unavailable);
        assert_eq!(scanner.take(), ScanResult::Stopped);
    }

    #[test]
    fn dropping_the_last_handle_releases_an_idle_worker() {
        let (alive, exited) = mpsc::channel::<()>();
        let scanner = Scanner::with_decoder(move |_| {
            alive.send(()).unwrap();
            qr::Seen::default()
        });
        let clone = scanner.clone();
        drop(scanner);
        assert_eq!(clone.take(), ScanResult::Scanning);
        drop(clone);
        assert_eq!(
            exited.recv_timeout(WAIT),
            Err(mpsc::RecvTimeoutError::Disconnected)
        );
    }

    #[test]
    fn new_marks_update_the_preview_and_survive_until_the_next_decode() {
        let scanner = Scanner::new();
        let start = Instant::now();
        let (link, side) = frame_of("https://example.com/a/page");
        let blank = vec![255; side * side];
        scanner.frame(&link, side, side, start);
        let marked = wait_for(|| scanner.view_after(0).filter(|view| view.corners.len() == 1));
        scanner.frame(&blank, side, side, start + Duration::from_millis(30));
        let skipped = scanner.view_after(marked.serial).unwrap();
        assert_eq!(skipped.corners, marked.corners);
        scanner.frame(&blank, side, side, start + LOOK_EVERY);
        wait_for(|| {
            scanner
                .view_after(skipped.serial)
                .filter(|view| view.corners.is_empty())
        });
    }

    #[test]
    fn invalid_frames_and_frames_after_stop_are_never_shown() {
        let scanner = Scanner::new();
        let start = Instant::now();
        scanner.frame(&[1, 2, 3], 4, 4, start);
        scanner.frame(&[], 0, 0, start);
        assert!(scanner.view_after(0).is_none());
        scanner.frame(&[100; 16], 4, 4, start);
        assert!(scanner.view_after(0).is_some());
        scanner.stop();
        scanner.frame(&[100; 16], 4, 4, start + LOOK_EVERY);
        assert!(scanner.view_after(0).is_none());
        assert_eq!(scanner.take(), ScanResult::Stopped);
    }
}
