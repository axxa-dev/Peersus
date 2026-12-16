//! The demo's screens, opened and driven with no display.
//!
//! These run the real root component, layout and drawing code on the demo's synthetic
//! fixture. They are evidence that a screen builds, lays out, draws and answers a press; they
//! are not evidence of the desktop window on a compositor or of any device.
//!
//! Unit tests of the library and not an integration test on purpose: an integration test
//! makes Cargo build the package's program with this feature on, and that would leave a
//! demo-capable `peersus-ui` where the ordinary development build is expected.

use super::{DESKTOP, NARROW, PHONE, Window};
use freya::prelude::{Code, Key, Modifiers, NamedKey};

/// Each screen `--demo-page` opens, with words only that screen shows.
const PAGES: [(&str, &[&str]); 5] = [
    ("send", &["CHOOSE FILES", "Alice's laptop"]),
    ("receive", &["READY TO RECEIVE", "Paste the code"]),
    ("peers", &["PAIRED PEERS", "Test connection"]),
    ("transfers", &["Search transfers", "fixture-file-02.dat"]),
    ("settings", &["HOW THINGS STAND", "Paired devices"]),
];

fn open(page: &str, size: (f32, f32)) -> Window {
    Window::open(
        &[
            format!("--demo-page={page}"),
            "--demo-peers=5".to_owned(),
            "--demo-transfers=8".to_owned(),
        ],
        size,
    )
    .expect("the demo opens")
}

#[test]
fn tutorial_first_run_prefills_the_owner_name_and_skipping_closes_it() {
    let fixture = tempfile::tempdir().unwrap();
    let (session, own, _) = crate::link::Session::paired_for_test(fixture.path());
    tutorial_unseen(&own, true);
    let name = own.snapshot().settings.device_name.clone();
    let mut window = Window::on(session, PHONE);
    assert!(window.shows("Make files fly."), "{:?}", window.texts());
    assert!(window.click_text("Start"));
    assert!(window.shows("Name this device"));
    assert!(window.shows(&name), "{:?}", window.texts());
    assert!(window.click_text("Skip"));
    until(&mut window, "normal Send page", |window| {
        window.shows("CHOOSE FILES") && !window.shows("Skip tutorial")
    });
    assert_eq!(own.snapshot().settings.device_name, name);
    assert!(own.snapshot().settings.tutorial_seen);
}

fn tutorial_unseen(own: &peersus_app::runtime::Client, reduced: bool) {
    use peersus_core::{config::SettingsPatch, model::Command};
    let runtime = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    runtime
        .block_on(own.command(Command::PatchSettings {
            patch: Box::new(SettingsPatch {
                tutorial_seen: Some(false),
                reduced_motion: Some(reduced),
                ..Default::default()
            }),
        }))
        .unwrap();
}

#[test]
fn tutorial_replays_from_settings_about_without_clearing_seen() {
    use std::sync::Arc;
    let fixture = tempfile::tempdir().unwrap();
    let (mut session, own, _) = crate::link::Session::paired_for_test(fixture.path());
    Arc::get_mut(&mut session).unwrap().start =
        Some((crate::Page::Settings, crate::view::SettingsTab::About));
    let mut window = Window::on(session, DESKTOP);
    assert!(
        window.click_text("Show the tutorial again"),
        "{:?}",
        window.texts()
    );
    assert!(window.shows("Make files fly."));
    assert!(window.click_text("Start"));
    assert!(window.shows("Name this device"));
    assert!(window.click_text("Show the tutorial"));
    assert!(window.shows("CHOOSE FILES") && window.shows("Skip tutorial"));
    assert!(window.click_text("Skip tutorial"));
    assert!(window.shows("Show the tutorial again"));
    assert!(own.snapshot().settings.tutorial_seen);
    assert!(window.click_text("Show the tutorial again"));
    assert!(window.shows("Make files fly."));
    assert!(!window.shows("Show the tutorial again"));
}

#[test]
fn about_opens_and_closes_a_bundled_notice_on_demand() {
    use std::sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    };
    let fixture = tempfile::tempdir().unwrap();
    let (mut session, _own, _) = crate::link::Session::paired_for_test(fixture.path());
    let reads = Arc::new(AtomicUsize::new(0));
    let inner = Arc::get_mut(&mut session).unwrap();
    inner.start = Some((crate::Page::Settings, crate::view::SettingsTab::About));
    inner.platform.licences.push(crate::link::Licence {
        title: "FixtureSDK · MIT",
        read: Arc::new({
            let reads = reads.clone();
            move || {
                reads.fetch_add(1, Ordering::Relaxed);
                Some("Copyright FixtureSDK".into())
            }
        }),
    });
    for size in [(1800., 1350.), PHONE] {
        let before = reads.load(Ordering::Relaxed);
        let mut window = Window::on(session.clone(), size);
        // A phone has one continuous sheet. Navigate through the same search result as a user.
        if size == PHONE {
            let (left, top, right, bottom) = search_button(&window);
            window.click(
                f64::from((left + right) / 2.),
                f64::from((top + bottom) / 2.),
            );
            assert!(window.click_text("Search settings"));
            window.write("FixtureSDK");
            assert!(
                window.click_text("FixtureSDK · MIT · About"),
                "{:?}",
                window.texts()
            );
            window.settle();
        }
        for _ in 0..15 {
            if window
                .text_area("FixtureSDK · MIT")
                .is_some_and(|(_, top, _, bottom)| top > 0. && bottom < size.1 - 130.)
            {
                break;
            }
            window.scroll(
                (f64::from(size.0) / 2., f64::from(size.1) / 2.),
                (0., -160.),
            );
        }
        assert_eq!(reads.load(Ordering::Relaxed), before);
        assert!(
            window.click_text("FixtureSDK · MIT"),
            "{:?}",
            window.texts()
        );
        window.settle();
        assert!(window.shows("Copyright FixtureSDK"));
        assert!(window.click_text("FixtureSDK · MIT"));
        window.settle();
        assert!(!window.shows("Copyright FixtureSDK"));
        assert_eq!(reads.load(Ordering::Relaxed), before + 1);
    }
}

#[test]
fn about_privacy_policy_opens_through_the_platform_opener() {
    use std::sync::{Arc, Mutex};
    let fixture = tempfile::tempdir().unwrap();
    let (mut session, _own, _) = crate::link::Session::paired_for_test(fixture.path());
    let opens = Arc::new(Mutex::new(Vec::<String>::new()));
    let inner = Arc::get_mut(&mut session).unwrap();
    // The Android adapter's opener: the toolkit's own launch does nothing there.
    inner.platform.open_url = Some(crate::link::UrlOpener(Arc::new({
        let opens = opens.clone();
        move |url| {
            opens.lock().unwrap().push(url.to_owned());
            true
        }
    })));
    inner.start = Some((crate::Page::Settings, crate::view::SettingsTab::About));
    let mut window = Window::on(session, DESKTOP);
    assert!(window.click_text("Privacy policy"), "{:?}", window.texts());
    assert_eq!(*opens.lock().unwrap(), [crate::about::PRIVACY_POLICY_URL]);
}

/// A window on a fresh owner, as an install leaves it: the tutorial not yet seen and the device still on the name it was installed with.
fn fresh_install() -> (
    tempfile::TempDir,
    std::sync::Arc<crate::link::Session>,
    Window,
    peersus_app::runtime::Client,
) {
    use peersus_core::{config::SettingsPatch, model::Command};
    let fixture = tempfile::tempdir().unwrap();
    let (session, own, _) = crate::link::Session::paired_for_test(fixture.path());
    tutorial_unseen(&own, true);
    let runtime = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    runtime
        .block_on(own.command(Command::PatchSettings {
            patch: Box::new(SettingsPatch {
                device_name: Some(peersus_core::Settings::default().device_name),
                ..Default::default()
            }),
        }))
        .unwrap();
    let window = Window::on(session.clone(), PHONE);
    (fixture, session, window, own)
}

#[test]
fn skip_always_ends_the_tutorial_even_on_a_fresh_install_and_it_is_not_shown_again() {
    let default = peersus_core::Settings::default().device_name;
    let normal = |window: &Window| window.shows("CHOOSE FILES") && !window.shows("Skip tutorial");
    // Skip on the very first screen: the normal application, the name as it was, the tutorial marked seen.
    let (_fixture, session, mut window, own) = fresh_install();
    assert!(window.shows("Make files fly."), "{:?}", window.texts());
    assert!(window.click_text("Skip tutorial"));
    until(&mut window, "the normal Send page", normal);
    assert_eq!(own.snapshot().settings.device_name, default);
    assert!(own.snapshot().settings.tutorial_seen);
    // A window opened afterwards on the same owner, which kept the flag, shows no tutorial.
    let later = Window::on(session, PHONE);
    assert!(
        normal(&later) && !later.shows("Make files fly."),
        "{:?}",
        later.texts()
    );
    // The choice Skip at the question for the name, with the name left as it is.
    let (_fixture, _session, mut window, own) = fresh_install();
    assert!(window.click_text("Start"));
    assert!(window.shows("Name this device"), "{:?}", window.texts());
    assert!(window.click_text("Skip"));
    until(&mut window, "the normal Send page", normal);
    assert_eq!(own.snapshot().settings.device_name, default);
    assert!(own.snapshot().settings.tutorial_seen);
    // The same with a name of its own typed: it is kept with the choice.
    let (_fixture, _session, mut window, own) = fresh_install();
    assert!(window.click_text("Start"));
    assert!(window.click_text(&default));
    window.chord(Key::Character("a".into()), Code::KeyA, Modifiers::CONTROL);
    window.write("Desk");
    assert!(window.click_text("Skip"));
    until(&mut window, "the normal Send page", normal);
    assert_eq!(own.snapshot().settings.device_name, "Desk");
    assert!(own.snapshot().settings.tutorial_seen);
}

mod languages;
mod tutorial;

/// An extension that is running and agreed to, with one page in the main navigation labelled `label`.
fn extension_page(snapshot: &mut peersus_core::model::Snapshot, id: &str, label: &str) {
    use peersus_api::{
        contributions::{Page, Placement, Surface},
        manifest::{Execution, Manifest},
    };
    use peersus_core::{
        model::{PluginInfo, PluginStatus, Standing},
        plugins::PluginId,
    };
    let mut manifest = Manifest::new(Execution::Process);
    manifest.contributions.pages = vec![Page {
        id: "main".into(),
        label: label.into(),
        placement: Placement::Primary,
        icon: None,
        source: None,
        surface: Some(Surface::Elements),
        needs_device: false,
        capability: None,
        platforms: vec![],
    }];
    snapshot.plugins.push(PluginInfo {
        started_in_ms: None,
        id: PluginId::new(id).unwrap(),
        manifest,
        standing: Standing::Ready,
        status: PluginStatus::Running,
        grantable: Default::default(),
        program: None,
        package: None,
        agreed: true,
        from_store: false,
    });
}

#[test]
fn one_extension_page_keeps_its_own_place_and_two_or_more_share_one_with_a_switcher() {
    use crate::{Page, link::Session, navigation, view::View};
    for size in [DESKTOP, PHONE] {
        let mut snapshot = crate::demo::snapshot_sized(1, 0);
        snapshot.plugins.clear();
        snapshot.store = Default::default();
        snapshot.settings.reduced_motion = true;
        // On unless the person turned it off.
        assert!(snapshot.settings.extension_pages_together);

        // No page: nothing of an extension in the navigation.
        assert!(navigation::contributed_entries(&View::of(&snapshot)).is_empty());

        // Exactly one page: its own place, with its own name, opening its page at once, and no switcher.
        extension_page(&mut snapshot, "alpha-fixture", "Alpha");
        let entries = navigation::contributed_entries(&View::of(&snapshot));
        assert_eq!(entries.len(), 1, "{size:?}");
        assert_eq!(entries[0].caption, "Alpha");
        assert!(matches!(entries[0].page, Page::Contributed(_)));
        let mut window = Window::on(Session::serving(snapshot.clone()), size);
        assert!(
            window.shows("Alpha") && !window.shows("EXTENSIONS"),
            "{size:?}: {:?}",
            window.texts()
        );
        assert!(window.click_text("Alpha"));
        assert!(
            !window.shows("EXTENSIONS") && !window.shows("▾"),
            "one page has no switcher: {size:?}: {:?}",
            window.texts()
        );

        // Two pages: one place, Extensions, with the switcher over the pages.
        extension_page(&mut snapshot, "beta-fixture", "Beta");
        let entries = navigation::contributed_entries(&View::of(&snapshot));
        assert_eq!(entries.len(), 1, "{size:?}");
        assert!(entries[0].page == Page::Extensions);
        let mut window = Window::on(Session::serving(snapshot.clone()), size);
        assert!(
            window.shows("EXTENSIONS") && !window.shows("Alpha") && !window.shows("Beta"),
            "{size:?}: {:?}",
            window.texts()
        );
        assert!(window.click_text("EXTENSIONS"));
        assert!(
            window.shows("▾") && window.shows("Alpha"),
            "the switcher names the page that is shown: {size:?}: {:?}",
            window.texts()
        );

        // The person who turned it off has a place of their own for each page, whatever their number.
        snapshot.settings.extension_pages_together = false;
        let entries = navigation::contributed_entries(&View::of(&snapshot));
        assert_eq!(
            entries
                .iter()
                .map(|e| e.caption.as_str())
                .collect::<Vec<_>>(),
            ["Alpha", "Beta"]
        );
        let window = Window::on(Session::serving(snapshot), size);
        assert!(
            window.shows("Alpha") && window.shows("Beta") && !window.shows("EXTENSIONS"),
            "{size:?}: {:?}",
            window.texts()
        );
    }
}

#[test]
fn pages_share_one_place_only_from_two_pages_and_only_while_the_setting_is_on() {
    use crate::{link::Session, navigation, view::View};
    // The one rule of the navigation, tried on the number of pages and on the setting; and a place left with one page is that page's own.
    for (pages, together, shared) in [
        (0, true, false),
        (1, true, false),
        (2, true, true),
        (5, true, true),
        (0, false, false),
        (1, false, false),
        (2, false, false),
        (5, false, false),
    ] {
        assert_eq!(
            navigation::pages_share_a_place(together, pages),
            shared,
            "{pages} pages, together {together}"
        );
    }
    let mut snapshot = crate::demo::snapshot_sized(1, 0);
    snapshot.plugins.clear();
    snapshot.store = Default::default();
    extension_page(&mut snapshot, "alpha-fixture", "Alpha");
    extension_page(&mut snapshot, "beta-fixture", "Beta");
    let mut window = Window::on(Session::serving(snapshot.clone()), DESKTOP);
    assert!(window.click_text("EXTENSIONS"));
    assert!(window.shows("▾"), "{:?}", window.texts());
    // The same window after one of the two went away is opened on the lone page's place.
    snapshot.plugins.pop();
    let model = View::of(&snapshot);
    let entries = navigation::contributed_entries(&model);
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].caption, "Alpha");
}

#[test]
fn settings_on_a_phone_shows_the_tutorial_replay_at_the_top_and_in_about_and_search_finds_it() {
    use crate::{
        Page, i18n,
        link::Session,
        settings_search::{Features, entries},
        view::{SettingsTab, View},
    };
    use std::sync::Arc;
    let fixture = tempfile::tempdir().unwrap();
    let (mut session, own, _) = Session::paired_for_test(fixture.path());
    Arc::get_mut(&mut session).unwrap().start = Some((Page::Settings, SettingsTab::Overview));
    let mut window = Window::on(session, (335., 1100.));
    assert!(window.shows("HOW THINGS STAND"), "{:?}", window.texts());
    // On the first group of the phone's Settings, where nothing has to be scrolled to.
    assert!(
        window.shows("Show the tutorial again"),
        "{:?}",
        window.texts()
    );
    assert!(window.click_text("Show the tutorial again"));
    assert!(window.shows("Make files fly."), "{:?}", window.texts());
    assert!(
        own.snapshot().settings.tutorial_seen,
        "the replay leaves what was seen as it is"
    );
    // And found by the search of Settings, under About.
    let snapshot = own.snapshot();
    let found = entries(
        &View::of(&snapshot),
        i18n::Language::ENGLISH,
        Features::default(),
    );
    assert!(
        found
            .iter()
            .any(|entry| entry.title == "Show the tutorial again"
                && entry.target.tab() == SettingsTab::About),
        "{:?}",
        found.iter().map(|entry| &entry.title).collect::<Vec<_>>()
    );
}

/// On demand, for a person to look at: with `PEERSUS_TUTORIAL_SHOTS=<folder>` a picture of the window is kept at each step of the
/// tutorial the tests reach, and where one gets stuck. Nothing is written otherwise.
fn tutorial_shot(window: &mut Window, name: &str) {
    let Some(folder) = std::env::var_os("PEERSUS_TUTORIAL_SHOTS") else {
        return;
    };
    let name: String = name
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect();
    let file = std::path::Path::new(&folder).join(format!("{name}.png"));
    window
        .save(&file)
        .unwrap_or_else(|error| panic!("{}: {error}", file.display()));
}

fn tutorial_circle(window: &mut Window, target: [f32; 4], ms: u64) {
    use freya::prelude::MouseButton;
    use freya_testing::prelude::{MouseEventName, PlatformEvent};
    let scale = f64::from(window.scale) / 2.;
    let cursor = (
        f64::from(target[0] + target[2]) * scale,
        f64::from(target[1] + target[3]) * scale,
    )
        .into();
    window.runner.send_event(PlatformEvent::Mouse {
        name: MouseEventName::MouseDown,
        cursor,
        button: Some(MouseButton::Left),
    });
    window.runner.process_events_and_layout();
    run_until(&mut window.runner, std::time::Instant::now(), ms);
    window.runner.send_event(PlatformEvent::Mouse {
        name: MouseEventName::MouseUp,
        cursor,
        button: Some(MouseButton::Left),
    });
    window.settle();
}

#[test]
fn send_and_text_receipt_take_clipboard_and_browser_actions_only_on_presses() {
    use crate::{
        Page,
        link::{Session, SharedText, UrlOpener},
        view::SettingsTab,
    };
    use freya::clipboard::{
        Clipboard, ClipboardError, ClipboardFuture, ClipboardProvider, DataFormat, DataValue,
        TransferData,
    };
    use freya::prelude::GlobalContexts;
    use peersus_core::model::{Command, FileDestination, TransferText};
    use std::{
        cell::{Cell, RefCell},
        rc::Rc,
        sync::{Arc, Mutex},
    };

    struct ClipboardProbe {
        contents: Rc<RefCell<String>>,
        reads: Rc<Cell<usize>>,
        copies: Rc<Cell<usize>>,
    }
    impl ClipboardProvider for ClipboardProbe {
        fn get(&self, format: DataFormat) -> ClipboardFuture<DataValue> {
            assert_eq!(format, DataFormat::Text);
            self.reads.set(self.reads.get() + 1);
            Box::pin(std::future::ready(Ok(DataValue::Text(
                self.contents.borrow().clone(),
            ))))
        }
        fn set(&self, data: TransferData) -> ClipboardFuture<()> {
            let [(DataFormat::Text, DataValue::Text(text))] = data.formats.as_slice() else {
                return Box::pin(std::future::ready(Err(ClipboardError::UnsupportedFormat)));
            };
            self.contents.replace(text.clone());
            self.copies.set(self.copies.get() + 1);
            Box::pin(std::future::ready(Ok(())))
        }
    }

    for size in [DESKTOP, PHONE] {
        let fixture = tempfile::tempdir().unwrap();
        let (mut session, own, other) = Session::paired_for_test(fixture.path());
        let opens = Arc::new(Mutex::new(Vec::<String>::new()));
        let incoming = Arc::new(Mutex::new(None));
        let (shared_event, arrivals) = tokio::sync::watch::channel(());
        let platform = &mut Arc::get_mut(&mut session).unwrap().platform;
        platform.open_url = Some(UrlOpener(Arc::new({
            let opens = opens.clone();
            move |url| {
                opens.lock().unwrap().push(url.to_owned());
                true
            }
        })));
        platform.shared_text = Some(SharedText {
            take: Arc::new({
                let incoming = incoming.clone();
                move || incoming.lock().unwrap().take()
            }),
            arrivals,
        });
        Arc::get_mut(&mut session).unwrap().start = Some((Page::Send, SettingsTab::Overview));
        let contents = Rc::new(RefCell::new("staged explicitly".to_owned()));
        let reads = Rc::new(Cell::new(0));
        let copies = Rc::new(Cell::new(0));
        let provider = ClipboardProbe {
            contents: contents.clone(),
            reads: reads.clone(),
            copies: copies.clone(),
        };
        let mut window = Window::configured(session, size, 1., || {
            GlobalContexts::get().insert_context(Clipboard::create(Box::new(provider)));
        });
        assert_eq!(reads.get(), 0);
        // Text reaches Send only as a share from another application (the Android adapter's single plain-text item).
        incoming
            .lock()
            .unwrap()
            .replace(Ok(
                TransferText::try_from("staged explicitly".to_owned()).unwrap()
            ));
        shared_event.send_replace(());
        until(&mut window, "shared draft", |_| {
            own.snapshot()
                .staged_text
                .as_ref()
                .is_some_and(|draft| draft.text.as_str() == "staged explicitly")
        });
        assert_eq!(reads.get(), 0, "a share never reads the clipboard");
        assert!(own.snapshot().transfers.is_empty());
        let ask = tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap();

        if size == DESKTOP {
            // Drive the actual Send portal, then read the QR from the rendered
            // screen with the same decoder the Receive camera uses.
            until(&mut window, "the code-making portal", |window| {
                window.shows("TAP FOR")
            });
            use freya::prelude::{Label, MouseButton};
            use freya_testing::prelude::{MouseEventName, PlatformEvent};
            let at = window
                .runner
                .find(|node, element| {
                    let label = Label::try_downcast(element)?;
                    (label.text == "TAP FOR" && node.is_visible())
                        .then(|| node.layout().area.center())
                })
                .unwrap();
            let cursor = (f64::from(at.x), f64::from(at.y)).into();
            for name in [MouseEventName::MouseDown, MouseEventName::MouseUp] {
                window.runner.send_event(PlatformEvent::Mouse {
                    name,
                    cursor,
                    button: Some(MouseButton::Left),
                });
                window.runner.process_events_and_layout();
                if matches!(name, MouseEventName::MouseDown) {
                    // The portal rejects contacts shorter than a deliberate tap.
                    std::thread::sleep(std::time::Duration::from_millis(
                        crate::view::MIN_TOUCH_MS + 10,
                    ));
                }
            }
            until(&mut window, "the QR code to be drawn", |window| {
                let state = own.snapshot();
                state.files_code.is_some_and(|code| code.live)
                    && state.staged_text.is_none()
                    && !window.shows("TAP FOR")
                    && !window.shows("CHOOSE FILES")
            });
            let frame = image::load_from_memory(&window.png()).unwrap().to_luma8();
            let invitation = crate::qr::invitation_in_frame(
                frame.as_raw(),
                frame.width() as usize,
                frame.height() as usize,
            )
            .expect("Send did not draw a readable QR code for the staged text");
            ask.block_on(other.command(Command::JoinInvitation { invitation }))
                .unwrap();
            until(&mut window, "the text offered through the QR", |_| {
                other
                    .snapshot()
                    .transfers
                    .iter()
                    .any(|row| row.awaits_answer())
            });
            let transfer = other.snapshot().transfers[0].id.clone();
            ask.block_on(other.command(Command::AcceptTextTransfer { transfer }))
                .unwrap();
            until(
                &mut window,
                "the invited receiver to retain the text",
                |_| {
                    other.snapshot().transfers.iter().any(|row| {
                        matches!(
                            &row.item,
                            peersus_core::model::TransferItem::Text { received: Some(receipt) }
                                if receipt.text.as_str() == "staged explicitly"
                        )
                    })
                },
            );
        }

        // Represent the single plain-text item handed over by the Android adapter.
        assert!(window.click_text("RECEIVE") || window.click_text("Receive"));
        let shared = "shared from another app";
        incoming
            .lock()
            .unwrap()
            .replace(Ok(TransferText::try_from(shared.to_owned()).unwrap()));
        shared_event.send_replace(());
        until(
            &mut window,
            "the share to reopen Send and replace the draft",
            |window| {
                window.shows("Make files")
                    && own
                        .snapshot()
                        .staged_text
                        .as_ref()
                        .is_some_and(|draft| draft.text.as_str() == shared)
            },
        );
        assert_eq!(reads.get(), 0, "sharing did not request a clipboard read");

        let raw = " \thttp://example.test/here\n";
        let peer = other.snapshot().peers[0].id.clone();
        ask.block_on(other.command(Command::QueueText {
            destination: FileDestination::Peer { peer },
            text: TransferText::try_from(raw.to_owned()).unwrap(),
        }))
        .unwrap();
        until(&mut window, "wait for the text offer", |window| {
            window.shows("other-device wants to send you text") && window.shows("Accept")
        });
        assert!(
            own.snapshot()
                .transfers
                .iter()
                .any(|row| row.awaits_answer())
        );
        assert_eq!(copies.get(), 0);
        assert!(window.click_text("Accept"));
        until(&mut window, "the receipt card", |window| {
            window.shows("Text from other-device")
        });
        assert_eq!(copies.get(), 0);
        assert!(opens.lock().unwrap().is_empty());
        assert!(window.shows("Open") && window.shows("Copy") && window.shows("Close"));
        assert!(window.click_text("Open"));
        assert_eq!(*opens.lock().unwrap(), ["http://example.test/here"]);
        assert!(window.click_text("Copy"));
        assert_eq!(*contents.borrow(), raw);
        assert_eq!(copies.get(), 1);
        assert!(window.click_text("Close"));
        until(&mut window, "the card to close", |window| {
            !window.shows("Close")
        });
        assert!(window.click_text("TRANSFERS") || window.click_text("Transfers"));
        until(
            &mut window,
            "open and copy on the history entry",
            |window| window.shows("Open") && window.shows("Copy"),
        );
        assert_eq!(copies.get(), 1);
        assert!(window.click_text("Copy"));
        assert_eq!(copies.get(), 2);
    }
}

