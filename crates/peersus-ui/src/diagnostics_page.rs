//! The Diagnostics page of Settings (desktop): crash capture, switched on or off, how it stands for the owner and for this
//! window, the crash reports it wrote (minidumps and a development build's text reports), with a way to open their folder and to
//! delete them, the session's own timeline, and a summary of all of it to copy.
//!
//! Capture itself is `peersus_diagnostics::crash_watch`: each program starts `peersus-diag` beside it. The owner reports its
//! own in the snapshot; this window keeps its own here ([`use_window_capture`]), since it is a process of its own. The timeline is
//! the owner's ([`peersus_diagnostics::trail`]): fixed words for what the application did and elapsed times, and nothing private.
use crate::{
    i18n,
    link::Link,
    mono, renderer_settings, text,
    theme::Palette,
    toggle_row::{Preference, ToggleRow},
    view,
};
use freya::prelude::*;
use freya_winit::config::{RendererBackend, RendererStatus};
use peersus_core::config::Renderer;
use peersus_core::model::{CaptureState, Command, DiagnosticsState, TimelineEntry};

/// How capture of this window stands, for the page.
#[derive(Clone, Copy)]
pub(crate) struct WindowCapture(pub State<CaptureState>);

/// Keeps this window's crash capture as the `crash_capture` preference says, and provides how it stands. Starting and
/// stopping happen on a thread of their own; the window never waits for them.
pub(crate) fn use_window_capture(wanted: bool) {
    let status = use_state(|| CaptureState::Off);
    provide_context(WindowCapture(status));
    #[cfg(not(target_os = "android"))]
    {
        let controller = use_hook(move || {
            let folder = peersus_app::instance::data_directory()
                .map(|data| peersus_diagnostics::crash_watch::folder(&data))?;
            let (sender, mut changes) =
                tokio::sync::watch::channel(peersus_diagnostics::crash_watch::Status::Off);
            let controller = std::rc::Rc::new(peersus_diagnostics::crash_watch::Controller::new(
                "peersus-ui",
                folder,
                move |next| {
                    let _ = sender.send(next);
                },
            ));
            let mut status = status;
            spawn(async move {
                while changes.changed().await.is_ok() {
                    let next = *changes.borrow_and_update();
                    status.set_if_modified(peersus_app::crash_capture::state(next));
                }
            });
            Some(controller)
        });
        use_side_effect_with_deps(&wanted, move |on| {
            if let Some(controller) = &controller {
                controller.set(*on);
            }
        });
    }
    #[cfg(target_os = "android")]
    let _ = wanted;
}

const CAPTURE: &str = "Crash capture";
const TITLE: &str = "Capture crashes";
const NOTE: &str = "On Linux, capture saves a local minidump if Peersus or this window crashes. Minidumps contain process memory; share them only with someone you trust. Development text reports are separate from this switch.";
const PRIVACY: &str = "Reports stay on this device. Older reports are removed automatically.";
const OPEN_FOLDER: &str = "Open folder";
const REFRESH: &str = "Refresh reports";
const DELETE: &str = "Delete reports";
const NONE: &str = "No crash reports.";
const NO_REPORT_FOLDER: &str = "Crash reports are not kept on this device";
const LOCAL: &str = "Local diagnostics";
const TIMELINE: &str = "Session timeline";
const COPY: &str = "Copy diagnostic summary";
const SUMMARY_PRIVACY: &str = "The summary includes build and renderer details, capture states, report and extension counts, and the session timeline. It excludes names, paths and credentials. Nothing is sent automatically.";
const TIMELINE_PRIVACY: &str = "The timeline contains application event types and elapsed times only. It does not include extension messages, process names, paths or credentials. Nothing is sent automatically.";
const NO_EVENTS: &str = "No session events yet.";

/// What the Extensions place knows about the extensions, for the summary: how many are installed and running, and the longest a
/// process of one took to start. No name of an extension is here: a summary carries nothing of what one says or is called.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Extensions {
    pub installed: usize,
    pub running: usize,
    pub slowest_start_ms: Option<u32>,
}

/// What the person reads for how capture of one program stands.
fn status_words(state: CaptureState) -> &'static str {
    match state {
        CaptureState::Off => "Off",
        CaptureState::Starting => "Starting…",
        CaptureState::Watching => "Watching",
        CaptureState::NotThisSystem => "Crash capture is available on Linux only",
        CaptureState::Missing => "The crash capture program is not installed beside Peersus",
        CaptureState::NotStarted => "The crash capture program did not start",
        CaptureState::Refused => {
            "The system does not allow crash capture (ptrace is restricted, or a debugger is attached)"
        }
    }
}

