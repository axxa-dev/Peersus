//! The Languages group of the real Settings page, at both widths and through a download.
use super::{NARROW, Window, near, phone_gear, search_button, tutorial_shot, until};
use crate::{Page, i18n, link::Session, view::SettingsTab};
use freya::prelude::{AccessibilityRole, Label};
use peersus_app::{
    catalog::Refusal,
    languages::{Languages, Offer, RELEASE},
    store_runtime::StoreFetcher,
    store_service::StoreService,
};
use peersus_core::{
    config::{Language, SettingsPatch},
    model::{Command, HeldLanguage, LanguageFile, LanguageState, LanguageStatus, Snapshot},
};
use std::{future::Future, pin::Pin, sync::Arc};
use tokio::sync::watch;

const DESK: (f32, f32) = (1100., 800.);
const LONG_NAME: &str = "Română (traducere comunitară pentru toate dispozitivele Peersus)";
type Bounds = (f32, f32, f32, f32);

fn file(tag: &str, name: &str, percent: u32, bytes: u64, machine: bool) -> LanguageFile {
    LanguageFile {
        language: Language::parse(tag).unwrap(),
        name: name.to_owned(),
        translated: (i18n::messages() * percent).div_ceil(100),
        bytes,
        machine,
    }
}

fn catalog_snapshot(name: &str) -> Snapshot {
    let mut snapshot = crate::demo::snapshot_sized(1, 0);
    snapshot.update = Default::default();
    snapshot.plugins.clear();
    snapshot.store = Default::default();
    snapshot.settings.language = Some(Language::ENGLISH);
    snapshot.settings.reduced_motion = true;
    let downloaded = file("de", "Deutsch", 99, 24 * 1024, false);
    snapshot.languages = LanguageState {
        offered: vec![downloaded.clone(), file("ro", name, 97, 12 * 1024, true)],
        held: vec![HeldLanguage {
            file: downloaded,
            release: Some(RELEASE.to_owned()),
        }],
        ..Default::default()
    };
    snapshot
}

fn open_search(window: &mut Window, query: &str) {
    let (left, top, right, bottom) = search_button(window);
    window.click(
        f64::from((left + right) / 2.),
        f64::from((top + bottom) / 2.),
    );
    assert!(window.click_text("Search settings"), "{:?}", window.texts());
    window.write(query);
}

fn open_languages(mut session: Arc<Session>, size: (f32, f32)) -> Window {
    let phone = crate::view::Form::of(size.0, size.1, false).settings_places_come_from_the_top();
    if !phone {
        Arc::get_mut(&mut session).unwrap().start = Some((Page::Settings, SettingsTab::Languages));
    }
    let mut window = Window::on(session, size);
    if phone {
        let (x, y) = phone_gear(&window);
        window.click(x, y);
        let title = heading_y(&window, "Languages").expect("the Languages group in the sheet");
        window.scroll(
            (x / 2., f64::from(size.1) / 2.),
            (0., -f64::from(title - 20.)),
        );
    }
    assert!(window.shows("LANGUAGE"), "{size:?}: {:?}", window.texts());
    window
}

fn shown(window: &Window, text: &str) -> Bounds {
    window
        .text_area(text)
        .unwrap_or_else(|| panic!("{text:?} is missing: {:?}", window.texts()))
}

fn same_line(a: Bounds, b: Bounds) -> bool {
    ((a.1 + a.3) - (b.1 + b.3)).abs() < 5.
}

fn ai_badge(window: &Window) -> Bounds {
    let badges = window.runner.find_many(|node, element| {
        let a11y = &element.accessibility().builder;
        (a11y.role() == AccessibilityRole::Image
            && a11y.label() == Some("AI translated")
            && node.is_visible())
        .then(|| node.layout().area)
    });
    assert_eq!(
        badges.len(),
        1,
        "only the machine-translated card has a badge"
    );
    let area = badges[0];
    (area.min_x(), area.min_y(), area.max_x(), area.max_y())
}