#[test]
fn navigation_lifts_only_the_incoming_tab_unless_motion_is_reduced() {
    use crate::{Page, link::Session, view::SettingsTab};
    use std::{sync::Arc, time::Duration};

    for (from, tab, title) in [
        (Page::Send, "RECEIVE", "READY TO RECEIVE"),
        (Page::Settings, "Device", "THIS DEVICE"),
    ] {
        for reduced in [false, true] {
            let mut snapshot = crate::demo::snapshot_sized(5, 8);
            snapshot.settings.reduced_motion = reduced;
            let mut session = Session::serving(snapshot);
            Arc::get_mut(&mut session).unwrap().start = Some((from, SettingsTab::Overview));
            let mut window = Window::on(session, DESKTOP);
            if !reduced {
                window.runner.animation_clock().set_speed(0.25);
            }
            let top = |w: &Window, name| w.text_area(name).unwrap().1;
            let tab_y = top(&window, tab);
            assert!(window.click_text(tab));
            let first = top(&window, title);
            if !reduced {
                window.runner.poll_n(Duration::from_millis(10), 9);
                window.settle();
            }
            let middle = top(&window, title);
            if !reduced {
                window.runner.poll_n(Duration::from_millis(10), 90);
                window.settle();
            }
            let settled = top(&window, title);
            assert_eq!(top(&window, tab), tab_y, "the navigation stays still");
            if reduced {
                assert_eq!((first, middle), (settled, settled));
            } else {
                assert!(
                    first > middle && middle > settled,
                    "{tab}: {first} → {middle} → {settled}"
                );
            }
            assert!(window.click_text(tab));
            assert_eq!(top(&window, title), settled, "reselecting does not replay");
        }
    }
}

#[test]
fn desktop_tabs_fade_their_selected_fill_without_moving() {
    use crate::{Page, link::Session, view::SettingsTab};
    use freya::engine::prelude::SkImage;
    use std::{sync::Arc, time::Duration};

    for reduced in [false, true] {
        let mut snapshot = crate::demo::snapshot_sized(5, 8);
        snapshot.settings.theme = peersus_core::config::Theme::Dark;
        snapshot.settings.reduced_motion = reduced;
        let mut session = Session::serving(snapshot);
        Arc::get_mut(&mut session).unwrap().start = Some((Page::Send, SettingsTab::Overview));
        let mut window = Window::on(session, DESKTOP);
        // The first input dismisses the independent wordmark animation in the window bar.
        window.key(NamedKey::Escape);
        window.settle();
        if !reduced {
            window.runner.animation_clock().set_speed(0.25);
        }
        let place = |w: &Window, name: &str| {
            let (left, top, right, _) = w.text_area(name).unwrap();
            (
                ((left + right) / 2.).round() as i32,
                (top - 9.).round() as i32,
            )
        };
        let send = place(&window, "SEND");
        let receive = place(&window, "RECEIVE");
        let shade = |w: &mut Window| {
            let image = SkImage::from_encoded(w.runner.render())
                .and_then(|image| image.make_raster_image(None, None))
                .unwrap();
            let pixels = image.peek_pixels().unwrap();
            [send, receive].map(|at| {
                let ink = pixels.get_color(at);
                u16::from(ink.r()) + u16::from(ink.g()) + u16::from(ink.b())
            })
        };
        let start = shade(&mut window);
        assert!(window.click_text("RECEIVE"));
        window.runner.poll_n(Duration::from_millis(10), 9);
        window.settle();
        let middle = shade(&mut window);
        window.runner.poll_n(Duration::from_millis(10), 96);
        window.settle();
        let end = shade(&mut window);
        assert_eq!(
            [place(&window, "SEND"), place(&window, "RECEIVE")],
            [send, receive]
        );
        assert!(
            start[0] > end[0] && start[1] < end[1],
            "{start:?} → {end:?}"
        );
        if reduced {
            assert_eq!(middle, end);
        } else {
            assert!(
                start[0] > middle[0]
                    && middle[0] > end[0]
                    && start[1] < middle[1]
                    && middle[1] < end[1],
                "{start:?} → {middle:?} → {end:?}",
            );
        }
    }
}

#[test]
fn desktop_tabs_center_their_contents_and_keep_the_accent_inside_the_capsule() {
    use crate::{Page, glyph, link::Session, view::SettingsTab};
    use freya::engine::prelude::SkImage;
    use peersus_core::config::{DesktopBarPosition, Theme};
    use std::sync::Arc;

    for size in [DESKTOP, (760., 560.)] {
        for edge in [DesktopBarPosition::Top, DesktopBarPosition::Bottom] {
            let mut snapshot = crate::demo::snapshot_sized(1, 4);
            snapshot.plugins.clear();
            snapshot.settings.theme = Theme::Dark;
            snapshot.settings.desktop_bar_position = edge;
            snapshot.settings.reduced_motion = true;
            let mut session = Session::serving(snapshot);
            Arc::get_mut(&mut session).unwrap().start =
                Some((Page::Receive, SettingsTab::Overview));
            let mut window = Window::on(session, size);
            let centres = ["SEND", "RECEIVE", "PEERS", "TRANSFERS"].map(|label| {
                let (left, _, right, _) = window.text_area(label).unwrap();
                (left + right - glyph::BAR - 8.) / 2.
            });
            let [(left, y), (right, _)] = wide_bar_gaps(&window);
            let step = centres[1] - centres[0];
            for pair in centres.windows(2) {
                assert!(
                    (pair[1] - pair[0] - step).abs() < 1.5,
                    "{size:?}: {centres:?}"
                );
            }
            assert!((f64::from(centres[0] + centres[3]) - (left + right)).abs() < 2.);

            let image = SkImage::from_encoded(window.runner.render())
                .and_then(|image| image.make_raster_image(None, None))
                .unwrap();
            let pixels = image.peek_pixels().unwrap();
            let x = centres[1].round() as i32;
            let y = y.round() as i32;
            let toward_page = if edge == DesktopBarPosition::Top {
                1
            } else {
                -1
            };
            let blue = |x, offset| pixels.get_color((x, y + toward_page * offset)).b();
            assert!(blue(x, 16) > blue(centres[0].round() as i32, 16));
            let peak = (20..32).max_by_key(|&offset| blue(x, offset)).unwrap();
            assert!(blue(x, peak) > blue(x + 24, peak).saturating_add(64));
            assert!(blue(x, peak) > blue(x, 35).saturating_add(64));
        }
    }
}

/// The eight bytes every PNG file begins with.
const PNG: &[u8] = b"\x89PNG\r\n\x1a\n";

#[test]
fn no_installed_extensions_leave_only_the_application_navigation() {
    use crate::{contributed_page, link::Session, navigation, view::View};
    use peersus_api::contributions::Placement;
    let mut snapshot = crate::demo::snapshot_sized(1, 0);
    snapshot.plugins.clear();
    snapshot.settings.extension_pages_together = true;
    let model = View::of(&snapshot);
    assert!(navigation::contributed_entries(&model).is_empty());
    for placement in [Placement::Primary, Placement::Settings, Placement::Status] {
        assert!(contributed_page::pages_here(&model, placement).is_empty());
    }
    let mut window = Window::on(Session::serving(snapshot), DESKTOP);
    assert!(window.shows("CHOOSE FILES"));
    assert!(
        !window.shows("EXTENSIONS"),
        "the main navigation must not offer an empty extension page"
    );
    assert!(window.png().starts_with(PNG));
}

#[test]
fn extension_navigation_keeps_its_labels_out_of_the_application_catalog() {
    use crate::{
        Page, i18n,
        navigation::{BottomTab, NavEntry, Tab},
        theme::DARK,
    };
    use freya::prelude::*;
    use freya_testing::TestingRunner;

    let language = i18n::fixture::language("ro");
    for mobile in [false, true] {
        let (mut runner, ()) = TestingRunner::new(
            move || {
                let entry = NavEntry {
                    page: Page::Contributed(1),
                    caption: "Battery".into(),
                    icon: "settings",
                };
                let on_select = EventHandler::new(|_| {});
                if mobile {
                    BottomTab {
                        entry,
                        active: true,
                        side: false,
                        palette: DARK,
                        on_select,
                        face: None,
                    }
                    .into_element()
                } else {
                    Tab {
                        entry,
                        active: true,
                        palette: DARK,
                        dense: false,
                        bottom: false,
                        reduced_motion: true,
                        on_select,
                        face: None,
                    }
                    .into_element()
                }
            },
            (300., 80.).into(),
            |runner| {
                runner.provide_root_context(|| {
                    i18n::Current(State::create(i18n::Shown {
                        language,
                        revision: 0,
                    }))
                });
            },
            1.,
        );
        runner.animation_clock().disable();
        runner.poll_n(std::time::Duration::from_millis(2), 12);
        runner.sync_and_update();
        runner.render_to_surface();
        let captions: Vec<_> = runner.find_many(|_, element| {
            Label::try_downcast(element).map(|label| label.text.into_owned())
        });
        assert_eq!(captions, ["Battery"], "mobile: {mobile}");
    }
}

#[test]
fn every_screen_opens_with_its_own_words_and_draws_at_both_widths() {
    for size in [DESKTOP, NARROW] {
        let mut pictures = Vec::new();
        for (page, words) in PAGES {
            let mut window = open(page, size);
            let texts = window.texts();
            for word in words {
                assert!(
                    texts.iter().any(|text| text == word),
                    "{page} at {size:?} does not show {word:?}; it shows {texts:?}"
                );
            }
            let picture = window.png();
            assert!(
                picture.starts_with(PNG) && picture.len() > 2_000,
                "{page} at {size:?} drew {} bytes, which is not a picture of a screen",
                picture.len()
            );
            pictures.push(picture);
        }
        // Five screens are five pictures: a root that ignored the page, or drew nothing but
        // its frame, would make them equal.
        for (index, picture) in pictures.iter().enumerate() {
            assert!(
                !pictures[..index].contains(picture),
                "{} at {size:?} drew the same picture as an earlier screen",
                PAGES[index].0
            );
        }
    }
}

#[test]
fn native_demo_settings_routes_show_timing_reports_and_update_offer() {
    for (page, words) in [
        (
            "diagnostics",
            &["Session timeline", "Session started", "demo-crash.dmp"][..],
        ),
        ("plugins", &["Started in 182 ms"][..]),
        (
            "device",
            &["UPDATES", "Version 99.0.0-demo is available."][..],
        ),
    ] {
        // Square is the desktop form. Make it tall enough to see sections below the fold.
        let mut window = open(page, (1600., 1600.));
        window.frame();
        for &text in words {
            assert!(
                window.shows(text),
                "{page}: missing {text:?}; {:?}",
                window.texts()
            );
        }
    }
}

#[test]
fn update_channel_choice_patches_settings_and_stays_hidden_for_managed_updates() {
    use crate::{Page, link::Session, view::SettingsTab};
    use peersus_app::app_update::{Installer, Kind, Target, UpdateService, Verified};
    use peersus_core::config::UpdateChannel;
    use std::sync::Arc;

    struct Installation(Result<Target, &'static str>);

    impl Installer for Installation {
        fn target(&self) -> Result<Target, &'static str> {
            self.0
        }

        fn install(&self, _: Verified, _: bool) -> Result<(), &'static str> {
            panic!("the channel choice must not install anything")
        }
    }

    let root = tempfile::tempdir().unwrap();
    for (name, reason) in [
        ("self-updating", None),
        ("flatpak", Some("This installation is updated by Flatpak")),
    ] {
        let executor = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .unwrap();
        let target = reason.map_or(
            Ok(Target {
                platform: "linux",
                architecture: "x86_64",
                kind: Kind::Archive,
            }),
            Err,
        );
        let (client, _) = executor
            .block_on(crate::demo_owner::start_with(
                root.path(),
                name,
                Default::default(),
                Default::default(),
                |owner| {
                    owner.with_updates(
                        UpdateService::new(target, &root.path().join(name)),
                        Arc::new(Installation(target)),
                    )
                },
            ))
            .unwrap();
        let mut session = Session::over(client.clone(), executor);
        Arc::get_mut(&mut session).unwrap().start = Some((Page::Settings, SettingsTab::Device));
        let mut window = Window::on(session, (1600., 1600.));
        window.scroll((800., 1000.), (0., -12000.));
        assert!(window.shows("UPDATES"), "{:?}", window.texts());
        if let Some(reason) = reason {
            assert!(window.shows(reason));
            assert!(!window.shows("Update channel") && !window.shows("Pre-release"));
        } else {
            assert!(window.shows("Update channel"), "{:?}", window.texts());
            assert!(window.click_text("Pre-release"), "{:?}", window.texts());
            until(&mut window, "the owner keeps the new channel", |_| {
                let snapshot = client.snapshot();
                snapshot.settings.update_channel == Some(UpdateChannel::PreRelease)
                    && snapshot.update.channel == Some(UpdateChannel::PreRelease)
            });
        }
    }
}

#[test]
fn update_channel_managed_store_opens_its_link_and_drives_only_store_actions() {
    use crate::link::{
        ManagedUpdateAction as Action, ManagedUpdateChannel, ManagedUpdateState as Status,
        ManagedUpdates, Session, UrlOpener,
    };
    use std::sync::{Arc, Mutex};

    let mut snapshot = crate::demo::snapshot_sized(0, 0);
    snapshot.update.status = peersus_core::model::UpdateStatus::Unsupported;
    snapshot.update.channel = None;
    let mut session = Session::serving(snapshot);
    let session_mut = Arc::get_mut(&mut session).unwrap();
    session_mut.start = Some((crate::Page::Settings, crate::view::SettingsTab::Device));
    let (updates, state) = tokio::sync::watch::channel(Status::Available { build: 42 });
    let pressed = Arc::new(Mutex::new(Vec::new()));
    session_mut.platform.managed_updates = Some(ManagedUpdates {
        state,
        act: Arc::new({
            let pressed = pressed.clone();
            move |action| {
                pressed.lock().unwrap().push(action);
                true
            }
        }),
        channel: Some(ManagedUpdateChannel {
            url: "https://example.test/testing/sample.app".into(),
            title: "Testing program",
            detail: "Join to receive test builds from this store.",
        }),
    });
    let opened = Arc::new(Mutex::new(Vec::new()));
    session_mut.platform.open_url = Some(UrlOpener(Arc::new({
        let opened = opened.clone();
        move |url| {
            opened.lock().unwrap().push(url.to_owned());
            true
        }
    })));

    // Tall enough for the whole Device tab, whose last row is the store's own channel, and wider than tall, so that the tabs
    // stay beside the page as in a desktop window.
    let mut window = Window::on(session, (2400., 2000.));
    assert!(window.shows("Build 42 is available from the store."));
    assert!(!window.shows("Update channel") && !window.shows("Update automatically"));
    assert!(window.click_text("Testing program"), "{:?}", window.texts());
    assert_eq!(
        *opened.lock().unwrap(),
        ["https://example.test/testing/sample.app"]
    );
    assert!(window.click_text("Update"));
    assert_eq!(*pressed.lock().unwrap(), [Action::Update]);

    updates.send_replace(Status::Downloading {
        downloaded: 1,
        total: 4,
    });
    until(
        &mut window,
        "store's measured download progress",
        |window| window.shows("Downloading the update… 25%"),
    );
    assert!(!window.shows("Update") && !window.shows("Restart to finish"));
    updates.send_replace(Status::Ready);
    until(&mut window, "restart to install", |window| {
        window.shows("Restart to finish")
    });
    assert!(window.click_text("Restart to finish"));
    assert_eq!(*pressed.lock().unwrap(), [Action::Update, Action::Finish]);
}

#[test]
fn peers_and_send_keep_presence_above_the_custom_status() {
    for size in [DESKTOP, NARROW] {
        for (page, messages) in [
            ("peers", &["In a meeting", "Muted"][..]),
            ("send", &["In a meeting +1"][..]),
        ] {
            let mut window = open(page, size);
            window.frame();
            let texts = window.texts();
            let first = texts
                .iter()
                .position(|text| text == "Alice's laptop")
                .expect("peer card");
            assert_eq!(texts[first + 1], "ONLINE", "{page} {size:?}");
            assert_eq!(
                &texts[first + 2..first + 2 + messages.len()],
                messages,
                "{page} {size:?}"
            );
        }
    }
}

#[test]
fn the_fixture_marks_the_window_as_a_demo_on_the_screen_itself() {
    // The marker is how nobody takes a picture of this window for a real device: it has to
    // be among what is drawn, not only in the data.
    let window = open("settings", DESKTOP);
    assert!(
        window.shows("Synthetic Demo (read-only)"),
        "{:?}",
        window.texts()
    );
}

#[test]
fn pressing_a_tab_changes_the_screen_at_both_widths() {
    for size in [DESKTOP, NARROW] {
        let mut window = open("send", size);
        assert!(window.shows("CHOOSE FILES"));
        for (tab, word) in [
            ("PEERS", "PAIRED PEERS"),
            ("TRANSFERS", "Search transfers"),
            ("RECEIVE", "READY TO RECEIVE"),
            ("SEND", "CHOOSE FILES"),
        ] {
            assert!(window.click_text(tab), "no {tab} tab at {size:?}");
            assert!(
                window.shows(word),
                "pressing {tab} at {size:?} did not show {word:?}; it shows {:?}",
                window.texts()
            );
        }
    }
}

#[test]
fn desktop_window_bar_wheel_reaches_the_page_through_gaps_and_curved_edges() {
    use crate::link::Session;
    use peersus_core::{
        config::DesktopBarPosition::{Bottom, Top},
        model::TransferState,
    };

    // The default opening size and the smallest allowed by the desktop window.
    for size in [DESKTOP, (760., 560.)] {
        for edge in [Top, Bottom] {
            let mut snapshot = crate::demo::snapshot_sized(1, 28);
            snapshot.settings.desktop_bar_position = edge;
            snapshot.settings.reduced_motion = true;
            snapshot.plugins.clear();
            snapshot.store = Default::default();
            for transfer in &mut snapshot.transfers {
                transfer.state = TransferState::Complete;
            }
            let mut window = Window::on(Session::serving(snapshot), size);
            assert!(window.click_text("TRANSFERS"));
            let [left, right] = wide_bar_gaps(&window);
            // The last point is inside the centre piece's bounding box, but not its round.
            let cutout = (right.0 - 8., right.1 + 26.);
            // The newest is listed first, so one of the newest is on screen before anything scrolls.
            let marker = "fixture-file-25.dat";
            for point in [left, right, cutout] {
                let before = window.text_area(marker).expect("transfer before scrolling");
                window.scroll(point, (0., -32.));
                let after = window.text_area(marker).expect("transfer after scrolling");
                assert!(
                    after.1 < before.1,
                    "{edge:?}, {size:?}, {point:?}: transfer did not move: {before:?} -> {after:?}"
                );
            }
        }
    }
}

fn wide_bar_gaps(window: &Window) -> [(f64, f64); 2] {
    use freya::prelude::{Color, Fill};
    let mut pieces = window.runner.find_many(|node, element| {
        let area = node.layout().area;
        let fill = element.style().background.clone();
        (area.height() == crate::view::HEADER_HEIGHT
            && [crate::theme::DARK.header, crate::theme::LIGHT.header]
                .into_iter()
                .any(|rgb| fill == Fill::Color(Color::from(rgb))))
        .then_some(area)
    });
    pieces.sort_by(|left, right| left.min_x().total_cmp(&right.min_x()));
    assert_eq!(pieces.len(), 3, "wide bar pieces: {pieces:?}");
    std::array::from_fn(|i| {
        assert!((pieces[i + 1].min_x() - pieces[i].max_x() - 12.).abs() < 0.5);
        (
            f64::from((pieces[i + 1].min_x() + pieces[i].max_x()) / 2.),
            f64::from(pieces[i].center().y),
        )
    })
}

fn desktop_gear(window: &Window) -> (f64, f64) {
    let [_, (right_gap, y)] = wide_bar_gaps(window);
    let diameter = crate::HEADER_ROUND;
    let discs: Vec<_> = window.runner.find_many(|node, _| {
        let area = node.layout().area;
        let centre = area.center();
        (f64::from(centre.x) > right_gap
            && (f64::from(centre.y) - y).abs() < 1.
            && (area.width() - diameter).abs() < 0.5
            && (area.height() - diameter).abs() < 0.5)
            .then_some(f64::from(centre.x))
    });
    (
        discs.into_iter().reduce(f64::min).expect("Settings gear"),
        y,
    )
}

/// The round controls of the header's size, wherever they are: the gear and the window buttons, and on approach the button that brings
/// them out. Their centres, left to right.
fn header_discs(window: &Window) -> Vec<(f64, f64)> {
    let diameter = crate::HEADER_ROUND;
    let mut discs: Vec<(f64, f64)> = window.runner.find_many(|node, _| {
        let area = node.layout().area;
        ((area.width() - diameter).abs() < 0.5
            && (area.height() - diameter).abs() < 0.5
            && node.is_visible())
        .then(|| (f64::from(area.center().x), f64::from(area.center().y)))
    });
    discs.sort_by(|a, b| a.0.total_cmp(&b.0));
    // A control and the box that holds it may be the same size at the same place: one disc.
    discs.dedup_by(|a, b| (a.0 - b.0).abs() < 0.5 && (a.1 - b.1).abs() < 0.5);
    discs
}

#[test]
fn window_buttons_on_approach_come_out_near_their_button_and_stay_while_it_was_pressed() {
    use crate::link::Session;
    use peersus_core::config::WindowButtons;

    let root = tempfile::tempdir().unwrap();
    let (session, owner, _other) = Session::paired_for_test(root.path());
    let mut window = Window::on(session, DESKTOP);
    let (_, bar_y) = desktop_gear(&window);
    let in_bar = |window: &Window| {
        header_discs(window)
            .into_iter()
            .filter(|(_, y)| (y - bar_y).abs() < 1.)
            .count()
    };
    // Always shown, as before: the gear and three window buttons in the bar.
    assert_eq!(in_bar(&window), 4);
    let (x, y) = desktop_gear(&window);
    window.click(x, y);
    assert!(window.click_text("Appearance"));
    assert!(window.click_text("Show on approach"));
    until(
        &mut window,
        "the gear and the three buttons giving way to one",
        |window| {
            owner.snapshot().settings.window_buttons == WindowButtons::OnApproach
                && in_bar(window) == 1
        },
    );
    // Away from Settings, so that the gear that comes out is seen to open it.
    assert!(window.click_text("SEND"), "{:?}", window.texts());
    until(&mut window, "Settings left for Send", |window| {
        !window.shows("Appearance")
    });
    let trigger = header_discs(&window)
        .into_iter()
        .rfind(|(_, y)| (y - bar_y).abs() < 1.)
        .unwrap();
    let below = |window: &Window| {
        header_discs(window)
            .into_iter()
            .filter(|(_, y)| *y > bar_y + f64::from(crate::HEADER_ROUND))
            .collect::<Vec<_>>()
    };
    assert!(below(&window).is_empty());
    // Near the button (not on it): Settings and the three come out under the bar, and none of the bar's own controls move.
    window.hover(trigger.0 + 20., trigger.1);
    until(&mut window, "the buttons coming out", |window| {
        below(window).len() == 4
    });
    assert_eq!(in_bar(&window), 1);
    // Away down the page: they go a moment later.
    window.hover(f64::from(DESKTOP.0 / 2.), f64::from(DESKTOP.1 / 2.));
    until(&mut window, "the buttons going away", |window| {
        below(window).is_empty()
    });
    // Pressed: they stay out wherever the pointer goes, until a press elsewhere.
    window.click(trigger.0, trigger.1);
    window.hover(f64::from(DESKTOP.0 / 2.), f64::from(DESKTOP.1 / 2.));
    until(&mut window, "the pressed buttons out", |window| {
        below(window).len() == 4
    });
    std::thread::sleep(std::time::Duration::from_millis(
        crate::view::WindowBatch::GRACE_MS + 200,
    ));
    window.settle();
    assert_eq!(below(&window).len(), 4, "pressed out, they stay");
    // Settings is the first of them and opens Settings, as it does in the bar; the pressed row stays out.
    let gear = below(&window)[0];
    window.click(gear.0, gear.1);
    until(
        &mut window,
        "Settings opened from the gear that came out",
        |window| window.shows("Appearance") && below(window).len() == 4,
    );
    // In the gap between two pieces of the bar, which belongs to the page and presses nothing.
    let (gap_x, gap_y) = wide_bar_gaps(&window)[0];
    window.click(gap_x, gap_y);
    until(
        &mut window,
        "a press elsewhere putting them away",
        |window| below(window).is_empty(),
    );
}

#[test]
fn the_window_buttons_move_to_the_left_end_of_the_bar_when_chosen_and_back_to_the_right() {
    use crate::link::Session;
    use peersus_core::config::WindowButtonsSide;

    let root = tempfile::tempdir().unwrap();
    let (session, owner, _other) = Session::paired_for_test(root.path());
    let mut window = Window::on(session, DESKTOP);
    let [_, (right_gap, bar_y)] = wide_bar_gaps(&window);
    let in_bar = |window: &Window| -> Vec<f64> {
        header_discs(window)
            .into_iter()
            .filter(|(_, y)| (y - bar_y).abs() < 1.)
            .map(|(x, _)| x)
            .collect()
    };
    // As the system has it on this one (not macOS): the gear and the three buttons at the right end.
    assert_eq!(
        owner.snapshot().settings.window_buttons_side,
        WindowButtonsSide::System
    );
    let discs = in_bar(&window);
    assert_eq!(discs.len(), 4, "{discs:?}");
    assert!(discs.iter().all(|x| *x > right_gap), "{discs:?}");
    let (x, y) = desktop_gear(&window);
    window.click(x, y);
    assert!(window.click_text("Appearance"));
    assert!(window.shows("Buttons side"), "{:?}", window.texts());
    assert!(window.click_text("Left"));
    until(
        &mut window,
        "the window buttons and the gear at the left end, read from the other side",
        |window| {
            let discs = in_bar(window);
            owner.snapshot().settings.window_buttons_side == WindowButtonsSide::Left
                && discs.len() == 4
                && discs.iter().all(|x| *x < wide_bar_gaps(window)[0].0)
        },
    );
    assert!(window.click_text("Right"));
    until(&mut window, "the buttons back at the right end", |window| {
        let discs = in_bar(window);
        discs.len() == 4 && discs.iter().all(|x| *x > wide_bar_gaps(window)[1].0)
    });
}

