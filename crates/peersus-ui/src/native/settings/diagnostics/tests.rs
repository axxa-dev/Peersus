use super::{super::about::testing::*, *};
use crate::{native::App, view::SettingsTab};
use peersus_api::manifest::{Execution, Manifest};
use peersus_core::{
    model::{CrashReport, DiagnosticsState, PluginInfo, PluginStatus, Standing},
    plugins::PluginId,
};
use std::sync::{Arc, Mutex};
use xen::{RendererFailure, Role, Scroll, Value};

fn report(file: &str, bytes: u64) -> CrashReport {
    CrashReport {
        file: file.into(),
        bytes,
        unix_seconds: 1_700_000_000,
        text: file.ends_with(".txt"),
    }
}

fn diagnostics() -> DiagnosticsState {
    DiagnosticsState {
        owner: CaptureState::Watching,
        reports: vec![
            report("crash-peersus-000123.dmp", 4096),
            report("incident-0000000000000001.txt", 512),
        ],
        folder: Some(std::path::PathBuf::from("/nonexistent/diagnostics folder")),
        timeline: vec![
            TimelineEntry {
                ms: 0,
                kind: trail::SESSION_STARTED.into(),
            },
            TimelineEntry {
                ms: 182,
                kind: trail::EXTENSION_CONNECTED.into(),
            },
        ],
    }
}

fn recovered() -> RendererStatus {
    RendererStatus {
        active: Backend::Software,
        software_adapter: false,
        failures: vec![
            (Backend::OpenGl, RendererFailure::Device),
            (Backend::Vulkan, RendererFailure::Presentation),
        ],
    }
}

#[test]
fn metal_preference_is_distinct_from_a_fallback_renderer() {
    let status = RendererStatus {
        active: Backend::Metal,
        software_adapter: false,
        failures: Vec::new(),
    };
    let lines = |status| renderer_lines(Language::ENGLISH, Some(status), Some(Renderer::Metal));
    assert_eq!(lines(&status), ["Renderer: Metal"]);
    let fallback = RendererStatus {
        active: Backend::Software,
        software_adapter: false,
        failures: vec![(Backend::Metal, RendererFailure::Device)],
    };
    assert_eq!(
        lines(&fallback),
        [
            "Renderer: Software (preference: Metal)",
            "Metal could not start on this display.",
        ]
    );
}

#[test]
fn native_report_controls_use_the_actual_folder_and_live_renderer() {
    for size in SIZES {
        let mut fixture = snapshot();
        fixture.diagnostics = diagnostics();
        fixture.settings.crash_capture = true;
        let addresses = Arc::new(Mutex::new(Vec::new()));
        let trace = addresses.clone();
        let platform = Platform {
            open_url: Some(UrlOpener(Arc::new(move |url| {
                trace.lock().unwrap().push(url.to_owned());
                true
            }))),
            ..Default::default()
        };
        let mut app = App::showing(View::of(&fixture));
        xen::Render::renderer_changed(
            &mut app,
            RendererStatus {
                active: Backend::Vulkan,
                software_adapter: false,
                failures: vec![],
            },
        );
        let mut host = on(app, SettingsTab::Diagnostics, size, &platform);
        assert_eq!(
            host.find(Role::Switch, TITLE).unwrap().value,
            Value::On(true)
        );
        assert!(shows(&host, "Watching"));
        for (file, bytes) in [
            ("crash-peersus-000123.dmp", "4 KiB"),
            ("incident-0000000000000001.txt", "1 KiB"),
        ] {
            assert!(host.find(Role::Text, file).is_some());
            assert!(shows(&host, bytes));
        }
        assert_eq!(addresses.lock().unwrap().len(), 0);
        press(&mut host, Role::Button, OPEN_FOLDER);
        assert_eq!(
            *addresses.lock().unwrap(),
            ["file:///nonexistent/diagnostics%20folder"]
        );
        assert!(shows(&host, "Renderer: Vulkan (preference: Automatic)"));
        shot_pair(&mut host, size, "diagnostics");
        xen::Render::renderer_changed(host.app_mut(), recovered());
        host.frame();
        reach(&mut host, size, Role::Button, COPY);
        assert!(shows(&host, "Renderer: Software (preference: Automatic)"));
        assert!(shows(&host, "OpenGL could not start on this display."));
        assert!(shows(
            &host,
            "Vulkan stopped working while this window was open."
        ));
        assert!(!shows(&host, "Renderer: Vulkan"));
        // Even a window over just a reading copies to the host on its own UI thread.
        assert!(xen::clipboard::write("previous selection"));
        press(&mut host, Role::Button, COPY);
        let copied = xen::clipboard::read().expect("copied visible diagnostics");
        assert!(copied.lines().any(|line| line == "Crash reports: 2"));
        assert!(
            copied
                .lines()
                .any(|line| line == "182 ms · An extension connected")
        );
        assert!(!copied.contains("crash-peersus-000123.dmp"));
        assert!(!copied.contains("diagnostics folder"));
        if size == WIDE {
            wheel(&mut host, size, Scroll::End);
        } else {
            wheel(&mut host, size, Scroll::Pixels(170.));
        }
        let newest = text(&host, trail::EXTENSION_CONNECTED);
        let first = text(&host, trail::SESSION_STARTED);
        assert!(newest.y < first.y);
        shot_pair(&mut host, size, "renderer-recovery");
    }
}