#[test]
fn cards_share_a_row_only_in_wide_settings_and_show_the_right_controls() {
    for (name, size, wide) in [("desktop", DESK, true), ("phone", NARROW, false)] {
        let mut window = open_languages(Session::serving(catalog_snapshot("Română")), size);
        let english = shown(&window, "English");
        let german = shown(&window, "Deutsch");
        let romanian = shown(&window, "Română");
        assert_eq!(
            same_line(english, german),
            wide,
            "{name}: {english:?} {german:?}"
        );
        assert!(romanian.1 > german.1, "the third card begins a new row");
        assert!(
            near(romanian.0, english.0),
            "the third card starts at the left edge"
        );
        if wide {
            assert!(german.0 > english.2);
        } else {
            assert!(near(english.0, german.0));
        }

        let active = shown(&window, "IN USE");
        let use_german = shown(&window, "Use");
        let remove = shown(&window, "Remove");
        let held_size = shown(&window, "24.0 KB");
        let download = shown(&window, "Download and use");
        let download_size = shown(&window, "12.0 KB");
        assert!(active.1 > english.3 && near(active.0, english.0));
        assert!(use_german.1 > german.3 && use_german.0 >= german.0);
        assert!(use_german.2 < remove.0 && remove.2 < held_size.0);
        assert!(same_line(use_german, remove) && same_line(remove, held_size));
        assert!(download.1 > romanian.3 && download.2 < download_size.0);
        assert!(same_line(download, download_size));
        assert_eq!(window.texts().iter().filter(|s| *s == "Remove").count(), 1);
        for old in ["Downloaded", "Not downloaded", "AI translated"] {
            assert!(
                !window.texts().iter().any(|text| text.contains(old)),
                "{old}"
            );
        }
        let percent = shown(&window, "97% translated");
        let badge = ai_badge(&window);
        assert!(same_line(romanian, percent) && same_line(percent, badge));
        assert!(romanian.2 <= percent.0 && percent.2 < badge.0);
        tutorial_shot(&mut window, &format!("languages-{name}"));
    }
}

#[test]
fn a_long_name_leaves_room_for_the_percentage_and_badge_and_import_shows_its_size() {
    let mut snapshot = catalog_snapshot(LONG_NAME);
    snapshot.languages.held.push(HeldLanguage {
        file: file("fr", "Français", 95, 16 * 1024, false),
        release: None,
    });
    for (name, size) in [("desktop", DESK), ("phone", NARROW)] {
        let mut window = open_languages(Session::serving(snapshot.clone()), size);
        let title = shown(&window, LONG_NAME);
        let percent = shown(&window, "97% translated");
        let badge = ai_badge(&window);
        assert!(title.2 <= percent.0 && percent.2 < badge.0 && badge.2 < size.0);
        assert!(same_line(title, percent) && same_line(title, badge));
        assert!(
            window
                .narrower_than_itself()
                .iter()
                .any(|text| text == LONG_NAME)
        );
        let imported = shown(&window, "Imported");
        let size_label = shown(&window, "16.0 KB");
        assert!(same_line(imported, size_label) && imported.2 < size_label.0);
        if size == DESK {
            window.hover(
                f64::from((badge.0 + badge.2) / 2.),
                f64::from((badge.1 + badge.3) / 2.),
            );
            until(&mut window, "AI translated tooltip", |window| {
                window.shows("AI translated")
            });
        }
        tutorial_shot(&mut window, &format!("languages-{name}-imported"));
    }
}

#[test]
fn settings_search_finds_a_language_by_ai_state_and_coverage() {
    for terms in ["AI translated", "97% translated", "Not downloaded"] {
        let mut window = open_languages(Session::serving(catalog_snapshot("Română")), DESK);
        open_search(&mut window, terms);
        assert!(
            window.shows("Română · Languages"),
            "{terms:?}: {:?}",
            window.texts()
        );
    }
}

// The owner, cache and PO loader are real; only the bytes the network would return are provided by the test. The PO is held
// back until a fetching frame can be inspected. Turkish also exercises a percent sign before the number.
const PO: &str = r#"msgid ""
msgstr ""
"Language: tr\n"
"X-Language-Name: Türkçe\n"

msgid "LANGUAGE"
msgstr "DİL"

msgid "{percent}% translated"
msgstr "%{percent} çevrildi"
"#;
const OFFER_SHA: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const FILE_SHA: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";

struct Download {
    offer: Vec<u8>,
    ready: watch::Receiver<bool>,
}

impl StoreFetcher for Download {
    fn fetch(
        &self,
        name: String,
        limit: usize,
    ) -> Pin<Box<dyn Future<Output = Result<Vec<u8>, Refusal>> + Send>> {
        let mut ready = self.ready.clone();
        let bytes = match name.strip_prefix("store-blob-") {
            Some(OFFER_SHA) => self.offer.clone(),
            Some(FILE_SHA) => PO.as_bytes().to_vec(),
            _ if name == "languages-tree" => serde_json::to_vec(&serde_json::json!({"truncated": false, "tree": [
                {"path": format!("languages/{RELEASE}/languages.json"), "type": "blob", "sha": OFFER_SHA},
                {"path": format!("languages/{RELEASE}/tr.po"), "type": "blob", "sha": FILE_SHA},
            ]})).unwrap(),
            _ => return Box::pin(async { Err(Refusal("Unexpected fixture request")) }),
        };
        Box::pin(async move {
            if name.strip_prefix("store-blob-") == Some(FILE_SHA) {
                ready
                    .wait_for(|ready| *ready)
                    .await
                    .map_err(|_| Refusal("Fixture closed"))?;
            }
            (bytes.len() <= limit)
                .then_some(bytes)
                .ok_or(Refusal("Fixture exceeds the limit"))
        })
    }
}