#[test]
fn desktop_window_bar_choice_saves_from_settings_and_is_used_when_reopened() {
    use crate::link::Session;
    use peersus_core::config::DesktopBarPosition::{Bottom, Top};

    let root = tempfile::tempdir().unwrap();
    let (session, owner, _other) = Session::paired_for_test(root.path());
    let mut window = Window::on(session, DESKTOP);
    let (x, y) = desktop_gear(&window);
    window.click(x, y);
    assert!(window.click_text("Appearance"));
    assert!(window.shows("Bar position"), "{:?}", window.texts());
    // One card, each title on the line of its choice and the choice after it.
    for (title, choice) in [
        ("Bar position", "Top"),
        ("Buttons", "Always shown"),
        ("Buttons side", "As the system"),
    ] {
        let (_, title_top, title_right, title_bottom) = window.text_area(title).unwrap();
        let (choice_left, choice_top, _, choice_bottom) = window.text_area(choice).unwrap();
        let middle = |top: f32, bottom: f32| (top + bottom) / 2.;
        assert!(
            (middle(title_top, title_bottom) - middle(choice_top, choice_bottom)).abs() < 4.
                && choice_left > title_right,
            "{title} beside {choice}"
        );
    }
    assert!(!window.shows("Window bar position") && !window.shows("Window buttons side"));
    assert_eq!(owner.snapshot().settings.desktop_bar_position, Top);
    assert!(window.click_text("Bottom"));
    until(
        &mut window,
        "the bar moving down without leaving Settings",
        |window| {
            owner.snapshot().settings.desktop_bar_position == Bottom
                && wide_bar_gaps(window)[0].1 > f64::from(DESKTOP.1 / 2.)
                && window.shows("Bar position")
        },
    );
    let saved = peersus_net::settings::SettingsStore::open(
        root.path().join("this-device").join("preferences.json"),
    )
    .unwrap();
    assert_eq!(saved.current().desktop_bar_position, Bottom);
    let mut restart = (*owner.snapshot()).clone();
    restart.settings = saved.current().clone();
    drop(window);
    let restarted = Window::on(Session::serving(restart), DESKTOP);
    assert!(wide_bar_gaps(&restarted)[0].1 > f64::from(DESKTOP.1 / 2.));
}

#[test]
fn separate_text_size_previews_during_drag_and_saves_only_on_release() {
    use crate::link::Session;
    use freya::prelude::AccessibilityRole;

    let root = tempfile::tempdir().unwrap();
    let (mut session, owner, _other) = Session::paired_for_test(root.path());
    std::sync::Arc::get_mut(&mut session).unwrap().start =
        Some((crate::Page::Settings, crate::view::SettingsTab::Appearance));
    let mut window = Window::on(session, (1120., 2100.));
    assert!(window.shows("Interface and text size"));
    assert!(!window.shows("Text size"));
    let (_, top, _, bottom) = window
        .text_area("Size text separately")
        .expect("separate sizing option");
    let point = window
        .runner
        .find(|node, element| {
            let center = node.layout().area.center();
            (element.accessibility().builder.role() == AccessibilityRole::Switch
                && node.is_visible()
                && (top - 10. ..=bottom + 25.).contains(&center.y))
            .then_some((f64::from(center.x), f64::from(center.y)))
        })
        .expect("the scale option has a switch");
    window.click(point.0, point.1);
    until(&mut window, "separate text slider", |window| {
        owner.snapshot().settings.scale_text_separately && window.shows("Text size")
    });

    let (start, end) = window
        .runner
        .find(|node, element| {
            let area = node.layout().area;
            (element.accessibility().builder.label() == Some("Text size") && node.is_visible())
                .then(|| {
                    let at = |fraction| {
                        (
                            f64::from(area.min_x() + 10. + (area.width() - 20.) * fraction),
                            f64::from(area.center().y),
                        )
                    };
                    (at(0.2), at(0.6))
                })
        })
        .expect("the text slider is reachable");
    window.runner.move_cursor_to(start);
    window.runner.press_at(start);
    window.runner.move_cursor_to(end);
    window.settle();
    assert!(window.shows("150 %"), "the slider follows the held pointer");
    assert_eq!(owner.snapshot().settings.text_scale, 1.);
    window.runner.release_at(end);
    until(&mut window, "the text size being saved", |_| {
        owner.snapshot().settings.text_scale == 1.5
    });
    let saved = peersus_net::settings::SettingsStore::open(
        root.path().join("this-device/preferences.json"),
    )
    .unwrap();
    assert_eq!(saved.current().text_scale, 1.5);
    assert_eq!(saved.current().scale, 1.);
}

#[test]
fn the_name_beside_the_mark_stays_on_one_line_at_either_end_of_the_bar() {
    use crate::link::Session;
    use freya::prelude::{Label, Paragraph};
    use peersus_core::config::WindowButtonsSide;
    for side in [WindowButtonsSide::Right, WindowButtonsSide::Left] {
        let mut snapshot = crate::demo::snapshot_sized(1, 4);
        snapshot.settings.reduced_motion = true;
        snapshot.settings.window_buttons_side = side;
        let window = Window::on(Session::serving(snapshot), DESKTOP);
        let name: Vec<_> = window.runner.find_many(|node, element| {
            (text_of!(element).as_deref()
                == Some(crate::view::name_shown(crate::view::name_part(1.)))
                && node.is_visible())
            .then(|| node.layout().area)
        });
        assert_eq!(name.len(), 1, "{side:?}: {:?}", window.texts());
        // One line of the 26-pixel bold word, as at the left: a word broken over two lines is about twice as tall.
        assert!(name[0].height() < 40., "{side:?}: {:?}", name[0]);
    }
}

#[test]
fn desktop_window_bar_settings_menu_opens_toward_the_page_and_accepts_a_press() {
    use crate::{link::Session, view::HEADER_HEIGHT};
    use freya::prelude::MouseButton;
    use freya_testing::prelude::{MouseEventName, PlatformEvent};
    use peersus_core::config::DesktopBarPosition::{Bottom, Top};
    for edge in [Top, Bottom] {
        let mut snapshot = crate::demo::snapshot_sized(1, 4);
        snapshot.settings.desktop_bar_position = edge;
        snapshot.settings.reduced_motion = true;
        let mut window = Window::on(Session::serving(snapshot), DESKTOP);
        assert!(window.click_text("TRANSFERS"));
        let open = |window: &mut Window| {
            let point = desktop_gear(window);
            for name in [MouseEventName::MouseDown, MouseEventName::MouseUp] {
                window.runner.send_event(PlatformEvent::Mouse {
                    name,
                    cursor: point.into(),
                    button: Some(MouseButton::Right),
                });
                window.settle();
            }
        };
        open(&mut window);
        let (_, top, _, bottom) = window.text_area("Appearance").expect("settings menu item");
        match edge {
            Top => assert!(top > HEADER_HEIGHT),
            Bottom => assert!(bottom < DESKTOP.1 - HEADER_HEIGHT),
        }
        window.click(445., 356.);
        assert!(!window.shows("Appearance"));
        open(&mut window);
        assert!(window.click_text("Device"));
        assert!(window.shows("THIS DEVICE"), "{:?}", window.texts());
    }
}

/// Where the round button of the search of Settings is laid out, in logical pixels: `(left, top, right, bottom)`. It is the one control
/// named "Search settings" that is a button, and it is there whether the field is open or not.
fn search_button(window: &Window) -> (f32, f32, f32, f32) {
    use freya::prelude::AccessibilityRole;
    let scale = window.scale;
    window
        .runner
        .find(|node, element| {
            let data = element.accessibility();
            (data.builder.label() == Some("Search settings")
                && data.builder.role() == AccessibilityRole::Button
                && node.is_visible())
            .then(|| {
                let area = node.layout().area;
                (
                    area.min_x() / scale,
                    area.min_y() / scale,
                    area.max_x() / scale,
                    area.max_y() / scale,
                )
            })
        })
        .expect("the round search button")
}

fn near(a: f32, b: f32) -> bool {
    (a - b).abs() < 0.5
}

/// How wide the shape of the search is: the widest painted box as tall as the button that ends where the button ends. The button itself
/// while the field is closed.
fn search_shape_width(window: &Window) -> f32 {
    use freya::prelude::{Color, Fill, Rect};
    let (_, top, right, bottom) = search_button(window);
    let scale = window.scale;
    window
        .runner
        .find_many(|node, element| {
            let rect = Rect::try_downcast(element)?;
            let area = node.layout().area;
            (rect.style.background != Fill::Color(Color::TRANSPARENT)
                && near(area.max_x() / scale, right)
                && near(area.height() / scale, bottom - top))
            .then(|| area.width() / scale)
        })
        .into_iter()
        .fold(0., f32::max)
}

/// The pixels of the square of `half` pixels each way round `(x, y)`, in the picture the window draws now.
fn pixels_round(window: &mut Window, x: f32, y: f32, half: i32) -> Vec<[u8; 4]> {
    use freya::engine::prelude::SkImage;
    let scale = window.scale;
    let image = SkImage::from_encoded(window.runner.render())
        .and_then(|image| image.make_raster_image(None, None))
        .unwrap();
    let pixels = image.peek_pixels().unwrap();
    let (cx, cy) = ((x * scale) as i32, (y * scale) as i32);
    let mut found = Vec::new();
    for dy in -half..=half {
        for dx in -half..=half {
            let colour = pixels.get_color((cx + dx, cy + dy));
            found.push([colour.r(), colour.g(), colour.b(), colour.a()]);
        }
    }
    found
}

