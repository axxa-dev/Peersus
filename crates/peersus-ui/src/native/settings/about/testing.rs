//! Screen fixtures for the four detailed Settings tabs. All owners use ephemeral identities and storage.
use crate::{
    Page,
    link::{Platform, Session},
    native::{
        Action, App,
        settings::{Act, action},
        tests::{bar, named, shot, shot_at},
    },
    view::{SettingsTab, View, tests::snapshot_with},
};
use peersus_app::runtime::{Client, Runtime};
use peersus_core::{
    config::SettingsPatch,
    model::{Command, Snapshot},
};
use std::{
    path::Path,
    time::{Duration, Instant},
};
use xen::{Headless, Primitive, Rect, Role, Scroll};

pub(crate) type Host = Headless<App>;
pub(crate) type Size = (u32, u32);
pub(crate) const WIDE: Size = (1200, 780);
pub(crate) const NARROW: Size = (420, 900);
pub(crate) const SIZES: [Size; 2] = [WIDE, NARROW];

pub(crate) fn snapshot() -> Snapshot {
    let mut snapshot = snapshot_with(Vec::new(), Vec::new());
    snapshot.settings.reduced_motion = true;
    snapshot.settings.tutorial_seen = true;
    snapshot
}

pub(crate) fn open(snapshot: &Snapshot, tab: SettingsTab, size: Size) -> Host {
    on(
        App::showing(View::of(snapshot)),
        tab,
        size,
        &Platform::default(),
    )
}

pub(crate) fn on(mut app: App, tab: SettingsTab, size: Size, platform: &Platform) -> Host {
    app.settings.platform(platform);
    let mut host = Headless::new(app, size.0, size.1);
    host.app_mut().page = Page::Settings;
    host.app_mut().settings.open(tab);
    host.frame();
    host.advance(Duration::from_millis(450));
    host.frame();
    host
}

pub(crate) fn owner(
    root: &Path,
    tab: SettingsTab,
    size: Size,
    prepare: impl FnOnce(Runtime) -> Runtime,
) -> (Host, Client) {
    let executor = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap();
    let (client, _task) = executor
        .block_on(crate::demo_owner::start_with(
            root,
            "tabs-fixture",
            Default::default(),
            Default::default(),
            prepare,
        ))
        .unwrap();
    executor
        .block_on(client.command(Command::PatchSettings {
            patch: Box::new(SettingsPatch {
                reduced_motion: Some(true),
                language: Some(Some(crate::i18n::Language::ENGLISH)),
                ..Default::default()
            }),
        }))
        .unwrap();
    let app = App::new(Session::over(client.clone(), executor)).unwrap();
    (on(app, tab, size, &Platform::default()), client)
}

pub(crate) fn until(host: &mut Host, message: &str, condition: impl Fn(&Host) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(8);
    while !condition(host) {
        assert!(
            Instant::now() < deadline,
            "{message}: {:?}",
            named(host, Role::Button)
        );
        if !host.needs_frame() {
            std::thread::park_timeout(Duration::from_millis(5));
        }
        host.advance(Duration::from_millis(20));
        host.frame();
    }
}

pub(crate) fn shot_pair(host: &mut Host, size: Size, name: &str) {
    if size == WIDE {
        shot(host, &format!("tabs-{name}-wide"));
    } else {
        shot_at(host, &format!("tabs-{name}-narrow"), size);
    }
}

pub(crate) fn text_rect(host: &Host, words: &str) -> Option<Rect> {
    let scene = host.scene();
    scene
        .primitives
        .iter()
        .find_map(|primitive| match primitive {
            // As high as its letters: what may be seen of a line reaches past its row.
            Primitive::Text {
                range,
                x,
                y,
                size,
                clip,
                ..
            } if scene.text.get(range.clone()) == Some(words) => {
                Some(Rect::new(*x, *y, clip.w, *size))
            }
            _ => None,
        })
}

pub(crate) fn text(host: &Host, words: &str) -> Rect {
    text_rect(host, words)
        .unwrap_or_else(|| panic!("{words:?} is missing: {:?}", named(host, Role::Button)))
}

pub(crate) fn shows(host: &Host, words: &str) -> bool {
    let scene = host.scene();
    scene.primitives.iter().any(|primitive| match primitive {
        Primitive::Text { range, .. } => {
            scene.text[range.clone()].replace('\n', " ").contains(words)
        }
        _ => false,
    })
}