/// The heading's layout position, even when it passes under the window bar, tells whether the viewport itself moved.
fn heading_y(window: &Window, words: &str) -> Option<f32> {
    window.runner.find(|node, element| {
        (Label::try_downcast(element)?.text == words).then(|| node.layout().area.min_y())
    })
}

#[test]
fn download_and_use_switches_languages_without_resetting_settings_scroll() {
    for size in [DESK, NARROW] {
        let root = tempfile::tempdir().unwrap();
        let data = root.path().join("languages-test");
        let executor = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .unwrap();
        let (deliver, ready) = watch::channel(false);
        let mut files = vec![file("tr", "Türkçe", 90, PO.len() as u64, false)];
        files.extend(
            [
                "cs", "de", "el", "es", "fi", "fr", "it", "ja", "ko", "nl", "pl", "pt", "ro", "sv",
                "zh",
            ]
            .map(|tag| file(tag, &format!("Zulu {tag}"), 90, 12 * 1024, false)),
        );
        let offer = serde_json::to_vec(&Offer {
            release: RELEASE.to_owned(),
            messages: i18n::messages(),
            languages: files,
        })
        .unwrap();
        let (client, _) = executor
            .block_on(crate::demo_owner::start_with(
                root.path(),
                "languages-test",
                Default::default(),
                Default::default(),
                move |owner| {
                    owner
                        .with_languages(Languages::new(&data, RELEASE))
                        .with_store(
                            StoreService::new(None, &data),
                            Arc::new(Download { offer, ready }),
                        )
                },
            ))
            .unwrap();
        executor
            .block_on(client.command(Command::PatchSettings {
                patch: Box::new(SettingsPatch {
                    language: Some(Some(Language::ENGLISH)),
                    reduced_motion: Some(true),
                    ..Default::default()
                }),
            }))
            .unwrap();
        let mut window = open_languages(Session::over(client.clone(), executor), size);
        until(&mut window, "languages offer", |window| {
            window.shows("Türkçe")
        });
        let unscrolled = heading_y(&window, "LANGUAGE").unwrap();
        window.scroll((f64::from(size.0) / 2., f64::from(size.1) / 2.), (0., -48.));
        let before = heading_y(&window, "LANGUAGE").unwrap();
        assert!(
            before < unscrolled - 10.,
            "{size:?}: the page must be scrolled before pressing"
        );
        assert!(
            window.click_text("Download and use"),
            "{size:?}: {:?}",
            window.texts()
        );
        until(&mut window, "download in progress", |window| {
            window.shows("Looking for languages…")
        });
        let locale = Language::parse("tr").unwrap();
        let pending = client.snapshot();
        assert_eq!(
            pending.settings.language,
            Some(locale),
            "the button chose that language in the owner"
        );
        assert_eq!(pending.languages.status, LanguageStatus::Fetching);
        assert_eq!(pending.languages.shown, Language::ENGLISH);
        let during = heading_y(&window, "LANGUAGE").unwrap();
        assert!(
            near(during, before),
            "{size:?}: before {before}, fetching {during}"
        );

        deliver.send(true).unwrap();
        until(&mut window, "new language in Settings", |window| {
            heading_y(window, "DİL").is_some()
        });
        let final_state = client.snapshot();
        assert_eq!(final_state.languages.shown, locale);
        assert_eq!(final_state.languages.status, LanguageStatus::Idle);
        let after = heading_y(&window, "DİL").unwrap();
        assert!(
            near(after, before),
            "{size:?}: before {before}, translated {after}"
        );
        assert!(window.shows("%90 çevrildi"), "{:?}", window.texts());
        let in_use = shown(&window, "IN USE");
        let remove = shown(&window, "Remove");
        let bytes = shown(&window, &crate::view::size_in_words(PO.len() as u64));
        assert!(same_line(in_use, remove) && same_line(remove, bytes));
        assert!(in_use.2 < remove.0 && remove.2 < bytes.0);
    }
}