/// A size in the units a person reads.
fn size_words(bytes: u64) -> String {
    const KIB: u64 = 1024;
    const MIB: u64 = KIB * 1024;
    if bytes >= MIB {
        format!("{:.1} MiB", bytes as f64 / MIB as f64)
    } else {
        format!("{} KiB", bytes.div_ceil(KIB))
    }
}

/// Everything the page and the summary it copies are made of, gathered where the settings page already has it.
#[derive(Clone, PartialEq)]
pub struct Facts {
    /// The version and build of the window, as About shows it.
    pub version: String,
    /// The saved renderer preference. It may not match the backend in use.
    pub renderer: Renderer,
    pub extensions: Extensions,
}

fn active_renderer_line(language: i18n::Language, active: Option<RendererBackend>) -> String {
    active.map_or_else(
        || i18n::translate(language, renderer_settings::NO_NATIVE_RENDERER).to_owned(),
        |backend| {
            i18n::format(
                language,
                "Renderer: {renderer}",
                &[("renderer", renderer_settings::name_in(backend, language))],
            )
        },
    )
}

fn renderer_line(
    language: i18n::Language,
    active: Option<RendererBackend>,
    saved: Renderer,
) -> String {
    if let Some(active) = active
        && renderer_settings::preference(saved).backend() != Some(active)
    {
        i18n::format(
            language,
            "Renderer: {renderer} (preference: {preference})",
            &[
                ("renderer", renderer_settings::name_in(active, language)),
                (
                    "preference",
                    renderer_settings::choice_name_in(saved, language),
                ),
            ],
        )
    } else {
        active_renderer_line(language, active)
    }
}

/// The summary the Copy button writes, in the person's language: what this build is, how capture stands for each program, what
/// the diagnostics folder holds, and the timeline. Nothing private: no path, no report's file name, no extension's name, and
/// nothing any extension or other device said.
fn summary(
    language: i18n::Language,
    facts: &Facts,
    renderer: Option<&RendererStatus>,
    owner: CaptureState,
    window: CaptureState,
    reports: usize,
    timeline: &[TimelineEntry],
) -> String {
    let mut lines = vec![
        i18n::format(
            language,
            "Peersus {version}",
            &[("version", &facts.version)],
        ),
        i18n::format(
            language,
            "Channel: {channel}",
            &[("channel", peersus_app::app_update::CHANNEL)],
        ),
        i18n::format(
            language,
            "Platform: {platform}",
            &[(
                "platform",
                &format!("{} {}", std::env::consts::OS, std::env::consts::ARCH),
            )],
        ),
        active_renderer_line(language, renderer.map(|status| status.active)),
        i18n::format(
            language,
            "Saved preference: {renderer}",
            &[(
                "renderer",
                renderer_settings::choice_name_in(facts.renderer, language),
            )],
        ),
    ];
    lines.extend(
        renderer
            .into_iter()
            .flat_map(|status| renderer_settings::startup_notes(status, language)),
    );
    lines.extend([
        i18n::format(
            language,
            "Peersus core: {state}",
            &[("state", i18n::translate(language, status_words(owner)))],
        ),
        i18n::format(
            language,
            "This window: {state}",
            &[("state", i18n::translate(language, status_words(window)))],
        ),
        i18n::format(
            language,
            "Extensions: {running} running of {installed}",
            &[
                ("running", &facts.extensions.running.to_string()),
                ("installed", &facts.extensions.installed.to_string()),
            ],
        ),
    ]);
    if let Some(ms) = facts.extensions.slowest_start_ms {
        lines.push(i18n::format(
            language,
            "Slowest extension start: {ms} ms",
            &[("ms", &ms.to_string())],
        ));
    }
    lines.push(i18n::format(
        language,
        "Crash reports: {count}",
        &[("count", &reports.to_string())],
    ));
    lines.push(i18n::translate(language, TIMELINE).to_owned());
    lines.extend(timeline.iter().map(|entry| {
        i18n::format(
            language,
            "{ms} ms · {event}",
            &[
                ("ms", &entry.ms.to_string()),
                ("event", i18n::translate(language, &entry.kind)),
            ],
        )
    }));
    lines.join("\n")
}

