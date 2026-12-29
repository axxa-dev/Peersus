use super::{super::Note, *};
use crate::{native::settings::about::testing::*, view::SettingsTab};
use peersus_app::{
    catalog::Refusal, store_runtime::StoreFetcher, store_service::StoreService, themes::Themes,
};
use peersus_core::{
    config::{CustomTheme, Theme, ThemeColor},
    themes::{READ_ON, write_offer},
};
use std::{
    pin::Pin,
    sync::{Arc, Mutex},
};
use xen::Scroll;

fn theme(name: &str, page: u8) -> NamedTheme {
    let read = READ_ON
        .iter()
        .flat_map(|&(text, surface)| [(text, [0xee; 3]), (surface, [page; 3])]);
    NamedTheme {
        name: name.into(),
        palette: CustomTheme {
            colors: read.collect(),
            ..Default::default()
        },
    }
}

/// The owner, what it keeps and what the window reads are real: only what the network would bring is the test's. Nothing
/// comes until `answer` is there, and every request is counted.
#[derive(Clone, Default)]
struct Network {
    answer: Arc<Mutex<Option<Vec<u8>>>>,
    asked: Arc<Mutex<Vec<String>>>,
}

impl Network {
    fn answers(&self, bytes: impl Into<Vec<u8>>) {
        *self.answer.lock().unwrap() = Some(bytes.into());
    }
    fn asked(&self) -> usize {
        self.asked
            .lock()
            .unwrap()
            .iter()
            .filter(|name| *name == "themes")
            .count()
    }
}

impl StoreFetcher for Network {
    fn fetch(
        &self,
        name: String,
        limit: usize,
    ) -> Pin<Box<dyn Future<Output = Result<Vec<u8>, Refusal>> + Send>> {
        self.asked.lock().unwrap().push(name.clone());
        let answer = self.answer.clone();
        Box::pin(async move {
            if name != "themes" {
                return Err(Refusal("Not of this test"));
            }
            loop {
                if let Some(bytes) = answer.lock().unwrap().take() {
                    return (bytes.len() <= limit)
                        .then_some(bytes)
                        .ok_or(Refusal("Too large"));
                }
                tokio::time::sleep(std::time::Duration::from_millis(2)).await;
            }
        })
    }
}

fn opened(
    size: Size,
    network: &Network,
) -> (Host, peersus_app::runtime::Client, tempfile::TempDir) {
    let root = tempfile::tempdir().unwrap();
    let (data, store) = (root.path().join("themes"), network.clone());
    let (host, client) = owner(root.path(), SettingsTab::Themes, size, move |owner| {
        owner
            .with_themes(Themes::new(&data))
            .with_store(StoreService::new(None, &data), Arc::new(store))
    });
    (host, client, root)
}

/// The editor below has buttons with the same words; these are the ones that stand beside the theme.
fn click_beside(host: &mut Host, act: Act) {
    let button = at(host, id(act)).unwrap_or_else(|| panic!("{act:?} is not there"));
    click(host, button);
}

#[test]
fn themes_are_asked_for_by_a_press_tried_without_saving_and_kept_when_saved() {
    for size in SIZES {
        let network = Network::default();
        let (mut host, client, _root) = opened(size, &network);
        reach(&mut host, size, Role::Button, "Show themes");
        // The page alone asks nobody for anything.
        assert_eq!((network.asked(), client.snapshot().themes.revision), (0, 0));

        press(&mut host, Role::Button, "Show themes");
        until(&mut host, "asking", |host| {
            shows(host, "Looking for themes…")
        });
        // A second press while the first is on its way is not another request.
        assert!(!host.click_on(Role::Button, "Show themes"));
        let (dusk, sand) = (theme("Dusk", 0x20), theme("Sand", 0x30));
        network.answers(write_offer(vec![dusk.clone(), sand]).unwrap());
        until(&mut host, "the themes", |host| {
            host.find(Role::Button, "Dusk").is_some() && host.find(Role::Button, "Sand").is_some()
        });
        assert_eq!(network.asked(), 1);
        assert!(!shows(&host, "Looking for themes…"));

        // Trying one colours the window and saves nothing.
        let before = client.snapshot().settings.clone();
        press(&mut host, Role::Button, "Dusk");
        assert_eq!(
            host.app().settings.preview_theme.as_ref(),
            Some(&dusk.palette)
        );
        assert_eq!(client.snapshot().settings, before);
        shot_pair(&mut host, size, "themes-tried");
        click_beside(&mut host, Act::Back);
        assert_eq!(host.app().settings.preview_theme, None);
        assert!(shows(&host, "Changes discarded"));

        // Saved, it is in the library under its own name and the application wears it.
        press(&mut host, Role::Button, "Dusk");
        click_beside(&mut host, Act::Keep);
        until(&mut host, "saved", |host| shows(host, Note::Saved.text()));
        let settings = client.snapshot().settings.clone();
        assert_eq!(settings.theme, Theme::Custom);
        assert_eq!(settings.custom_theme, dusk.palette);
        assert_eq!(settings.saved_themes.get("Dusk"), Some(&dusk.palette));
        assert_eq!(host.app().settings.preview_theme, None);
    }
}

