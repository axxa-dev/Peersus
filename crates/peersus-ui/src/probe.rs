//! Workload and measurements shared by the Xen demo window and the benchmark programs.
//! The first frame is counted separately. Later samples time scene composition (including
//! layout), rasterisation and presentation together, and the whole frame, in microseconds.
//! A finished draw is not a display scan-out time. The heap counter, installed only by
//! examples, counts Rust allocations, not driver allocations or total process memory.
use std::{
    path::PathBuf,
    sync::{
        Arc, OnceLock,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};
use xen::{Backend, Scene, Scroll, WindowCommand};

/// The longest a probe may be asked to measure for: ten minutes shows a slow leak, and a
/// mistaken number cannot leave a window open for a day.
pub const MAX_SECONDS: usize = 600;

/// What one probe run was told (see [`crate::demo::parse`]).
pub struct Run {
    pub(crate) seconds: u64,
    pub(crate) out: Option<PathBuf>,
    pub(crate) peers: usize,
    pub(crate) transfers: usize,
    pub(crate) replay_hz: usize,
    /// Turn a wheel over the middle of the window for the whole run (`--demo-probe-scroll`): what scrolling a page costs.
    pub(crate) scroll: bool,
}

/// What a counting allocator says of the Rust heap, in bytes.
#[derive(Clone, Copy)]
pub struct Heap {
    /// Held now.
    pub live: usize,
    /// The most ever held at one moment.
    pub peak: usize,
    /// Everything ever asked for, freed or not.
    pub allocated: usize,
}

static HEAP: OnceLock<fn() -> Heap> = OnceLock::new();

/// Tell the measuring code how to read the heap. This workspace forbids the `unsafe` an
/// allocator is written with, so the counting one is a measuring program's own choice (a
/// development dependency of its examples): the program that installed it calls this once,
/// first thing, and a program that did not has no heap figures, never zeros.
pub fn count_heap(read: fn() -> Heap) {
    HEAP.get_or_init(|| read);
}

/// The heap now, when the program counts it.
pub fn heap() -> Option<Heap> {
    HEAP.get().map(|read| read())
}

/// The numbers of one metric, in microseconds: a middle that one slow sample cannot move, a
/// tail, and the ends. No sample at all is said as a count of zero, never as zeros.
pub fn stats(samples: &mut [f64]) -> serde_json::Value {
    samples.sort_unstable_by(f64::total_cmp);
    let (Some(least), Some(most)) = (samples.first(), samples.last()) else {
        return serde_json::json!({ "count": 0 });
    };
    let tail = ((samples.len() as f64) * 0.95).ceil() as usize;
    serde_json::json!({
        "count": samples.len(),
        "median_us": samples[samples.len() / 2],
        "p95_us": samples[tail.clamp(1, samples.len()) - 1],
        "min_us": least,
        "max_us": most,
    })
}

/// How many samples a stage keeps at most; past it they are counted and not kept, so that a
/// long run cannot grow the very memory it reports.
const MAX_SAMPLES: usize = 100_000;

static STARTED: OnceLock<Instant> = OnceLock::new();

/// Note the moment the program began. A program that wants its start-up measured from its
/// first statement calls this there; without it the clock starts when the arguments are read.
pub fn mark_start() {
    STARTED.get_or_init(Instant::now);
}

/// What the operating system counts for this process, now. Each is absent where the platform
/// has no such counter this module reads.
#[derive(Clone, Copy, Default)]
struct Counters {
    cpu: Option<Duration>,
    resident_kib: Option<u64>,
    peak_resident_kib: Option<u64>,
    threads: Option<u64>,
    voluntary_switches: Option<u64>,
    involuntary_switches: Option<u64>,
    read_bytes: Option<u64>,
    written_bytes: Option<u64>,
    heap: Option<Heap>,
}

/// The number after `key` at the start of a line of one of the kernel's `key: value` files.
#[cfg(target_os = "linux")]
fn field(text: &str, key: &str) -> Option<u64> {
    text.lines()
        .find_map(|line| line.strip_prefix(key))?
        .split_whitespace()
        .next()?
        .parse()
        .ok()
}

#[cfg(target_os = "linux")]
fn counters() -> Counters {
    let status = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
    // Bytes that reached or left a block device for this process; absent in a sandbox that
    // hides the file.
    let io = std::fs::read_to_string("/proc/self/io").unwrap_or_default();
    let cpu = rustix::time::clock_gettime(rustix::time::ClockId::ProcessCPUTime);
    Counters {
        cpu: u64::try_from(cpu.tv_sec)
            .ok()
            .zip(u32::try_from(cpu.tv_nsec).ok())
            .map(|(seconds, nanos)| Duration::new(seconds, nanos)),
        resident_kib: field(&status, "VmRSS:"),
        peak_resident_kib: field(&status, "VmHWM:"),
        threads: field(&status, "Threads:"),
        voluntary_switches: field(&status, "voluntary_ctxt_switches:"),
        involuntary_switches: field(&status, "nonvoluntary_ctxt_switches:"),
        read_bytes: field(&io, "read_bytes:"),
        written_bytes: field(&io, "write_bytes:"),
        heap: heap(),
    }
}

#[cfg(not(target_os = "linux"))]
fn counters() -> Counters {
    Counters {
        heap: heap(),
        resident_kib: memory_stats::memory_stats().map(|m| (m.physical_mem / 1024) as u64),
        ..Counters::default()
    }
}

/// One stage of a frame: when the one now running began, and how long each finished one took.
#[derive(Default)]
struct Stage {
    began: Option<Instant>,
    micros: Vec<f64>,
    not_kept: u64,
}

impl Stage {
    fn begin(&mut self) {
        self.began = Some(Instant::now());
    }

    /// End the stage now and keep its time; `None` when it was never begun.
    fn end(&mut self) -> Option<f64> {
        let micros = self.began.take()?.elapsed().as_secs_f64() * 1_000_000.0;
        if self.micros.len() < MAX_SAMPLES {
            self.micros.push(micros);
        } else {
            self.not_kept += 1;
        }
        Some(micros)
    }

    fn forget(&mut self) {
        self.micros.clear();
        self.not_kept = 0;
    }

    fn report(&mut self) -> serde_json::Value {
        let mut report = stats(&mut self.micros);
        if self.not_kept > 0 {
            report["not_kept"] = self.not_kept.into();
        }
        report
    }
}

/// What the first frame's arrival fixed: when, what it cost, and what the process had used.
struct First {
    at: Instant,
    since_start: Duration,
    frame_us: f64,
    counters: Counters,
}

#[derive(Default)]
struct Seen {
    driver: Option<Backend>,
    first: Option<First>,
    render: Stage,
    present: Stage,
    frame: Stage,
    settled_frames: u64,
}

/// The event-loop thread owns the probe, including the clock used to inject scroll input.
pub(crate) struct Probe {
    run: Run,
    started: Instant,
    wheel: Instant,
    seen: Seen,
    ended: bool,
    unwritten: Arc<AtomicBool>,
    #[cfg(not(target_os = "linux"))]
    cpu: cpu_time::ProcessTime,
}

impl Probe {
    pub(crate) fn new(run: Run, started: Instant) -> Self {
        Self {
            run,
            started: STARTED.get().copied().unwrap_or(started),
            wheel: Instant::now(),
            seen: Seen::default(),
            ended: false,
            unwritten: Arc::default(),
            #[cfg(not(target_os = "linux"))]
            cpu: cpu_time::ProcessTime::now(),
        }
    }

    pub(crate) fn begin_frame(&mut self) {
        self.seen.frame.begin();
        self.seen.render.begin();
    }

    pub(crate) fn finish_frame(&mut self) {
        if self.ended {
            return;
        }
        self.seen.present.end();
        let Some(frame_us) = self.seen.frame.end() else {
            return;
        };
        if let Some(first) = &self.seen.first {
            if first.at.elapsed().as_secs_f64() >= self.run.seconds as f64 / 2. {
                self.seen.settled_frames += 1;
            }
        } else {
            let at = Instant::now();
            self.seen.first = Some(First {
                at,
                since_start: at.saturating_duration_since(self.started),
                frame_us,
                counters: self.counters(),
            });
            self.seen.frame.forget();
            self.seen.render.forget();
            self.seen.present.forget();
        }
    }

    fn counters(&self) -> Counters {
        #[cfg(target_os = "linux")]
        {
            counters()
        }
        #[cfg(not(target_os = "linux"))]
        {
            Counters {
                cpu: Some(self.cpu.elapsed()),
                ..counters()
            }
        }
    }

    pub(crate) fn draw<A: Copy>(
        &mut self,
        scene: &mut Scene<A>,
        command: &mut Option<WindowCommand>,
        renderer: Option<&xen::RendererStatus>,
    ) -> Option<Scroll> {
        self.seen.driver = renderer.map(|status| status.active);
        let Some(first) = &self.seen.first else {
            scene.request_frame_in(Duration::ZERO);
            return None;
        };
        let mut scroll = None;
        let elapsed = first.at.elapsed();
        let duration = Duration::from_secs(self.run.seconds);
        if elapsed < duration {
            // Only completed steady-state frames belong in the stage distributions.
            // The first and the closing frame are both outside that interval.
            self.seen.render.end();
            self.seen.present.begin();
            scene.request_frame_in(duration - elapsed);
            if self.run.scroll {
                let now = Instant::now();
                if now >= self.wheel {
                    let by = if (elapsed.as_millis() / 1200).is_multiple_of(2) {
                        53.
                    } else {
                        -53.
                    };
                    scroll = Some(Scroll::Pixels(by));
                    self.wheel = now + Duration::from_millis(66);
                }
                scene.request_frame_in(self.wheel.saturating_duration_since(now));
            }
        } else if !self.ended {
            self.write_report();
            *command = Some(WindowCommand::Close);
        }
        scroll
    }

    /// Read after the window has closed: a run whose report could not be written must not end as a success.
    pub(crate) fn unwritten(&self) -> Arc<AtomicBool> {
        Arc::clone(&self.unwritten)
    }

    fn write_report(&mut self) {
        self.ended = true;
        let end = self.counters();
        let report = report(&self.run, STARTED.get().is_some(), &mut self.seen, end);
        if let Some(path) = &self.run.out {
            if std::fs::write(path, report.to_string()).is_err() {
                self.unwritten.store(true, Ordering::Release);
            }
        } else {
            println!("{report}");
        }
    }
}

impl Drop for Probe {
    fn drop(&mut self) {
        // A failed display or renderer must not leave the caller with a stale success report.
        if !self.ended && self.seen.first.is_none() {
            self.write_report();
        }
    }
}

/// `later - earlier` of two counters, when the platform gave both.
fn grown(earlier: Option<u64>, later: Option<u64>) -> Option<u64> {
    Some(later?.saturating_sub(earlier?))
}

fn report(run: &Run, from_main: bool, seen: &mut Seen, end: Counters) -> serde_json::Value {
    let workload = serde_json::json!({
        "fixture": "peersus_ui::demo::replay (synthetic, deterministic)",
        "peers": run.peers,
        "transfers": run.transfers,
        "replay_hz": run.replay_hz,
        "wheel": run.scroll,
        "seconds_asked": run.seconds,
    });
    let window = serde_json::json!({
        "graphics_driver": seen.driver.map(|backend| format!("{backend:?}")),
    });
    let build = if cfg!(debug_assertions) {
        "debug"
    } else {
        "release"
    };
    let Some(first) = &seen.first else {
        return serde_json::json!({
            "tool": "demo_probe",
            "build": build,
            "workload": workload,
            "window": window,
            "error": "No frame was presented: no display, or the graphics driver did not start",
        });
    };
    let measured = first.at.elapsed().as_secs_f64();
    let cpu = end
        .cpu
        .zip(first.counters.cpu)
        .map(|(end, first)| end.saturating_sub(first).as_secs_f64());
    let frames = seen.frame.micros.len() as u64 + seen.frame.not_kept;
    let settled = (measured - run.seconds as f64 / 2.0).max(f64::MIN_POSITIVE);
    serde_json::json!({
        "tool": "demo_probe",
        "build": build,
        "workload": workload,
        "window": window,
        "startup": {
            "clock_from": if from_main { "first statement of main" } else { "arguments read" },
            "first_frame_ms": first.since_start.as_secs_f64() * 1000.0,
            "first_frame_work_us": first.frame_us,
            "cpu_ms": first.counters.cpu.map(|cpu| cpu.as_secs_f64() * 1000.0),
            "resident_kib": first.counters.resident_kib,
            "heap_live_bytes": first.counters.heap.map(|heap| heap.live),
            "threads": first.counters.threads,
            "read_bytes": first.counters.read_bytes,
            "written_bytes": first.counters.written_bytes,
        },
        "steady": {
            "seconds": measured,
            "frames": frames,
            "frames_per_second": frames as f64 / measured,
            // The same, for the second half of the run only: a screen that opens with a
            // short burst of frames and then rests shows it here, where the figure above
            // would spread the burst over the whole run.
            "settled": {
                "seconds": settled,
                "frames": seen.settled_frames,
                "frames_per_second": seen.settled_frames as f64 / settled,
            },
            "cpu_ms": cpu.map(|cpu| cpu * 1000.0),
            "cpu_percent_of_one_core": cpu.map(|cpu| cpu / measured * 100.0),
            "voluntary_switches": grown(first.counters.voluntary_switches, end.voluntary_switches),
            "involuntary_switches": grown(
                first.counters.involuntary_switches,
                end.involuntary_switches,
            ),
            "read_bytes": grown(first.counters.read_bytes, end.read_bytes),
            "written_bytes": grown(first.counters.written_bytes, end.written_bytes),
            "resident_kib_grown": end
                .resident_kib
                .zip(first.counters.resident_kib)
                .map(|(end, first)| end as i64 - first as i64),
            // What the heap holds more at the end than at the first frame: caches filling,
            // or something that is never given back.
            "heap_live_bytes_grown": end
                .heap
                .zip(first.counters.heap)
                .map(|(end, first)| end.live as i64 - first.live as i64),
            // Everything asked of the allocator meanwhile; it follows the number of frames.
            "heap_allocated_bytes": end
                .heap
                .zip(first.counters.heap)
                .map(|(end, first)| end.allocated.saturating_sub(first.allocated)),
        },
        "end": {
            "resident_kib": end.resident_kib,
            "peak_resident_kib": end.peak_resident_kib,
            "heap_live_bytes": end.heap.map(|heap| heap.live),
            "heap_peak_bytes": end.heap.map(|heap| heap.peak),
            "threads": end.threads,
        },
        "frame_stages": {
            "render": seen.render.report(),
            "present": seen.present.report(),
            "whole_frame": seen.frame.report(),
        },
        "not_measured": [
            "separate layout, graphics driver, window creation and display scan-out times",
            if end.heap.is_some() {
                "memory outside the Rust allocator"
            } else {
                "the heap: this program installed no counting allocator"
            },
            "the owner process, extensions, network and saved state",
            "input latency",
            "process counters on a platform other than Linux",
        ],
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_report_that_cannot_be_written_closes_the_window_and_fails_the_run() {
        let missing =
            std::env::temp_dir().join(format!("peersus-probe-missing-{}", std::process::id()));
        for (out, unwritten) in [
            (missing.join("report.json"), true),
            (missing.with_extension("json"), false),
        ] {
            let run = Run {
                seconds: 0,
                out: Some(out.clone()),
                peers: 0,
                transfers: 0,
                replay_hz: 0,
                scroll: false,
            };
            let mut probe = Probe::new(run, Instant::now());
            let flag = probe.unwritten();
            probe.begin_frame();
            probe.finish_frame();
            let mut command = None;
            probe.draw(&mut Scene::<()>::default(), &mut command, None);
            assert_eq!(command, Some(WindowCommand::Close));
            assert_eq!(flag.load(Ordering::Acquire), unwritten);
            assert_eq!(out.exists(), !unwritten);
            let _ = std::fs::remove_file(&out);
        }
    }

    #[test]
    fn stats_say_the_middle_the_tail_and_the_ends_and_nothing_of_no_samples() {
        let mut samples: Vec<f64> = (1..=100).rev().map(f64::from).collect();
        let report = stats(&mut samples);
        assert_eq!(report["count"], 100);
        assert_eq!(report["median_us"], 51.0);
        assert_eq!(report["p95_us"], 95.0);
        assert_eq!(report["min_us"], 1.0);
        assert_eq!(report["max_us"], 100.0);
        assert_eq!(stats(&mut [7.0])["p95_us"], 7.0);
        assert_eq!(stats(&mut []), serde_json::json!({ "count": 0 }));
    }

    #[test]
    fn a_stage_keeps_what_ended_and_only_what_began() {
        let mut stage = Stage::default();
        assert!(stage.end().is_none(), "nothing began");
        stage.begin();
        assert!(stage.end().is_some());
        assert!(stage.end().is_none(), "one beginning ends once");
        assert_eq!(stage.report()["count"], 1);
        stage.forget();
        assert_eq!(stage.report()["count"], 0);
    }

    #[test]
    fn a_run_with_no_frame_reports_the_failure_and_no_numbers() {
        let run = Run {
            seconds: 1,
            out: None,
            peers: 3,
            transfers: 4,
            replay_hz: 0,
            scroll: false,
        };
        let report = report(&run, false, &mut Seen::default(), Counters::default());
        assert!(report["error"].is_string());
        assert!(report.get("steady").is_none());
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn the_process_counters_are_read_on_linux() {
        let now = counters();
        assert!(now.cpu.is_some());
        assert!(now.resident_kib.is_some_and(|kib| kib > 0));
        assert!(now.threads.is_some_and(|threads| threads >= 1));
        assert_eq!(
            field("VmRSS:\t  1234 kB\nThreads:\t7\n", "Threads:"),
            Some(7)
        );
        assert_eq!(field("VmRSS:\t  1234 kB\n", "VmHWM:"), None);
    }
}