#[derive(PartialEq)]
pub struct DiagnosticsPage {
    pub link: Link,
    pub palette: Palette,
    pub state: DiagnosticsState,
    pub capture_on: bool,
    pub facts: Facts,
}

impl Component for DiagnosticsPage {
    fn render(&self) -> impl IntoElement {
        let palette = self.palette;
        // The folder is read again each time the page is shown: a window that crashed left a report the owner did not see.
        let refresh = self.link.clone();
        use_hook(move || refresh.send(Command::RefreshDiagnostics {}));
        let window = try_consume_context::<WindowCapture>()
            .map_or(CaptureState::Off, |capture| *capture.0.read());
        let renderer = use_try_consume::<State<RendererStatus>>();
        let renderer = renderer.as_ref().map(|renderer| renderer.read());
        let renderer = renderer.as_deref();
        let language = i18n::language();
        let fact = |name: &'static str, value: String| -> Element {
            rect()
                .width(Size::fill())
                .horizontal()
                .content(Content::flex())
                .spacing(12.)
                .child(
                    label()
                        .text(i18n::tr(name))
                        .color(palette.muted)
                        .font_size(14.)
                        .width(Size::flex(1.)),
                )
                .child(
                    label()
                        .text(value)
                        .color(palette.text)
                        .font_size(14.)
                        .max_width(Size::percent(60.)),
                )
                .into()
        };
        let mut capture = card(palette)
            .child(heading(palette, CAPTURE))
            .child(
                ToggleRow {
                    link: self.link.clone(),
                    palette,
                    text: TITLE,
                    note: NOTE,
                    on: self.capture_on,
                    which: Preference::CrashCapture,
                }
                .body(),
            )
            .child(fact(
                "Peersus core",
                i18n::tr(status_words(self.state.owner)).to_owned(),
            ))
            .child(fact(
                "This window",
                i18n::tr(status_words(window)).to_owned(),
            ))
            .child(heading(palette, "Crash reports").font_size(14.))
            .maybe_child(self.state.reports.is_empty().then(|| {
                label()
                    .text(i18n::tr(if self.state.folder.is_some() {
                        NONE
                    } else {
                        NO_REPORT_FOLDER
                    }))
                    .color(palette.muted)
                    .font_size(13.)
            }));
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |elapsed| elapsed.as_secs());
        for report in &self.state.reports {
            capture = capture.child(
                rect()
                    .width(Size::fill())
                    .horizontal()
                    .content(Content::flex())
                    .spacing(12.)
                    .child(
                        text::caption(report.file.clone())
                            .width(Size::flex(1.))
                            .text_overflow(TextOverflow::Ellipsis)
                            .color(palette.text)
                            .font_size(13.),
                    )
                    .child(
                        label()
                            .text(format!(
                                "{} · {}",
                                view::seen_words_in(language, Some(report.unix_seconds), now),
                                size_words(report.bytes)
                            ))
                            .color(palette.muted)
                            .font_size(13.),
                    ),
            );
        }
        let mut buttons = rect()
            .width(Size::fill())
            .horizontal()
            .content(Content::wrap_spacing(8.))
            .spacing(8.);
        if let Some(folder) = self.state.folder.clone() {
            let opener = try_consume_context::<crate::link::UrlOpener>();
            buttons = buttons.child(
                Button::new()
                    .on_press(move |_| {
                        let url = format!("file://{}", folder.display());
                        match &opener {
                            Some(opener) => {
                                let _ = opener.open(&url);
                            }
                            #[cfg(not(target_os = "android"))]
                            None => Platform::get().open_url(url),
                            #[cfg(target_os = "android")]
                            None => {}
                        }
                    })
                    .child(text::caption(i18n::tr(OPEN_FOLDER).to_owned())),
            );
            let link = self.link.clone();
            buttons = buttons.child(
                Button::new()
                    .enabled(!self.link.read_only())
                    .on_press(move |_| link.send(Command::RefreshDiagnostics {}))
                    .child(text::caption(i18n::tr(REFRESH).to_owned())),
            );
        }
        // Always there, as Open folder and Refresh are: with nothing to delete it is shown and cannot be pressed.
        let link = self.link.clone();
        buttons = buttons.child(
            Button::new()
                .enabled(!self.state.reports.is_empty() && !self.link.read_only())
                .on_press(move |_| link.send(Command::DeleteCrashReports {}))
                .child(text::caption(i18n::tr(DELETE).to_owned())),
        );
        // The summary is made here, from what is on screen and the owner's timeline, and written to the clipboard off the thread
        // that draws; nothing about where it went is kept.
        let copy_text = summary(
            language,
            &self.facts,
            renderer,
            self.state.owner,
            window,
            self.state.reports.len(),
            &self.state.timeline,
        );
        let copy = move |_| {
            // Written where the clipboard's own thread answers: the text moves into the task, so nothing borrowed from this draw
            // outlives it.
            let text = copy_text.clone();
            spawn(async move {
                let _ = Clipboard::set_text(text).await;
            });
        };
        let mut timeline = card(palette)
            .child(heading(palette, TIMELINE))
            .child(
                label()
                    .text(i18n::tr(TIMELINE_PRIVACY))
                    .color(palette.muted)
                    .font_size(12.),
            )
            .maybe_child(self.state.timeline.is_empty().then(|| {
                label()
                    .text(i18n::tr(NO_EVENTS))
                    .color(palette.muted)
                    .font_size(13.)
            }));
        for entry in self
            .state
            .timeline
            .iter()
            .rev()
            .take(peersus_diagnostics::trail::CAPACITY)
        {
            timeline = timeline.child(
                rect()
                    .width(Size::fill())
                    .horizontal()
                    .spacing(12.)
                    .cross_align(Alignment::Center)
                    .child(
                        mono(format!("{} ms", entry.ms), palette.muted, 11.).width(Size::px(96.)),
                    )
                    .child(
                        label()
                            .text(i18n::tr(&entry.kind).to_owned())
                            .color(palette.text)
                            .font_size(13.),
                    ),
            );
        }
        rect()
            .width(Size::fill())
            .spacing(14.)
            .child(
                capture
                    .child(
                        label()
                            .text(i18n::tr(PRIVACY))
                            .color(palette.muted)
                            .font_size(12.),
                    )
                    .child(buttons),
            )
            .child(
                card(palette)
                    .child(heading(palette, LOCAL))
                    .child(
                        label()
                            .text(renderer_line(
                                language,
                                renderer.map(|status| status.active),
                                self.facts.renderer,
                            ))
                            .color(palette.text)
                            .font_size(14.),
                    )
                    .children(
                        renderer
                            .into_iter()
                            .flat_map(|status| renderer_settings::startup_notes(status, language))
                            .map(|note| label().text(note).color(palette.muted).font_size(13.)),
                    )
                    .child(
                        label()
                            .text(i18n::tr(SUMMARY_PRIVACY))
                            .color(palette.muted)
                            .font_size(12.),
                    )
                    .child(
                        Button::new()
                            .enabled(!self.link.read_only())
                            .on_press(copy)
                            .child(text::caption(i18n::tr(COPY).to_owned())),
                    ),
            )
            .child(timeline)
    }
}

