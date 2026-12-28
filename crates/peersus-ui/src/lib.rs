//! The Peersus interface: one library shared by the desktop entry and the Android one. `view`
//! holds every rule about what a person is told, `link` the connection to the owner, `theme`
//! the palettes and `qr` the pairing picture; the components here only draw. The Android entry
//! (which needs `unsafe`) lives in its own platform crate, never here.
pub mod about;
pub mod agreement_flow;
mod appearance;
pub mod avatar;
pub mod avatar_file;
mod binds_page;
pub mod clipboard_files;
/// The read-only demo the `demo` feature makes of the same screens. Absent in a product build.
#[cfg(all(feature = "demo", not(target_os = "android")))]
pub mod demo;
/// Owners that live only in this process: an extension shown as it really runs in a demo, and the window's own tests.
#[cfg(all(any(feature = "demo", test), not(target_os = "android")))]
mod demo_owner;
mod diagnostics_page;
mod follow;
pub mod font;
mod foreground;
pub mod glyph;
pub mod i18n;
pub mod icon;
pub mod intake;
mod languages_page;
#[cfg(all(target_os = "linux", target_env = "gnu"))]
mod launch_env;
pub mod link;
pub mod native;
mod navigation;
pub mod outgoing;
/// The bindings asked of the desktop while the window is not in front.
#[cfg(target_os = "linux")]
mod outside_chords;
pub mod preview;
/// The demo window measuring itself (`--demo-probe`). Absent in a product build.
#[cfg(all(feature = "demo", not(target_os = "android")))]
pub mod probe;
pub mod qr;
mod relay_choice;
mod render_budget;
mod renderer_settings;
#[cfg(not(target_os = "android"))]
mod replay_fixture;
pub mod scanner;
pub mod settings_index;
mod settings_page;
pub mod settings_search;
pub mod shelf;
pub mod signs;
pub mod support;
mod system_theme;
pub mod theme;
pub mod view;

use peersus_core::config::{CustomTheme, Theme as ThemeChoice, ThemeBase};
use theme::Palette;
use view::SettingsTab;

#[cfg(not(target_os = "android"))]
pub use peersus_core::APPLICATION_ID;

/// Offer placement is available precisely where the owner can start an outside panel.
fn desktop_panel() -> bool {
    #[cfg(target_os = "linux")]
    {
        peersus_app::offer_panel::has_display(std::env::var_os("DISPLAY").as_deref())
    }
    #[cfg(not(target_os = "linux"))]
    {
        false
    }
}

#[cfg(all(test, not(target_os = "android")))]
mod application_id_tests {
    /// The desktop matches a window to an entry by the window's id: the entry's file is named by it, the entry says its
    /// windows carry it, and the icon is named by it. Change one without the others and the dock shows a window with no icon.
    #[test]
    fn the_windows_id_names_the_desktop_entry_its_windows_and_its_icon() {
        let id = super::APPLICATION_ID;
        let entry = std::fs::read_to_string(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../packaging/linux")
                .join(format!("{id}.desktop")),
        )
        .expect("no desktop entry is named by the window's id");
        for line in [format!("StartupWMClass={id}"), format!("Icon={id}")] {
            assert!(
                entry.lines().any(|found| found == line),
                "{line} is not in the entry"
            );
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Page {
    Send,
    Receive,
    Peers,
    Transfers,
    Settings,
    /// The one place the extensions' pages share.
    Extensions,
    /// A page an extension registered in the main navigation, by its stable key (see `tab_key`).
    Contributed(u64),
}

impl Page {
    /// The four screens of the main navigation, in the header.
    const MAIN: [Page; 4] = [Page::Send, Page::Receive, Page::Peers, Page::Transfers];

    fn name(self) -> &'static str {
        match self {
            Page::Send => "SEND",
            Page::Receive => "RECEIVE",
            Page::Peers => "PEERS",
            Page::Transfers => "TRANSFERS",
            Page::Settings => "Settings",
            Page::Extensions => "EXTENSIONS",
            Page::Contributed(_) => "",
        }
    }

    /// The accent of the screen: what goes out is warm, what comes in is cool.
    fn accent(self, palette: &Palette) -> (u8, u8, u8) {
        match self {
            Page::Receive => palette.receive,
            _ => palette.send,
        }
    }
}

/// The screen and Settings tab a name opens on, shared by the environment and `--demo-page`.
/// The environment falls back to Send; the demo refuses an unknown name.
fn page_named(name: &str) -> Option<(Page, SettingsTab)> {
    Some(match name {
        "send" => (Page::Send, SettingsTab::default()),
        "receive" => (Page::Receive, SettingsTab::default()),
        "peers" | "devices" => (Page::Peers, SettingsTab::default()),
        "transfers" => (Page::Transfers, SettingsTab::default()),
        "settings" => (Page::Settings, SettingsTab::default()),
        // The old pages are tabs of Settings now: these names open Settings on that tab.
        "plugins" => (Page::Settings, SettingsTab::Extensions),
        "extensions" => (Page::Extensions, SettingsTab::default()),
        "about" => (Page::Settings, SettingsTab::About),
        "diagnostics" => (Page::Settings, SettingsTab::Diagnostics),
        // The history is the Transfers page now: the one place that lists what was sent and received.
        "history" => (Page::Transfers, SettingsTab::default()),
        "device" => (Page::Settings, SettingsTab::Device),
        "appearance" => (Page::Settings, SettingsTab::Appearance),
        "themes" => (Page::Settings, SettingsTab::Themes),
        _ => return None,
    })
}

/// The colours a surface is drawn in, and whether they are a dark set: the person's own theme when one is given, otherwise
/// their choice, with the system's answer where they left it to the system. One rule for the window and the panel of an offer.
fn appearance_of(
    choice: ThemeChoice,
    custom: Option<&CustomTheme>,
    platform_dark: bool,
    accent: [u8; 3],
) -> (Palette, bool) {
    match custom {
        Some(custom) => (Palette::custom(custom), custom.base == ThemeBase::Dark),
        None => (
            Palette::of_choice(choice, platform_dark, accent),
            choice == ThemeChoice::Dark || (choice == ThemeChoice::System && platform_dark),
        ),
    }
}