/// The demo's notice of an update is drawn over everything at the foot of the window, a button there too: it is waited for, and closed
/// first, so that what a test presses is the button and not the notice over it.
fn without_the_demo_notice(window: &mut Window) {
    for _ in 0..40 {
        window.settle();
        if window.shows("✕") {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    if window.shows("✕") {
        assert!(window.click_text("✕"));
        until(window, "notice dismissed", |window| !window.shows("✕"));
    }
}

/// The whole life of the search on a window that shows Settings: a button that the field grows out of, the same button, with the same
/// magnifier and at the same place, closing it, and the field closing by itself when what was written in it is deleted.
fn the_search_grows_out_of_its_button_and_shrinks_back_into_it(window: &mut Window, what: &str) {
    use crate::view::SearchPill;
    without_the_demo_notice(window);
    assert!(
        !window.shows("Search settings"),
        "{what}: no field is drawn before the button is pressed"
    );
    let (left, top, right, bottom) = search_button(window);
    assert!(
        near(right - left, SearchPill::SIZE) && near(bottom - top, SearchPill::SIZE),
        "{what}: a disc a thumb can hit"
    );
    let (x, y) = ((left + right) / 2., (top + bottom) / 2.);
    let (click_x, click_y) = (f64::from(x), f64::from(y));
    // The picture of the magnifier is rasterised off the window's thread: it is waited for.
    let mut closed = pixels_round(window, x, y, 9);
    for _ in 0..80 {
        if closed.iter().any(|pixel| *pixel != closed[0]) {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(25));
        window.settle();
        closed = pixels_round(window, x, y, 9);
    }
    assert!(
        closed.iter().any(|pixel| *pixel != closed[0]),
        "{what}: the magnifier is drawn on the button"
    );
    window.click(click_x, click_y);
    assert!(
        window.shows("Search settings"),
        "{what}: {:?}",
        window.texts()
    );
    let field = search_shape_width(window);
    assert!(
        field > SearchPill::SIZE * 2.,
        "{what}: the field grew out of the button: {field}"
    );
    let (l, t, r, b) = search_button(window);
    assert!(
        near(l, left) && near(t, top) && near(r, right) && near(b, bottom),
        "{what}: the button stayed where it was, under the thumb"
    );
    assert_eq!(
        pixels_round(window, x, y, 9),
        closed,
        "{what}: the magnifier is the same picture when the field is open, not a mark that closes"
    );
    // Pressed again where it was pressed, it is the button again.
    window.click(click_x, click_y);
    assert!(!window.shows("Search settings"), "{what}");
    assert!(
        near(search_shape_width(window), SearchPill::SIZE),
        "{what}: the field went back into the button"
    );
    // Words find what they name; deleting all of them closes the search by itself.
    window.click(click_x, click_y);
    assert!(window.click_text("Search settings"), "{what}");
    window.write("lang");
    assert!(
        window.shows("Language · Device"),
        "{what}: {:?}",
        window.texts()
    );
    for _ in 0..4 {
        window.key(NamedKey::Backspace);
    }
    assert!(
        !window.shows("Search settings") && !window.shows("Language · Device"),
        "{what}: {:?}",
        window.texts()
    );
    assert!(near(search_shape_width(window), SearchPill::SIZE), "{what}");
    // With words in it, the same button closes it, and empties it.
    window.click(click_x, click_y);
    assert!(window.click_text("Search settings"), "{what}");
    window.write("lan");
    assert!(window.shows("lan"), "{what}: {:?}", window.texts());
    window.click(click_x, click_y);
    assert!(
        !window.shows("lan") && !window.shows("Search settings"),
        "{what}: {:?}",
        window.texts()
    );
}

#[test]
fn desktop_settings_search_is_a_round_button_at_the_foot_of_the_page_that_grows_into_its_field() {
    use crate::{
        Page,
        link::Session,
        view::{HEADER_HEIGHT, SearchPill, SettingsTab},
    };
    use peersus_core::config::DesktopBarPosition::{Bottom, Top};
    use std::sync::Arc;
    for edge in [Top, Bottom] {
        let mut snapshot = crate::demo::snapshot_sized(1, 4);
        snapshot.settings.desktop_bar_position = edge;
        snapshot.settings.reduced_motion = true;
        snapshot.settings.device_name = "Desk".into();
        let mut session = Session::serving(snapshot);
        Arc::get_mut(&mut session).unwrap().start = Some((Page::Settings, SettingsTab::Device));
        let mut window = Window::on(session, DESKTOP);
        assert!(
            window.shows("THIS DEVICE"),
            "{edge:?}: {:?}",
            window.texts()
        );
        // At the foot of the page, at the right, whichever edge the window bar is on: above the bar where it is along the bottom.
        let (left, top, _, bottom) = search_button(&window);
        assert!(left > DESKTOP.0 / 2. && top > DESKTOP.1 / 2., "{edge:?}");
        let bar = if edge == Bottom { HEADER_HEIGHT } else { 0. };
        assert!(bottom <= DESKTOP.1 - bar, "{edge:?}: {bottom}");
        the_search_grows_out_of_its_button_and_shrinks_back_into_it(
            &mut window,
            &format!("{edge:?}"),
        );
        assert!(
            window.shows("THIS DEVICE"),
            "{edge:?}: {:?}",
            window.texts()
        );
        // A word typed with no field holding the keyboard opens the search, and deleting it closes it.
        for letter in ["l", "a", "n", "g"] {
            window.write(letter);
        }
        assert!(window.shows("lang"), "{edge:?}: {:?}", window.texts());
        assert!(
            search_shape_width(&window) > SearchPill::SIZE * 2.,
            "{edge:?}: the field opened"
        );
        for _ in 0..4 {
            window.key(NamedKey::Backspace);
        }
        assert!(!window.shows("lang"), "{edge:?}: {:?}", window.texts());
        assert!(
            near(search_shape_width(&window), SearchPill::SIZE),
            "{edge:?}"
        );
        // What is typed into a field stays there: no search comes. The name is also in the window bar; the field is the last one drawn.
        let field = {
            use freya::prelude::{Label, Paragraph};
            window
                .runner
                .find_many(|node, element| {
                    (text_of!(element).as_deref() == Some("Desk") && node.is_visible())
                        .then(|| node.layout().area.center())
                })
                .pop()
                .expect("the device name field")
        };
        window.click(
            f64::from(field.x / window.scale),
            f64::from(field.y / window.scale),
        );
        window.write("x");
        assert!(
            window.shows("THIS DEVICE") && !window.texts().iter().any(|text| text == "x"),
            "{edge:?}: {:?}",
            window.texts()
        );
    }
}

#[test]
fn phone_settings_has_no_heading_and_the_same_search_button_is_above_the_bar_of_places() {
    for size in [PHONE, (360., 840.), NARROW] {
        let mut window = open("settings", size);
        window.settle();
        assert!(
            window.shows("HOW THINGS STAND"),
            "{size:?}: {:?}",
            window.texts()
        );
        // No title, no field and no Close: the heading is gone, and nothing in the page closes Settings.
        for words in ["Settings", "Close", "Search settings"] {
            assert!(
                !window.shows(words),
                "{size:?}: {words:?} is drawn: {:?}",
                window.texts()
            );
        }
        // Reachable by the thumb: in the lower right of the page, above the bar of places, which is always there.
        let (left, top, _, bottom) = search_button(&window);
        let bar = window.text_area("SEND").expect("the bar of places").1;
        assert!(left > size.0 / 2. && top > size.1 / 2., "{size:?}");
        assert!(
            bottom <= bar,
            "{size:?}: {bottom} is below the bar at {bar}"
        );
        the_search_grows_out_of_its_button_and_shrinks_back_into_it(
            &mut window,
            &format!("{size:?}"),
        );
        assert!(
            window.shows("HOW THINGS STAND"),
            "{size:?}: {:?}",
            window.texts()
        );
    }
}

/// How the four places of the bar are coloured, by name: a place that is marked has a colour of its own.
fn marks(window: &Window) -> Vec<String> {
    use freya::prelude::Label;
    ["SEND", "RECEIVE", "PEERS", "TRANSFERS"]
        .map(|name| {
            window
                .runner
                .find(|node, element| {
                    let label = Label::try_downcast(element)?;
                    (label.text == name && node.is_visible())
                        .then(|| format!("{:?}", label.text_style_data.color))
                })
                .unwrap_or_else(|| panic!("no {name} in the bar: {:?}", window.texts()))
        })
        .to_vec()
}

/// Where the button of Settings is in the header of a phone, in logical pixels.
fn phone_gear(window: &Window) -> (f64, f64) {
    let diameter = crate::HEADER_ROUND;
    let found = window.runner.find_many(|node, _| {
        let area = node.layout().area;
        (near(area.width(), diameter)
            && near(area.height(), diameter)
            && area.center().y < 80.
            && node.is_visible())
        .then(|| (area.center().x, area.center().y))
    });
    found
        .into_iter()
        .max_by(|a, b| a.0.total_cmp(&b.0))
        .map(|(x, y)| (f64::from(x / window.scale), f64::from(y / window.scale)))
        .expect("the Settings button")
}

#[test]
fn while_settings_is_open_no_place_of_the_bar_is_marked_and_the_place_under_it_is_marked_again_after()
 {
    let mut window = open("send", NARROW);
    window.settle();
    let before = marks(&window);
    assert!(
        before[0] != before[1] && before[1..].iter().all(|mark| *mark == before[1]),
        "Send is the place that is marked: {before:?}"
    );
    let (x, y) = phone_gear(&window);
    window.click(x, y);
    window.frame();
    window.settle();
    assert!(window.shows("HOW THINGS STAND"), "{:?}", window.texts());
    let open = marks(&window);
    assert!(
        open.iter().all(|mark| *mark == open[0]),
        "no place is marked while Settings is open: {open:?}"
    );
    // The same rule as the desktop's, where Settings is a page and no place of the bar is it.
    window.key(NamedKey::BrowserBack);
    window.frame();
    window.settle();
    assert!(!window.shows("HOW THINGS STAND"), "{:?}", window.texts());
    assert_eq!(
        marks(&window),
        before,
        "the place under the sheet is marked again"
    );
}

/// The layer every node is drawn on, as the toolkit works it out from the tree: its own layer, the layer it asked for, its label and
/// its width.
fn drawn_on(window: &Window) -> Vec<(i16, freya::prelude::Layer, Option<String>, f32)> {
    use freya::prelude::Layer;
    use freya_testing::TestingNode;
    fn walk(node: TestingNode, above: i16, out: &mut Vec<(i16, Layer, Option<String>, f32)>) {
        let element = node.element();
        let own = element.layer();
        let layer = match own {
            Layer::Relative(raise) => above.saturating_add(raise).saturating_add(1),
            Layer::Overlay => above.saturating_add(i16::MAX / 16),
            Layer::OverlayLevel(level) => i16::from(level.max(1)).saturating_mul(i16::MAX / 16),
        };
        let label = element.accessibility().builder.label().map(str::to_owned);
        out.push((layer, own, label, node.layout().area.width()));
        for child in node.children() {
            walk(child, layer, out);
        }
    }
    let root: TestingNode = window
        .runner
        .find(|node, _| Some(node))
        .expect("a window has a root");
    let mut all = Vec::new();
    walk(root, 0, &mut all);
    all
}

#[test]
fn a_picker_opened_in_settings_is_drawn_above_the_search_button_wherever_the_two_meet() {
    use freya::prelude::Layer;
    let mut window =
        Window::open(&["--demo-page=settings".to_owned()], (1100., 3200.)).expect("the demo opens");
    let english = |window: &Window| {
        window
            .texts()
            .iter()
            .filter(|text| *text == "English")
            .count()
    };
    let closed = english(&window);
    assert!(window.click_text("English"), "{:?}", window.texts());
    window.frame();
    window.settle();
    assert!(english(&window) > closed, "the list did not open");
    let all = drawn_on(&window);
    let button = all
        .iter()
        .find(|(_, _, label, _)| label.as_deref() == Some("Search settings"))
        .expect("the search button");
    let list: Vec<_> = all
        .iter()
        .filter(|(_, own, _, width)| *own == Layer::Overlay && (*width - 260.).abs() < 0.5)
        .collect();
    assert!(
        !list.is_empty(),
        "the list of languages is a layer of its own"
    );
    for (layer, ..) in list {
        assert!(
            *layer > button.0,
            "the list is drawn on layer {layer}, under the search button on {}",
            button.0
        );
    }
}

/// The hint of the way back on a window of its own, over the owner's link, with the waits it is given.
fn hint_runner(
    link: crate::link::Link,
    counted: u8,
    reduced: bool,
    times: crate::view::HintTimes,
) -> freya_testing::TestingRunner {
    let (mut runner, ()) = freya_testing::TestingRunner::new(
        move || crate::back_hint::Host {
            link: link.clone(),
            palette: crate::theme::DARK,
            reduced_motion: reduced,
            counted,
        },
        (335., 700.).into(),
        move |_| {
            freya::prelude::GlobalContexts::get().insert_context(times);
        },
        1.,
    );
    runner.animation_clock().enable();
    runner.poll_n(std::time::Duration::from_millis(2), 12);
    runner
}

/// Let the window turn until `ms` after `started`.
fn run_until(runner: &mut freya_testing::TestingRunner, started: std::time::Instant, ms: u64) {
    let end = started + std::time::Duration::from_millis(ms);
    while std::time::Instant::now() < end {
        runner.poll_n(std::time::Duration::from_millis(10), 2);
    }
}

/// Where the left edge of the arrow is, while it is in sight.
fn arrow_left(runner: &freya_testing::TestingRunner) -> Option<f32> {
    use freya::prelude::Rect;
    let size = crate::view::BackHint::SIZE;
    runner.find(|node, element| {
        let area = node.layout().area;
        (Rect::try_downcast(element).is_some()
            && near(area.width(), size)
            && near(area.height(), size)
            && node.is_visible())
        .then_some(area.min_x())
    })
}

#[test]
fn the_back_hint_is_shown_at_the_first_three_entries_then_only_when_idle_and_once_for_the_visit() {
    use crate::{link::Session, view::HintTimes};
    use std::time::Instant;
    let times = HintTimes {
        idle_ms: 600,
        come_ms: 100,
        hold_ms: 300,
        go_ms: 100,
        still_ms: 300,
    };
    let root = tempfile::tempdir().unwrap();
    let (session, own, _other) = Session::paired_for_test(root.path());
    let link = session.link.as_ref().expect("an owner").clone();
    for visit in 1..=4_u8 {
        // The owner holds the visits counted before this one: it is what makes the third entry the last that shows the hint.
        let counted = own.snapshot().settings.settings_visits;
        assert_eq!(counted, visit - 1, "visit {visit}");
        let started = Instant::now();
        let mut runner = hint_runner(link.clone(), counted, false, times);
        run_until(&mut runner, started, 250);
        assert_eq!(
            arrow_left(&runner).is_some(),
            visit <= 3,
            "visit {visit}: {:?}",
            arrow_left(&runner)
        );
        if visit == 4 {
            // Idle: nothing yet, then once, then not again however long the person stays still.
            run_until(&mut runner, started, 850);
            assert!(
                arrow_left(&runner).is_some(),
                "shown to a person who stayed idle"
            );
            run_until(&mut runner, started, 1500);
            assert!(arrow_left(&runner).is_none(), "and gone again");
            let mut shown = 0;
            let mut was = false;
            for step in 0..15 {
                run_until(&mut runner, started, 1500 + 100 * (step + 1));
                let now = arrow_left(&runner).is_some();
                shown += u32::from(now && !was);
                was = now;
            }
            assert_eq!(shown, 0, "once for the visit, not again while it lasts");
        }
        // The owner is told of the visit, once, and counts it.
        for _ in 0..200 {
            if own.snapshot().settings.settings_visits == visit {
                break;
            }
            run_until(&mut runner, Instant::now(), 25);
        }
        assert_eq!(
            own.snapshot().settings.settings_visits,
            visit,
            "visit {visit}"
        );
    }
    // A touch puts the moment off: the visit after the fourth, touched at 350 ms, is shown nothing at 800 ms but is shown at 1150 ms.
    let started = Instant::now();
    let mut runner = hint_runner(link, own.snapshot().settings.settings_visits, false, times);
    run_until(&mut runner, started, 350);
    runner.move_cursor_to((20., 20.));
    run_until(&mut runner, started, 800);
    assert!(arrow_left(&runner).is_none(), "a touch put the moment off");
    run_until(&mut runner, started, 1150);
    assert!(
        arrow_left(&runner).is_some(),
        "shown once nothing was touched for as long as it takes"
    );
}

#[test]
fn with_reduced_motion_the_back_hint_stands_still_in_its_place_for_a_moment_and_goes() {
    use crate::{
        link::Session,
        view::{BackHint, HintTimes},
    };
    use std::time::Instant;
    let times = HintTimes {
        idle_ms: 5_000,
        come_ms: 400,
        hold_ms: 300,
        go_ms: 300,
        still_ms: 400,
    };
    let root = tempfile::tempdir().unwrap();
    let (session, _own, _other) = Session::paired_for_test(root.path());
    let link = session.link.as_ref().expect("an owner").clone();
    let started = Instant::now();
    let mut runner = hint_runner(link, 0, true, times);
    run_until(&mut runner, started, 100);
    let first = arrow_left(&runner).expect("shown from the first moment, with no slide");
    assert!(near(first, BackHint::REST), "{first}");
    run_until(&mut runner, started, 300);
    assert_eq!(arrow_left(&runner), Some(first), "it does not move");
    run_until(&mut runner, started, 800);
    assert!(arrow_left(&runner).is_none(), "and it is brief");
}

#[test]
fn the_back_hint_slides_in_from_the_edge_stays_and_leaves_when_motion_is_not_reduced() {
    use crate::{
        link::Session,
        view::{BackHint, HintTimes},
    };
    use std::time::Instant;
    let times = HintTimes {
        idle_ms: 5_000,
        come_ms: 400,
        hold_ms: 300,
        go_ms: 300,
        still_ms: 300,
    };
    let root = tempfile::tempdir().unwrap();
    let (session, _own, _other) = Session::paired_for_test(root.path());
    let link = session.link.as_ref().expect("an owner").clone();
    let started = Instant::now();
    let mut runner = hint_runner(link, 0, false, times);
    run_until(&mut runner, started, 100);
    let coming = arrow_left(&runner).expect("coming in");
    run_until(&mut runner, started, 250);
    let nearer = arrow_left(&runner).expect("nearer");
    run_until(&mut runner, started, 600);
    let in_place = arrow_left(&runner).expect("in its place");
    assert!(coming < BackHint::REST - 8., "{coming}");
    assert!(
        coming < nearer && nearer < in_place + 0.01,
        "{coming} {nearer} {in_place}"
    );
    assert!(near(in_place, BackHint::REST), "{in_place}");
    run_until(&mut runner, started, 1300);
    assert!(arrow_left(&runner).is_none(), "it went the way it came");
}

#[test]
fn desktop_window_bar_leaves_the_offer_and_notice_clear_of_either_edge() {
    use crate::{link::Session, view::HEADER_HEIGHT};
    use peersus_api::notification::Notification;
    use peersus_core::{
        config::DesktopBarPosition::{Bottom, Top},
        model::{NotificationSource, PostedNotification, TransferState},
    };

    for edge in [Top, Bottom] {
        let mut snapshot = crate::demo::snapshot_sized(1, 1);
        snapshot.settings.desktop_bar_position = edge;
        snapshot.settings.reduced_motion = true;
        let offer = &mut snapshot.transfers[0];
        offer.incoming = true;
        offer.state = TransferState::Offered;
        offer.name = "Offered document.txt".into();
        snapshot.notifications.push(PostedNotification {
            id: 1,
            source: NotificationSource::App,
            notification: Notification::saying("Document is ready"),
        });
        let window = Window::on(Session::serving(snapshot), DESKTOP);
        let (_, offer_y, _, _) = window.text_area("Offered document.txt").expect("offer");
        let (_, _, _, cancel_bottom) = window.text_area("Cancel").expect("offer control");
        let (_, notice_y, _, notice_bottom) =
            window.text_area("Document is ready").expect("notice");
        assert!(notice_y > DESKTOP.1 / 2.);
        match edge {
            Top => assert!(notice_bottom < offer_y && cancel_bottom <= DESKTOP.1),
            Bottom => {
                assert!(cancel_bottom < DESKTOP.1 / 2.);
                assert!(notice_bottom <= DESKTOP.1 - HEADER_HEIGHT);
            }
        }
    }
}

const CANVAS_INK: [u8; 4] = [38, 170, 133, 255];

fn document_on(
    snapshot: &mut peersus_core::model::Snapshot,
    canvas: bool,
) -> Option<crate::canvas_view::TestFrame> {
    use peersus_api::{
        contributions::{Page, Placement, Surface},
        elements::{Colour, Length, Node, Style, Tone},
        manifest::{Execution, Manifest},
    };
    use peersus_core::{
        model::{PageView, PluginInfo, PluginStatus, Standing},
        plugins::PluginId,
    };
    let plugin = PluginId::new("layout-fixture").unwrap();
    let mut manifest = Manifest::new(Execution::Process);
    manifest.contributions.pages = vec![Page {
        id: "document".into(),
        label: "Document".into(),
        placement: Placement::Primary,
        icon: None,
        source: None,
        surface: Some(Surface::Elements),
        needs_device: false,
        capability: None,
        platforms: vec![],
    }];
    snapshot.plugins.push(PluginInfo {
        started_in_ms: None,
        id: plugin.clone(),
        manifest,
        standing: Standing::Ready,
        status: PluginStatus::Running,
        grantable: Default::default(),
        program: None,
        package: None,
        agreed: true,
        from_store: false,
    });

    let style = Style {
        width: Length::Percent(10000),
        height: Length::Px(1100),
        background: if canvas {
            Colour::Transparent
        } else {
            Colour::Accent
        },
        ..Default::default()
    };
    let plane = if canvas {
        Node::Canvas {
            id: "picture".into(),
            style,
            observe: vec![],
            a11y: vec![],
        }
    } else {
        Node::Box {
            id: None,
            style,
            children: vec![],
            observe: vec![],
        }
    };
    let row = |text: &str| Node::Text {
        text: text.into(),
        tone: Tone::Body,
        lines: None,
        size: Some(20),
        overflow: Default::default(),
    };
    let tree = Node::Box {
        id: None,
        style: Style {
            width: Length::Percent(10000),
            gap: 12,
            ..Default::default()
        },
        children: vec![row("First item"), plane, row("Last item")],
        observe: vec![],
    };
    tree.validate().unwrap();
    snapshot.page_views.push(PageView {
        plugin: plugin.clone(),
        page: "document".into(),
        view: tree,
    });
    canvas.then(|| {
        crate::canvas_view::TestFrame::new(
            peersus_app::ipc::FrameKey {
                plugin,
                page: "document".into(),
                canvas: "picture".into(),
            },
            2,
            2,
            CANVAS_INK.repeat(4),
        )
        .expect("checked Canvas frame")
    })
}

#[test]
fn desktop_window_bar_renders_every_page_kind_through_the_gaps_at_both_edges() {
    use crate::{link::Session, view::HEADER_HEIGHT};
    use peersus_core::{
        config::{DesktopBarPosition, Theme},
        model::TransferState,
    };
    let output = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/px-topbar");
    std::fs::create_dir_all(&output).unwrap();
    let background = [0, 0, 0, 255];
    let (r, g, b) = crate::theme::DARK.receive;
    let elements_ink = [r, g, b, 255];

    for (edge, placement) in [
        (DesktopBarPosition::Top, "top"),
        (DesktopBarPosition::Bottom, "bottom"),
    ] {
        let (clear_top, clear_bottom) = crate::view::Form::Wide.window_bar(edge).clearance();
        for (kind, first, last) in [
            ("built-in", "Search transfers", "fixture-file-01.dat"),
            ("settings", "THIS DEVICE", "Save as…"),
            ("elements", "First item", "Last item"),
            ("canvas", "First item", "Last item"),
        ] {
            let mut snapshot = crate::demo::snapshot_sized(3, 28);
            snapshot.settings.desktop_bar_position = edge;
            snapshot.settings.theme = Theme::Dark;
            snapshot.settings.reduced_motion = true;
            snapshot.plugins.clear();
            snapshot.store = Default::default();
            for transfer in &mut snapshot.transfers {
                transfer.state = TransferState::Complete;
            }
            let frame = if matches!(kind, "elements" | "canvas") {
                document_on(&mut snapshot, kind == "canvas")
            } else {
                None
            };
            let mut window = Window::on(Session::serving(snapshot), DESKTOP);
            if let Some(frame) = frame {
                window
                    .runner
                    .run_in(|| freya::prelude::provide_root_context(frame));
            }
            match kind {
                "built-in" => assert!(window.click_text("TRANSFERS")),
                "settings" => {
                    let (x, y) = desktop_gear(&window);
                    window.click(x, y);
                    assert!(window.click_text("Device"));
                }
                _ => assert!(window.click_text("Document")),
            }
            window.settle();
            let gaps = wide_bar_gaps(&window);
            let [_, (x, y)] = gaps;
            let edge_y = if edge == DesktopBarPosition::Top {
                HEADER_HEIGHT / 2.
            } else {
                DESKTOP.1 - HEADER_HEIGHT / 2.
            };
            assert!(
                (y - f64::from(edge_y)).abs() < 1.,
                "{kind} {placement}: {y}"
            );
            let area = |window: &Window, label: &str| {
                window.text_area(label).unwrap_or_else(|| {
                    panic!("{kind} {placement}: no {label:?}: {:?}", window.texts())
                })
            };
            let first_area = area(&window, first);
            assert!(first_area.1 >= clear_top && first_area.3 <= DESKTOP.1 - clear_bottom);

            let rendered = (0..16).find_map(|_| {
                let png = window.png();
                let pixels = image::load_from_memory(&png).unwrap().to_rgba8();
                let colour = match kind {
                    "elements" => Some(elements_ink),
                    "canvas" => Some(CANVAS_INK),
                    _ => None,
                };
                // In Settings the left gap is over the fixed sidebar, not over the scroll view.
                let start = usize::from(kind == "settings");
                let shows_page = gaps[start..].iter().all(|&(x, y)| {
                    let x = x.round() as u32;
                    let y = y.round() as u32;
                    (y - 18..=y + 18).any(|y| {
                        let pixel = pixels.get_pixel(x, y).0;
                        colour.map_or(pixel != background, |ink| pixel == ink)
                    })
                });
                if shows_page {
                    if let Some(ink) = colour {
                        assert_ne!(
                            pixels
                                .get_pixel((x - 45.).round() as u32, y.round() as u32)
                                .0,
                            ink,
                            "{kind} {placement}: the centre piece must be above the document"
                        );
                    }
                    Some(png)
                } else {
                    window.scroll((x, y), (0., -56.));
                    None
                }
            });
            std::fs::write(
                output.join(format!("{kind}-{placement}.png")),
                rendered.unwrap_or_else(|| panic!("{kind} {placement}: no page paint in the gaps")),
            )
            .unwrap();

            window.scroll((x, 400.), (0., -12000.));
            let last_area = area(&window, last);
            assert!(
                last_area.1 >= clear_top && last_area.3 <= DESKTOP.1 - clear_bottom,
                "{kind} {placement}: last row is laid under the bar: {last_area:?}"
            );
        }
    }
}

#[test]
fn copy_settings_shows_the_actions_of_the_direction_chosen_and_follows_a_change_of_it() {
    use crate::link::Session;
    let mut snapshot = crate::demo::snapshot_sized(1, 0);
    snapshot.settings.reduced_motion = true;
    snapshot.plugins.clear();
    snapshot.store = Default::default();
    let mut window = Window::on(Session::serving(snapshot), DESKTOP);
    let (x, y) = desktop_gear(&window);
    window.click(x, y);
    assert!(window.click_text("Device"));
    window.settle();
    // The section is the last of the tab.
    window.scroll((600., 400.), (0., -12000.));
    window.settle();
    let shows = |window: &Window, words: &str| window.text_area(words).is_some();
    // Export is the direction a person starts in: its two actions, and none of Import's.
    assert!(
        shows(&window, "Export") && shows(&window, "Import"),
        "{:?}",
        window.texts()
    );
    assert!(shows(&window, "Copy") && shows(&window, "Save as…"));
    assert!(!shows(&window, "Paste") && !shows(&window, "Load file…"));
    assert!(window.click_text("Import"));
    window.settle();
    assert!(
        shows(&window, "Paste") && shows(&window, "Load file…"),
        "{:?}",
        window.texts()
    );
    assert!(!shows(&window, "Save as…"));
    // And back: the chosen direction is the only one whose actions show.
    assert!(window.click_text("Export"));
    window.settle();
    assert!(shows(&window, "Save as…") && !shows(&window, "Load file…"));
}

/// Draws every `*.json` extension page in `$PAGE_JSON_DIR` in the real window, as the application draws an extension's page,
/// and writes `<name>.png` beside it: the narrowest phone for a name with `phone` in it, a larger phone for `narrow`, else the
/// desktop window. How an
/// extension's own rendered page is seen without a device (Chat's `dump_pages` writes such files). Run by hand:
/// `PAGE_JSON_DIR=dir cargo test -p peersus-ui --features headless draws_extension_pages_from_files -- --ignored`.
#[test]
#[ignore]
fn draws_extension_pages_from_files() {
    let Some(dir) = std::env::var_os("PAGE_JSON_DIR") else {
        return;
    };
    for entry in std::fs::read_dir(&dir).unwrap() {
        let path = entry.unwrap().path();
        if path.extension() != Some("json".as_ref()) {
            continue;
        }
        let value: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        let tree = peersus_api::elements::Node::parse(&value)
            .unwrap_or_else(|refused| panic!("{}: {refused:?}", path.display()));
        let name = path.to_string_lossy();
        let size = if name.contains("phone") {
            PHONE
        } else if name.contains("narrow") {
            NARROW
        } else {
            DESKTOP
        };
        let mut snapshot = crate::demo::snapshot_sized(1, 0);
        snapshot.settings.reduced_motion = true;
        snapshot.plugins.clear();
        snapshot.store = Default::default();
        document_on(&mut snapshot, false);
        snapshot.page_views.last_mut().unwrap().view = tree;
        // The page is in the navigation under its extension's name and picture, taken from the file's name
        // (`chat-conversation-phone.json` is Chat's): these pictures are also the ones its store listing shows.
        let owner = path
            .file_stem()
            .and_then(|stem| stem.to_str())
            .and_then(|stem| stem.split('-').next())
            .unwrap_or("document")
            .to_owned();
        let label = owner[..1].to_uppercase() + &owner[1..];
        let page = &mut snapshot
            .plugins
            .last_mut()
            .unwrap()
            .manifest
            .contributions
            .pages[0];
        page.label = label.clone();
        page.icon = Some(owner.clone());
        let mut window = Window::on(crate::link::Session::serving(snapshot), size);
        assert!(
            window.click_text(&label),
            "{}: no page to open",
            path.display()
        );
        std::fs::write(path.with_extension("png"), window.png()).unwrap();
    }
}

#[test]
fn page_segments_keep_every_option_on_a_phone_whatever_its_words() {
    use peersus_api::elements::{ChoiceOption, MAX_SEGMENTS, Node};
    let long = |n: usize| format!("A rather long option, number {n}, in some language");
    for count in [2, MAX_SEGMENTS] {
        let tree = Node::Column {
            children: vec![Node::Segments {
                id: "way".into(),
                options: (0..count)
                    .map(|n| ChoiceOption {
                        id: format!("o{n}"),
                        label: long(n),
                    })
                    .collect(),
                chosen: "o0".into(),
            }],
        };
        tree.validate().unwrap();
        let mut snapshot = crate::demo::snapshot_sized(1, 0);
        snapshot.settings.reduced_motion = true;
        snapshot.plugins.clear();
        snapshot.store = Default::default();
        document_on(&mut snapshot, false);
        snapshot.page_views.last_mut().unwrap().view = tree;
        let mut window = Window::on(crate::link::Session::serving(snapshot), PHONE);
        assert!(window.click_text("Document"), "{count}: no page to open");
        window.settle();
        for n in 0..count {
            let words = window.text_area(&long(n)).unwrap_or_else(|| {
                panic!("{count}: option {n} is not drawn: {:?}", window.texts())
            });
            assert!(
                words.0 >= 0. && words.2 <= PHONE.0,
                "{count}: option {n} leaves the phone: {words:?}"
            );
        }
    }
}

#[test]
fn a_fixed_width_column_of_an_extension_page_is_cut_to_a_narrow_card_and_not_clipped() {
    // Two columns of a fixed 340 px beside each other, as a page may lay out a wide window, drawn in the extension's card in
    // Settings on a phone. Each column is narrowed to the card: its segments and its switch stay inside, none cut at the edge.
    let column = |tag: &str| {
        serde_json::json!({"k":"box","style":{"width":{"unit":"px","value":340},"gap":12},"children":[
            {"k":"text","text":format!("Column {tag}"),"tone":"title"},
            {"k":"segments","id":format!("access-{tag}"),"options":[
                {"id":"off","label":"Off"},{"id":"read","label":"Read"},{"id":"write","label":"Read and write"}
            ],"chosen":"write"},
            {"k":"toggle","id":format!("remember-{tag}"),"label":format!("Remember {tag}"),"on":true}
        ]})
    };
    let tree = serde_json::json!({"k":"box","style":{"horizontal":true,"wrap":true,"gap":24},"children":[
        column("a"), column("b")
    ]});
    let tree = peersus_api::elements::Node::parse(&tree).unwrap();
    let size = (360., 9000.);
    let mut snapshot = crate::demo::snapshot_sized(1, 0);
    snapshot.settings.reduced_motion = true;
    snapshot.plugins.clear();
    snapshot.store = Default::default();
    document_on(&mut snapshot, false);
    snapshot
        .plugins
        .last_mut()
        .unwrap()
        .manifest
        .contributions
        .pages[0]
        .placement = peersus_api::contributions::Placement::Settings;
    snapshot.page_views.last_mut().unwrap().view = tree;
    let mut session = crate::link::Session::serving(snapshot);
    std::sync::Arc::get_mut(&mut session).unwrap().start =
        Some((crate::Page::Settings, crate::view::SettingsTab::Extensions));
    let mut window = Window::on(session, size);
    window.settle();
    let card = window
        .text_area("Column a")
        .expect("the page is drawn in its card");
    let write = window.text_area("Read and write");
    assert!(
        window.cut_off_at_the_side(size.0).is_empty(),
        "cut at the side: {:?} (Read and write at {write:?})",
        window.cut_off_at_the_side(size.0)
    );
    assert!(card.0 > 0. && write.is_none_or(|w| w.2 <= size.0));
}

fn dock_document(
    edge: peersus_core::config::DesktopBarPosition,
    tree: peersus_api::elements::Node,
) -> Window {
    let mut snapshot = crate::demo::snapshot_sized(1, 0);
    snapshot.settings.desktop_bar_position = edge;
    snapshot.settings.reduced_motion = true;
    snapshot.plugins.clear();
    snapshot.store = Default::default();
    document_on(&mut snapshot, false);
    tree.validate().unwrap();
    snapshot.page_views.last_mut().unwrap().view = tree;
    let mut window = Window::on(crate::link::Session::serving(snapshot), DESKTOP);
    assert!(window.click_text("Document"));
    window
}

fn dock_box(
    style: peersus_api::elements::Style,
    children: Vec<peersus_api::elements::Node>,
) -> peersus_api::elements::Node {
    peersus_api::elements::Node::Box {
        id: None,
        style,
        children,
        observe: vec![],
    }
}

#[test]
fn a_page_choice_opens_from_its_words_and_closes_once_an_option_is_picked() {
    use peersus_api::elements::{ChoiceOption, Node};
    use peersus_core::config::DesktopBarPosition::Top;
    let option = |id: &str, label: &str| ChoiceOption {
        id: id.into(),
        label: label.into(),
    };
    let mut window = dock_document(
        Top,
        Node::Column {
            children: vec![Node::Choice {
                id: "card".into(),
                options: vec![
                    option("auto", "Automatic: AMD (external)"),
                    option("c0", "AMD (external)"),
                    option("c1", "AMD"),
                ],
                chosen: "auto".into(),
                above: false,
                lead: None,
            }],
        },
    );
    assert!(window.shows("Automatic: AMD (external)") && !window.shows("AMD"));
    // Pressed on its words, not only on its chevron.
    assert!(window.click_text("Automatic: AMD (external)"));
    assert!(
        window.shows("AMD (external)") && window.shows("AMD"),
        "the menu did not open from the words: {:?}",
        window.texts()
    );
    // What is chosen is in the button; the menu offers only the others.
    assert_eq!(
        window
            .texts()
            .iter()
            .filter(|text| *text == "Automatic: AMD (external)")
            .count(),
        1,
        "the chosen option is listed again: {:?}",
        window.texts()
    );
    assert!(window.click_text("AMD"));
    assert!(
        !window.shows("AMD (external)"),
        "the menu stayed open after a pick: {:?}",
        window.texts()
    );
}

#[test]
fn a_long_page_choice_opens_where_the_window_has_room_and_scrolls_within_it() {
    use peersus_api::elements::{ChoiceOption, Length, Node, Style};
    use peersus_core::config::DesktopBarPosition::Top;
    let options: Vec<ChoiceOption> = (0..peersus_api::contributions::MAX_CHOICES)
        .map(|n| ChoiceOption {
            id: format!("d{n}"),
            label: format!("Disk {n:02}"),
        })
        .collect();
    // At the top of the page, and at its foot inside a page that scrolls (as Monitor's cards are).
    for space in [0_u16, 560] {
        let mut window = dock_document(
            Top,
            dock_box(
                Style {
                    width: Length::Percent(10000),
                    height: Length::Percent(10000),
                    scroll: true,
                    ..Default::default()
                },
                vec![
                    dock_box(
                        Style {
                            height: Length::Px(space),
                            ..Default::default()
                        },
                        vec![],
                    ),
                    Node::Choice {
                        id: "disk".into(),
                        options: options.clone(),
                        chosen: "d0".into(),
                        above: false,
                        lead: None,
                    },
                ],
            ),
        );
        let button = window.text_area("Disk 00").expect("the choice is shown");
        assert!(window.click_text("Disk 00"));
        // Every row that is drawn lies inside the window, on the side of the button with room for it.
        let rows: Vec<(f32, f32, f32, f32)> = (1..options.len())
            .filter_map(|n| window.text_area(&format!("Disk {n:02}")))
            .collect();
        assert!(
            rows.len() >= 3,
            "{space}: the menu did not open: {:?}",
            window.texts()
        );
        let (_, window_height) = DESKTOP;
        for row in &rows {
            assert!(
                row.1 >= 0. && row.3 <= window_height && row.0 >= 0. && row.2 <= DESKTOP.0,
                "{space}: a row is drawn outside the window: {row:?}"
            );
        }
        let below = rows.iter().all(|row| row.1 >= button.3);
        let above = rows.iter().all(|row| row.3 <= button.1);
        assert!(
            below || above,
            "{space}: the menu lies over its button: {rows:?} {button:?}"
        );
        assert_eq!(
            below,
            space == 0,
            "{space}: opened on the side without room"
        );
        // More rows than fit: it scrolls within its room rather than running off the window.
        assert!(rows.len() < options.len() - 1 || rows.iter().all(|row| row.3 <= window_height));
        // The last row drawn can be picked; a press elsewhere closes it too.
        let last = rows.last().copied().unwrap();
        window.click(
            f64::from((last.0 + last.2) / 2.),
            f64::from((last.1 + last.3) / 2.),
        );
        assert!(
            window.text_area("Disk 01").is_none(),
            "{space}: a pick left the menu open"
        );
        assert!(window.click_text("Disk 00"));
        assert!(window.text_area("Disk 01").is_some());
        window.click(f64::from(DESKTOP.0) - 40., f64::from(window_height) / 2.);
        assert!(
            window.text_area("Disk 01").is_none(),
            "{space}: a press elsewhere left it open"
        );
        // The rows that did not fit are reached by scrolling the menu, and the last of them picked.
        assert!(window.click_text("Disk 00"));
        let last_label = format!("Disk {:02}", options.len() - 1);
        let over = window.text_area("Disk 02").expect("the menu is open");
        let point = (
            f64::from((over.0 + over.2) / 2.),
            f64::from((over.1 + over.3) / 2.),
        );
        for _ in 0..40 {
            if window
                .text_area(&last_label)
                .is_some_and(|row| row.3 <= window_height)
            {
                break;
            }
            window.scroll(point, (0., -120.));
        }
        let row = window
            .text_area(&last_label)
            .expect("the last row was never scrolled into view");
        assert!(row.1 >= 0. && row.3 <= window_height, "{space}: {row:?}");
        assert!(window.click_text(&last_label));
        assert!(
            window.text_area("Disk 01").is_none(),
            "{space}: picking the last row left the menu open"
        );
    }
}

#[test]
fn a_page_choice_holds_its_picture_against_its_words_and_lists_each_option_whole() {
    use peersus_api::elements::{ChoiceOption, Length, Node, Style};
    use peersus_core::config::DesktopBarPosition::Top;
    const LONG: &str = "md127: RAID 1, 3.6 TB, /srv/archive";
    let choice = |chosen: &str| Node::Choice {
        id: "disk".into(),
        options: vec![
            ChoiceOption {
                id: "short".into(),
                label: "md0".into(),
            },
            ChoiceOption {
                id: "long".into(),
                label: LONG.into(),
            },
        ],
        chosen: chosen.into(),
        above: false,
        lead: Some(Box::new(Node::Drawing {
            width: 16,
            height: 16,
            layers: vec![],
            shapes: vec![],
        })),
    };
    let narrow = |chosen: &str| {
        dock_document(
            Top,
            dock_box(
                Style {
                    width: Length::Px(120),
                    ..Default::default()
                },
                vec![choice(chosen)],
            ),
        )
    };
    // The long option's natural width, chosen on a page with room.
    let whole = dock_document(
        Top,
        Node::Column {
            children: vec![choice("long")],
        },
    )
    .text_area(LONG)
    .expect("the chosen option is shown");
    let whole = whole.2 - whole.0;
    let mut window = narrow("short");
    let words = window.text_area("md0").expect("the chosen option is shown");
    // The picture is inside the button.
    window.click(f64::from(words.0) - 8., f64::from((words.1 + words.3) / 2.));
    let row = window
        .text_area(LONG)
        .unwrap_or_else(|| panic!("pressing the picture did not open: {:?}", window.texts()));
    assert!(
        (row.2 - row.0 - whole).abs() < 1.,
        "the listed option is cut to {} of {whole}",
        row.2 - row.0
    );
    assert!(
        row.0 >= 0. && row.2 <= DESKTOP.0,
        "the row leaves the window: {row:?}"
    );
}

#[test]
fn desktop_dock_window_controls_take_the_press_over_nested_scrollbars() {
    use freya::prelude::Layer;
    use peersus_api::elements::{Length, MAX_DEPTH, Style};
    use peersus_core::config::DesktopBarPosition::Top;

    let content = dock_box(
        Style {
            height: Length::Px(840),
            ..Default::default()
        },
        vec![],
    );
    let scroller = dock_box(
        Style {
            // The nested scrollbar must sit beneath the gear at the desktop's right edge.
            width: Length::Px(DESKTOP.0 as u16 - 210),
            height: Length::Px(160),
            scroll: true,
            ..Default::default()
        },
        vec![content],
    );
    let raised = (0..MAX_DEPTH - 3).fold(scroller, |child, _| {
        dock_box(
            Style {
                width: Length::Percent(10000),
                height: Length::Px(160),
                overlay: true,
                ..Default::default()
            },
            vec![child],
        )
    });
    let mut window = dock_document(
        Top,
        dock_box(
            Style {
                width: Length::Percent(10000),
                height: Length::Px(1200),
                ..Default::default()
            },
            vec![raised],
        ),
    );
    let gear = desktop_gear(&window);
    window.scroll((600., 350.), (0., -100.));
    assert!(
        window
            .runner
            .find(|node, element| {
                let area = node.layout().area;
                (element.layer() == Layer::Relative(999)
                    && area.contains((gear.0 as f32, gear.1 as f32).into()))
                .then_some(())
            })
            .is_some(),
        "a guest scrollbar must actually cross the gear at {gear:?}",
    );
    window.click(gear.0, gear.1);
    assert!(
        window.shows("HOW THINGS STAND"),
        "the gear did not open Settings through the scrollbar: {:?}",
        window.texts()
    );
}

fn dock_device_chooser(edge: peersus_core::config::DesktopBarPosition) -> Window {
    use peersus_api::elements::{Length, Node, Style};
    use peersus_core::config::DesktopBarPosition::Bottom;
    let chooser = dock_box(
        Style {
            // The bottom fixture starts under the dock, even when the default height changes.
            at: Some([
                340_000,
                if edge == Bottom {
                    (DESKTOP.1 as i32 - 79) * 1000
                } else {
                    0
                },
            ]),
            ..Default::default()
        },
        vec![Node::Devices {
            id: "destination".into(),
            chosen: None,
            pick: Default::default(),
            show: Default::default(),
            above: false,
            this_device: false,
            entries: vec![],
        }],
    );
    dock_document(
        edge,
        dock_box(
            Style {
                width: Length::Percent(10000),
                height: Length::Px(1150),
                ..Default::default()
            },
            vec![chooser],
        ),
    )
}

#[test]
fn desktop_dock_focus_reveals_a_page_control_before_keyboard_activation_at_either_edge() {
    use crate::view::HEADER_HEIGHT;
    use peersus_core::config::DesktopBarPosition::{Bottom, Top};

    for edge in [Top, Bottom] {
        let mut window = dock_device_chooser(edge);
        let label = "Choose a device";
        if edge == Top {
            window.scroll((700., 350.), (0., -90.));
        }
        let (_, top, _, bottom) = window.text_area(label).expect("chooser face");
        let [left, right] = wide_bar_gaps(&window);
        let (x0, _, x1, _) = window.text_area(label).unwrap();
        assert!(f64::from(x0) > left.0 + 12. && f64::from(x1) < right.0 - 12.);
        assert!(
            if edge == Top {
                top >= 0. && bottom < HEADER_HEIGHT
            } else {
                top > DESKTOP.1 - HEADER_HEIGHT && bottom <= DESKTOP.1
            },
            "{edge:?}: chooser is not under the solid centre piece: {top}..{bottom}",
        );
        // The page's scroll view is a tab stop of its own (Freya 0.6.0-alpha.5): it takes the first Tab and moves nothing.
        window.key(NamedKey::Tab);
        assert_eq!(
            window
                .text_area(label)
                .map(|(_, top, _, bottom)| (top, bottom)),
            Some((top, bottom)),
            "{edge:?}: the focused page moved"
        );
        window.key(NamedKey::Tab);
        let (_, top, _, bottom) = window.text_area(label).expect("focused chooser");
        assert!(
            if edge == Top {
                top >= HEADER_HEIGHT
            } else {
                bottom <= DESKTOP.1 - HEADER_HEIGHT
            },
            "{edge:?}: Tab left the control behind the dock: {top}..{bottom}",
        );
        window.key(NamedKey::Enter);
        assert!(
            window.shows("No device is paired"),
            "the revealed chooser did not take Enter"
        );
    }
}

#[test]
fn desktop_dock_does_not_let_a_page_menu_follow_its_anchor_into_the_bar() {
    use crate::view::HEADER_HEIGHT;
    use peersus_core::config::DesktopBarPosition::Bottom;

    let mut window = dock_device_chooser(Bottom);
    let point = (700., 350.);
    window.scroll(point, (0., -120.));
    assert!(window.click_text("Choose a device"));
    assert!(window.shows("No device is paired"));
    window.scroll(point, (0., 120.));
    assert!(
        window.text_area("Choose a device").unwrap().1 > DESKTOP.1 - HEADER_HEIGHT,
        "the open menu's anchor must be behind the dock",
    );
    let menu = window.text_area("No device is paired");
    assert!(
        menu.is_none_or(|area| area.3 <= DESKTOP.1 - HEADER_HEIGHT),
        "the page menu moved across the dock: {menu:?}",
    );
}

#[test]
fn desktop_dock_resize_grip_takes_the_press_over_the_occupied_edge_with_the_menu_closed() {
    use crate::link::Session;
    use freya::prelude::{AppCommand, CursorIcon, GlobalContexts, Platform};
    use peersus_core::config::DesktopBarPosition::{Bottom, Top};
    use std::{cell::Cell, rc::Rc};

    let actual = [Top, Bottom].map(|edge| {
        let mut snapshot = crate::demo::snapshot_sized(1, 4);
        snapshot.settings.desktop_bar_position = edge;
        snapshot.settings.reduced_motion = true;
        let mut window = Window::on(Session::serving(snapshot), DESKTOP);
        let peers = window.text_area("PEERS").expect("the middle dock piece");
        let x = f64::from((peers.0 + peers.2) / 2.);
        let y = if edge == Top { 3. } else { DESKTOP.1 - 3. };
        let grip = (x, f64::from(y));
        window.runner.move_cursor_to(grip);
        let cursor = window.runner.cursor_icon();

        // There is no native window in this runner. Count the platform callback queued
        // by the first pointer-down, before any release, movement, or double click.
        let requests = Rc::new(Cell::new(0));
        window.runner.run_in(|| {
            let original = Platform::get();
            let native_window = original.current_window();
            let requests = requests.clone();
            let observer = Platform::new(move |event| match event {
                AppCommand::Erased(_) => requests.set(requests.get() + 1),
                event => original.send(event),
            });
            observer.register_window(native_window);
            GlobalContexts::get().insert_context(observer);
        });
        window.runner.press_at(grip);
        (requests.get(), cursor)
    });
    assert_eq!(actual, [(1, CursorIcon::NResize), (1, CursorIcon::SResize)]);
}

#[test]
fn desktop_dock_resize_grip_still_handles_pointer_down_with_the_quick_menu_open() {
    use freya::prelude::{CursorIcon, MouseButton};
    use freya_testing::prelude::{MouseEventName, PlatformEvent};

    let mut window = open("transfers", DESKTOP);
    let grip = (3., 230.);
    window.runner.move_cursor_to(grip);
    assert_eq!(window.runner.cursor_icon(), CursorIcon::WResize);
    let gear = desktop_gear(&window);
    for name in [MouseEventName::MouseDown, MouseEventName::MouseUp] {
        window.runner.send_event(PlatformEvent::Mouse {
            name,
            cursor: gear.into(),
            button: Some(MouseButton::Right),
        });
        window.settle();
    }
    assert!(window.shows("Appearance"));
    window.runner.press_at(grip);
    window.settle();
    assert!(
        !window.shows("Appearance"),
        "the grip did not handle the resize press"
    );
}

#[test]
fn desktop_dock_room_filling_canvas_fits_the_viewport_without_scrolling_at_either_edge() {
    use peersus_api::elements::{Length, Node};
    use peersus_core::config::{DesktopBarPosition, Theme};

    for edge in [DesktopBarPosition::Top, DesktopBarPosition::Bottom] {
        let mut snapshot = crate::demo::snapshot_sized(1, 0);
        snapshot.settings.desktop_bar_position = edge;
        snapshot.settings.theme = Theme::Dark;
        snapshot.settings.reduced_motion = true;
        snapshot.plugins.clear();
        snapshot.store = Default::default();
        let frame = document_on(&mut snapshot, true).unwrap();
        let page = snapshot.page_views.last_mut().unwrap();
        let Node::Box { children, .. } = &mut page.view else {
            panic!("the fixture must contain a canvas");
        };
        let mut root = children.remove(1);
        let Node::Canvas { style, .. } = &mut root else {
            panic!("a viewport-sized Canvas root");
        };
        style.height = Length::Percent(10000);
        root.validate().unwrap();
        page.view = root;
        let mut window = Window::on(crate::link::Session::serving(snapshot), DESKTOP);
        window
            .runner
            .run_in(|| freya::prelude::provide_root_context(frame));
        assert!(window.click_text("Document"));
        let gaps = wide_bar_gaps(&window);
        let shows_canvas = |window: &mut Window| {
            let image = image::load_from_memory(&window.png()).unwrap().to_rgba8();
            gaps.into_iter()
                .all(|(x, y)| image.get_pixel(x.round() as u32, y.round() as u32).0 == CANVAS_INK)
        };
        // The page is the room between the document's padding and the bar's clearance: nothing of it lies behind the
        // bar, and the document has nothing to scroll, whichever edge the bar is on.
        let before = window.png();
        assert!(
            !shows_canvas(&mut window),
            "{edge:?}: canvas must stay clear of the bar"
        );
        window.scroll((600., 350.), (0., -300.));
        assert!(
            !shows_canvas(&mut window),
            "{edge:?}: canvas must stay clear of the bar"
        );
        assert!(
            before == window.png(),
            "{edge:?}: a page that fills the room must not scroll"
        );
    }
}

#[test]
fn desktop_dock_keeps_tall_notices_out_of_the_incoming_offer_at_high_scale() {
    use crate::link::Session;
    use peersus_api::notification::{Button, Notification};
    use peersus_core::{
        config::DesktopBarPosition::Bottom,
        model::{NotificationSource, PostedNotification, TransferState},
    };
    let mut snapshot = crate::demo::snapshot_sized(1, 2);
    snapshot.settings.desktop_bar_position = Bottom;
    snapshot.settings.reduced_motion = true;
    for (i, transfer) in snapshot.transfers.iter_mut().enumerate() {
        transfer.state = TransferState::Offered;
        transfer.incoming = true;
        transfer.name = format!("Offered file {}.txt", i + 1);
    }
    let response = |id| format!("Answer notice {id}");
    for id in 1..=3 {
        let notification = Notification {
            buttons: vec![Button {
                id: "answer".into(),
                label: response(id),
            }],
            ..Notification::saying(
                "This notification contains sufficient detail to wrap across several lines. "
                    .repeat(4),
            )
        };
        notification.validate().unwrap();
        snapshot.notifications.push(PostedNotification {
            id,
            source: NotificationSource::App,
            notification,
        });
    }
    let mut window = Window::on_scaled(Session::serving(snapshot), (762., 510.), 1.5);
    let offer = window.text_area("View files").expect("incoming offer");
    assert!(!window.shows("Offered file 2.txt"));
    assert!(!window.shows(&response(3)), "not all three notices fit");
    for id in 1..=3 {
        if let Some(notice) = window.text_area(&response(id)) {
            assert!(
                notice.1 >= offer.3,
                "notice {id} overlapped the offer: {notice:?} vs {offer:?}"
            );
        }
    }
    assert!(window.click_text("View files"));
    assert!(
        window.shows("Offered file 2.txt"),
        "a notice intercepted the offer's press"
    );
    assert!(window.click_text("View files"));
    // This row is below the notice viewport at first, not discarded or permanently clipped.
    window.scroll((660., 330.), (0., -1200.));
    assert!(window.shows(&response(3)), "{:?}", window.texts());
}

#[test]
fn a_command_pressed_in_the_demo_changes_nothing_it_shows() {
    // Every command is refused by the demo's client. What the screen must not do is act as
    // though it had been carried out: the device is still listed after "Forget".
    let mut window = open("peers", DESKTOP);
    assert!(window.shows("Alice's laptop"));
    assert!(window.click_text("Forget"), "{:?}", window.texts());
    // A confirmation, if the screen asks for one, is answered too.
    for confirm in ["Forget", "Forget device", "Yes"] {
        if window.click_text(confirm) {
            break;
        }
    }
    assert!(
        window.shows("Alice's laptop"),
        "a refused command removed the device from the screen: {:?}",
        window.texts()
    );
}

#[test]
fn a_window_opened_with_a_store_link_shows_that_extension_in_the_extensions_of_settings() {
    for size in [DESKTOP, NARROW] {
        let mut window = Window::open(
            &[
                "--demo-page=send".to_owned(),
                "--demo-link=peersus://store/synthetic-maps".to_owned(),
            ],
            size,
        )
        .expect("the demo opens");
        window.settle();
        window.frame();
        window.settle();
        // Settings, on its Extensions tab (the page on a desktop, the sheet over Send on a phone), with the linked extension's row
        // and its Install. Neither has a heading or a field until the round search button is pressed.
        assert!(
            !window.shows("Search settings") && !window.shows("Close"),
            "{size:?}: {:?}",
            window.texts()
        );
        assert!(
            window.shows("synthetic-maps") && window.shows("Install"),
            "{size:?}: {:?}",
            window.texts()
        );
        // What Install downloads is on the card before it is pressed, and the line is whole on a phone too.
        let credit = format!(
            "by Synthetic authors · version 1.2.0 · {}",
            crate::view::size_in_words(71_253)
        );
        assert!(window.shows(&credit), "{size:?}: {:?}", window.texts());
        assert!(
            !window.cut_off_at_the_side(size.0).contains(&credit),
            "{size:?}: the credit line runs past the window"
        );
        if size == DESKTOP {
            assert!(
                !window.shows("CHOOSE FILES"),
                "the page is Settings, not Send: {:?}",
                window.texts()
            );
        }
    }
    // Without a link the same window opens where it was asked to.
    let mut plain =
        Window::open(&["--demo-page=send".to_owned()], DESKTOP).expect("the demo opens");
    plain.settle();
    assert!(
        plain.shows("CHOOSE FILES") && !plain.shows("synthetic-maps"),
        "{:?}",
        plain.texts()
    );
}

#[test]
fn a_store_row_keeps_its_place_while_its_extension_is_staged_and_installed() {
    use std::sync::Arc;
    // The last listed extension goes through what Install does to the snapshot: listed, waiting for its licence, installed.
    // Its card, and the cards around it, stay where they were in every state (it once jumped to the top once installed).
    let maps = peersus_core::plugins::PluginId::new("synthetic-maps").unwrap();
    let listed = crate::demo::snapshot_sized(1, 0);
    let mut package = listed.plugins[0].clone();
    package.id = maps.clone();
    package.from_store = true;
    let mut staged = listed.clone();
    staged.staged.push(package.clone());
    let mut installed = listed.clone();
    installed.plugins.push(package);
    for listing in &mut installed.store.listings {
        if listing.plugin == maps {
            listing.installed_version = Some(listing.version.clone());
        }
    }
    let executor = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap();
    // The store remembers what was installed on the first render. A periodic replay could
    // advance past that render before the window opened, or skip the staged card entirely.
    let (snapshots, receiver) = tokio::sync::watch::channel(Arc::new(listed));
    let (client, mut commands) = peersus_app::runtime::Client::local(receiver);
    executor.spawn(async move {
        while commands
            .answer_next(|_| Some(Err(peersus_app::runtime::DEMO_READ_ONLY)))
            .await
        {}
    });
    let mut session = crate::link::Session::over(client, executor);
    Arc::get_mut(&mut session).unwrap().start =
        Some((crate::Page::Settings, crate::view::SettingsTab::Extensions));
    // Keep the desktop's two columns and show every card. A portrait window lays out all
    // Settings groups above the store, so the first measurement of another group moves it.
    let mut window = Window::on(session, (3600., 3500.));
    let places = |window: &Window| {
        ["synthetic-maps", "synthetic-notes", "synthetic-gallery"]
            .map(|name| window.text_area(name).map(|(left, top, _, _)| (left, top)))
    };
    until(&mut window, "the listed store card", |window| {
        window.shows("Install") && places(window).iter().all(Option::is_some)
    });
    let first = places(&window).map(Option::unwrap);
    // Not installed first: maps is the first card.
    let maps = first[0];
    assert!(
        first[1..].iter().all(|&(x, y)| y > maps.1 || x != maps.0),
        "{first:?}"
    );
    let check_places = |window: &Window| {
        let now = places(window).map(Option::unwrap);
        for (name, (was, is)) in ["maps", "notes", "gallery"]
            .iter()
            .zip(first.iter().zip(&now))
        {
            // Every card stays in its column. Its own card and those in the other column stay put; a card under it in its
            // column follows its height, which changes with its buttons.
            let same_column_below = near(was.0, maps.0) && was.1 > maps.1;
            assert!(
                near(was.0, is.0) && (same_column_below || near(was.1, is.1)),
                "{name} moved from {was:?} to {is:?}"
            );
        }
    };
    snapshots.send(Arc::new(staged)).unwrap();
    until(&mut window, "the staged store card", |window| {
        check_places(window);
        window.shows("WAITING FOR YOU") && window.shows("Install")
    });
    snapshots.send(Arc::new(installed)).unwrap();
    until(&mut window, "the installed store card", |window| {
        check_places(window);
        !window.shows("Install")
            && !window.shows("WAITING FOR YOU")
            && window.shows("synthetic-maps")
    });
    window.settle();
    check_places(&window);
}

#[test]
fn the_words_under_a_moving_transfer_change_once_a_second_and_not_with_every_snapshot() {
    use std::time::{Duration, Instant};
    // Thirty snapshots a second, each moving every transfer on.
    let mut window = Window::open(
        &[
            "--demo-page=transfers".to_owned(),
            "--demo-transfers=12".to_owned(),
            "--demo-replay=30".to_owned(),
        ],
        DESKTOP,
    )
    .expect("the demo opens");
    window.settle();
    let mut words = Vec::new();
    let mut shares = Vec::new();
    let start = Instant::now();
    while start.elapsed() < Duration::from_millis(700) {
        window.runner.poll_n(Duration::from_millis(10), 3);
        let texts = window.texts();
        words.push(
            texts
                .iter()
                .filter(|text| text.ends_with("elapsed"))
                .cloned()
                .collect::<Vec<_>>(),
        );
        shares.push(
            texts
                .into_iter()
                .filter(|text| text.ends_with('%'))
                .collect::<Vec<_>>(),
        );
    }
    assert!(
        words.iter().all(|said| !said.is_empty()),
        "no moving transfer"
    );
    shares.dedup();
    assert!(
        shares.len() > 3,
        "the snapshots did not move the transfers: {shares:?}"
    );
    words.dedup();
    // Within 0.7 s the clock turns at most once.
    assert!(
        words.len() <= 2,
        "the words changed {} times: {words:?}",
        words.len() - 1
    );
}

#[test]
fn back_closes_what_is_open_on_top_first_and_then_nothing_more() {
    // On a phone the store link opens Settings as a sheet over Send; Back closes it, and the page under it is as it was.
    let mut window = Window::open(
        &[
            "--demo-page=send".to_owned(),
            "--demo-link=peersus://store/synthetic-maps".to_owned(),
        ],
        NARROW,
    )
    .expect("the demo opens");
    window.settle();
    window.frame();
    window.settle();
    assert!(window.shows("Install"), "{:?}", window.texts());
    window.key(NamedKey::BrowserBack);
    window.frame();
    window.settle();
    assert!(!window.shows("Install"), "{:?}", window.texts());
    assert!(window.shows("CHOOSE FILES"), "{:?}", window.texts());
    // Nothing open: Back does nothing more here (a desktop or the demo has no platform Back to hand it to).
    window.key(NamedKey::BrowserBack);
    window.settle();
    assert!(window.shows("CHOOSE FILES"), "{:?}", window.texts());
}

#[test]
fn back_closes_the_newest_list_and_leaves_the_page_under_it() {
    // The language list over the Settings page: Back closes the list and nothing else.
    let mut window =
        Window::open(&["--demo-page=settings".to_owned()], (1100., 3200.)).expect("the demo opens");
    let english = |window: &Window| {
        window
            .texts()
            .iter()
            .filter(|text| *text == "English")
            .count()
    };
    let closed = english(&window);
    assert!(window.click_text("English"), "{:?}", window.texts());
    window.frame();
    window.settle();
    assert!(
        english(&window) > closed,
        "the list did not open: {:?}",
        window.texts()
    );
    window.key(NamedKey::BrowserBack);
    window.frame();
    window.settle();
    assert_eq!(english(&window), closed, "{:?}", window.texts());
    assert!(
        window.shows("HOW THINGS STAND"),
        "Back went further than the list: {:?}",
        window.texts()
    );
}

#[test]
fn escape_on_a_desktop_closes_the_newest_list_then_goes_to_the_first_screen_then_does_nothing() {
    let mut window =
        Window::open(&["--demo-page=settings".to_owned()], (1100., 3200.)).expect("the demo opens");
    let english = |window: &Window| {
        window
            .texts()
            .iter()
            .filter(|text| *text == "English")
            .count()
    };
    let closed = english(&window);
    assert!(window.click_text("English"), "{:?}", window.texts());
    window.frame();
    window.settle();
    assert!(english(&window) > closed, "the list did not open");
    window.key(NamedKey::Escape);
    window.frame();
    window.settle();
    assert_eq!(english(&window), closed, "{:?}", window.texts());
    assert!(
        window.shows("HOW THINGS STAND"),
        "Escape went further than the list"
    );
    window.key(NamedKey::Escape);
    window.frame();
    window.settle();
    assert!(!window.shows("HOW THINGS STAND"), "{:?}", window.texts());
    assert!(window.shows("CHOOSE FILES"), "{:?}", window.texts());
    // On the first screen a desktop's Escape has nowhere to go and leaves nothing.
    window.key(NamedKey::Escape);
    window.settle();
    assert!(window.shows("CHOOSE FILES"), "{:?}", window.texts());
}

#[test]
fn a_colour_typed_in_the_theme_editor_is_applied_at_once_and_an_unreadable_one_is_named() {
    const WARNING: &str = "Low contrast: “Primary text” on “Page background” may be hard to read.";
    const HINT: &str = "Enter six hexadecimal RGB digits, such as #708090.";
    // Open the desktop Appearance page directly. This test is about editing, not how a
    // portrait Settings sheet scrolls past other groups to get to the editor.
    let mut window = open("appearance", (1400., 1400.));
    // The page background is the element chosen when the editor opens, and the draft starts from the dark base.
    assert!(
        window.shows("Editing: Page background"),
        "{:?}",
        window.texts()
    );
    assert!(!window.shows(WARNING) && !window.shows(HINT));
    assert!(window.click_text("#000000"), "{:?}", window.texts());
    window.key(freya::prelude::NamedKey::End);
    for _ in 0..7 {
        window.key(freya::prelude::NamedKey::Backspace);
    }
    assert!(
        window.shows(HINT),
        "an empty colour is not said to be one: {:?}",
        window.texts()
    );
    // The colour of the dark base's own text: the page can no longer be read, and no button was pressed to apply it.
    window.write("#EEF2EE");
    assert!(
        window.shows(WARNING) && !window.shows(HINT),
        "{:?}",
        window.texts()
    );
    // The editor's buttons are under the colour field, below the window's first screen on this page: brought into view.
    window.scroll((700., 700.), (0., -240.));
    assert!(
        window.click_text("Reset selected element"),
        "{:?}",
        window.texts()
    );
    assert!(
        window.shows("#000000") && !window.shows(WARNING),
        "resetting the element did not give the base's colour back: {:?}",
        window.texts()
    );
    // What an action came to is said under the title, and discarding says so.
    assert!(window.click_text("Discard changes"));
    assert!(
        window.shows("Changes discarded; saved preferences are unchanged."),
        "{:?}",
        window.texts()
    );
}

/// The sizes every screen is laid out at, in logical pixels. A larger interface (the size a person chooses in Settings, or a
/// display with larger text) is the same window with fewer logical pixels across, so the narrow ones stand for a small phone
/// with the interface made larger, and the last for the desktop window. No size is offered that makes a window narrower than the
/// first (`interface_size::Percent::largest`).
const SIZES: [(f32, f32); 4] = [
    (crate::interface_size::Percent::NARROWEST, 6000.),
    (360., 6000.),
    (412., 6000.),
    DESKTOP,
];

#[test]
fn no_text_is_broken_inside_a_word_at_any_size_in_any_language() {
    use crate::{i18n, view::SettingsTab};
    let mut found = Vec::new();
    // English, the test languages, and every language file of the local copy of the languages branch when there is one.
    let fixtures = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/i18n/fixtures");
    let branch = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../languages");
    let mut files: Vec<Option<std::path::PathBuf>> = vec![None];
    for directory in std::iter::once(fixtures).chain(
        std::fs::read_dir(&branch)
            .into_iter()
            .flatten()
            .flatten()
            .map(|entry| entry.path()),
    ) {
        let mut here: Vec<_> = std::fs::read_dir(directory)
            .into_iter()
            .flatten()
            .flatten()
            .map(|entry| entry.path())
            .filter(|path| path.extension().is_some_and(|extension| extension == "po"))
            .collect();
        here.sort();
        files.extend(here.into_iter().map(Some));
    }
    for file in files {
        let language = file.as_deref().map_or(i18n::Language::ENGLISH, |path| {
            let text = std::fs::read_to_string(path).expect("a language file reads");
            i18n::install(&text).expect("a language file installs")
        });
        let tag = file
            .as_deref()
            .map_or_else(|| "en".to_owned(), |path| path.display().to_string());
        for size in SIZES {
            let open = |page: &str| {
                let mut arguments = vec![format!("--demo-page={page}")];
                if let Some(path) = &file {
                    arguments.push(format!("--demo-language={}", path.display()));
                }
                Window::open(&arguments, size).expect("the demo opens")
            };
            let place = |page: &str| format!("{tag} {}x{} {page}", size.0, size.1);
            let mut look = |window: &Window, place: String| {
                found.extend(
                    window
                        .broken_words()
                        .into_iter()
                        .map(|broken| format!("{place}: {broken}")),
                );
            };
            for page in ["send", "receive", "peers", "transfers"] {
                look(&open(page), place(page));
            }
            // Upright, Settings is one page of every section; lying down, each section is opened by its name.
            let mut settings = open("settings");
            look(&settings, place("settings"));
            if size.0 > size.1 {
                for tab in SettingsTab::ALL {
                    let title = i18n::translate(language, tab.title());
                    if settings.click_text(title) {
                        look(&settings, place(title));
                    }
                }
            }
        }
    }
    found.sort();
    found.dedup();
    assert!(
        found.is_empty(),
        "{} texts are broken inside a word; give each what `crate::text` says its kind of text gets:\n{}",
        found.len(),
        found.join("\n")
    );
}

#[test]
fn saved_devices_that_do_not_fit_in_a_row_go_on_under_it_instead_of_off_the_window() {
    // The demo's own three cards fit one row of a desktop window, which is how a row that did not wrap went unseen: a person with a
    // fourth saved device had the fourth card cut by the window's edge. Eight of them cannot fit any of these widths.
    for size in [(1100., 720.), (900., 720.), (700., 720.)] {
        let window = Window::open(
            &["--demo-page=send".to_owned(), "--demo-peers=8".to_owned()],
            size,
        )
        .expect("the demo opens");
        let cut = window.cut_off_at_the_side(size.0);
        assert!(
            cut.is_empty(),
            "at {}x{} these are cut off at the window's side: {cut:?}",
            size.0,
            size.1
        );
    }
}

#[test]
fn nothing_on_the_settings_sheet_of_a_phone_is_drawn_under_the_group_icons() {
    use freya::prelude::{Label, Paragraph};
    // The icons of the groups stand in a column at the right edge of the sheet's scrolling area. A card's button and a long
    // group title ran under them on NX (E-146), 335 logical pixels across: the page now keeps that column free. Taller than NX,
    // so that a card with a button is on the screen at once.
    let size = (335., 1100.);
    let mut window = open("settings", size);
    window.frame();
    window.settle();
    // The demo's notice of an extension's update is drawn over everything, the icons too: closed first.
    if window.shows("✕") {
        assert!(window.click_text("✕"));
        until(&mut window, "notice dismissed", |window| !window.shows("✕"));
    }
    let top_of = |window: &Window, words: &str, bottom: bool| -> f32 {
        let found: Option<f32> = window.runner.find(|node, element| {
            (text_of!(element).as_deref() == Some(words) && node.is_visible()).then(|| {
                let area = node.layout().area;
                if bottom { area.max_y() } else { area.min_y() }
            })
        });
        found.unwrap_or_else(|| panic!("no {words:?} on the sheet: {:?}", window.texts()))
    };
    // What scrolls is between the top of the sheet and the tabs at the bottom.
    let (from, to) = (0., top_of(&window, "SEND", false));
    let edge = size.0 - crate::GroupMarks::COLUMN;
    let under = window.runner.find_many(|node, element| {
        let text = text_of!(element)?;
        let area = node.layout().area;
        (node.is_visible() && area.min_y() > from && area.max_y() < to && area.max_x() > edge + 0.5)
            .then(|| format!("{text:?} to x {}", area.max_x()))
    });
    assert!(
        window.shows("Paired devices") && window.shows("Remove"),
        "{:?}",
        window.texts()
    );
    assert!(
        under.is_empty(),
        "these are drawn under the column of group icons (right of x {edge}): {under:?}"
    );
}

#[test]
fn the_same_arguments_draw_the_same_picture_twice() {
    // What makes a picture comparable between two revisions: the fixture, the font and the
    // drawing are deterministic. Settings has no clock or animation on it.
    let first = open("settings", DESKTOP).png();
    let second = open("settings", DESKTOP).png();
    assert!(first == second, "two runs of one screen drew two pictures");
}

#[test]
fn the_binds_tab_lists_what_a_key_can_run_and_record_waits_for_the_keys() {
    let mut window = open("settings", DESKTOP);
    assert!(window.click_text("Binds"), "{:?}", window.texts());
    for words in [
        "KEY BINDINGS",
        "Accept incoming files",
        "Accepts the newest offer of files waiting for you, saved where your rule for received files says.",
        "Decline incoming files",
    ] {
        assert!(window.shows(words), "{words}: {:?}", window.texts());
    }
    assert!(window.click_text("+"));
    assert!(window.shows("press the keys…"), "{:?}", window.texts());
    // A modifier held on its own is shown as the start of a chord while the recording waits for a key.
    window.key_down(Key::Named(NamedKey::Alt), Code::AltLeft, Modifiers::empty());
    assert!(window.shows("alt+…"), "{:?}", window.texts());
    // The keys pressed together end the recording; a read-only demo changes nothing, so the row says none again.
    window.chord(
        Key::Character("g".into()),
        Code::KeyG,
        Modifiers::CONTROL | Modifiers::ALT,
    );
    assert!(!window.shows("press the keys…"), "{:?}", window.texts());
}

#[test]
fn arguments_the_demo_refuses_open_no_window() {
    let refused = Window::open(&["--demo-page=nowhere".to_owned()], DESKTOP);
    assert!(refused.is_err());
}

/// Let the window turn until `so`, for ten seconds at most: what an owner did reaches the window a moment later.
fn until(window: &mut Window, what: &str, mut so: impl FnMut(&Window) -> bool) {
    for _ in 0..200 {
        if so(window) {
            return;
        }
        window.settle();
        std::thread::sleep(std::time::Duration::from_millis(25));
    }
    tutorial_shot(window, &format!("stuck-{what}"));
    panic!(
        "{what}: it did not come. The window shows {:?}",
        window.texts()
    );
}

/// What the demo's pictures cannot show, since the demo hands nothing over: the Send page itself carrying out a send
/// to a device held near (experimental; `docs/nearby-send.md`). The real window, on a real owner that runs in this
/// process and is paired with a second one; only what the radio would say is said by the test.
///
/// It holds two things nothing else does. The page sends ONCE, with nothing pressed, when the paired device that is
/// near has Receive open, and not before. And the window goes on answering afterwards: the hand-over once read, inside
/// the effect that calls it, the very list it then empties, the effect called itself for ever, and the window drew
/// nothing more (engineering log, E-035). A window that stops answering stops its thread, so it lives on a thread of
/// its own and is given a time.
#[test]
fn files_listed_on_send_go_once_to_the_paired_device_held_near_with_receive_open_and_the_window_still_answers()
 {
    let (done, waited) = std::sync::mpsc::channel();
    let window = std::thread::spawn(move || {
        hand_over_to_the_device_held_near();
        let _ = done.send(());
    });
    match waited.recv_timeout(std::time::Duration::from_secs(120)) {
        Ok(()) => window.join().unwrap(),
        Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
            panic!("the window stopped answering: two minutes passed and it had not finished")
        }
        // It ended without a word: what it panicked with is the failure.
        Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => {
            if let Err(why) = window.join() {
                std::panic::resume_unwind(why);
            }
        }
    }
}

fn hand_over_to_the_device_held_near() {
    use crate::link::Session;
    use peersus_core::{config::SettingsPatch, model::Command, nearby::Found};
    const HINT: &str = "other-device is near. Open Receive on it and these files go to it.";
    const SENT: &str =
        "Sent to the device held near with Receive open. Each file is that person's to accept.";
    let root = tempfile::tempdir().unwrap();
    let (session, own, other) = Session::paired_for_test(root.path());
    // A command is a message and an answer: any executor carries it.
    let ask = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    let tell = |command: Command| {
        ask.block_on(own.command(command)).unwrap();
    };
    tell(Command::PatchSettings {
        patch: Box::new(SettingsPatch {
            nearby_send: Some(true),
            ..Default::default()
        }),
    });
    let friend = own.snapshot().peers[0].id.clone();
    // What this device's radio would tell its owner: the paired device is near, and whether it says it takes files.
    let heard = |receiving: bool| Command::SetNearby {
        found: Found {
            near: vec![friend.clone()],
            receiving: if receiving {
                vec![friend.clone()]
            } else {
                Vec::new()
            },
            ..Found::default()
        },
        offers: Vec::new(),
    };
    let files: Vec<std::path::PathBuf> = ["first.bin", "second.bin"]
        .iter()
        .map(|name| {
            let path = root.path().join(name);
            std::fs::write(&path, [7_u8; 300]).unwrap();
            path
        })
        .collect();
    let sent = || -> Vec<String> {
        own.snapshot()
            .transfers
            .iter()
            .filter(|transfer| !transfer.incoming)
            .map(|transfer| transfer.name.clone())
            .collect()
    };
    // Tall enough that what the page says under the listed files is on the screen.
    let mut window = Window::on(session, (1100., 1600.));
    assert!(window.shows("CHOOSE FILES"), "{:?}", window.texts());

    // Near, with some other page open: a file listed goes nowhere, and the page says what is missing.
    tell(heard(false));
    window.drop_files((300., 300.), vec![files[0].clone()]);
    until(&mut window, "the file listed", |window| {
        window.shows("first.bin")
    });
    until(&mut window, "what is missing, said", |window| {
        window.shows(HINT)
    });
    assert!(sent().is_empty(), "sent to a device without Receive open");

    // Its person opens Receive: the file goes, once, with nothing pressed here.
    tell(heard(true));
    until(&mut window, "the file sent", |_| !sent().is_empty());
    until(&mut window, "the sending, said", |window| {
        window.shows(SENT)
    });
    assert!(!window.shows(HINT), "{:?}", window.texts());
    // The window turns on: nothing is sent a second time, and the other device was offered that one file.
    for _ in 0..20 {
        window.settle();
    }
    assert_eq!(sent(), ["first.bin"]);
    until(&mut window, "the offer at the other device", |_| {
        other.snapshot().transfers.len() == 1
    });
    assert!(other.snapshot().transfers[0].incoming);

    // It still answers: another page opens, and back on Send a file listed while it stays so goes too.
    assert!(window.click_text("RECEIVE"));
    until(&mut window, "Receive opened", |window| {
        window.shows("READY TO RECEIVE")
    });
    assert!(window.click_text("SEND"));
    until(&mut window, "Send opened again", |window| {
        !window.shows("READY TO RECEIVE")
    });
    window.drop_files((300., 300.), vec![files[1].clone()]);
    until(&mut window, "the second file sent", |_| sent().len() == 2);
    assert_eq!(sent(), ["first.bin", "second.bin"]);

    // The other device leaves Receive: a file listed now stays listed.
    tell(heard(false));
    until(
        &mut window,
        "the sending no longer said for a new list",
        |_| own.snapshot().nearby.receiving.is_empty(),
    );
    window.drop_files((300., 300.), vec![files[0].clone()]);
    until(&mut window, "what is missing, said again", |window| {
        window.shows(HINT)
    });
    for _ in 0..20 {
        window.settle();
    }
    assert_eq!(sent().len(), 2, "sent after Receive was left");

    for client in [&own, &other] {
        let _ = ask.block_on(client.command(Command::Shutdown {}));
    }
}

/// An extension that pans or zooms is painted from its live geometry, not new raster assets.
#[test]
fn changing_vector_drawings_do_not_create_raster_assets() {
    use freya::prelude::*;
    use freya_testing::TestingRunner;
    use peersus_api::elements::{Colour, Shape};
    fn graph() -> impl IntoElement {
        let step = use_consume::<State<u32>>();
        let peak = 5 + step() % 30;
        crate::contributed_page::drawing_view(
            100,
            40,
            &[Shape {
                path: format!("M 0 35 L 50 {peak} L 100 35"),
                stroke: Colour::Accent,
                line: 20,
                fill: Colour::default(),
                opacity: None,
                round: true,
            }],
            crate::theme::DARK,
        )
    }
    let (mut runner, (mut step, cache)) = TestingRunner::new(
        graph,
        (200., 100.).into(),
        |runner| {
            (
                runner.provide_root_context(|| State::create(0_u32)),
                runner.run_in(AssetCacher::get),
            )
        },
        1.,
    );
    let initial = runner.render().as_bytes().to_vec();
    for _ in 0..61 {
        *step.write() += 1;
        runner.sync_and_update();
        runner.render_to_surface();
        runner.poll_n(std::time::Duration::from_millis(1), 4);
    }
    let current = runner.render();
    assert_ne!(
        current.as_bytes(),
        initial,
        "updated vector path was not drawn"
    );
    assert_eq!(cache.size(), 0, "vector drawings allocated an image asset");
}

#[test]
fn a_vector_globe_is_round_and_scales_without_stretching_on_a_wide_surface() {
    use freya::prelude::*;
    use freya_testing::TestingRunner;
    use peersus_api::elements::{Colour, Shape};

    let (mut runner, mut zoom) = TestingRunner::new(
        || {
            let zoom = use_consume::<State<bool>>();
            let radius = if zoom() { 40 } else { 28 };
            let (left, right) = (120 - radius, 120 + radius);
            rect().expanded().background((0, 0, 0)).child(crate::contributed_page::drawing_view(
                240, 120,
                &[Shape {
                    path: format!("M{left} 60 A{radius} {radius} 0 1 0 {right} 60 A{radius} {radius} 0 1 0 {left} 60 Z"),
                    stroke: Colour::Transparent, line: 0, fill: Colour::Text, opacity: None, round: false,
                }],
                crate::theme::DARK,
            ))
        },
        (240., 120.).into(),
        |runner| runner.provide_root_context(|| State::create(false)),
        1.,
    );
    runner.sync_and_update();
    let first = image::load_from_memory(runner.render().as_bytes())
        .unwrap()
        .to_rgba8();
    assert_eq!(first.get_pixel(86, 60), first.get_pixel(120, 26));
    assert_eq!(first.get_pixel(86, 60), first.get_pixel(10, 10));
    zoom.set(true);
    runner.sync_and_update();
    let png = runner.render();
    let pixels = image::load_from_memory(png.as_bytes()).unwrap().to_rgba8();
    let inside = *pixels.get_pixel(120, 60);
    let outside = *pixels.get_pixel(10, 10);
    assert_ne!(inside, outside);
    for (x, y) in [(86, 60), (154, 60), (120, 26), (120, 94)] {
        assert_eq!(*pixels.get_pixel(x, y), inside);
    }
    for (x, y) in [(78, 60), (162, 60), (120, 18), (120, 102), (86, 26)] {
        assert_eq!(*pixels.get_pixel(x, y), outside);
    }
}

/// What a person saw on a phone in an extension's page: chips side by side in a box that wraps, the last one squeezed into what the
/// others left of the line and its word broken letter by letter ("b or de r"). A child of a box that wraps is measured against a
/// whole line (vendor/torin/PATCHES.md), so a text that does not fit the rest of the line goes under the others whole.
#[test]
fn a_text_in_a_box_that_wraps_goes_under_the_others_whole() {
    use freya::{engine::prelude::SkParagraph, prelude::*};
    use freya_testing::TestingRunner;
    const WORDS: [&str; 3] = ["surface", "raised", "border"];
    fn chips() -> impl IntoElement {
        // As the elements of an extension's page draw a box that wraps and a text of no fixed number of lines.
        WORDS.iter().fold(
            rect()
                .width(Size::px(150.))
                .horizontal()
                .content(Content::wrap_spacing(8.))
                .spacing(8.),
            |row, word| row.child(rect().padding(8.).child(label().text(*word).font_size(13.))),
        )
    }
    let (mut runner, ()) = TestingRunner::new(chips, (300., 200.).into(), |_| (), 1.);
    runner.sync_and_update();
    // Each word: how many lines it was laid out on, and the top of its box.
    let laid: Vec<(String, usize, f32)> = runner.find_many(|node, element| {
        let text = Label::try_downcast(element)?.text.into_owned();
        let layout = node.layout();
        let lines = layout
            .data
            .as_ref()?
            .downcast_ref::<SkParagraph>()?
            .get_line_metrics()
            .len();
        Some((text, lines, layout.area.min_y()))
    });
    assert_eq!(laid.len(), WORDS.len(), "{laid:?}");
    for (word, lines, _) in &laid {
        assert_eq!(
            *lines, 1,
            "{word:?} was broken over {lines} lines: {laid:?}"
        );
    }
    let top = |word: &str| {
        laid.iter()
            .find(|(text, ..)| text == word)
            .map(|(.., y)| *y)
    };
    assert_eq!(
        top("surface"),
        top("raised"),
        "the two that fit share the first line: {laid:?}"
    );
    assert!(
        top("border") > top("surface"),
        "the one that does not fit went under the others: {laid:?}"
    );
}

/// The pictures of the application the website shows (`site/shots/`), drawn by the application itself on the demo's made-up
/// data, at twice the density of a phone's logical pixels. Not a check: run on demand with `PEERSUS_SITE_SHOTS=<folder>`, as
/// docs/website.md says, and nothing is written without it.
#[test]
#[ignore = "writes the website's pictures; run on demand"]
fn site_shots() {
    let Some(folder) = std::env::var_os("PEERSUS_SITE_SHOTS").map(std::path::PathBuf::from) else {
        return;
    };
    std::fs::create_dir_all(&folder).expect("the pictures' folder");
    // The runner's size is in device pixels: twice the logical size is the same layout, drawn twice as finely.
    const SCALE: f32 = 2.;
    let shoot = |name: &str, args: &[&str], size: (f32, f32)| {
        let args: Vec<String> = ["--demo-theme=dark"]
            .iter()
            .chain(args)
            .map(|arg| (*arg).to_owned())
            .collect();
        let mut window =
            Window::open_scaled(&args, (size.0 * SCALE, size.1 * SCALE), f64::from(SCALE))
                .expect("the demo opens");
        window.settle();
        window.frame();
        window.settle();
        // The fixture's notice of an extension's update is not what a picture of the screen is about: it goes by itself after
        // a few seconds of the wall clock (`notices::NOTICE_MS`), and the picture is taken once it has gone.
        let notice = "Update available: 1.2.0";
        let until = std::time::Instant::now()
            + std::time::Duration::from_millis(crate::notices::NOTICE_MS + 3_000);
        while window.texts().iter().any(|text| text == notice) && std::time::Instant::now() < until
        {
            std::thread::sleep(std::time::Duration::from_millis(250));
            window.settle();
        }
        window.frame();
        window.settle();
        window
            .save(&folder.join(format!("{name}.png")))
            .expect("the picture is written");
    };
    for page in ["send", "receive", "peers", "transfers"] {
        shoot(
            &format!("phone-{page}"),
            &[
                &format!("--demo-page={page}"),
                "--demo-peers=3",
                "--demo-transfers=6",
            ],
            NARROW,
        );
    }
    shoot(
        "phone-store",
        &[
            "--demo-page=send",
            "--demo-peers=3",
            "--demo-link=peersus://store/synthetic-maps",
        ],
        NARROW,
    );
    shoot(
        "desktop-send",
        &["--demo-page=send", "--demo-peers=3", "--demo-transfers=6"],
        DESKTOP,
    );
}

/// The list of the actions an extension offers for the file listed on Send: pressing the extension's button opens it right under
/// that button, each action by its own name whole (`short_label`, else `label`), over the page and inside the window; a press
/// on a row, anywhere else, or Back closes it. A file with a misleading name must still show only the destinations that
/// accept its contents. Pictures of the open list at both widths are written to `target/bench/`.
#[test]
fn the_actions_of_an_extension_for_the_listed_file_open_in_a_list_under_its_button_at_both_widths()
{
    use crate::link::Session;
    use peersus_api::contributions::{Action, ActionInput, MediaClass, Source};
    use peersus_core::model::{PluginInfo, PluginStatus, Standing};
    const FIRST: &str = "Upload selected file (poo.wang)";
    const SECOND_LONG: &str = "Upload selected file (Catbox, anonymous)";
    const SECOND: &str = "Catbox (anonymous)";
    const IMAGE_ONLY: &str = "Image-only destination";
    // The longest a label may be (80 characters), with no short one: on a phone it cannot be on one line.
    const LONG: &str =
        "Upload the selected file to the destination the person chose in settings page";
    const SCALE: f32 = 2.;
    let action = |id: &str, label: &str, short: Option<&str>, class: Option<MediaClass>| Action {
        id: id.into(),
        label: label.into(),
        short_label: short.map(str::to_owned),
        input: ActionInput::SelectedFile,
        accepts: class.map(|class| vec![class]),
        target: Source {
            service: "svc".into(),
            method: id.into(),
        },
        capability: None,
        needs_device: false,
        destructive: false,
        timeout_ms: peersus_api::contributions::default_action_timeout(),
        chord: None,
        help: None,
    };
    let mut manifest =
        peersus_api::manifest::Manifest::new(peersus_api::manifest::Execution::Process);
    manifest.contributions.actions = vec![
        action("first", FIRST, None, Some(MediaClass::Document)),
        action("second", SECOND_LONG, Some(SECOND), None),
        action("third", LONG, None, None),
        action("image", IMAGE_ONLY, None, Some(MediaClass::Image)),
    ];
    let plugin = PluginInfo {
        started_in_ms: None,
        id: peersus_core::plugins::PluginId::new("synthetic-files").unwrap(),
        manifest,
        standing: Standing::Ready,
        status: PluginStatus::Running,
        grantable: Default::default(),
        program: None,
        package: Some(peersus_api::package::Package {
            name: "Upload".into(),
            version: "0.1.0".into(),
            description: String::new(),
            changelog: String::new(),
            author: String::new(),
            link: String::new(),
        }),
        agreed: false,
        from_store: false,
    };
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("holiday-photo.png");
    std::fs::write(&file, b"%PDF-1.7\n").unwrap();
    let pictures = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/bench");
    std::fs::create_dir_all(&pictures).unwrap();
    for (size, picture) in [
        (DESKTOP, "upload-chooser-desktop"),
        (NARROW, "upload-chooser-phone"),
    ] {
        let mut snapshot = crate::demo::snapshot_sized(3, 0);
        snapshot.plugins.push(plugin.clone());
        let mut window = Window::on_scaled(
            Session::serving(snapshot),
            (size.0 * SCALE, size.1 * SCALE),
            f64::from(SCALE),
        );
        assert!(window.shows("CHOOSE FILES"), "{:?}", window.texts());
        window.drop_files((f64::from(size.0) / 2., 300.), vec![file.clone()]);
        until(&mut window, "the file listed", |window| {
            window.shows("holiday-photo.png")
        });
        // Closed: the extension's one button, and none of its actions.
        until(&mut window, "the extension's button", |window| {
            window.shows("Upload")
        });
        assert!(!window.shows(FIRST) && !window.shows(SECOND));

        let open = |window: &mut Window| {
            assert!(window.click_text("Upload"), "{:?}", window.texts());
            until(window, "the list", |window| window.shows(FIRST));
        };
        open(&mut window);
        // Each action by its own name: the short one in place of its long one, and every name whole, in the window.
        assert!(
            window.shows(SECOND) && !window.shows(SECOND_LONG) && !window.shows(IMAGE_ONLY),
            "{:?}",
            window.texts()
        );
        assert!(
            window.broken_words().is_empty(),
            "{:?}",
            window.broken_words()
        );
        let cut: Vec<String> = window
            .narrower_than_itself()
            .into_iter()
            .filter(|text| [FIRST, SECOND].contains(&text.as_str()))
            .collect();
        assert!(cut.is_empty(), "a name is cut short or wrapped: {cut:?}");
        // The picture is written before the geometry is judged, so that a failure of it can be looked at.
        window.frame();
        window.settle();
        window
            .save(&pictures.join(format!("{picture}.png")))
            .expect("the picture is written");
        let button = window.text_area("Upload").expect("the button");
        let (mut above, mut lowest) = (button.3, button.3);
        let mut edge = None;
        for name in [FIRST, SECOND, LONG] {
            let (left, top, right, bottom) = window.text_area(name).expect(name);
            assert!(
                left >= 0. && top >= 0. && right <= size.0 && bottom <= size.1,
                "{name} is not inside the window: {left} {top} {right} {bottom}"
            );
            // Right under the button, one row under the other, every name on the list's one left edge.
            assert!(
                top > above && edge.is_none_or(|edge: f32| (left - edge).abs() < 2.),
                "{name} is not right under the button: {left} {top} {right} {bottom} against {above} {button:?}"
            );
            edge = Some(left);
            above = bottom;
            lowest = lowest.max(bottom);
        }
        // On the button's left edge, unless the list had to be pushed in so its widest name stays in the window.
        let edge = edge.unwrap();
        assert!(
            (edge - button.0).abs() < 24. || edge < button.0,
            "the list is not under the button: {edge} against {button:?}"
        );
        assert!(
            lowest < button.3 + 320.,
            "the list is as tall as its three rows only"
        );
        // There is no sheet: no Cancel and no title over the page.
        assert!(!window.shows("Cancel"), "{:?}", window.texts());

        // Every way out: a press on a row, anywhere else, and Back.
        assert!(window.click_text(SECOND));
        assert!(!window.shows(FIRST), "a row pressed left the list open");
        open(&mut window);
        window.click(5., f64::from(size.1) - 5.);
        assert!(!window.shows(FIRST), "a press elsewhere left the list open");
        open(&mut window);
        window.key(NamedKey::BrowserBack);
        assert!(!window.shows(FIRST), "Back left the list open");
        // And it opens again: the button is not left held by the layer that closed the list.
        open(&mut window);
    }
}

#[test]
fn send_offers_shared_text_and_compatible_file_actions_for_the_same_draft() {
    use crate::link::Session;
    use peersus_api::{
        contributions::{Action, ActionInput, MediaClass, Source, default_action_timeout},
        manifest::{Execution, Manifest},
        permission::Permission,
    };
    use peersus_core::{
        model::{PluginInfo, PluginStatus, StagedText, Standing, TransferText},
        plugins::{Grants, PluginId},
    };

    let action = |id: &str, label: &str, input, accepts| Action {
        id: id.into(),
        label: label.into(),
        short_label: None,
        input,
        accepts,
        target: Source {
            service: "fixture".into(),
            method: id.into(),
        },
        capability: None,
        needs_device: input == ActionInput::SharedText,
        destructive: false,
        timeout_ms: default_action_timeout(),
        chord: None,
        help: None,
    };
    let extension = |id, actions| {
        let mut manifest = Manifest::new(Execution::Process);
        manifest.contributions.actions = actions;
        PluginInfo {
            started_in_ms: None,
            id: PluginId::new(id).unwrap(),
            manifest,
            standing: Standing::Ready,
            status: PluginStatus::Running,
            grantable: Default::default(),
            program: None,
            package: None,
            agreed: false,
            from_store: false,
        }
    };
    let upload = |id, label, accepts| action(id, label, ActionInput::SelectedFile, accepts);
    let file_extension = extension(
        "fixture-files",
        vec![
            upload("plain", "Upload text file", Some(vec![MediaClass::Text])),
            upload("any", "Upload any file", None),
            upload("empty", "Upload all file types", Some(vec![])),
            upload("image", "Upload image only", Some(vec![MediaClass::Image])),
        ],
    );
    let text_extension = extension(
        "fixture-shared-text",
        vec![action("share", "Copy draft", ActionInput::SharedText, None)],
    );
    let mut snapshot = crate::demo::snapshot_sized(1, 0);
    let peer = &mut snapshot.peers[0];
    let share_label = format!("Copy draft · {}", peer.name);
    peer.grants.insert(
        text_extension.id.clone(),
        Grants::new([Permission::new(
            peersus_api::HOST,
            peersus_app::runtime::PEERS_SEND_CAPABILITY,
        )
        .unwrap()])
        .unwrap(),
    );
    snapshot.plugins.extend([file_extension, text_extension]);
    snapshot.staged_text = Some(StagedText {
        serial: 7,
        text: TransferText::try_from("https://example.test/draft".to_owned()).unwrap(),
    });

    let folder = tempfile::tempdir().unwrap();
    let files = ["first.txt", "second.txt"].map(|name| {
        let path = folder.path().join(name);
        std::fs::write(&path, b"file").unwrap();
        path
    });

    for size in [DESKTOP, NARROW] {
        let mut send = Window::on(Session::serving(snapshot.clone()), size);
        until(&mut send, "both extension destinations", |window| {
            window.shows("Destinations")
        });
        assert!(send.click_text("Destinations"));
        until(&mut send, "the destination rows", |window| {
            window.shows(&share_label)
                && window.shows("Upload text file")
                && window.shows("Upload any file")
                && window.shows("Upload all file types")
        });
        assert!(!send.shows("Upload image only"));
        assert!(send.click_text("Upload text file"));
        assert!(!send.shows(&share_label), "an enabled row closes the menu");

        send.drop_files((f64::from(size.0) / 2., 300.), files.to_vec());
        until(
            &mut send,
            "the files and the shared-text destination",
            |window| {
                window.shows("first.txt")
                    && window.shows("second.txt")
                    && window.shows("fixture-shared-text")
            },
        );
        assert!(send.click_text("fixture-shared-text"));
        assert!(send.shows(&share_label));
        assert!(!send.shows("Upload text file"));
    }
}

/// The real Send page on a real owner with its real file service, from a press on an extension's destination to what the
/// extension reads of the staged text. Only the extension is made up: a guest in this process that connects to the owner as any
/// extension does and asks it for what it was handed. The test builds no command, redeems no context and reads no draft for the
/// owner, so a press that sends nothing leaves the guest uncalled.
#[test]
fn a_press_on_a_destination_hands_the_extension_the_staged_text_as_text_txt() {
    use crate::link::Session;
    use peersus_api::{
        contributions::{Action, ActionInput, MediaClass, Source, default_action_timeout},
        manifest::{Execution, Export, Import, Manifest, Member},
        message::{Delivery, Operation, Outcome},
        permission::Permission,
    };
    use peersus_app::{
        desktop_services::DesktopServices,
        platform_services::{FILES_CAPABILITY, FILES_SERVICE},
        plugin_host::{PluginSpec, Registry},
        runtime::Runtime,
    };
    use peersus_core::{
        model::{ActionState, Command, PluginStatus, TransferText},
        plugins::PluginId,
    };
    use peersus_plugin::{
        frame,
        hub::HOST,
        link::Hello,
        supervisor::{Bootstrap, Launcher, Lifecycle},
        transport,
    };
    use std::{
        future::Future,
        pin::Pin,
        sync::{Arc, mpsc},
        time::Duration,
    };

    // Whitespace at both ends and a character of three bytes: what is read must be exactly these bytes.
    const DRAFT: &str = " see https://example.test/a%20b ★\n";
    const DIGEST: &str = "1a2ffe41fc3eb62d65202310b40302857fe43b77c28ae876a033c8f01cb49d86";
    /// What the extension saw: the arguments its action was called with, and what the owner answered when it asked for the
    /// file those arguments name.
    type Seen = (serde_json::Value, Outcome);

    async fn guest(bootstrap: Bootstrap, report: mpsc::Sender<Seen>) {
        let mut stream = transport::connect(&bootstrap.socket)
            .await
            .expect("the extension connects");
        let hello = Hello {
            token: bootstrap.token,
        };
        frame::write(&mut stream, &hello, frame::CONTROL_LIMIT)
            .await
            .expect("the extension identifies itself");
        while let Ok(delivery) = frame::read::<Delivery>(&mut stream, frame::CONTROL_LIMIT).await {
            let Delivery::Call { ticket, args, .. } = delivery else {
                continue;
            };
            let request = Operation::Call {
                id: 1,
                provider: HOST.into(),
                service: FILES_SERVICE.into(),
                version: 1,
                method: "selected".into(),
                args: serde_json::json!({ "context": args["context"] }),
                timeout_ms: 5_000,
            };
            frame::write(&mut stream, &request, frame::CONTROL_LIMIT)
                .await
                .expect("the extension asks for its file");
            let answer = loop {
                match frame::read::<Delivery>(&mut stream, frame::CONTROL_LIMIT).await {
                    Ok(Delivery::Result { id: 1, result }) => break result,
                    Ok(_) => {}
                    Err(_) => return,
                }
            };
            let _ = report.send((args, answer));
            let done = Operation::Reply {
                ticket,
                result: Outcome::ok(serde_json::Value::Null),
            };
            frame::write(&mut stream, &done, frame::CONTROL_LIMIT)
                .await
                .expect("the extension answers its action");
        }
    }

    /// Starts the guest in this process where the application would start the extension's program.
    struct Extension(mpsc::Sender<Seen>);
    struct Running(tokio::task::JoinHandle<()>);
    impl Launcher for Extension {
        fn launch(&self, bootstrap: Bootstrap) -> std::io::Result<Box<dyn Lifecycle>> {
            Ok(Box::new(Running(tokio::spawn(guest(
                bootstrap,
                self.0.clone(),
            )))))
        }
    }
    impl Lifecycle for Running {
        fn wait(&mut self) -> Pin<Box<dyn Future<Output = ()> + Send + '_>> {
            Box::pin(async move {
                let _ = (&mut self.0).await;
            })
        }
        fn stop(&mut self) -> Pin<Box<dyn Future<Output = ()> + Send + '_>> {
            Box::pin(async move {
                self.0.abort();
                let _ = (&mut self.0).await;
            })
        }
    }
    impl Drop for Running {
        fn drop(&mut self) {
            self.0.abort();
        }
    }

    let root = tempfile::tempdir().unwrap();
    // Where a file would be copied to. A text is kept in memory, so it must never be made.
    let scratch = root.path().join("scratch");
    let plugin = PluginId::new("text-guest").unwrap();
    let mut manifest = Manifest::new(Execution::Process);
    manifest.exports = vec![Export {
        service: "svc".into(),
        version: 1,
        description: "What the extension does with a text.".into(),
        consumers: [HOST.to_owned()].into(),
        methods: [(
            "go".to_owned(),
            Member {
                capability: None,
                description: "Takes the staged text as a file.".into(),
            },
        )]
        .into(),
        events: Default::default(),
    }];
    manifest.imports = vec![Import {
        provider: HOST.into(),
        service: FILES_SERVICE.into(),
        version: 1,
        methods: ["selected".into()].into(),
        events: Default::default(),
    }];
    manifest.contributions.actions = vec![Action {
        id: "go".into(),
        label: "Upload text file".into(),
        short_label: None,
        input: ActionInput::SelectedFile,
        accepts: Some(vec![MediaClass::Text]),
        target: Source {
            service: "svc".into(),
            method: "go".into(),
        },
        capability: None,
        needs_device: false,
        destructive: false,
        timeout_ms: default_action_timeout(),
        chord: None,
        help: None,
    }];
    let mut registry = Registry::default();
    registry
        .register(PluginSpec {
            id: plugin.clone(),
            manifest,
            program: None,
            arguments: Vec::new(),
            restart_policy: None,
            languages: Default::default(),
        })
        .unwrap();

    let (report, reports) = mpsc::channel();
    let executor = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap();
    let client = executor.block_on(async {
        let prepare = {
            let (scratch, data, plugin) = (
                scratch.clone(),
                root.path().join("public-approvals"),
                plugin.clone(),
            );
            move |owner: Runtime| {
                owner
                    .with_platform_services(DesktopServices::new(scratch, data))
                    .with_launcher(plugin, Arc::new(Extension(report)))
            }
        };
        let (client, _owner) = crate::demo_owner::start_with(
            root.path(),
            "this-device",
            Default::default(),
            registry,
            prepare,
        )
        .await
        .unwrap();
        client
            .command(Command::Allow {
                plugin: plugin.clone(),
                peer: None,
                permission: Permission::new(HOST, FILES_CAPABILITY).unwrap(),
                on: true,
            })
            .await
            .unwrap();
        client
            .command(Command::StageText {
                text: TransferText::try_from(DRAFT.to_owned()).unwrap(),
                expected: None,
            })
            .await
            .unwrap();
        let mut changes = client.subscribe();
        tokio::time::timeout(Duration::from_secs(20), async {
            while !client
                .snapshot()
                .plugins
                .iter()
                .any(|info| info.id == plugin && info.status == PluginStatus::Running)
            {
                changes.changed().await.expect("the owner ended");
            }
        })
        .await
        .expect("the extension did not connect");
        client
    });

    let mut window = Window::on(Session::over(client.clone(), executor), DESKTOP);
    until(&mut window, "the extension's destination", |window| {
        window.shows("text-guest")
    });
    assert!(window.click_text("text-guest"));
    until(&mut window, "the destination's row", |window| {
        window.shows("Upload text file")
    });
    assert!(window.click_text("Upload text file"));

    let (args, answer) = reports
        .recv_timeout(Duration::from_secs(20))
        .expect("the press did not reach the extension");
    let context = args["context"].as_u64().expect("a context");
    assert_eq!(
        args,
        serde_json::json!({"context":context,"kind":"file","class":"text","mime":"text/plain"})
    );
    let Outcome::Ok { value } = answer else {
        panic!("the owner did not give the extension its file: {answer:?}");
    };
    assert_eq!(value["name"], "text.txt");
    assert_eq!(value["bytes"], DRAFT.len());
    assert_eq!(value["sha256"], DIGEST);
    until(&mut window, "the action to end", |_| {
        client.snapshot().actions.iter().any(|status| {
            status.plugin == plugin && status.action == "go" && status.state == ActionState::Done
        })
    });
    assert!(!scratch.exists(), "the draft was copied to disk");
    let ask = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    let _ = ask.block_on(client.command(Command::Shutdown {}));
}

