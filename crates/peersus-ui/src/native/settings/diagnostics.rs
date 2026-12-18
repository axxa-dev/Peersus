//! Desktop crash capture, local reports, and a summary limited to public build facts and the owner's event vocabulary.
#[cfg(test)]
mod tests;

use super::{
    super::{
        Action,
        flow::{Flow, Overflow},
        room::Cx,
        shell::Frame,
    },
    about::tab::Notice,
};
use crate::{
    i18n::{self, Language},
    link::{Link, Platform, UrlOpener},
    view::{self, View},
};
use peersus_core::{
    config::{Renderer, SettingsPatch},
    model::{CaptureState, Command, TimelineEntry},
};
use peersus_diagnostics::trail;
use xen::{
    Align, Backend, Editor, Element, Event, Keystroke, Redraw, RendererFailure, RendererStatus,
};
use xen_kit::{GlideState, OverflowLine};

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

const NO_RENDERER: &str = "This window does not report a native renderer.";
const NO_FOLDER: &str = "The folder could not be opened";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Act {
    Capture,
    Report(usize),
    Open,
    Refresh,
    Delete,
    Copy,
}

fn action(act: Act) -> Action {
    Action::Settings(super::Act::Diagnostics(act))
}

struct Report {
    detail: String,
    slide: GlideState,
}

#[derive(Default)]
pub(crate) struct State {
    link: Option<Link>,
    opener: Option<UrlOpener>,
    #[cfg(not(target_os = "android"))]
    controller: Option<peersus_diagnostics::crash_watch::Controller>,
    wanted: bool,
    renderer: Option<RendererStatus>,
    drawn: bool,
    open: bool,
    background: bool,
    shown: Option<i18n::Shown>,
    reports: Vec<Report>,
    events: Vec<(String, &'static str)>,
    graphics: Vec<String>,
    note: Notice,
}

impl State {
    pub(in super::super) fn platform(&mut self, platform: &Platform) {
        self.opener.clone_from(&platform.open_url);
    }

    pub(in super::super) fn focus(&mut self, focused: bool) {
        self.background = !focused;
    }

    /// The window can crash independently of the owner, whether or not this tab is open.
    pub(in super::super) fn mounted(&mut self, redraw: Redraw, link: Option<&Link>) {
        self.link = link.cloned();
        #[cfg(not(target_os = "android"))]
        if let Some(link) = link.filter(|link| link.external_input_error().is_none())
            && let Some(data) = peersus_app::instance::data_directory()
        {
            use peersus_diagnostics::crash_watch;
            let controller =
                crash_watch::Controller::new("peersus-ui", crash_watch::folder(&data), move |_| {
                    redraw.request()
                });
            self.wanted = link.client().snapshot().settings.crash_capture;
            controller.set(self.wanted);
            self.controller = Some(controller);
        }
        #[cfg(target_os = "android")]
        let _ = redraw;
    }

    pub(in super::super) fn refreshed(&mut self, view: &View, _link: Option<&Link>) {
        if self.wanted != view.settings.crash_capture {
            self.wanted = view.settings.crash_capture;
            #[cfg(not(target_os = "android"))]
            if let Some(controller) = &self.controller {
                controller.set(self.wanted);
            }
        }
        self.shown = None;
    }

    pub(in super::super) fn renderer_changed(&mut self, status: &RendererStatus) {
        self.renderer = Some(status.clone());
        self.shown = None;
    }

    fn window(&self) -> CaptureState {
        #[cfg(not(target_os = "android"))]
        if let Some(controller) = &self.controller {
            return peersus_app::crash_capture::state(controller.status());
        }
        CaptureState::Off
    }

    fn read_only(&self) -> bool {
        self.link
            .as_ref()
            .is_some_and(|link| link.external_input_error().is_some())
    }

    /// Keep a snapshot's presentation across frames while the reports are being read.
    fn prepare(&mut self, view: &View, shown: i18n::Shown) {
        if self.shown == Some(shown) {
            return;
        }
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |time| time.as_secs());
        self.reports = view
            .diagnostics
            .reports
            .iter()
            .map(|report| Report {
                detail: format!(
                    "{} · {}",
                    view::seen_words_in(shown.language, Some(report.unix_seconds), now),
                    size_words(report.bytes)
                ),
                slide: GlideState::default(),
            })
            .collect();
        self.events = timeline(view)
            .rev()
            .map(|(entry, key)| (format!("{} ms", entry.ms), key))
            .collect();
        self.graphics = renderer_lines(
            shown.language,
            self.renderer.as_ref(),
            Some(view.settings.renderer),
        );
        self.shown = Some(shown);
    }

