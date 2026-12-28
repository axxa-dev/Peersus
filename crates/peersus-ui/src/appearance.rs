//! What Settings search finds on the Appearance and Themes tabs, and the names of a theme's colours.
use peersus_core::config::ThemeColor;

pub(crate) const ROLES: &[(ThemeColor, &str)] = &[
    (ThemeColor::Background, "Page background"),
    (ThemeColor::Surface, "Cards and panels"),
    (ThemeColor::Raised, "Raised controls and hover"),
    (ThemeColor::Header, "Top header background"),
    (ThemeColor::Sidebar, "Sidebar background"),
    (ThemeColor::Border, "Borders and separators"),
    (ThemeColor::Text, "Primary text"),
    (ThemeColor::Muted, "Secondary text"),
    (ThemeColor::Portal, "Portal disc"),
    (ThemeColor::PortalText, "Portal text"),
    (ThemeColor::Send, "Send indicators"),
    (ThemeColor::Receive, "Receive indicators"),
    (ThemeColor::Good, "Connected and successful"),
    (ThemeColor::Bad, "Offline and failed"),
    (ThemeColor::Warning, "Warning text"),
    (ThemeColor::WarningBackground, "Warning background"),
    (ThemeColor::Button, "Primary button background"),
    (ThemeColor::ButtonText, "Primary button text"),
    (ThemeColor::Minimise, "Minimise window control"),
    (ThemeColor::Maximise, "Maximise window control"),
    (ThemeColor::Close, "Close window control"),
    (ThemeColor::Icons, "Navigation icons"),
    (ThemeColor::ActiveIcons, "Selected navigation icon"),
    (ThemeColor::ScannerOutline, "Camera detection outline"),
];

pub fn search(index: &mut crate::settings_index::Index) {
    crate::renderer_settings::search(index);
    if !cfg!(target_os = "android") {
        let words = index
            .tr("A closed bar shows only its pictures. Off, a closed bar is not shown at all.");
        index.add("Keep icons when the bar is closed", words);
    }
    let words = index.tr(crate::settings_page::EXTENSION_PAGES_APART_NOTE);
    index.add(crate::settings_page::EXTENSION_PAGES_APART, words);
    let words = index.tr("Turn off decorative animation.");
    index.add("Reduce motion", words);
}

/// Include the editable roles and saved theme names, not the contents of theme documents.
pub fn search_themes(index: &mut crate::settings_index::Index, view: &crate::view::View) {
    let choices = ["System", "Light", "Dark", "Custom", "Accent colour"]
        .map(|choice| index.tr(choice))
        .join(" · ");
    index.add("THEME", choices);
    let words = index.tr("Share a theme (opens browser)");
    index.add("MORE THEMES", words);
    index.add("CUSTOM THEME", String::new());
    let custom = index.tr("CUSTOM THEME");
    for (_, title) in ROLES {
        index.add(title, custom.clone());
    }
    index.add("SAVED THEME LIBRARY", String::new());
    let library = index.tr("SAVED THEME LIBRARY");
    for title in view.settings.saved_themes.keys() {
        index.add(title, library.clone());
    }
    let words = index.tr("Import theme file · Export theme file · JSON");
    index.add("IMPORT / EXPORT", words);
}