#[test]
fn send_live_destinations_replace_stale_results_and_keep_parallel_actions_reachable() {
    for size in [DESKTOP, NARROW] {
        check_send_live_destinations(size);
    }
}

fn check_send_live_destinations(size: (f32, f32)) {
    use crate::{link::Session, plugin_controls::SelectedControls, view::View};
    use freya::prelude::*;
    use freya_testing::TestingRunner;
    use peersus_api::contributions::{Action, ActionInput, Source};
    use peersus_api::manifest::{Execution, Manifest};
    use peersus_core::model::{
        ActionState, ActionStatus, PluginInfo, PluginStatus, Snapshot, Standing,
    };
    use peersus_core::plugins::PluginId;

    let id = PluginId::new("fixture-destinations").unwrap();
    let mut manifest = Manifest::new(Execution::Process);
    for (id, label) in [
        ("one", "First destination"),
        ("two", "Second destination"),
        ("three", "Third destination"),
    ] {
        manifest.contributions.actions.push(Action {
            id: id.into(),
            label: label.into(),
            short_label: None,
            input: ActionInput::SelectedFile,
            accepts: None,
            target: Source {
                service: "fixture".into(),
                method: id.into(),
            },
            capability: None,
            needs_device: false,
            destructive: false,
            timeout_ms: peersus_api::contributions::default_action_timeout(),
            chord: None,
            help: None,
        });
    }
    let mut snapshot = crate::demo::snapshot_sized(3, 0);
    snapshot.plugins.push(PluginInfo {
        started_in_ms: None,
        id: id.clone(),
        manifest,
        standing: Standing::Ready,
        status: PluginStatus::Running,
        grantable: Default::default(),
        program: None,
        package: None,
        agreed: false,
        from_store: false,
    });
    let action = |which: &str, state, progress| ActionStatus {
        plugin: id.clone(),
        action: which.into(),
        peer: None,
        state,
        progress,
    };
    {
        // Actual Send, no file listed locally and no menu press: two other-client actions must
        // stay distinguishable and reachable for cancellation.
        let mut parallel = snapshot.clone();
        parallel.actions = vec![
            action("one", ActionState::Running, Some((28, 100))),
            action("two", ActionState::Running, Some((74, 100))),
        ];
        let mut send = Window::on(Session::serving(parallel), size);
        until(
            &mut send,
            "both CLI actions without a file selection",
            |window| {
                window.shows("First destination · 28% · Cancel")
                    && window.shows("Second destination · 74% · Cancel")
            },
        );
        assert!(send.shows("CHOOSE FILES"));
        assert!(!send.shows("Third destination"));
        assert!(send.click_text(id.as_str()));
        until(&mut send, "the full menu", |window| {
            window.shows("Third destination")
        });
        assert!(send.click_text("Third destination"));
        assert!(
            send.shows("Third destination"),
            "a row started work without a local file"
        );
        assert!(send.click_text("First destination · 28% · Cancel"));
        assert!(send.shows("Second destination · 74% · Cancel"));
        assert!(
            !send.shows("Third destination"),
            "pressing a running row did not close the full menu"
        );
    }

    let cancelled = "First destination · Cancelled. Check any external result before retrying.";
    let other = action("two", ActionState::Done, None);
    snapshot.actions = vec![action("one", ActionState::Cancelled, None), other.clone()];
    let session = Session::serving(snapshot.clone());
    let link = session.link.as_ref().unwrap().clone();
    let (runner, mut latest) = TestingRunner::new(
        move || {
            // Like Send's viewport, a clipped root gives normal children inherited
            // visibility state before the dropdown moves onto its own overlay.
            rect()
                .expanded()
                .overflow(Overflow::Clip)
                .child(SelectedControls {
                    link: link.clone(),
                    view: View::of(&use_consume::<State<Snapshot>>().read()).into(),
                    path: Some("staged.txt".into()),
                    held: None,
                    files_listed: true,
                    class: None,
                    text: None,
                    palette: crate::theme::DARK,
                })
        },
        size.into(),
        |runner| runner.provide_root_context(|| State::create(snapshot)),
        1.,
    );
    let mut menu = Window {
        runner,
        _session: session,
        scale: 1.,
    };
    menu.settle();
    assert!(menu.click_text(id.as_str()));
    until(&mut menu, "the earlier outcome", |window| {
        window.shows(cancelled)
    });
    for (state, label) in [
        (
            Some(action("one", ActionState::Running, None)),
            "First destination · Working… · Cancel",
        ),
        (
            Some(action("one", ActionState::Running, Some((67, 134)))),
            "First destination · 50% · Cancel",
        ),
        (
            Some(action("one", ActionState::Running, Some((134, 134)))),
            "First destination · Finishing… · Cancel",
        ),
        (
            Some(action("one", ActionState::Done, None)),
            "First destination · Completed",
        ),
        (None, "First destination"),
    ] {
        latest.write().actions = state.into_iter().chain([other.clone()]).collect();
        until(&mut menu, label, |window| window.shows(label));
        assert!(!menu.shows(cancelled));
        assert!(
            menu.shows("Second destination · Completed"),
            "another action's result was changed"
        );
    }
}