    pub(in super::super) fn event(&mut self, act: Act, event: Event, cx: &mut Cx<'_>) -> bool {
        // The tab itself is desktop-only. Clipboard access goes through the host on every platform.
        if cfg!(target_os = "android") && act != Act::Copy {
            return false;
        }
        if let Act::Report(index) = act {
            return self
                .reports
                .get_mut(index)
                .is_some_and(|report| OverflowLine::changed(&event, &mut report.slide));
        }
        let (Event::Press, Some(view)) = (event, cx.view) else {
            return false;
        };
        if self.read_only() {
            return false;
        }
        match act {
            Act::Capture => cx.ask(Command::PatchSettings {
                patch: Box::new(SettingsPatch {
                    crash_capture: Some(!view.settings.crash_capture),
                    ..Default::default()
                }),
            }),
            Act::Open => {
                let Some(folder) = &view.diagnostics.folder else {
                    return false;
                };
                match url::Url::from_file_path(folder) {
                    Ok(url) => self
                        .note
                        .open(cx, self.opener.as_ref(), url.as_str(), NO_FOLDER),
                    Err(()) => self.note.set(Some(NO_FOLDER)),
                }
            }
            Act::Refresh if view.diagnostics.folder.is_some() => {
                cx.ask(Command::RefreshDiagnostics {})
            }
            Act::Delete if !view.diagnostics.reports.is_empty() => {
                cx.ask(Command::DeleteCrashReports {})
            }
            Act::Copy => {
                let words = summary(view, self.renderer.as_ref(), self.window());
                self.note.set(
                    (!xen::clipboard::write(&words)).then_some("Could not write to the clipboard"),
                );
            }
            _ => return false,
        }
        true
    }

    pub(in super::super) fn editor(&mut self) -> Option<(Act, &mut Editor)> {
        None
    }
    pub(in super::super) fn key(&mut self, _key: &Keystroke<'_>, _cx: &mut Cx<'_>) -> bool {
        false
    }
}

fn backend_name(language: Language, backend: Backend) -> &'static str {
    match backend {
        Backend::OpenGl if cfg!(target_os = "android") => "OpenGL ES",
        Backend::OpenGl => "OpenGL",
        Backend::Software => i18n::translate(language, "Software"),
        Backend::Vulkan => "Vulkan",
    }
}

fn saved_backend(saved: Renderer) -> Option<Backend> {
    match saved {
        Renderer::Auto => None,
        Renderer::Software => Some(Backend::Software),
        Renderer::OpenGl => Some(Backend::OpenGl),
        Renderer::Vulkan => Some(Backend::Vulkan),
    }
}

fn saved_name(language: Language, saved: Renderer) -> &'static str {
    saved_backend(saved).map_or_else(
        || i18n::translate(language, "Automatic"),
        |backend| backend_name(language, backend),
    )
}

/// The saved choice never stands in for a live renderer. A presentation failure means recovery, not startup failure.
fn renderer_lines(
    language: Language,
    status: Option<&RendererStatus>,
    saved: Option<Renderer>,
) -> Vec<String> {
    let Some(status) = status else {
        return vec![i18n::translate(language, NO_RENDERER).to_owned()];
    };
    let active = backend_name(language, status.active);
    let first = if let Some(preference) = saved
        .filter(|&choice| saved_backend(choice) != Some(status.active))
        .map(|choice| saved_name(language, choice))
    {
        i18n::format(
            language,
            "Renderer: {renderer} (preference: {preference})",
            &[("renderer", active), ("preference", preference)],
        )
    } else {
        i18n::format(language, "Renderer: {renderer}", &[("renderer", active)])
    };
    let mut lines = vec![first];
    for &(backend, failure) in &status.failures {
        let key = match failure {
            RendererFailure::NotCompiled => "{renderer} is not included in this build.",
            RendererFailure::SoftwareAdapter => {
                "Automatic selection skipped the basic {renderer} software adapter."
            }
            RendererFailure::Presentation => {
                "{renderer} stopped working while this window was open."
            }
            _ => "{renderer} could not start on this display.",
        };
        lines.push(i18n::format(
            language,
            key,
            &[("renderer", backend_name(language, backend))],
        ));
    }
    lines
}

/// Keep the same bounded, closed vocabulary for both the screen and the clipboard.
fn timeline(view: &View) -> impl DoubleEndedIterator<Item = (&TimelineEntry, &'static str)> {
    view.diagnostics
        .timeline
        .iter()
        .rev()
        .take(trail::CAPACITY)
        .rev()
        .filter_map(|entry| {
            trail::ALL
                .iter()
                .copied()
                .find(|&kind| kind == entry.kind)
                .map(|key| (entry, key))
        })
}