/// `Home` and `End` go to the edges of the group being read: all groups are one page.
pub(crate) fn wheel(host: &mut Host, size: Size, by: Scroll) {
    if matches!(by, Scroll::Home | Scroll::End) && !host.app().settings.compact {
        return group_edge(host, matches!(by, Scroll::End));
    }
    host.wheel(size.0 as f32 * 0.62, size.1 as f32 * 0.55, by);
    host.frame();
}

pub(crate) fn group_edge(host: &mut Host, end: bool) {
    /// The heading's gap, the search control and the page's own margin under a group's last row.
    const FOOT: f32 = 150.;
    let (lane, _, _) = bar(host, action(Act::Scroll));
    let settings = &mut host.app_mut().settings;
    let shown = SettingsTab::shown().len();
    let at = settings.groups[..shown]
        .iter()
        .position(|(tab, _)| *tab == settings.tab)
        .unwrap();
    let top = settings.groups[at].1;
    let offset = match settings.groups[..shown].get(at + 1) {
        Some((_, next)) if end => (next - lane.h + FOOT).max(top),
        None if end => settings.scroll.limit(),
        _ => top,
    };
    settings.scroll.scroll_to(offset);
    host.frame();
}

pub(crate) fn reach(host: &mut Host, size: Size, role: Role, name: &str) -> Rect {
    for _ in 0..50 {
        if let Some(item) = host.find(role, name)
            && item.bounds.h >= 8.
            && item.bounds.y + item.bounds.h < size.1 as f32 - 98.
        {
            return item.bounds;
        }
        wheel(host, size, Scroll::Pixels(190.));
    }
    panic!("could not reach {name:?}: {:?}", named(host, role));
}

pub(crate) fn press(host: &mut Host, role: Role, name: &str) {
    assert!(host.click_on(role, name), "{name}: {:?}", named(host, role));
    host.frame();
}

pub(crate) fn at(host: &Host, target: Action) -> Option<Rect> {
    host.scene()
        .described()
        .iter()
        .find(|region| !region.blocked && region.target == Some(target))
        .map(|region| region.bounds)
}

pub(crate) fn click(host: &mut Host, rect: Rect) {
    host.click(rect.x + rect.w / 2., rect.y + rect.h / 2.);
    host.frame();
}

#[test]
fn local_sessions_cannot_open_an_external_page_a_file_picker_or_the_clipboard() {
    use std::sync::Arc;
    let mut snapshot = snapshot();
    snapshot.diagnostics.folder = Some("/nonexistent/reports".into());
    let (_send, snapshots) = tokio::sync::watch::channel(Arc::new(snapshot));
    let (client, _inbox) = Client::local(snapshots);
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .enable_all()
        .build()
        .unwrap();
    let mut session = Session::over(client.clone(), runtime);
    let local = session
        .link
        .as_ref()
        .unwrap()
        .over_local(client, "No external input");
    let inner = Arc::get_mut(&mut session).unwrap();
    inner.link = Ok(local);
    inner.platform.open_url = Some(crate::link::UrlOpener(Arc::new(|_| {
        panic!("local browser launch")
    })));
    inner.platform.language_picker = Some(crate::link::LanguagePicker(Arc::new(|| {
        panic!("local import")
    })));
    let mut host = on(
        App::new(session).unwrap(),
        SettingsTab::Languages,
        WIDE,
        &Platform::default(),
    );
    assert!(xen::clipboard::write("local selection"));
    for (tab, role, names) in [
        (
            SettingsTab::Languages,
            Role::Button,
            &[
                "Import a language file…",
                "Save the template…",
                "Share a translation (opens browser)",
            ][..],
        ),
        (SettingsTab::About, Role::Link, &["Privacy policy"][..]),
        (
            SettingsTab::Diagnostics,
            Role::Button,
            &["Open folder", "Refresh reports", "Copy diagnostic summary"][..],
        ),
    ] {
        press(&mut host, Role::Tab, tab.title());
        for &name in names {
            assert!(
                host.scene()
                    .described()
                    .iter()
                    .any(|d| d.blocked && d.role == role && host.scene().name(d) == name),
                "{name}"
            );
            assert!(!host.click_on(role, name));
        }
    }
    assert_eq!(xen::clipboard::read().as_deref(), Some("local selection"));
}