/// The rendered diagnostics page and its copy action use the same live renderer report, including after recovery.
#[test]
fn the_diagnostics_page_groups_reports_and_shows_live_renderer_recovery() {
    use crate::link::Session;
    use freya::prelude::*;
    use freya_testing::TestingRunner;
    use freya_winit::config::{RendererBackend, RendererFailure, RendererStatus};
    use peersus_core::model::{CaptureState, CrashReport, DiagnosticsState, TimelineEntry};
    let mut snapshot = crate::demo::snapshot_sized(1, 0);
    snapshot.settings.reduced_motion = true;
    snapshot.diagnostics = DiagnosticsState {
        owner: CaptureState::Watching,
        reports: vec![
            CrashReport {
                file: "crash-peersus-000123.dmp".into(),
                bytes: 4096,
                unix_seconds: 1_700_000_000,
                text: false,
            },
            CrashReport {
                file: format!(
                    "incident-{}-{}-{}.txt",
                    "0".repeat(39),
                    "1".repeat(10),
                    "2".repeat(20)
                ),
                bytes: 512,
                unix_seconds: 1_700_000_001,
                text: true,
            },
        ],
        folder: Some(std::path::PathBuf::from("/nonexistent/diagnostics")),
        timeline: vec![
            TimelineEntry {
                ms: 0,
                kind: "Session started".into(),
            },
            TimelineEntry {
                ms: 182,
                kind: "An extension connected".into(),
            },
        ],
    };
    let session = Session::serving(snapshot.clone());
    let link = session.link.as_ref().expect("a fixture link").clone();
    let state = snapshot.diagnostics.clone();
    let (runner, mut renderer) = TestingRunner::new(
        move || {
            rect().expanded().overflow(Overflow::Clip).child(
                crate::diagnostics_page::DiagnosticsPage {
                    link: link.clone(),
                    palette: crate::theme::DARK,
                    state: state.clone(),
                    capture_on: true,
                    facts: crate::diagnostics_page::Facts {
                        version: "0.1.0 (build 3)".into(),
                        renderer: peersus_core::config::Renderer::Auto,
                        extensions: crate::diagnostics_page::Extensions {
                            installed: 2,
                            running: 1,
                            slowest_start_ms: Some(182),
                        },
                    },
                },
            )
        },
        (760., 1600.).into(),
        |runner| {
            runner.provide_root_context(|| {
                crate::i18n::Current(State::create(crate::i18n::Shown {
                    language: crate::i18n::Language::ENGLISH,
                    revision: 0,
                }))
            });
            runner.provide_root_context(|| {
                State::create(RendererStatus {
                    preference: RendererPreference::Auto,
                    environment_override: None,
                    active: RendererBackend::Vulkan,
                    startup_failures: vec![],
                    recovered_from: None,
                })
            })
        },
        1.,
    );
    let mut page = Window {
        runner,
        _session: session,
        scale: 1.,
    };
    page.runner.animation_clock().disable();
    page.settle();
    page.frame();
    let cards = page.runner.find_many(|_, element| {
        let style = element.style();
        (style.background == Fill::Color(crate::theme::DARK.surface.into())
            && !style.borders.is_empty())
        .then_some(())
    });
    assert_eq!(cards.len(), 3, "three bordered cards without nesting");
    let texts = page.texts();
    for shown in [
        "Crash capture",
        "Capture crashes",
        "Local diagnostics",
        "Session timeline",
        "Session started",
        "An extension connected",
        "Copy diagnostic summary",
        "Renderer: Vulkan (preference: Automatic)",
        "Watching",
        "crash-peersus-000123.dmp",
        "Refresh reports",
    ] {
        assert!(
            texts.iter().any(|text| text == shown),
            "{shown:?} is not on the page: {texts:?}"
        );
    }
    // The newest event is above the one before it.
    let newest = texts
        .iter()
        .position(|text| text == "An extension connected");
    let oldest = texts.iter().position(|text| text == "Session started");
    assert!(newest < oldest, "{texts:?}");
    assert!(
        texts.iter().any(|text| text.ends_with(".txt")),
        "a text report is listed beside the minidumps: {texts:?}"
    );
    renderer.set(RendererStatus {
        preference: RendererPreference::Auto,
        environment_override: None,
        active: RendererBackend::Software,
        startup_failures: vec![(RendererBackend::OpenGl, RendererFailure::Initialization)],
        recovered_from: Some(RendererBackend::Vulkan),
    });
    page.settle();
    page.frame();
    until(&mut page, "the recovered renderer", |page| {
        page.shows("Renderer: Software (preference: Automatic)")
    });
    assert!(page.shows("OpenGL could not start on this display."));
    assert!(page.shows("Vulkan stopped working while this window was open."));
    assert!(!page.shows("Renderer: Vulkan (preference: Automatic)"));
    page.frame();

    assert!(page.click_text("Copy diagnostic summary"));
    let copied = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap()
        .block_on(page.runner.run_in(Clipboard::get_text))
        .expect("a diagnostic summary was copied");
    for line in [
        "Renderer: Software",
        "Saved preference: Automatic",
        "OpenGL could not start on this display.",
        "Vulkan stopped working while this window was open.",
    ] {
        assert!(copied.lines().any(|text| text == line), "{copied}");
    }
    assert!(!copied.contains("crash-peersus-000123.dmp"), "{copied}");
    assert!(!copied.contains("/nonexistent/diagnostics"), "{copied}");
    page.frame();
}