/// The summary deliberately never takes report paths, device or extension names, transfer data, or free-form messages.
fn summary(view: &View, renderer: Option<&RendererStatus>, window: CaptureState) -> String {
    let language = i18n::shown(&view.languages).language;
    let diagnostics = &view.diagnostics;
    let mut lines = vec![
        i18n::format(
            language,
            "Peersus {version}",
            &[("version", view::running_version(&view.update))],
        ),
        i18n::format(
            language,
            "Channel: {channel}",
            &[("channel", peersus_app::app_update::BUILD_CHANNEL.name())],
        ),
        i18n::format(
            language,
            "Platform: {platform}",
            &[(
                "platform",
                &format!("{} {}", std::env::consts::OS, std::env::consts::ARCH),
            )],
        ),
    ];
    let mut renderer_lines = renderer_lines(language, renderer, None);
    renderer_lines.insert(
        1,
        i18n::format(
            language,
            "Saved preference: {renderer}",
            &[("renderer", saved_name(language, view.settings.renderer))],
        ),
    );
    lines.extend(renderer_lines);
    for (key, state) in [
        ("Peersus core: {state}", diagnostics.owner),
        ("This window: {state}", window),
    ] {
        lines.push(i18n::format(
            language,
            key,
            &[("state", i18n::translate(language, status_words(state)))],
        ));
    }
    let running = view
        .plugins
        .iter()
        .filter(|plugin| plugin.status == peersus_core::model::PluginStatus::Running);
    lines.push(i18n::format(
        language,
        "Extensions: {running} running of {installed}",
        &[
            ("running", &running.clone().count().to_string()),
            ("installed", &view.plugins.len().to_string()),
        ],
    ));
    if let Some(ms) = running.filter_map(|plugin| plugin.started_in_ms).max() {
        lines.push(i18n::format(
            language,
            "Slowest extension start: {ms} ms",
            &[("ms", &ms.to_string())],
        ));
    }
    lines.push(i18n::format(
        language,
        "Crash reports: {count}",
        &[("count", &diagnostics.reports.len().to_string())],
    ));
    lines.push(i18n::translate(language, TIMELINE).to_owned());
    for (entry, key) in timeline(view) {
        lines.push(i18n::format(
            language,
            "{ms} ms · {event}",
            &[
                ("ms", &entry.ms.to_string()),
                ("event", i18n::translate(language, key)),
            ],
        ));
    }
    lines.join("\n")
}

