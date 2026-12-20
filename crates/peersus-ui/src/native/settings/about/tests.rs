use super::{testing::*, *};
use crate::{
    Page,
    link::Session,
    native::{
        App,
        tests::{casters, named, rgb},
    },
    view::SettingsTab,
};
use peersus_app::runtime::{Client, Reply};
use std::sync::{
    Mutex,
    atomic::{AtomicUsize, Ordering},
};
use xen::{KeyValue, NamedKey, Pointer, Primitive, Scroll};

const RISKS: &str = "IMPORTANT — DATA AND SECURITY RISKS";
const FIRST_LINE: &str = "This software is provided AS IS";

fn show_notice(host: &mut Host) {
    let heading = reach(host, WIDE, Role::Button, RISKS);
    if heading.y > 300. {
        wheel(host, WIDE, Scroll::Pixels(heading.y - 300.));
    }
}

fn assert_notice(host: &Host, open: bool) {
    let heading = host.find(Role::Button, RISKS).unwrap();
    assert_eq!(heading.value, Value::Selected(open));
    assert_eq!(shows(host, FIRST_LINE), open);
}

#[test]
fn risk_notice_records_only_visible_content_once_and_folds_on_the_next_visit() {
    for read_only in [false, true] {
        let (snapshots, records) = tokio::sync::watch::channel(Arc::new(snapshot()));
        let (client, mut inbox) = Client::local(records);
        let executor = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            .enable_all()
            .build()
            .unwrap();
        let (tx, patches) = std::sync::mpsc::channel();
        executor.spawn(async move {
            while inbox
                .answer_next(|command| {
                    if let Command::PatchSettings { patch } = command {
                        tx.send(*patch).unwrap();
                    }
                    Some(Ok(Reply::Applied))
                })
                .await
            {}
        });
        let mut host = on(
            App::new(Session::over(client, executor)).unwrap(),
            SettingsTab::About,
            WIDE,
            &Platform::default(),
        );
        host.app_mut().settings.about.read_only = read_only;
        assert!(host.find(Role::Button, RISKS).is_none());
        let quiet = Duration::from_millis(100);
        assert!(patches.recv_timeout(quiet).is_err());
        show_notice(&mut host);
        assert_notice(&host, true);
        if !read_only {
            let patch = patches.recv_timeout(Duration::from_secs(3)).unwrap();
            assert_eq!(
                patch,
                SettingsPatch {
                    risk_notice_seen: Some(true),
                    ..SettingsPatch::default()
                }
            );
            // A delayed acknowledgement must neither repeat the write nor fold the notice.
            host.frame();
            wheel(&mut host, WIDE, Scroll::Home);
            show_notice(&mut host);
            snapshots.send_modify(|s| Arc::make_mut(s).settings.risk_notice_seen = true);
            until(&mut host, "risk notice acknowledgement", |host| {
                host.app().view.as_ref().unwrap().settings.risk_notice_seen
            });
            assert_notice(&host, true);
        }
        press(&mut host, Role::Button, RISKS);
        assert_notice(&host, false);
        press(&mut host, Role::Button, RISKS);
        assert_notice(&host, true);
        host.app_mut().page = Page::Send;
        host.frame();
        host.app_mut().page = Page::Settings;
        host.frame();
        show_notice(&mut host);
        assert_notice(&host, read_only);
        assert!(patches.recv_timeout(quiet).is_err());
    }
}

#[test]
fn seen_notice_snaps_both_ways_by_keyboard_and_pointer_with_reduced_motion() {
    let mut snapshot = snapshot();
    snapshot.settings.risk_notice_seen = true;
    let mut host = open(&snapshot, SettingsTab::About, WIDE);
    show_notice(&mut host);
    assert_notice(&host, false);
    let target = host.find(Role::Button, RISKS).unwrap().target.unwrap();
    for _ in 0..=host.scene().controls().count() {
        if host.scene().feedback.focused == Some(target) {
            break;
        }
        host.key(Keystroke::new(KeyValue::Named(NamedKey::Tab)));
        host.frame();
    }
    assert_eq!(host.scene().feedback.focused, Some(target));
    for open in [true, false] {
        host.key(Keystroke::new(KeyValue::Named(NamedKey::Enter)));
        host.frame();
        assert_notice(&host, open);
    }
    for open in [true, false] {
        press(&mut host, Role::Button, RISKS);
        assert_notice(&host, open);
    }
}