#[test]
fn no_folder_and_no_events_are_distinct_from_an_empty_directory() {
    let mut fixture = snapshot();
    let mut host = open(&fixture, SettingsTab::Diagnostics, WIDE);
    assert!(shows(&host, NO_REPORT_FOLDER));
    assert!(shows(&host, NO_RENDERER));
    for label in [OPEN_FOLDER, REFRESH, DELETE] {
        assert!(!host.click_on(Role::Button, label));
    }
    assert!(
        host.scene()
            .described()
            .iter()
            .any(|d| d.blocked && host.scene().name(d) == DELETE)
    );
    wheel(&mut host, WIDE, Scroll::End);
    assert!(shows(&host, NO_EVENTS));
    fixture.diagnostics.folder = Some("/nonexistent/diagnostics".into());
    let host = open(&fixture, SettingsTab::Diagnostics, WIDE);
    assert!(shows(&host, NONE));
    assert!(host.find(Role::Button, REFRESH).is_some());
    assert!(host.find(Role::Button, DELETE).is_none());
}

#[test]
fn owner_refreshes_and_deletes_only_reports_and_copies_the_visible_renderer() {
    let root = tempfile::tempdir().unwrap();
    let data = root.path().join("isolated-reports");
    let folder = peersus_diagnostics::crash_watch::folder(&data);
    std::fs::create_dir_all(&folder).unwrap();
    let path = folder.join("crash-test-1.dmp");
    let unrelated = folder.join("ordinary.txt");
    std::fs::write(&unrelated, b"kept").unwrap();
    let (mut host, client) = owner(
        root.path(),
        SettingsTab::Diagnostics,
        WIDE,
        move |runtime| {
            runtime.with_crash_capture(peersus_app::crash_capture::CrashCapture::new(
                "tabs-test",
                &data,
            ))
        },
    );
    assert!(host.find(Role::Button, DELETE).is_none());
    std::fs::write(&path, [0; 1025]).unwrap();
    press(&mut host, Role::Button, REFRESH);
    until(&mut host, "report discovered", |host| {
        shows(host, "crash-test-1.dmp")
    });
    assert!(shows(&host, "2 KiB"));
    xen::Render::renderer_changed(host.app_mut(), recovered());
    host.frame();
    reach(&mut host, WIDE, Role::Button, COPY);
    press(&mut host, Role::Button, COPY);
    let summary = xen::clipboard::read()
        .expect("the diagnostic summary reached this headless host's clipboard");
    for line in [
        "Renderer: Software",
        "Saved preference: Automatic",
        "OpenGL could not start on this display.",
        "Vulkan stopped working while this window was open.",
        "Crash reports: 1",
    ] {
        assert!(summary.lines().any(|found| found == line), "{line}");
    }
    assert!(!summary.contains("crash-test-1.dmp"));
    assert!(!summary.contains("isolated-reports"));
    wheel(&mut host, WIDE, Scroll::Home);
    press(&mut host, Role::Button, DELETE);
    until(&mut host, "reports deleted", |host| shows(host, NONE));
    assert!(!path.exists());
    assert_eq!(std::fs::read(unrelated).unwrap(), b"kept");
    assert!(
        client
            .snapshot()
            .diagnostics
            .timeline
            .iter()
            .any(|event| event.kind == trail::REPORTS_DELETED)
    );
    assert!(!host.click_on(Role::Button, DELETE));
}

