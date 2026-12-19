//! The places shown in the navigation and the stable keys of extension pages.
use crate::{
    Page, glyph,
    view::{self, View},
};
use peersus_api::contributions::Placement;
use peersus_core::model::PluginInfo;

/// The place a bottom-bar entry opens.
pub(crate) fn page_of(place: view::BottomPlace) -> Page {
    match place {
        view::BottomPlace::Send => Page::Send,
        view::BottomPlace::Peers => Page::Peers,
        view::BottomPlace::Receive => Page::Receive,
        view::BottomPlace::Transfers => Page::Transfers,
    }
}

/// One entry of the main navigation: where it goes, the words under it and its picture. The application's own places and every
/// extension's pages are the SAME entries, drawn by the same code into the same bar and opened into the same clipped page slot: the
/// application does not know what any page shows, only that an owner (itself or an extension) registered it.
#[derive(Clone, PartialEq)]
pub(crate) struct NavEntry {
    pub(crate) page: Page,
    /// A host message key for built-in places, or the extension's display label for contributed pages.
    pub(crate) caption: String,
    /// A picture the application has; a name an extension gave that it does not have is drawn as the generic one.
    pub(crate) icon: &'static str,
}

impl NavEntry {
    /// One of the application's own places.
    pub(crate) fn own(page: Page) -> Self {
        let icon = match page {
            Page::Send => "send",
            Page::Receive => "receive",
            Page::Peers => "peers",
            Page::Transfers => "transfers",
            Page::Extensions => "plugins",
            Page::Settings | Page::Contributed(_) => "settings",
        };
        Self {
            page,
            caption: page.name().to_owned(),
            icon,
        }
    }
}

/// Every entry of the main navigation for this form, in order: the application's own places, then what extensions registered.
/// The one list both the desktop's header and the phone's bottom bar are drawn from, so the two can never differ.
pub(crate) fn nav_entries(form: view::Form, contributed: &[NavEntry]) -> Vec<NavEntry> {
    let places = form.bottom_places();
    let own: Vec<Page> = if places.is_empty() {
        Page::MAIN.to_vec()
    } else {
        places.iter().map(|place| page_of(*place)).collect()
    };
    own.into_iter()
        .map(NavEntry::own)
        .chain(contributed.iter().cloned())
        .collect()
}

/// Pages offered here: only an agreed, running extension with a surface for this platform.
pub(crate) fn pages_here(
    view: &View,
    placement: Placement,
) -> Vec<(&PluginInfo, &peersus_api::contributions::Page)> {
    use peersus_core::model::{PluginStatus, Standing};
    let here = peersus_api::platform::OperatingSystem::current();
    view.plugins
        .iter()
        .filter(|plugin| {
            plugin.agreed
                && plugin.standing == Standing::Ready
                && plugin.status == PluginStatus::Running
        })
        .flat_map(|plugin| {
            plugin
                .manifest
                .contributions
                .pages
                .iter()
                .filter(move |page| {
                    page.placement == placement
                        && page.surface.is_some()
                        && (page.platforms.is_empty()
                            || here.is_some_and(|os| page.platforms.contains(&os)))
                })
                .map(move |page| (plugin, page))
        })
        .collect()
}

/// The pages extensions registered in the main navigation, in the order they are drawn, after the application's own: a place
/// of its own for each, or, when the person chose so (`extension_pages_together`, on unless they turned it off) and there are
/// two or more pages, one place, "Extensions", they all share. Exactly one page is never put behind a switcher: it has its own
/// place, with its own name and picture, whatever the choice is.
pub(crate) fn contributed_entries(view: &View) -> Vec<NavEntry> {
    let pages = pages_here(view, Placement::Primary);
    if pages.is_empty() {
        return Vec::new();
    }
    if pages_share_a_place(view.settings.extension_pages_together, pages.len()) {
        return vec![NavEntry::own(Page::Extensions)];
    }
    pages
        .into_iter()
        .map(|(plugin, page)| NavEntry {
            page: Page::Contributed(tab_key(plugin.id.as_str(), &page.id)),
            icon: glyph::known_or_generic(page.icon.as_deref()),
            caption: page.label.clone(),
        })
        .collect()
}

/// Whether `pages` primary pages are drawn in the one shared place: the person's choice, and a switcher only where there is
/// something to switch between.
pub(crate) fn pages_share_a_place(together: bool, pages: usize) -> bool {
    together && pages > 1
}

/// The identity of an extension's page in the navigation: its owner and its own id, and never its place among the others, so that
/// an extension that stops, or another that comes, never moves the person to someone else's page.
pub(crate) fn tab_key(owner: &str, page: &str) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::hash::DefaultHasher::new();
    (owner, page).hash(&mut hasher);
    hasher.finish()
}