#[test]
fn notice_keeps_its_paragraphs_during_the_fold_then_removes_them() {
    let mut snapshot = snapshot();
    snapshot.settings.reduced_motion = false;
    let mut host = open(&snapshot, SettingsTab::About, WIDE);
    show_notice(&mut host);
    assert_notice(&host, true);
    press(&mut host, Role::Button, RISKS);
    host.advance(Duration::from_millis(crate::view::Motion::DURATION_MS / 2));
    host.frame();
    assert!(shows(&host, FIRST_LINE));
    host.advance(Duration::from_millis(crate::view::Motion::DURATION_MS));
    host.frame();
    assert_notice(&host, false);
}

#[test]
fn legal_documents_are_local_exclusive_and_read_only_when_opened() {
    for size in SIZES {
        let reads = Arc::new(AtomicUsize::new(0));
        let mut platform = Platform::default();
        let count = reads.clone();
        let title = "FixtureSDK · MIT";
        platform.licences.push(Licence {
            title,
            read: Arc::new(move || {
                count.fetch_add(1, Ordering::Relaxed);
                Some("Copyright FixtureSDK\nauthor\n\nKeep this notice.".into())
            }),
        });
        platform.licences.push(Licence {
            title: "Unavailable · MIT",
            read: Arc::new(|| None),
        });
        let mut host = on(
            App::showing(View::of(&snapshot())),
            SettingsTab::About,
            size,
            &platform,
        );
        assert!(shows(
            &host,
            &format!(
                "VERSION {} · {}",
                env!("CARGO_PKG_VERSION"),
                about::APPLICATION_LICENCE
            )
        ));
        assert!(shows(&host, about::PROJECT_NOTICE.lines().next().unwrap()));
        shot_pair(&mut host, size, "about");
        if size == NARROW {
            press(&mut host, Role::Button, "Search settings");
            host.type_text("FixtureSDK");
            host.frame();
            press(&mut host, Role::Button, "FixtureSDK · MIT · About");
        }
        reach(&mut host, size, Role::Button, title);
        // Leave room for the opened text above the search and navigation bars.
        wheel(&mut host, size, Scroll::Pixels(120.));
        assert_eq!(reads.load(Ordering::Relaxed), 0);
        for (licence, _) in about::LICENCES {
            assert!(
                named(&host, Role::Button)
                    .iter()
                    .any(|name| name == licence)
            );
        }
        press(&mut host, Role::Button, title);
        assert!(shows(&host, "Copyright FixtureSDK author"));
        assert!(shows(&host, "Keep this notice."));
        shot_pair(&mut host, size, "licence");
        press(&mut host, Role::Button, title);
        assert!(!shows(&host, "Copyright FixtureSDK"));
        assert_eq!(reads.load(Ordering::Relaxed), 1);
        press(&mut host, Role::Button, title);
        reach(&mut host, size, Role::Button, "Unavailable · MIT");
        press(&mut host, Role::Button, "Unavailable · MIT");
        assert!(!shows(&host, "Copyright FixtureSDK"));
        assert!(shows(&host, "Licence text unavailable"));
        assert_eq!(reads.load(Ordering::Relaxed), 2);
    }
}