fn heading(palette: Palette, title: &'static str) -> Label {
    label()
        .text(i18n::tr(title))
        .color(palette.text)
        .font_size(16.)
        .font_weight(FontWeight::BOLD)
}

fn card(palette: Palette) -> Rect {
    rect()
        .width(Size::fill())
        .padding(18.)
        .spacing(8.)
        .corner_radius(12.)
        .background(palette.surface)
        .border(
            Border::new()
                .fill(palette.border)
                .width(1.)
                .alignment(BorderAlignment::Inner),
        )
}

/// What the Diagnostics page gives Settings search.
pub fn search(index: &mut crate::settings_index::Index) {
    index.add(TITLE, index.tr(NOTE));
    let actions = [OPEN_FOLDER, REFRESH, DELETE]
        .iter()
        .map(|label| index.tr(label))
        .collect::<Vec<_>>()
        .join(" · ");
    index.add("Crash reports", actions);
    index.add(TIMELINE, index.tr(TIMELINE_PRIVACY));
    index.add(COPY, index.tr(SUMMARY_PRIVACY));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_read_in_kibibytes_then_mebibytes() {
        assert_eq!(size_words(1), "1 KiB");
        assert_eq!(size_words(1024), "1 KiB");
        assert_eq!(size_words(1025), "2 KiB");
        assert_eq!(size_words(3 * 1024 * 1024 + 512 * 1024), "3.5 MiB");
    }

    #[test]
    fn every_capture_state_has_its_own_sentence() {
        let all = [
            CaptureState::Off,
            CaptureState::Starting,
            CaptureState::Watching,
            CaptureState::NotThisSystem,
            CaptureState::Missing,
            CaptureState::NotStarted,
            CaptureState::Refused,
        ];
        let words: std::collections::BTreeSet<&str> =
            all.iter().map(|state| status_words(*state)).collect();
        assert_eq!(words.len(), all.len());
    }

    /// Every word the timeline can hold, and every line the copied summary is made of, is a message of the template: a
    /// translation can reach all of it, and the English is never written here alone.
    #[test]
    fn the_timeline_and_the_summary_are_made_of_template_messages() {
        use peersus_diagnostics::trail;
        for kind in trail::ALL {
            assert!(
                i18n::has(kind),
                "the timeline word is not a message: {kind}"
            );
        }
        for message in [
            CAPTURE,
            TITLE,
            NOTE,
            REFRESH,
            NO_REPORT_FOLDER,
            NO_EVENTS,
            PRIVACY,
            LOCAL,
            TIMELINE,
            COPY,
            SUMMARY_PRIVACY,
            TIMELINE_PRIVACY,
            "Peersus {version}",
            "Channel: {channel}",
            "Platform: {platform}",
            "Renderer: {renderer}",
            "Renderer: {renderer} (preference: {preference})",
            "Saved preference: {renderer}",
            renderer_settings::NO_NATIVE_RENDERER,
            "Peersus core: {state}",
            "This window: {state}",
            "Extensions: {running} running of {installed}",
            "Slowest extension start: {ms} ms",
            "Crash reports: {count}",
            "{ms} ms · {event}",
        ] {
            assert!(
                i18n::has(message),
                "not a message of the template: {message}"
            );
        }
    }

    /// The summary a person copies reads as one line per fact and one per event, in the person's language, with nothing of a
    /// report's file name in it.
    #[test]
    fn the_summary_says_each_fact_once_and_nothing_private() {
        let facts = Facts {
            version: "0.1.0 (build 7)".to_owned(),
            renderer: Renderer::Auto,
            extensions: Extensions {
                installed: 2,
                running: 1,
                slowest_start_ms: Some(182),
            },
        };
        let timeline = vec![
            TimelineEntry {
                ms: 0,
                kind: peersus_diagnostics::trail::SESSION_STARTED.to_owned(),
            },
            TimelineEntry {
                ms: 1500,
                kind: peersus_diagnostics::trail::EXTENSION_CONNECTED.to_owned(),
            },
        ];
        let text = summary(
            i18n::Language::ENGLISH,
            &facts,
            Some(&RendererStatus {
                preference: RendererPreference::Auto,
                environment_override: None,
                active: RendererBackend::Vulkan,
                startup_failures: vec![],
                recovered_from: None,
            }),
            CaptureState::Watching,
            CaptureState::Missing,
            3,
            &timeline,
        );
        for line in [
            "Peersus 0.1.0 (build 7)",
            "Channel: stable",
            "Renderer: Vulkan",
            "Saved preference: Automatic",
            "Peersus core: Watching",
            "This window: The crash capture program is not installed beside Peersus",
            "Extensions: 1 running of 2",
            "Slowest extension start: 182 ms",
            "Crash reports: 3",
            "Session timeline",
            "0 ms · Session started",
            "1500 ms · An extension connected",
        ] {
            assert!(
                text.lines().any(|read| read == line),
                "the summary lacks {line:?}: {text}"
            );
        }
        assert!(
            !text.contains("crash-"),
            "a report's file name is not in the summary: {text}"
        );
        assert!(text.starts_with("Peersus 0.1.0 (build 7)\n"), "{text}");
        // Every line that names a thing a person reads is a template message; the fact values may be anything.
        assert_eq!(text.lines().count(), 13, "{text}");
    }

    #[test]
    fn the_summary_does_not_infer_a_renderer_from_the_saved_preference() {
        let facts = Facts {
            version: "0.1.0".to_owned(),
            renderer: Renderer::Vulkan,
            extensions: Extensions::default(),
        };
        let text = summary(
            i18n::Language::ENGLISH,
            &facts,
            None,
            CaptureState::Off,
            CaptureState::Off,
            0,
            &[],
        );
        assert!(text.contains("This window does not report a native renderer."));
        assert!(text.contains("Saved preference: Vulkan"));
        assert!(!text.contains("Renderer:"));
        assert_eq!(
            renderer_line(i18n::Language::ENGLISH, None, facts.renderer),
            "This window does not report a native renderer."
        );
        assert_eq!(
            renderer_line(
                i18n::Language::ENGLISH,
                Some(RendererBackend::Vulkan),
                facts.renderer,
            ),
            "Renderer: Vulkan"
        );
    }
}