/// A control whose pick changes by itself a moment after it is drawn: what a person's press on one of a row does, with the motion
/// that follows it. Used only by the frame test below.
#[derive(PartialEq)]
struct Flip {
    palette: crate::theme::Palette,
    reduced: bool,
}

impl freya::prelude::Component for Flip {
    fn render(&self) -> impl freya::prelude::IntoElement {
        use freya::prelude::*;
        let mut picked = use_state(|| true);
        use_hook(move || {
            spawn(async move {
                timer(std::time::Duration::from_millis(150)).await;
                picked.set(false);
            });
        });
        rect()
            .padding(24.)
            .background(self.palette.background)
            .child(crate::transitions::Choice {
                label: "Picked".into(),
                selected: picked(),
                enabled: true,
                palette: self.palette,
                reduced_motion: self.reduced,
                on_select: EventHandler::new(|()| {}),
            })
    }
}

/// Draws the frames the report of the diagnostics and motion work cites: the Diagnostics page and an extension's card in both
/// themes, a pick caught halfway through its colour, and the same pick with reduced motion. Ignored because it writes files:
/// run it with `PEERSUS_DIAG_SHOTS=<folder>` and `--ignored --exact headless::tests::diagnostics_motion_shots`.
#[test]
#[ignore]
fn diagnostics_motion_shots() {
    use crate::link::Session;
    use freya::prelude::*;
    use freya_testing::TestingRunner;
    use peersus_core::model::{
        CaptureState, CrashReport, DiagnosticsState, PluginInfo, PluginStatus, Standing,
        TimelineEntry,
    };
    let folder = std::path::PathBuf::from(
        std::env::var("PEERSUS_DIAG_SHOTS").expect("set PEERSUS_DIAG_SHOTS to a folder"),
    );
    std::fs::create_dir_all(&folder).expect("the shot folder is made");
    let diagnostics = || DiagnosticsState {
        owner: CaptureState::Watching,
        reports: vec![
            CrashReport {
                file: "crash-peersus-000123.dmp".into(),
                bytes: 4096,
                unix_seconds: 1_700_000_000,
                text: false,
            },
            CrashReport {
                file: format!(
                    "incident-{}-{}-{}.txt",
                    "0".repeat(39),
                    "1".repeat(10),
                    "2".repeat(20)
                ),
                bytes: 512,
                unix_seconds: 1_700_000_001,
                text: true,
            },
        ],
        folder: Some(std::path::PathBuf::from("/nonexistent/diagnostics")),
        timeline: vec![
            TimelineEntry {
                ms: 0,
                kind: "Session started".into(),
            },
            TimelineEntry {
                ms: 41,
                kind: "A window opened".into(),
            },
            TimelineEntry {
                ms: 182,
                kind: "An extension connected".into(),
            },
        ],
    };
    let language = || {
        crate::i18n::Current(State::create(crate::i18n::Shown {
            language: crate::i18n::Language::ENGLISH,
            revision: 0,
        }))
    };
    let save = |runner: &mut TestingRunner, name: &str| {
        let bytes = runner.render().as_bytes().to_vec();
        std::fs::write(folder.join(format!("{name}.png")), bytes).expect("a frame is written");
        println!("wrote {name}.png");
    };
    for (name, palette, theme) in [
        (
            "dark",
            crate::theme::DARK,
            peersus_core::config::Theme::Dark,
        ),
        (
            "light",
            crate::theme::LIGHT,
            peersus_core::config::Theme::Light,
        ),
    ] {
        let mut snapshot = crate::demo::snapshot_sized(2, 0);
        snapshot.settings.theme = theme;
        snapshot.diagnostics = diagnostics();
        let session = Session::serving(snapshot.clone());
        let link = session.link.as_ref().expect("a fixture link").clone();
        let state = snapshot.diagnostics.clone();
        let (mut runner, ()) = TestingRunner::new(
            move || crate::diagnostics_page::DiagnosticsPage {
                link: link.clone(),
                palette,
                state: state.clone(),
                capture_on: true,
                facts: crate::diagnostics_page::Facts {
                    version: "0.1.0 (build 3)".into(),
                    renderer: peersus_core::config::Renderer::Vulkan,
                    extensions: crate::diagnostics_page::Extensions {
                        installed: 2,
                        running: 1,
                        slowest_start_ms: Some(182),
                    },
                },
            },
            (760., 1560.).into(),
            move |runner| {
                runner.provide_root_context(language);
                runner.provide_root_context(|| {
                    use freya_winit::config::{RendererBackend, RendererFailure, RendererStatus};
                    State::create(RendererStatus {
                        preference: RendererPreference::Auto,
                        environment_override: None,
                        active: RendererBackend::Software,
                        startup_failures: vec![(
                            RendererBackend::Vulkan,
                            RendererFailure::Initialization,
                        )],
                        recovered_from: None,
                    })
                });
            },
            1.,
        );
        runner.animation_clock().disable();
        runner.poll_n(std::time::Duration::from_millis(2), 12);
        runner.sync_and_update();
        save(&mut runner, &format!("diagnostics-{name}"));

        // One extension's card, as the Extensions place draws it, with the time its process took to start.
        use peersus_api::manifest::{Execution, Manifest};
        let mut snapshot = crate::demo::snapshot_sized(1, 0);
        snapshot.settings.theme = theme;
        // The demo's own first extension is the one that runs: give it the time its process took, as an owner would.
        if let Some(first) = snapshot.plugins.first_mut() {
            first.started_in_ms = Some(182);
        }
        snapshot.plugins.push(PluginInfo {
            started_in_ms: Some(182),
            id: peersus_core::plugins::PluginId::new("count-key").expect("a plugin id"),
            manifest: Manifest::new(Execution::Process),
            standing: Standing::Ready,
            status: PluginStatus::Running,
            grantable: Default::default(),
            program: None,
            package: None,
            agreed: true,
            from_store: false,
        });
        let view: crate::PublishedView = crate::view::View::of(&snapshot).into();
        let session = Session::serving(snapshot.clone());
        let link = session.link.as_ref().expect("a fixture link").clone();
        let held = crate::shelf::Held::default();
        let (mut runner, ()) = TestingRunner::new(
            move || crate::plugin_manager::plugin_cards(&link, &view, &held, palette, false),
            (760., 420.).into(),
            move |runner| {
                runner.provide_root_context(language);
            },
            1.,
        );
        runner.animation_clock().disable();
        runner.poll_n(std::time::Duration::from_millis(2), 12);
        runner.sync_and_update();
        save(&mut runner, &format!("extensions-{name}"));
    }
    // A pick halfway through its colour, and the same pick with reduced motion: the frames the motion of the controls is judged on.
    for (name, reduced) in [("choice-motion", false), ("choice-reduced", true)] {
        let (mut runner, ()) = TestingRunner::new(
            move || Flip {
                palette: crate::theme::DARK,
                reduced,
            },
            (260., 120.).into(),
            |_| {},
            1.,
        );
        // The clock runs: these are frames of real motion, not of a settled screen.
        runner.animation_clock().enable();
        runner.poll_n(std::time::Duration::from_millis(5), 25);
        runner.sync_and_update();
        save(&mut runner, &format!("{name}-before"));
        // The pick changes at 150 ms; this frame is taken 50 ms into the 140 ms its colour takes to travel.
        runner.poll_n(std::time::Duration::from_millis(5), 10);
        runner.sync_and_update();
        save(&mut runner, &format!("{name}-mid"));
        runner.poll_n(std::time::Duration::from_millis(5), 40);
        runner.sync_and_update();
        save(&mut runner, &format!("{name}-after"));
    }
}