#[test]
fn browser_actions_are_deliberate_and_support_reports_unavailability() {
    for size in SIZES {
        let opened = Arc::new(Mutex::new(Vec::new()));
        let records = opened.clone();
        let platform = Platform {
            open_url: Some(UrlOpener(Arc::new(move |url| {
                records.lock().unwrap().push(url.to_owned());
                url != KO_FI_URL
            }))),
            ..Default::default()
        };
        let mut host = on(
            App::showing(View::of(&snapshot())),
            SettingsTab::About,
            size,
            &platform,
        );
        assert_eq!(opened.lock().unwrap().len(), 0);
        press(&mut host, Role::Link, about::PRIVACY_POLICY);
        assert_eq!(*opened.lock().unwrap(), [about::PRIVACY_POLICY_URL]);
        for _ in 0..15 {
            if host
                .find(Role::Button, SUPPORT)
                .is_some_and(|button| button.bounds.y < 460.)
            {
                break;
            }
            wheel(&mut host, size, Scroll::Pixels(192.));
        }
        assert!(shows(&host, "All app functions remain free"));
        assert!(shows(&host, "Card payments use"));
        assert!(shows(&host, "A tip buys no product"));
        assert_eq!(*opened.lock().unwrap(), [about::PRIVACY_POLICY_URL]);
        press(&mut host, Role::Button, SUPPORT);
        assert!(shows(&host, "Could not open a browser."));
        shot_pair(&mut host, size, "support");
        let risks = reach(&mut host, size, Role::Button, RISKS);
        let support = host.find(Role::Button, SUPPORT).unwrap().bounds;
        assert!(risks.y > support.y + support.h);
        assert!(shows(&host, "A tip buys no product"));
        press(&mut host, Role::Button, RISKS);
        let first = &about::SECTIONS[0].credits[0];
        reach(&mut host, size, Role::Link, first.url);
        assert!(shows(&host, &first.title()));
        assert!(shows(&host, first.licence));
        press(&mut host, Role::Link, first.url);
        assert_eq!(
            *opened.lock().unwrap(),
            [about::PRIVACY_POLICY_URL, KO_FI_URL, first.url]
        );
        wheel(&mut host, size, Scroll::End);
        assert!(shows(&host, "NOTICES"));
        for line in about::NOTICES {
            assert!(shows(&host, line), "{line}");
        }
        shot_pair(&mut host, size, "notices");
    }
}

#[test]
fn tutorial_replay_is_requested_once_without_clearing_the_seen_flag() {
    let root = tempfile::tempdir().unwrap();
    let (mut host, client) = owner(
        root.path(),
        SettingsTab::About,
        WIDE,
        std::convert::identity,
    );
    press(&mut host, Role::Button, "Show the tutorial again");
    assert!(shows(&host, "Make files fly."));
    assert!(host.find(Role::Button, "Show the tutorial again").is_none());
    press(&mut host, Role::Button, "Start");
    assert!(shows(&host, "Name this device"));
    press(&mut host, Role::Button, "Show the tutorial");
    until(&mut host, "the practice Send page", |host| {
        shows(host, "CHOOSE FILES") && host.find(Role::Button, "Skip tutorial").is_some()
    });
    press(&mut host, Role::Button, "Skip tutorial");
    until(&mut host, "return to About", |host| {
        host.find(Role::Button, "Show the tutorial again").is_some()
    });
    press(&mut host, Role::Button, "Show the tutorial again");
    assert!(shows(&host, "Make files fly."));
    assert!(client.snapshot().settings.tutorial_seen);
}

fn button_cost(host: &Host, area: Rect) -> usize {
    let mut ramps = 0;
    let mut paints = 0;
    for primitive in &host.scene().primitives {
        match primitive {
            Primitive::Gradient { rect, .. } if *rect == area => {
                ramps += 1;
                paints += 1;
            }
            Primitive::Shadow { rect, .. } | Primitive::Quad { rect, .. }
                if area.contains(rect.x, rect.y) =>
            {
                paints += 1
            }
            Primitive::Text { x, y, .. } if area.contains(*x, *y) => paints += 1,
            _ => {}
        }
    }
    assert_eq!(ramps, 1);
    assert!(paints <= 8, "the button took {paints} paint operations");
    paints
}