#[test]
fn summary_has_counts_and_elapsed_times_but_no_foreign_words_or_private_names() {
    let mut fixture = snapshot();
    fixture.diagnostics = diagnostics();
    fixture.diagnostics.timeline.push(TimelineEntry {
        ms: 555,
        kind: "foreign message".into(),
    });
    fixture.settings.renderer = Renderer::Vulkan;
    for (name, status, ms) in [
        ("private-running", PluginStatus::Running, 182),
        ("private-stopped", PluginStatus::Stopped, 900),
    ] {
        fixture.plugins.push(PluginInfo {
            id: PluginId::new(name).unwrap(),
            manifest: Manifest::new(Execution::Process),
            status,
            started_in_ms: Some(ms),
            standing: Standing::Ready,
            grantable: Default::default(),
            program: None,
            package: None,
            agreed: true,
            from_store: false,
        });
    }
    let summary = summary(&View::of(&fixture), None, CaptureState::Refused);
    for line in [
        NO_RENDERER,
        "Saved preference: Vulkan",
        "Peersus core: Watching",
        "Extensions: 1 running of 2",
        "Slowest extension start: 182 ms",
        "Crash reports: 2",
        "182 ms · An extension connected",
    ] {
        assert!(summary.lines().any(|actual| actual == line), "{line}");
    }
    for excluded in [
        "foreign message",
        "private-",
        "crash-",
        "diagnostics folder",
        "Renderer: Vulkan",
        "900 ms",
    ] {
        assert!(!summary.contains(excluded));
    }
    assert!(summary.find("0 ms · Session started").unwrap() < summary.find("182 ms ·").unwrap());
    assert_eq!(size_words(3 * 1024 * 1024 + 512 * 1024), "3.5 MiB");
}

#[test]
fn capture_follows_the_owner_even_before_the_diagnostics_tab_opens() {
    let root = tempfile::tempdir().unwrap();
    let (mut host, client) = owner(
        root.path(),
        SettingsTab::About,
        WIDE,
        std::convert::identity,
    );
    let link = host.app().link().unwrap().clone();
    let folder = peersus_diagnostics::crash_watch::folder(root.path());
    let redraw = host.app().redraw.as_ref().unwrap().clone();
    host.app_mut().settings.diagnostics.controller = Some(
        peersus_diagnostics::crash_watch::Controller::new("tabs-test", folder, move |_| {
            redraw.request()
        }),
    );
    link.executor()
        .block_on(client.command(Command::PatchSettings {
            patch: Box::new(SettingsPatch {
                crash_capture: Some(true),
                ..Default::default()
            }),
        }))
        .unwrap();
    until(
        &mut host,
        "the window starts watching or reports why it cannot",
        |host| host.app().settings.diagnostics.window() != CaptureState::Off,
    );
    assert_eq!(host.app().settings.tab, SettingsTab::About);
    host.app_mut().settings.open(SettingsTab::Diagnostics);
    host.frame();
    assert_eq!(
        host.find(Role::Switch, TITLE).unwrap().value,
        Value::On(true)
    );
    press(&mut host, Role::Switch, TITLE);
    until(
        &mut host,
        "the owner's switch stops the window capture",
        |host| {
            host.app().settings.diagnostics.window() == CaptureState::Off
                && host
                    .find(Role::Switch, TITLE)
                    .is_some_and(|s| s.value == Value::On(false))
        },
    );
    assert!(!client.snapshot().settings.crash_capture);
}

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
        NO_RENDERER,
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