#[test]
fn on_a_phone_held_on_its_side_settings_leaves_the_bar_of_places_clear_and_one_press_on_a_place_goes_there()
 {
    use crate::{
        Page,
        link::{BackControl, Session},
        view::SettingsTab,
    };
    use std::sync::Arc;
    let mut snapshot = crate::demo::snapshot_sized(1, 4);
    snapshot.settings.reduced_motion = true;
    snapshot.settings.device_name = "Phone".into();
    let mut session = Session::serving(snapshot);
    {
        let held = Arc::get_mut(&mut session).unwrap();
        // What a phone has and a desktop has not: a system Back, which is what makes a window one that is held in the hands.
        held.platform.back = Some(BackControl {
            presses: tokio::sync::watch::channel(0_u64).1,
            leave: Arc::new(|| {}),
            hint: Arc::new(|_| {}),
        });
        held.start = Some((Page::Send, SettingsTab::Overview));
    }
    let mut window = Window::on(session, (915., 412.));
    window.settle();
    // The places stand down the left edge, as on a phone turned on its side.
    let (left, ..) = window.text_area("RECEIVE").expect("the bar of places");
    assert!(left < crate::SIDE_BAR, "{left}: {:?}", window.texts());
    let before = marks(&window);
    assert!(
        before[0] != before[1] && before[1..].iter().all(|mark| *mark == before[1]),
        "Send is the place that is marked: {before:?}"
    );
    let (x, y) = phone_gear(&window);
    window.click(x, y);
    window.frame();
    window.settle();
    assert!(window.shows("HOW THINGS STAND"), "{:?}", window.texts());
    // Neither the sheet nor the dark layer under it covers the bar, which is always there and can be pressed.
    let (settings_left, ..) = window.text_area("HOW THINGS STAND").expect("Settings");
    assert!(settings_left >= crate::SIDE_BAR, "{settings_left}");
    let open = marks(&window);
    assert!(
        open.iter().all(|mark| *mark == open[0]),
        "no place is marked while Settings is open: {open:?}"
    );
    // One press on a place closes Settings and goes there.
    assert!(window.click_text("RECEIVE"));
    window.frame();
    window.settle();
    assert!(!window.shows("HOW THINGS STAND"), "{:?}", window.texts());
    assert!(window.shows("READY TO RECEIVE"), "{:?}", window.texts());
    let after = marks(&window);
    assert!(
        after[1] != after[0] && after[0] == after[2] && after[2] == after[3],
        "Receive is the place that is marked: {after:?}"
    );
}

/// A snapshot of the demo that keeps one entry for each of `texts`, the application's own words, oldest first.
fn snapshot_keeping(texts: &[&str]) -> peersus_core::model::Snapshot {
    use peersus_core::model::{KeptNotification, NotificationSource};
    let mut snapshot = crate::demo::snapshot_sized(1, 0);
    snapshot.settings.reduced_motion = true;
    snapshot.kept = texts
        .iter()
        .zip(1..)
        .map(|(text, id)| KeptNotification {
            id,
            source: NotificationSource::App,
            text: (*text).to_owned(),
            count: 1,
        })
        .collect();
    snapshot
}

/// Where the visible control of `role` whose name `named` accepts is laid out, in logical pixels: `(left, top, right, bottom)`.
fn control_area(
    window: &Window,
    role: freya::prelude::AccessibilityRole,
    named: impl Fn(&str) -> bool,
) -> Option<(f32, f32, f32, f32)> {
    let scale = window.scale;
    window.runner.find(|node, element| {
        let data = element.accessibility();
        (data.builder.label().is_some_and(&named)
            && data.builder.role() == role
            && node.is_visible())
        .then(|| {
            let area = node.layout().area;
            (
                area.min_x() / scale,
                area.min_y() / scale,
                area.max_x() / scale,
                area.max_y() / scale,
            )
        })
    })
}

/// The round button of the list of what the application kept: the one button named after how many entries it holds.
fn kept_button(window: &Window) -> Option<(f32, f32, f32, f32)> {
    control_area(window, freya::prelude::AccessibilityRole::Button, |name| {
        name.starts_with("Notifications: ")
    })
}

/// The list of what the application kept, while it is open.
fn kept_list(window: &Window) -> Option<(f32, f32, f32, f32)> {
    control_area(window, freya::prelude::AccessibilityRole::List, |name| {
        name == "Notifications"
    })
}

/// Press the middle of the button of the kept list.
fn press_kept_button(window: &mut Window) {
    let (left, top, right, bottom) = kept_button(window).expect("the button of the kept list");
    window.click(
        f64::from((left + right) / 2.),
        f64::from((top + bottom) / 2.),
    );
}

#[test]
fn the_button_of_the_kept_list_is_drawn_only_while_something_is_kept() {
    use crate::link::Session;
    let nothing = Window::on(Session::serving(snapshot_keeping(&[])), DESKTOP);
    assert!(kept_button(&nothing).is_none());
    assert!(kept_list(&nothing).is_none());
    let something = Window::on(
        Session::serving(snapshot_keeping(&["Update finished"])),
        DESKTOP,
    );
    assert!(kept_button(&something).is_some());
    // It is shut until it is pressed.
    assert!(kept_list(&something).is_none());
}

#[test]
fn the_button_stands_at_the_right_edge_beside_the_bar_on_the_side_of_the_page() {
    use crate::{
        link::Session,
        view::{HEADER_HEIGHT, HEADER_TAB, KeptList},
    };
    use freya::prelude::AccessibilityRole::Button;
    use peersus_core::config::DesktopBarPosition::{Bottom, Top};
    for (size, edge, bar) in [
        (DESKTOP, Top, HEADER_HEIGHT),
        (DESKTOP, Bottom, HEADER_HEIGHT),
        (NARROW, Top, HEADER_TAB),
        ((360., 640.), Top, HEADER_TAB),
    ] {
        let mut snapshot = snapshot_keeping(&["One", "Two", "Three"]);
        snapshot.settings.desktop_bar_position = edge;
        let window = Window::on(Session::serving(snapshot), size);
        let (left, top, right, bottom) = kept_button(&window).expect("the button");
        let at = format!("{size:?} {edge:?}: {left} {top} {right} {bottom}");
        assert!(
            near(right - left, KeptList::TARGET) && near(bottom - top, KeptList::TARGET),
            "{at}"
        );
        assert!(
            near(right, size.0 - (KeptList::GAP - KeptList::OVERHANG)),
            "{at}"
        );
        // Beside the bar, never over it: under a bar at the top, over one at the bottom.
        match edge {
            Top => assert!(top >= bar, "{at}"),
            Bottom => assert!(bottom <= size.1 - bar, "{at}"),
        }
        // How many it holds is said in words for whoever cannot see the button.
        assert!(control_area(&window, Button, |name| name == "Notifications: 3").is_some());
    }
    // On the button the count is the number, and 9+ above nine.
    let many: Vec<String> = (1..=12).map(|number| format!("Entry {number}")).collect();
    let many: Vec<&str> = many.iter().map(String::as_str).collect();
    let window = Window::on(Session::serving(snapshot_keeping(&many)), DESKTOP);
    let (left, top, right, bottom) = kept_button(&window).expect("the button");
    let count = window.text_area("9+").expect("the count on the button");
    assert!(count.0 >= left && count.2 <= right && count.1 >= top && count.3 <= bottom);
}

#[test]
fn pressing_the_button_grows_it_into_the_list_away_from_the_bar_and_a_press_outside_closes_it() {
    use crate::{link::Session, view::KeptList};
    use peersus_core::config::DesktopBarPosition::{Bottom, Top};
    for (size, edge) in [(DESKTOP, Top), (DESKTOP, Bottom), ((360., 640.), Top)] {
        let mut snapshot = snapshot_keeping(&["Document is ready", "Update finished"]);
        snapshot.settings.desktop_bar_position = edge;
        let mut window = Window::on(Session::serving(snapshot), size);
        let (button_left, button_top, button_right, button_bottom) =
            kept_button(&window).expect("the button");
        press_kept_button(&mut window);
        let (left, top, right, bottom) = kept_list(&window).expect("the list opened");
        let at = format!("{size:?} {edge:?}: {left} {top} {right} {bottom}");
        // Inside the window, no wider than a card, and grown out of the button: the bell is in its corner, where it was pressed, and
        // the list reaches toward the middle, down from a bar at the top and up from one at the bottom.
        assert!(
            left >= 0. && top >= 0. && right <= size.0 && bottom <= size.1,
            "{at}"
        );
        assert!(right - left <= KeptList::WIDTH + 0.5, "{at}");
        assert!(near(right, button_right - KeptList::OVERHANG), "{at}");
        assert!(left < button_left, "{at}");
        assert!(kept_button(&window).is_some(), "{at}");
        match edge {
            Top => assert!(
                near(top, button_top + KeptList::OVERHANG) && bottom > button_bottom,
                "{at}"
            ),
            Bottom => assert!(
                near(bottom, button_bottom - KeptList::OVERHANG) && top < button_top,
                "{at}"
            ),
        }
        // Newest first, and every entry past the row of the bell, never under it.
        let newest = window
            .text_area("Update finished")
            .expect("the newest entry");
        let oldest = window
            .text_area("Document is ready")
            .expect("the oldest entry");
        assert!(newest.1 < oldest.1, "{at}");
        match edge {
            Top => assert!(newest.1 >= button_bottom - KeptList::OVERHANG, "{at}"),
            Bottom => assert!(oldest.3 <= button_top + KeptList::OVERHANG, "{at}"),
        }
        // A press outside takes the list away and leaves the button.
        window.click(f64::from(size.0 / 4.), f64::from(size.1 / 2.));
        assert!(kept_list(&window).is_none(), "{at}");
        assert!(kept_button(&window).is_some(), "{at}");
        // The button opens it again, and the same button closes it.
        press_kept_button(&mut window);
        assert!(kept_list(&window).is_some(), "{at}");
        press_kept_button(&mut window);
        assert!(kept_list(&window).is_none(), "{at}");
    }
}

#[test]
fn escape_and_back_close_the_open_list_and_leave_the_button() {
    use crate::link::Session;
    for key in [NamedKey::Escape, NamedKey::BrowserBack] {
        let snapshot = snapshot_keeping(&["Update finished"]);
        let mut window = Window::on(Session::serving(snapshot), DESKTOP);
        press_kept_button(&mut window);
        assert!(kept_list(&window).is_some());
        window.key(key);
        assert!(kept_list(&window).is_none());
        assert!(kept_button(&window).is_some());
    }
}

#[test]
fn a_long_list_stays_inside_the_window_and_scrolls_what_does_not_fit() {
    use crate::{link::Session, view::KeptList};
    let entries: Vec<String> = (1..=20)
        .map(|number| {
            format!("Entry number {number} says something long enough to be read in two lines")
        })
        .collect();
    let entries: Vec<&str> = entries.iter().map(String::as_str).collect();
    for size in [(360., 640.), (1180., 780.), (1600., 900.)] {
        let mut window = Window::on(Session::serving(snapshot_keeping(&entries)), size);
        press_kept_button(&mut window);
        let (left, top, right, bottom) = kept_list(&window).expect("the list opened");
        let at = format!("{size:?}: {left} {top} {right} {bottom}");
        assert!(left >= 0. && top >= 0. && right <= size.0, "{at}");
        assert!(bottom <= size.1 - KeptList::GAP + 0.5, "{at}");
        assert!(right - left <= KeptList::WIDTH + 0.5, "{at}");
        // The newest is there; the oldest is further down than the list reaches.
        assert!(window.shows(entries[19]), "{at}");
        assert!(!window.shows(entries[0]), "{at}");
    }
}

#[test]
fn the_open_list_goes_back_into_the_button_when_nothing_touches_it_and_a_touch_keeps_it_longer() {
    use crate::{link::Session, view::KeptList};
    use std::time::{Duration, Instant};
    let idle = Duration::from_millis(KeptList::IDLE_MS);
    // Waits on the wall clock, as the list does, until `done` or `until`.
    let wait = |window: &mut Window, until: Instant, done: &dyn Fn(&Window) -> bool| {
        while !done(window) && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(100));
            window.settle();
        }
    };
    let mut window = Window::on(
        Session::serving(snapshot_keeping(&["Update finished"])),
        DESKTOP,
    );
    press_kept_button(&mut window);
    let opened = Instant::now();
    let (left, top, right, bottom) = kept_list(&window).expect("the list opened");
    // Past half the while, a pointer moving over it is a touch: it is still open when the first while is over.
    wait(&mut window, opened + idle / 2, &|_| false);
    assert!(
        kept_list(&window).is_some(),
        "open before the while is over"
    );
    let touched = Instant::now();
    window.hover(
        f64::from((left + right) / 2.),
        f64::from((top + bottom) / 2.),
    );
    wait(
        &mut window,
        opened + idle + Duration::from_millis(500),
        &|_| false,
    );
    assert!(
        kept_list(&window).is_some(),
        "a touch starts the while again"
    );
    // Then, untouched (the pointer resting where it is), it goes back into the button, which stays.
    wait(
        &mut window,
        touched + idle + Duration::from_secs(2),
        &|window| kept_list(window).is_none(),
    );
    assert!(kept_list(&window).is_none(), "closed when left untouched");
    assert!(
        touched.elapsed() >= idle,
        "not before the while after the touch"
    );
    assert!(kept_button(&window).is_some());
}

#[test]
fn in_settings_the_button_of_the_kept_list_and_the_search_stand_apart_and_both_take_their_press() {
    use crate::{Page, link::Session, view::SettingsTab};
    use peersus_core::config::DesktopBarPosition::{Bottom, Top};
    use std::sync::Arc;
    for (size, edge) in [
        (DESKTOP, Top),
        (DESKTOP, Bottom),
        (NARROW, Top),
        ((360., 640.), Top),
    ] {
        let mut snapshot = snapshot_keeping(&["Update finished"]);
        snapshot.settings.desktop_bar_position = edge;
        let mut session = Session::serving(snapshot);
        Arc::get_mut(&mut session).unwrap().start = Some((Page::Settings, SettingsTab::Device));
        let mut window = Window::on(session, size);
        let search = search_button(&window);
        let kept = kept_button(&window).expect("the button of the kept list");
        let at = format!("{size:?} {edge:?}: search {search:?}, kept {kept:?}");
        let apart =
            search.2 <= kept.0 || kept.2 <= search.0 || search.3 <= kept.1 || kept.3 <= search.1;
        assert!(apart, "{at}");
        // Each takes its own press: the bell opens the list, and the search is still there under the closed list.
        press_kept_button(&mut window);
        assert!(kept_list(&window).is_some(), "{at}");
        press_kept_button(&mut window);
        assert!(kept_list(&window).is_none(), "{at}");
        assert_eq!(search_button(&window), search, "{at}");
    }
}

#[test]
fn with_the_bar_at_the_bottom_the_notices_start_above_the_button_and_at_the_top_stay_put() {
    use crate::link::Session;
    use peersus_core::config::DesktopBarPosition::{Bottom, Top};
    use peersus_core::model::{NotificationSource, PostedNotification};
    for edge in [Bottom, Top] {
        // The bottom of the card on show, and the button, with `kept` entries kept.
        let card = |kept: &[&str]| {
            let mut snapshot = snapshot_keeping(kept);
            snapshot.settings.desktop_bar_position = edge;
            snapshot.notifications = vec![PostedNotification {
                id: 90,
                source: NotificationSource::App,
                notification: peersus_api::notification::Notification::saying("Document is ready"),
            }];
            let window = Window::on(Session::serving(snapshot), DESKTOP);
            let (_, _, _, bottom) = window
                .text_area("Document is ready")
                .expect("the card on show");
            (bottom, kept_button(&window))
        };
        let (alone, no_button) = card(&[]);
        assert!(no_button.is_none());
        let (beside, button) = card(&["Update finished"]);
        let (_, button_top, ..) = button.expect("the button");
        match edge {
            Bottom => assert!(beside <= button_top && beside < alone, "{beside} {alone}"),
            Top => assert!(near(beside, alone), "{beside} {alone}"),
        }
    }
}

#[test]
fn the_cross_and_clear_all_ask_the_owner_and_leave_the_list_open() {
    use freya::prelude::{AccessibilityRole, EventHandler};
    use freya_testing::prelude::TestingRunner;
    use peersus_core::config::DesktopBarPosition::Top;
    use peersus_core::model::{Command, KeptNotification, NotificationSource};
    use std::{
        borrow::Cow,
        collections::HashMap,
        sync::{Arc, Mutex},
        time::Duration,
    };
    // No window with an owner behind it takes a command in a test, so the list is drawn on its own, with a handler that writes
    // down what it is asked.
    let log: Arc<Mutex<Vec<Command>>> = Arc::default();
    let asked = log.clone();
    let kept = [KeptNotification {
        id: 7,
        source: NotificationSource::App,
        text: "Update finished".into(),
        count: 1,
    }];
    let cards = crate::view::kept_cards(&kept, &[]);
    let (mut runner, ()) = TestingRunner::new(
        move || crate::notices::KeptNotices {
            send: EventHandler::new({
                let asked = asked.clone();
                move |command: Command| asked.lock().unwrap().push(command)
            }),
            cards: cards.clone(),
            palette: crate::theme::DARK,
            bar: crate::view::Form::Wide.window_bar(Top),
            reduced_motion: true,
        },
        (800f32, 600f32).into(),
        |_| {},
        1.,
    );
    runner.set_fonts(HashMap::from([(crate::font::FAMILY, crate::font::BYTES)]));
    runner.set_default_fonts(&[Cow::Borrowed(crate::font::FAMILY)]);
    runner.animation_clock().disable();
    runner.poll_n(Duration::from_millis(2), 12);
    // A control of the list is in the tree only while it is drawn, and nothing here clips or scrolls it away: the toolkit keeps
    // what it needs to answer "is it visible" only under an element that clips, and this tree, the list alone, has none.
    let middle = |runner: &TestingRunner, role: AccessibilityRole, name: &str| {
        runner.find(|node, element| {
            let data = element.accessibility();
            (data.builder.label() == Some(name) && data.builder.role() == role).then(|| {
                let middle = node.layout().area.center();
                (f64::from(middle.x), f64::from(middle.y))
            })
        })
    };
    let press = |runner: &mut TestingRunner, role: AccessibilityRole, name: &str| {
        let at = middle(runner, role, name).unwrap_or_else(|| panic!("{name}: not on the screen"));
        runner.click_at(at);
        runner.poll_n(Duration::from_millis(2), 12);
    };
    press(&mut runner, AccessibilityRole::Button, "Notifications: 1");
    assert!(middle(&runner, AccessibilityRole::List, "Notifications").is_some());
    // A press on a control of the list is that control's, and not a press outside it: the list stays.
    press(&mut runner, AccessibilityRole::Button, "Close");
    assert!(middle(&runner, AccessibilityRole::List, "Notifications").is_some());
    press(&mut runner, AccessibilityRole::Button, "Clear all");
    assert!(middle(&runner, AccessibilityRole::List, "Notifications").is_some());
    let asked = log.lock().unwrap();
    assert!(
        matches!(
            asked.as_slice(),
            [
                Command::AnswerNotification {
                    id: 7,
                    button: None
                },
                Command::ClearNotifications {}
            ]
        ),
        "{asked:?}"
    );
}

/// The store's order is chosen by three phrases, long in most languages: on a phone each is read whole, in a row that scrolls
/// sideways, never three thirds of the page with each phrase cut to its first letters.
#[test]
fn the_words_of_the_stores_order_are_whole_on_a_phone() {
    let snapshot = crate::demo::snapshot_sized(1, 0);
    for size in [PHONE, DESKTOP] {
        let mut session = crate::link::Session::serving(snapshot.clone());
        std::sync::Arc::get_mut(&mut session).unwrap().start =
            Some((crate::Page::Settings, crate::view::SettingsTab::Extensions));
        let mut window = Window::on(session, size);
        window.settle();
        let orders = crate::view::StoreOrder::ALL.map(crate::view::StoreOrder::words);
        // On a phone the tabs are one page: the wheel is turned until the store's list is reached, a bounded number of times.
        let middle = (f64::from(size.0) / 2., f64::from(size.1) / 2.);
        for _ in 0..80 {
            if window.shows(orders[0]) {
                break;
            }
            window.scroll(middle, (0., -400.));
            window.settle();
        }
        assert!(
            window.shows(orders[0]),
            "{size:?}: the order is not offered: {:?}",
            window.texts()
        );
        let cut: Vec<String> = window
            .narrower_than_itself()
            .into_iter()
            .filter(|text| orders.contains(&text.as_str()))
            .collect();
        assert!(cut.is_empty(), "{size:?}: cut short: {cut:?}");
    }
}