#[test]
fn support_keeps_the_three_vivid_stops_and_a_glow_outside_one_rounded_fill() {
    for size in SIZES {
        let mut host = open(&snapshot(), SettingsTab::About, size);
        let area = reach(&mut host, size, Role::Button, SUPPORT);
        wheel(&mut host, size, Scroll::Pixels(area.y - 360.));
        host.move_to(Pointer::Mouse, 1., 1.);
        host.frame();
        let r = host.find(Role::Button, SUPPORT).unwrap().bounds;
        assert_eq!(casters(&host, 10.), [r]);
        let cost = button_cost(&host, r);
        let middle = r.y + r.h / 2.;
        // The centre-line pixel immediately to the right of the midpoint misses the
        // white lettering. The upper sample also checks the orange from above the label.
        for (x, y, expected) in [
            (r.x + 2., middle, [186, 104, 255]),
            (r.x + r.w / 2. + 1., middle, [255, 170, 64]),
            (r.x + r.w / 2., r.y + 4., [255, 170, 64]),
            (r.x + r.w - 3., middle, [255, 94, 91]),
        ] {
            let actual = rgb(&mut host, size, x, y);
            let tolerance = if size == WIDE { 5 } else { 12 };
            assert!(
                actual
                    .iter()
                    .zip(expected)
                    .all(|(&a, b)| a.abs_diff(b) <= tolerance),
                "{size:?} at {x},{y}: {actual:?} instead of {expected:?}"
            );
        }
        let near = rgb(&mut host, size, r.x - 3., middle);
        let far = rgb(&mut host, size, r.x - 13., middle);
        assert!(near[0] > far[0] + 15 && near[2] > far[2] + 5 && near[0] > near[2]);
        shot_pair(&mut host, size, "support-rest");
        host.advance(Duration::from_secs(2));
        host.frame();
        assert_eq!(button_cost(&host, r), cost);
    }
}

#[test]
fn support_light_runs_only_while_visible_and_motion_is_allowed() {
    let mut snapshot = snapshot();
    snapshot.settings.reduced_motion = false;
    let mut host = open(&snapshot, SettingsTab::About, WIDE);
    assert!(host.app().settings.about.sheen.get().is_none());
    let area = reach(&mut host, WIDE, Role::Button, SUPPORT);
    let cost = button_cost(&host, area);
    // At 500 ms the light is a quarter of the way from the right, not the left.
    let pixel =
        ((area.y + area.h * 0.5) as usize * WIDE.0 as usize) + (area.x + area.w * 0.75) as usize;
    let base = host.pixels()[pixel];
    host.advance(Duration::from_millis(500));
    host.frame();
    assert_ne!(base, host.pixels()[pixel]);
    assert_eq!(button_cost(&host, area), cost);
    let lit = rgb(
        &mut host,
        WIDE,
        area.x + area.w * 0.75,
        area.y + area.h / 2.,
    );
    assert!(
        lit[0] == 255 && lit[1].abs_diff(206) < 6 && lit[2].abs_diff(184) < 6,
        "{lit:?}"
    );
    // At 500 ms the bright stop is at 25%, its right shoulder at 11%. Halfway
    // down that slope the band still raises green and blue; at the edge it does not.
    let mid_y = area.y + area.h / 2.;
    for (x, expected) in [(0.82, [255, 158, 135]), (0.89, [255, 111, 85])] {
        let actual = rgb(&mut host, WIDE, area.x + area.w * x, mid_y);
        assert!(
            actual
                .iter()
                .zip(expected)
                .all(|(&a, b)| a.abs_diff(b) <= 6),
            "band at {x}: {actual:?}"
        );
    }
    shot_pair(&mut host, WIDE, "support-moving");
    host.app_mut()
        .view
        .as_mut()
        .unwrap()
        .settings
        .reduced_motion = true;
    host.frame();
    assert_eq!(host.pixels()[pixel], base);
    assert_eq!(button_cost(&host, area), cost);
    assert!(host.app().settings.about.sheen.get().is_none());
    host.app_mut()
        .view
        .as_mut()
        .unwrap()
        .settings
        .reduced_motion = false;
    wheel(&mut host, WIDE, Scroll::Home);
    assert!(host.app().settings.about.sheen.get().is_none());
    assert!(casters(&host, 10.).is_empty());
}