impl Frame<'_> {
    pub(in super::super) fn settings_diagnostics_in(
        &mut self,
        view: &View,
        flow: &mut Flow,
        state: &mut State,
    ) {
        if cfg!(target_os = "android") {
            return;
        }
        state.prepare(view, self.tab_language(view));
        if flow.draw && !state.open {
            if let Some(link) = &state.link
                && !state.read_only()
            {
                link.send(Command::RefreshDiagnostics {});
            }
            state.open = true;
        }
        state.drawn |= flow.draw;
        let palette = self.palette;
        let diagnostics = &view.diagnostics;
        let enabled = !state.read_only();
        let window = state.window();
        let reduced = view.settings.reduced_motion || state.background;
        let note = state.note.read();
        self.card(flow, |frame, flow| {
            frame.words(flow, frame.tr(CAPTURE), 16., palette.text, true);
            flow.gap(10.);
            frame.tab_toggle(
                flow,
                TITLE,
                frame.tr(NOTE),
                view.settings.crash_capture,
                super::Act::Diagnostics(Act::Capture),
                enabled,
            );
            for (name, state) in [("Peersus core", diagnostics.owner), ("This window", window)] {
                flow.gap(8.);
                frame.capture_status(flow, name, state);
            }
            flow.gap(14.);
            frame.words(flow, frame.tr("Crash reports"), 14., palette.text, true);
            if diagnostics.reports.is_empty() {
                flow.gap(8.);
                let message = if diagnostics.folder.is_some() {
                    NONE
                } else {
                    NO_REPORT_FOLDER
                };
                frame.words(flow, frame.tr(message), 13., palette.muted, false);
            }
            for (index, (report, row)) in diagnostics
                .reports
                .iter()
                .zip(&mut state.reports)
                .enumerate()
            {
                flow.gap(6.);
                let detail_width = frame.width(&row.detail, 13., false) + 2.;
                let stacked = flow.w < detail_width + 140.;
                let area = flow.take(20.);
                let detail = if stacked {
                    flow.take(19.)
                } else {
                    area.at(area.w - detail_width, 0., detail_width, area.h)
                };
                if flow.draw {
                    let name = if stacked {
                        area
                    } else {
                        area.at(0., 0., area.w - detail_width - 12., area.h)
                    };
                    let id = action(Act::Report(index));
                    Overflow {
                        text: &report.file,
                        size: 13.,
                        colour: palette.text,
                        bold: false,
                        automatic: false,
                        reduced,
                    }
                    .paint(frame, name, id, &mut row.slide);
                    if reduced {
                        frame.tip(id, name, &report.file);
                    }
                    frame.line(detail, &row.detail, 13., palette.muted, false, Align::Start);
                }
            }
            flow.gap(10.);
            frame.words(flow, frame.tr(PRIVACY), 12., palette.muted, false);
            flow.gap(10.);
            let controls = [
                (OPEN_FOLDER, action(Act::Open), enabled),
                (REFRESH, action(Act::Refresh), enabled),
                (
                    DELETE,
                    action(Act::Delete),
                    enabled && !diagnostics.reports.is_empty(),
                ),
            ];
            frame.tab_actions(
                flow,
                if diagnostics.folder.is_some() {
                    &controls
                } else {
                    &controls[2..]
                },
            );
            if let Some(note) = note {
                flow.gap(6.);
                frame.words(flow, frame.tr(note), 13., palette.bad, false);
            }
        });
        flow.gap(14.);
        self.card(flow, |frame, flow| {
            frame.words(flow, frame.tr(LOCAL), 16., palette.text, true);
            for (i, words) in state.graphics.iter().enumerate() {
                flow.gap(8.);
                frame.words(
                    flow,
                    words,
                    14.,
                    if i == 0 { palette.text } else { palette.muted },
                    false,
                );
            }
            flow.gap(8.);
            frame.words(flow, frame.tr(SUMMARY_PRIVACY), 12., palette.muted, false);
            flow.gap(10.);
            frame.tab_actions(flow, &[(COPY, action(Act::Copy), enabled)]);
        });
        flow.gap(14.);
        self.card(flow, |frame, flow| {
            frame.words(flow, frame.tr(TIMELINE), 16., palette.text, true);
            flow.gap(8.);
            frame.words(flow, frame.tr(TIMELINE_PRIVACY), 12., palette.muted, false);
            if state.events.is_empty() {
                flow.gap(8.);
                frame.words(flow, frame.tr(NO_EVENTS), 13., palette.muted, false);
            }
            for (time, key) in &state.events {
                flow.gap(7.);
                let left = flow.w.min(106.);
                let mut words = Flow {
                    x: flow.x + left,
                    y: flow.y,
                    w: (flow.w - left).max(0.),
                    draw: flow.draw,
                };
                frame.words(&mut words, frame.tr(key), 13., palette.text, false);
                let area = flow.take((words.y - flow.y).max(18.));
                if flow.draw {
                    frame
                        .label(time, 11., palette.muted, false)
                        .shrink_to_fit(9.)
                        .paint(frame.scene, area.at(0., 0., left - 6., area.h));
                }
            }
        });
    }

    fn capture_status(&mut self, flow: &mut Flow, name: &str, state: CaptureState) {
        let status = self.tr(status_words(state));
        let width = if self.form == crate::view::Form::Wide {
            self.width(status, 14. * self.scene.text_scale, false)
                .ceil()
                .min(flow.w * 0.6)
        } else {
            flow.w * 0.6 - 6.
        };
        let mut label = Flow {
            x: flow.x,
            y: flow.y,
            w: flow.w - width - 12.,
            draw: flow.draw,
        };
        let mut value = Flow {
            x: flow.x + flow.w - width,
            y: flow.y,
            w: width,
            draw: flow.draw,
        };
        self.words(&mut label, self.tr(name), 14., self.palette.muted, false);
        self.words(&mut value, status, 14., self.palette.text, false);
        flow.y = label.y.max(value.y);
    }

    pub(in super::super) fn settings_diagnostics_over(&mut self, view: &View, state: &mut State) {
        if view.settings.reduced_motion
            && let Some(id @ Action::Settings(super::Act::Diagnostics(Act::Report(_)))) =
                self.scene.feedback.pressed
        {
            self.held_tip(id);
        }
        state.open = std::mem::take(&mut state.drawn);
        if !state.open {
            state.shown = None;
        }
        for report in &mut state.reports {
            report.slide.finish_frame();
        }
    }
}