#[test]
fn an_answer_that_brings_nothing_says_why_and_leaves_what_was_there() {
    let network = Network::default();
    let (mut host, client, root) = opened(WIDE, &network);
    reach(&mut host, WIDE, Role::Button, "Show themes");
    network.answers("null");
    press(&mut host, Role::Button, "Show themes");
    until(&mut host, "nothing is offered", |host| {
        shows(host, "No themes are offered yet")
    });

    // One whose words could not be read is not among them, whatever the list says.
    let mut dark = theme("Black on black", 0x20);
    dark.palette.colors.insert(ThemeColor::Text, [0x20; 3]);
    network.answers(write_offer(vec![dark, theme("Dusk", 0x20)]).unwrap());
    press(&mut host, Role::Button, "Show themes");
    until(&mut host, "a theme", |host| {
        host.find(Role::Button, "Dusk").is_some()
    });
    assert!(host.find(Role::Button, "Black on black").is_none());
    assert!(!shows(&host, "No themes are offered yet"));

    network.answers("<html>");
    press(&mut host, Role::Button, "Check again");
    until(&mut host, "a broken answer", |host| {
        shows(host, "could not be read")
    });
    assert!(host.find(Role::Button, "Dusk").is_some());
    assert_eq!(client.snapshot().themes.revision, 1);

    // They are there at the next start, and nobody is asked for them.
    let asked = network.asked();
    let data = root.path().join("themes");
    let next = tempfile::tempdir().unwrap();
    let (mut host, _client) = owner(next.path(), SettingsTab::Themes, WIDE, move |owner| {
        owner.with_themes(Themes::new(&data))
    });
    until(&mut host, "held themes", |host| {
        !host.app().settings.appearance.shelf.themes.is_empty()
    });
    reach(&mut host, WIDE, Role::Button, "Dusk");
    assert_eq!(network.asked(), asked);
}

#[test]
fn many_themes_with_long_names_stay_inside_their_cards() {
    for size in SIZES {
        let network = Network::default();
        let (mut host, _client, _root) = opened(size, &network);
        reach(&mut host, size, Role::Button, "Show themes");
        let long = "W".repeat(peersus_core::config::MAX_THEME_NAME_CHARS);
        let mut themes = vec![theme(&long, 0x20)];
        themes.extend((0..40).map(|n| theme(&format!("Theme {n}"), 0x20)));
        network.answers(write_offer(themes).unwrap());
        press(&mut host, Role::Button, "Show themes");
        until(&mut host, "the themes", |host| {
            host.find(Role::Button, "Theme 1").is_some()
        });
        let first = host.find(Role::Button, &long).unwrap().bounds;
        let second = host.find(Role::Button, "Theme 0").unwrap().bounds;
        assert!(first.w >= LEAST_WIDTH && first.x + first.w <= size.0 as f32);
        assert!(second.x >= first.x + first.w || second.y >= first.y + first.h);
        let name = text(&host, &long);
        assert!(
            name.x >= first.x && name.x + name.w <= first.x + first.w + 1.,
            "{name:?} {first:?}"
        );
        shot_pair(&mut host, size, "themes-many");
        // The last one is reached by scrolling and can be tried there.
        reach(&mut host, size, Role::Button, "Theme 39");
        press(&mut host, Role::Button, "Theme 39");
        assert!(at(&host, id(Act::Keep)).is_some());
        wheel(&mut host, size, Scroll::Home);
    }
}

#[test]
fn words_wider_than_a_narrow_phone_are_made_smaller_and_not_cut() {
    let size = (260, 700);
    let (mut host, _client, _root) = opened(size, &Network::default());
    let words = "Share a theme (opens browser)";
    let button = reach(&mut host, size, Role::Button, words);
    // Cut words would begin at the same place: how large they are written says it, and how wide they are then.
    let written = text(&host, words);
    let size = written.h;
    let label = host.app().faces.regular.label(words, size, 0);
    let wide = label.measure_at_height(host.scene(), f32::INFINITY).width;
    let room = button.inset(8., 0.);
    assert!(size < 14. && wide <= room.w + 0.5, "{size} {wide} {room:?}");
    assert!(written.x >= room.x, "{written:?} {room:?}");
}
