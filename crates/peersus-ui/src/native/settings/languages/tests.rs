use super::{super::about::testing::*, *};
use crate::{
    native::{App, tests::named},
    view::SettingsTab,
};
use peersus_app::{
    catalog::Refusal,
    languages::{Languages, Offer, RELEASE},
    store_runtime::StoreFetcher,
    store_service::StoreService,
};
use peersus_core::model::{HeldLanguage, LanguageFile, Snapshot};
use std::{
    pin::Pin,
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::sync::watch;
use xen::{Pointer, Scroll, Value};

const FOLLOW: &str = "Use the device's language";
const LONG: &str = "Română (traducere comunitară pentru toate dispozitivele Peersus)";

fn file(tag: &str, name: &str, percent: u32, bytes: u64, machine: bool) -> LanguageFile {
    LanguageFile {
        language: Language::parse(tag).unwrap(),
        name: name.into(),
        translated: (i18n::messages() * percent).div_ceil(100),
        bytes,
        machine,
    }
}

fn catalog(name: &str) -> Snapshot {
    let mut snapshot = snapshot();
    snapshot.settings.language = Some(Language::ENGLISH);
    let german = file("de", "Deutsch", 99, 24 * 1024, false);
    snapshot.languages = LanguageState {
        device: Some(Language::parse("de-AT").unwrap()),
        offered: vec![german.clone(), file("ro", name, 97, 12 * 1024, true)],
        held: vec![HeldLanguage {
            file: german,
            release: Some(RELEASE.into()),
        }],
        ..Default::default()
    };
    snapshot
}

fn near(a: f32, b: f32) -> bool {
    (a - b).abs() < 4.
}

#[test]
fn cards_keep_selection_coverage_and_actions_together_at_both_widths() {
    for size in SIZES {
        let mut host = open(&catalog("Română"), SettingsTab::Languages, size);
        assert!(shows(&host, "This device is set to Deutsch."));
        let follow = host.find(Role::Switch, FOLLOW).unwrap();
        assert_eq!(follow.value, Value::On(false));
        let track = follow.bounds;
        let row = (track.y + track.h / 2.) as usize * size.0 as usize;
        let pixels = host.pixels();
        assert_ne!(
            pixels[row + (track.x + track.w - 8.) as usize],
            pixels[row + (track.x - 4.) as usize],
            "the off track must stand out from the sheet"
        );
        let english = text(&host, "English");
        let german = text(&host, "Deutsch");
        let romanian = text(&host, "Română");
        assert_eq!(near(english.y, german.y), size == WIDE);
        assert!(near(english.x, romanian.x) && german.y < romanian.y);
        if size == WIDE {
            assert!(english.x < german.x);
        } else {
            assert!(near(english.x, german.x));
        }
        let active = text(&host, "IN USE");
        assert!(active.y > english.y && near(active.x, english.x));
        let use_de = host.find(Role::Button, "Use").unwrap().bounds;
        let remove = host.find(Role::Button, "Remove").unwrap().bounds;
        let size_de = text(&host, "24.0 KB");
        assert!(
            near(use_de.y, remove.y)
                && use_de.x + use_de.w < remove.x
                && remove.x + remove.w < size_de.x
        );
        let download = host.find(Role::Button, "Download and use").unwrap().bounds;
        assert!(download.y > romanian.y && download.x + download.w < text(&host, "12.0 KB").x);
        assert_eq!(
            named(&host, Role::Button)
                .iter()
                .filter(|label| *label == "Remove")
                .count(),
            1
        );
        assert!(
            !shows(&host, "Downloaded")
                && !shows(&host, "Not downloaded")
                && !shows(&host, MACHINE)
        );
        let percent = text(&host, "97% translated");
        let badge = host.find(Role::Image, MACHINE).unwrap().bounds;
        assert_eq!(
            named(&host, Role::Image)
                .iter()
                .filter(|label| *label == MACHINE)
                .count(),
            1
        );
        assert!(near(romanian.y, percent.y) && near(percent.y, badge.y));
        assert!(romanian.x + romanian.w <= percent.x && percent.x + percent.w < badge.x);
        shot_pair(&mut host, size, "languages");
        host.move_to(Pointer::Mouse, badge.x + 5., badge.y + 5.);
        host.frame();
        host.advance(Duration::from_millis(500));
        host.frame();
        assert!(shows(&host, MACHINE));
        shot_pair(&mut host, size, "ai-tip");
        host.leave(Pointer::Mouse, badge.x, badge.y);
        host.frame();
        assert!(!shows(&host, MACHINE));
    }
}

#[test]
fn a_long_name_cannot_cover_coverage_or_the_badge_and_can_be_read_whole() {
    for size in SIZES {
        let mut fixture = catalog(LONG);
        fixture.languages.held.push(HeldLanguage {
            file: file("fr", "Français", 95, 16 * 1024, false),
            release: None,
        });
        let mut host = open(&fixture, SettingsTab::Languages, size);
        let title = host.find(Role::Text, LONG).unwrap().bounds;
        let percent = text(&host, "97% translated");
        let badge = host.find(Role::Image, MACHINE).unwrap().bounds;
        assert!(
            title.x + title.w <= percent.x
                && percent.x + percent.w < badge.x
                && badge.x + badge.w < size.0 as f32
        );
        let imported = text(&host, "Imported");
        let bytes = text(&host, "16.0 KB");
        assert!(near(imported.y, bytes.y) && bytes.x + bytes.w < imported.x);
        let pointer = Pointer::Touch(1);
        host.press(pointer, title.x + 10., title.y + 10.);
        host.frame();
        assert!(shows(&host, LONG));
        shot_pair(&mut host, size, "held-language");
        host.release(pointer, title.x + 10., title.y + 10.);
        host.frame();
        assert!(!shows(&host, LONG));
        host.app_mut()
            .view
            .as_mut()
            .unwrap()
            .settings
            .reduced_motion = false;
        host.move_to(Pointer::Mouse, title.x + 5., title.y + 5.);
        host.frame();
        let overflow = host.app().faces.regular.measure(LONG, 15.).width - title.w;
        host.advance(Duration::from_secs_f32(0.45 + overflow / 64.));
        host.frame();
        let midpoint = title.x - overflow / 2.;
        assert!(
            near(text(&host, LONG).x, midpoint),
            "{size:?}: expected {midpoint}, got {}",
            text(&host, LONG).x
        );
        let before = text(&host, LONG).x;
        host.wheel(title.x + 5., title.y + 5., Scroll::End);
        host.frame();
        assert!(text(&host, LONG).x < before);
        assert_eq!(text(&host, "97% translated").x, percent.x);
        click(&mut host, title);
        host.leave(Pointer::Mouse, title.x + 5., title.y + 5.);
        host.frame();
        assert!(!shows(&host, LONG), "a mouse click cannot outlive hover");
        host.press(pointer, title.x + 10., title.y + 10.);
        host.release(pointer, title.x + 10., title.y + 10.);
        host.frame();
        host.advance(Duration::from_secs_f32(0.45 + overflow / 64.));
        host.frame();
        assert!(
            near(text(&host, LONG).x, midpoint),
            "a touch gets a complete glide"
        );
    }
}

#[test]
fn search_matches_file_state_badge_and_formatted_coverage() {
    for terms in ["AI translated", "97% translated", "Not downloaded"] {
        let mut host = open(&catalog("Română"), SettingsTab::Languages, WIDE);
        press(&mut host, Role::Button, "Search settings");
        host.type_text(terms);
        host.frame();
        press(&mut host, Role::Button, "Română · Languages");
        assert!(host.find(Role::Button, "Download and use").is_some());
    }
}

#[test]
fn the_device_ribbon_fades_letters_into_the_page_at_both_ends() {
    let mut fixture = catalog("Română");
    for tag in ["es", "fr", "it", "pt"] {
        fixture
            .languages
            .offered
            .push(file(tag, "MMMMMMMMM", 90, 1024, false));
    }
    let mut host = open(&fixture, SettingsTab::Device, WIDE);
    let row = reach(&mut host, WIDE, Role::Button, "English");
    let fades: Vec<_> = host
        .scene()
        .primitives
        .iter()
        .filter_map(|p| match p {
            xen::Primitive::Gradient { rect, .. } if rect.y == row.y => Some(*rect),
            _ => None,
        })
        .collect();
    let [left, right]: [_; 2] = fades.try_into().unwrap();
    assert_eq!((left.w, right.w), (36., 36.));
    assert_eq!(right.x + right.w, row.x + row.w);
    shot_pair(&mut host, WIDE, "ribbon-fades");
    let ground = host.app().palette().background.0;
    let pixels = host.pixels();
    let contrast = |x: f32, width: f32| {
        let mut peak = 0;
        for y in row.y as usize..(row.y + row.h) as usize {
            for col in x as usize..(x + width) as usize {
                let red = (pixels[y * WIDE.0 as usize + col] >> 16) as u8;
                peak = peak.max(red.abs_diff(ground));
            }
        }
        peak
    };
    for (edge, inner) in [(left.x, left.x + 22.), (right.x + 29., right.x + 5.)] {
        let outside = contrast(edge, 7.);
        let inside = contrast(inner, 10.);
        assert!(
            outside < 32 && inside > 48,
            "edge {edge}: {outside} vs {inside}"
        );
    }
}

#[test]
fn device_ribbon_opens_the_same_choices_with_only_the_download_cost() {
    for size in SIZES {
        let mut host = open(&catalog("Română"), SettingsTab::Device, size);
        let anchor = reach(&mut host, size, Role::Button, "English");
        host.click(anchor.x + anchor.w - 24., anchor.y + anchor.h / 2.);
        host.frame();
        let panel = host.find(Role::Dialog, "Language").unwrap().bounds;
        assert!(panel.y >= 0. && panel.y + panel.h <= size.1 as f32);
        assert_eq!(
            host.find(Role::Button, "English").unwrap().value,
            Value::Selected(true)
        );
        assert_eq!(
            host.find(Role::Button, "Deutsch").unwrap().value,
            Value::Selected(false)
        );
        assert!(shows(&host, "12.0 KB"));
        assert!(!shows(&host, "24.0 KB"));
        assert!(!host.click_on(Role::Button, "Search settings"));
        shot_pair(&mut host, size, "picker");
        host.key(Keystroke::new(xen::KeyValue::Named(xen::NamedKey::Escape)));
        host.frame();
        assert!(host.find(Role::Dialog, "Language").is_none());
        assert_eq!(host.app().settings.tab, SettingsTab::Device);
        press(&mut host, Role::Button, "English");
        press(&mut host, Role::Button, "Română");
        assert!(host.find(Role::Dialog, "Language").is_none());
    }
}

#[test]
fn device_follow_uses_the_primary_language_and_picker_and_browser_failures_are_shown() {
    let mut fixture = catalog("Română");
    fixture.settings.language = None;
    let opened = Arc::new(Mutex::new(Vec::new()));
    let trace = opened.clone();
    let platform = Platform {
        language_picker: Some(LanguagePicker(Arc::new(|| {
            Err("The language file could not be read.")
        }))),
        open_url: Some(UrlOpener(Arc::new(move |url| {
            trace.lock().unwrap().push(url.to_owned());
            false
        }))),
        ..Default::default()
    };
    let mut host = on(
        App::showing(View::of(&fixture)),
        SettingsTab::Languages,
        WIDE,
        &platform,
    );
    assert_eq!(
        host.find(Role::Switch, FOLLOW).unwrap().value,
        Value::On(true)
    );
    assert!(near(text(&host, "IN USE").x, text(&host, "Deutsch").x));
    assert!(host.find(Role::Button, SAVE).is_some());
    assert_eq!(opened.lock().unwrap().len(), 0);
    press(&mut host, Role::Button, IMPORT);
    assert!(shows(&host, "The language file could not be read."));
    press(&mut host, Role::Button, SHARE);
    assert_eq!(*opened.lock().unwrap(), [peersus_app::languages::SHARE_URL]);
    assert!(shows(&host, "Could not open a browser."));
    press(&mut host, Role::Button, CHECK);
    assert!(!shows(&host, "Could not open a browser."));
    let mut empty = snapshot();
    let mut host = open(&empty, SettingsTab::Languages, WIDE);
    assert!(shows(
        &host,
        "This device names no language, so English is used."
    ));
    assert!(shows(
        &host,
        "No other language is offered for this version yet."
    ));
    empty.languages.status = LanguageStatus::Failed;
    host.app_mut().view = Some(View::of(&empty));
    host.app_mut().follow_pictures();
    host.frame();
    assert!(shows(&host, "The languages could not be fetched"));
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

#[test]
fn real_owner_download_and_remove_keep_the_viewport_and_install_the_translation() {
    for size in SIZES {
        let root = tempfile::tempdir().unwrap();
        let data = root.path().join("isolated-languages");
        let (deliver, ready) = watch::channel(false);
        let mut languages = vec![file("tr", "Türkçe", 90, PO.len() as u64, false)];
        languages.extend(
            [
                "cs", "de", "el", "es", "fi", "fr", "it", "ja", "ko", "nl", "pl", "pt", "ro", "sv",
                "zh",
            ]
            .map(|tag| file(tag, &format!("Zulu {tag}"), 90, 12 * 1024, false)),
        );
        let offer = serde_json::to_vec(&Offer {
            release: RELEASE.into(),
            messages: i18n::messages(),
            languages,
        })
        .unwrap();
        let (mut host, client) = owner(root.path(), SettingsTab::Languages, size, move |owner| {
            owner
                .with_languages(Languages::new(&data, RELEASE))
                .with_store(
                    StoreService::new(None, &data),
                    Arc::new(Download { offer, ready }),
                )
        });
        until(&mut host, "language catalog", |host| shows(host, "Türkçe"));
        let unscrolled = host.find(Role::Switch, FOLLOW).unwrap().bounds.y;
        wheel(&mut host, size, Scroll::Pixels(48.));
        let before = host.find(Role::Switch, FOLLOW).unwrap().bounds.y;
        assert!(before < unscrolled - 10.);
        let locale = Language::parse("tr").unwrap();
        let button = at(&host, action(Act::Use(locale))).unwrap();
        click(&mut host, button);
        until(&mut host, "file pending", |host| {
            shows(host, "Looking for languages…")
        });
        let pending = client.snapshot();
        assert_eq!(pending.settings.language, Some(locale));
        assert_eq!(pending.languages.status, LanguageStatus::Fetching);
        assert_eq!(pending.languages.shown, Language::ENGLISH);
        assert!(near(
            host.find(Role::Switch, FOLLOW).unwrap().bounds.y,
            before
        ));
        shot_pair(&mut host, size, "downloading");
        deliver.send(true).unwrap();
        until(&mut host, "translated catalog", |host| {
            shows(host, "%90 çevrildi")
        });
        assert_eq!(client.snapshot().languages.shown, locale);
        assert_eq!(client.snapshot().languages.status, LanguageStatus::Idle);
        assert!(near(
            host.find(Role::Switch, FOLLOW).unwrap().bounds.y,
            before
        ));
        let active = text(&host, "IN USE");
        let remove = text(&host, "Remove");
        let bytes = text(&host, &view::size_in_words(PO.len() as u64));
        assert!(near(active.y, remove.y) && near(remove.y, bytes.y));
        assert!(active.x < remove.x && remove.x < bytes.x);
        shot_pair(&mut host, size, "translated");
        wheel(&mut host, size, Scroll::Pixels(-48.));
        assert!(shows(&host, "DİL"));
        if size == WIDE {
            // A manual check bypasses the owner's usual interval, even for an already-held file.
            deliver.send(false).unwrap();
            wheel(&mut host, size, Scroll::End);
            press(&mut host, Role::Button, CHECK);
            wheel(&mut host, size, Scroll::Home);
            until(&mut host, "manual refresh starts", |host| {
                shows(host, "Looking for languages…")
            });
            assert!(shows(&host, "DİL"));
            deliver.send(true).unwrap();
            until(&mut host, "manual refresh complete", |host| {
                shows(host, "DİL") && !shows(host, "Looking for languages…")
            });
        }
        // The owner will fetch a removed file again if it is still the desired language.
        // Hold that response too; removal must actually drop the file and restore English first.
        deliver.send(false).unwrap();
        press(&mut host, Role::Button, "Remove");
        until(&mut host, "language removed", |host| {
            shows(host, "LANGUAGE") && host.find(Role::Button, "Remove").is_none()
        });
        assert_eq!(client.snapshot().languages.shown, Language::ENGLISH);
        assert_eq!(client.snapshot().settings.language, Some(locale));
        assert!(
            !client
                .snapshot()
                .languages
                .held
                .iter()
                .any(|held| held.file.language == locale)
        );
    }
}

#[test]
fn desktop_files_reject_invalid_or_oversized_input_and_reimport_updates_a_live_language() {
    let root = tempfile::tempdir().unwrap();
    let data = root.path().join("language-files");
    let (mut host, client) = owner(root.path(), SettingsTab::Languages, WIDE, move |owner| {
        owner.with_languages(Languages::new(&data, RELEASE))
    });
    let link = host.app().link().unwrap().clone();
    let executor = link.executor();
    let path = root.path().join("test.po");
    let template = root.path().join("messages.pot");
    assert_eq!(
        executor.block_on(save_template(link.clone(), template.clone())),
        Some("The template was saved.")
    );
    assert_eq!(
        std::fs::read_to_string(template).unwrap(),
        i18n::TEMPLATE_TEXT
    );
    assert_eq!(
        executor.block_on(save_template(link.clone(), root.path().into())),
        Some("The template could not be saved.")
    );
    assert_eq!(
        executor.block_on(import_file(link.clone(), path.clone())),
        Some("The language file could not be read.")
    );
    std::fs::write(&path, [0xff]).unwrap();
    assert_eq!(
        executor.block_on(import_file(link.clone(), path.clone())),
        Some("The language file could not be read.")
    );
    std::fs::write(&path, vec![b'x'; peersus_api::language::MAX_FILE_BYTES + 2]).unwrap();
    assert_eq!(
        executor.block_on(import_file(link.clone(), path.clone())),
        Some("The language file is too large")
    );
    let po = PO
        .replace("tr\\n", "da\\n")
        .replace("Türkçe", "Dansk")
        .replace("DİL", "Sprog");
    std::fs::write(&path, &po).unwrap();
    assert_eq!(
        executor.block_on(import_file(link.clone(), path.clone())),
        Some("The language file was imported.")
    );
    until(&mut host, "imported language", |host| {
        shows(host, "Imported")
    });
    press(&mut host, Role::Button, "Use");
    until(&mut host, "translation active", |host| shows(host, "Sprog"));
    std::fs::write(&path, po.replace("Sprog", "SPROG")).unwrap();
    executor.block_on(import_file(link.clone(), path)).unwrap();
    until(&mut host, "new revision active", |host| {
        shows(host, "SPROG")
    });
    let danish = Language::parse("da").unwrap();
    executor
        .block_on(client.command(Command::SetDeviceLanguage {
            language: Some(danish),
        }))
        .unwrap();
    until(&mut host, "device language set", |host| {
        shows(host, "This device is set to Dansk.")
    });
    press(&mut host, Role::Switch, FOLLOW);
    until(&mut host, "following device", |host| {
        host.find(Role::Switch, FOLLOW).unwrap().value == Value::On(true)
    });
    assert_eq!(client.snapshot().settings.language, None);
    press(&mut host, Role::Switch, FOLLOW);
    until(&mut host, "explicit device language", |host| {
        host.find(Role::Switch, FOLLOW).unwrap().value == Value::On(false)
    });
    assert_eq!(client.snapshot().settings.language, Some(danish));
    press(&mut host, Role::Button, "Remove");
    until(&mut host, "import removed", |host| !shows(host, "Imported"));
    assert_eq!(client.snapshot().languages.shown, Language::ENGLISH);
}
