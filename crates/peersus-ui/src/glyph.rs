//! Which picture stands for which place, and how large pictures are drawn. One definition for the
//! whole application, so the sidebar, the tabs and the header never choose different pictures for
//! the same thing, and a size is never a number typed into a screen.
//!
//! The pictures are small SVG files in `assets/icons`, with no colour of their own (`currentColor`), so that the theme
//! colours them. Most are drawn from IconPark (Apache-2.0, Copyright 2019-present Bytedance Inc.), changed by
//! `assets/import_icons.py`: split by layer, colours replaced. The licence is in `assets/IconPark-LICENSE` and is shown in About.
//!
//! A picture may have more layers than its line, each in a file of its own so that they can be coloured apart without any
//! colour ever being written in a file: `<name>-tint.svg` is the main shape and takes the person's accent, `<name>-soft.svg`
//! a second shape, and `<name>-cut.svg` the strokes drawn inside the shapes (white in the source), in the colour of the line.

use crate::view::SettingsTab;

/// Every picture the application has, by name, as the bytes of its SVG file.
pub const ALL: &[(&str, &[u8])] = &[
    ("send", include_bytes!("../assets/icons/send.svg")),
    ("receive", include_bytes!("../assets/icons/receive.svg")),
    ("peers", include_bytes!("../assets/icons/peers.svg")),
    ("plugins", include_bytes!("../assets/icons/plugins.svg")),
    ("settings", include_bytes!("../assets/icons/settings.svg")),
    ("about", include_bytes!("../assets/icons/about.svg")),
    ("collapse", include_bytes!("../assets/icons/collapse.svg")),
    ("expand", include_bytes!("../assets/icons/expand.svg")),
    ("overview", include_bytes!("../assets/icons/overview.svg")),
    ("device", include_bytes!("../assets/icons/device.svg")),
    (
        "appearance",
        include_bytes!("../assets/icons/appearance.svg"),
    ),
    ("themes", include_bytes!("../assets/icons/themes.svg")),
    ("network", include_bytes!("../assets/icons/network.svg")),
    (
        "permissions",
        include_bytes!("../assets/icons/permissions.svg"),
    ),
    ("minimise", include_bytes!("../assets/icons/minimise.svg")),
    ("maximise", include_bytes!("../assets/icons/maximise.svg")),
    ("restore", include_bytes!("../assets/icons/restore.svg")),
    ("close", include_bytes!("../assets/icons/close.svg")),
    // The button that brings the three above out of the bar (`WindowButtons::OnApproach`).
    ("window", include_bytes!("../assets/icons/window.svg")),
    ("history", include_bytes!("../assets/icons/history.svg")),
    ("transfers", include_bytes!("../assets/icons/transfers.svg")),
    ("pointer", include_bytes!("../assets/icons/pointer.svg")),
    ("layout", include_bytes!("../assets/icons/layout.svg")),
    ("backspace", include_bytes!("../assets/icons/backspace.svg")),
    ("keyboard", include_bytes!("../assets/icons/keyboard.svg")),
    (
        "diagnostics",
        include_bytes!("../assets/icons/diagnostics.svg"),
    ),
    ("languages", include_bytes!("../assets/icons/languages.svg")),
    ("location", include_bytes!("../assets/icons/location.svg")),
    ("chat", include_bytes!("../assets/icons/chat.svg")),
    ("volume", include_bytes!("../assets/icons/volume.svg")),
    ("terminal", include_bytes!("../assets/icons/terminal.svg")),
    ("split", include_bytes!("../assets/icons/split.svg")),
    // Generic controls an extension's page may show with the application's own pictures: playing a sound, recording,
    // discarding and sending a message.
    ("play", include_bytes!("../assets/icons/play.svg")),
    ("pause", include_bytes!("../assets/icons/pause.svg")),
    ("stop", include_bytes!("../assets/icons/stop.svg")),
    (
        "microphone",
        include_bytes!("../assets/icons/microphone.svg"),
    ),
    ("delete", include_bytes!("../assets/icons/delete.svg")),
    (
        "message-send",
        include_bytes!("../assets/icons/message-send.svg"),
    ),
    // Going back, adding, folding, attaching, and how far a message got.
    ("back", include_bytes!("../assets/icons/back.svg")),
    ("add", include_bytes!("../assets/icons/add.svg")),
    (
        "chevron-up",
        include_bytes!("../assets/icons/chevron-up.svg"),
    ),
    (
        "chevron-down",
        include_bytes!("../assets/icons/chevron-down.svg"),
    ),
    // Finding a setting.
    ("search", include_bytes!("../assets/icons/search.svg")),
    (
        "attachment",
        include_bytes!("../assets/icons/attachment.svg"),
    ),
    ("waiting", include_bytes!("../assets/icons/waiting.svg")),
    ("sent", include_bytes!("../assets/icons/sent.svg")),
    ("seen", include_bytes!("../assets/icons/seen.svg")),
    ("failed", include_bytes!("../assets/icons/failed.svg")),
    // What the application kept to be read later.
    ("bell", include_bytes!("../assets/icons/bell.svg")),
    // What is kept in view before the rest: a pinned conversation or message.
    ("pin", include_bytes!("../assets/icons/pin.svg")),
];

/// The layers of a picture other than its line, by picture name.
pub struct Layers {
    pub tint: Option<&'static [u8]>,
    pub soft: Option<&'static [u8]>,
    pub cut: Option<&'static [u8]>,
}

type LayerBytes = Option<&'static [u8]>;

/// The layers a picture has, or none for a picture that is its line alone.
pub fn layers_of(name: &str) -> Layers {
    let (tint, soft, cut): (LayerBytes, LayerBytes, LayerBytes) = match name {
        "send" => (
            Some(include_bytes!("../assets/icons/send-tint.svg")),
            None,
            Some(include_bytes!("../assets/icons/send-cut.svg")),
        ),
        "receive" => (
            Some(include_bytes!("../assets/icons/receive-tint.svg")),
            None,
            Some(include_bytes!("../assets/icons/receive-cut.svg")),
        ),
        "peers" => (
            Some(include_bytes!("../assets/icons/peers-tint.svg")),
            None,
            None,
        ),
        "overview" => (
            Some(include_bytes!("../assets/icons/overview-tint.svg")),
            None,
            None,
        ),
        "device" => (
            Some(include_bytes!("../assets/icons/device-tint.svg")),
            None,
            None,
        ),
        "appearance" => (
            Some(include_bytes!("../assets/icons/appearance-tint.svg")),
            Some(include_bytes!("../assets/icons/appearance-soft.svg")),
            Some(include_bytes!("../assets/icons/appearance-cut.svg")),
        ),
        "themes" => (
            Some(include_bytes!("../assets/icons/themes-tint.svg")),
            None,
            None,
        ),
        "network" => (
            Some(include_bytes!("../assets/icons/network-tint.svg")),
            None,
            None,
        ),
        "plugins" => (
            Some(include_bytes!("../assets/icons/plugins-tint.svg")),
            None,
            None,
        ),
        "permissions" => (
            Some(include_bytes!("../assets/icons/permissions-tint.svg")),
            None,
            Some(include_bytes!("../assets/icons/permissions-cut.svg")),
        ),
        "history" => (
            Some(include_bytes!("../assets/icons/history-tint.svg")),
            None,
            None,
        ),
        "transfers" => (
            Some(include_bytes!("../assets/icons/transfers-tint.svg")),
            None,
            None,
        ),
        "pointer" => (
            Some(include_bytes!("../assets/icons/pointer-tint.svg")),
            None,
            None,
        ),
        "layout" => (
            Some(include_bytes!("../assets/icons/layout-tint.svg")),
            None,
            Some(include_bytes!("../assets/icons/layout-cut.svg")),
        ),
        "about" => (
            Some(include_bytes!("../assets/icons/about-tint.svg")),
            None,
            Some(include_bytes!("../assets/icons/about-cut.svg")),
        ),
        "keyboard" => (
            Some(include_bytes!("../assets/icons/keyboard-tint.svg")),
            None,
            Some(include_bytes!("../assets/icons/keyboard-cut.svg")),
        ),
        "settings" => (
            Some(include_bytes!("../assets/icons/settings-tint.svg")),
            Some(include_bytes!("../assets/icons/settings-soft.svg")),
            Some(include_bytes!("../assets/icons/settings-cut.svg")),
        ),
        "location" => (
            Some(include_bytes!("../assets/icons/location-tint.svg")),
            Some(include_bytes!("../assets/icons/location-soft.svg")),
            Some(include_bytes!("../assets/icons/location-cut.svg")),
        ),
        "chat" => (
            Some(include_bytes!("../assets/icons/chat-tint.svg")),
            None,
            Some(include_bytes!("../assets/icons/chat-cut.svg")),
        ),
        "volume" => (
            Some(include_bytes!("../assets/icons/volume-tint.svg")),
            None,
            Some(include_bytes!("../assets/icons/volume-cut.svg")),
        ),
        _ => (None, None, None),
    };
    Layers { tint, soft, cut }
}

/// The names of the pictures that have layers.
pub const LAYERED: [&str; 20] = [
    "send",
    "receive",
    "peers",
    "transfers",
    "overview",
    "device",
    "appearance",
    "themes",
    "network",
    "plugins",
    "permissions",
    "history",
    "about",
    "settings",
    "pointer",
    "layout",
    "keyboard",
    "location",
    "chat",
    "volume",
];

fn named(name: &str) -> &'static [u8] {
    ALL.iter()
        .find(|(n, _)| *n == name)
        .map(|(_, bytes)| *bytes)
        .expect("a picture of that name")
}

/// The name of the picture of a tab of Settings.
pub fn name_of_tab(tab: SettingsTab) -> &'static str {
    match tab {
        SettingsTab::Overview => "overview",
        SettingsTab::Device => "device",
        SettingsTab::Appearance => "appearance",
        SettingsTab::Themes => "themes",
        SettingsTab::Languages => "languages",
        SettingsTab::Network => "network",
        SettingsTab::Extensions => "plugins",
        SettingsTab::Permissions => "permissions",
        SettingsTab::Binds => "keyboard",
        SettingsTab::Diagnostics => "diagnostics",
        SettingsTab::About => "about",
    }
}

/// The picture of a tab of Settings.
pub fn of_tab(tab: SettingsTab) -> &'static [u8] {
    named(name_of_tab(tab))
}

/// The picture with the given name, for the controls that are not a place.
pub fn by_name(name: &str) -> &'static [u8] {
    named(name)
}

/// The picture an extension named, when the application has one by that name, or the generic picture of an extension: a name it
/// does not know is never a failure.
pub fn known_or_generic(name: Option<&str>) -> &'static str {
    name.and_then(|name| ALL.iter().find(|(known, _)| *known == name))
        .map_or("plugins", |(known, _)| known)
}

/// The second shape's colour: the accent lightened toward white, so the second shape is lighter than the main one on a dark page and
/// on a light one alike. A mix toward the text colour would darken it on a light page, where the text is nearly black.
pub fn soft_of(accent: (u8, u8, u8)) -> (u8, u8, u8) {
    let mix = |a: u8| (f32::from(a) + (255. - f32::from(a)) * 0.5).round() as u8;
    (mix(accent.0), mix(accent.1), mix(accent.2))
}

/// `colour` moved from `page` toward itself, `strength` of the way (0 is the page, 1 is the colour).
pub fn dim(colour: (u8, u8, u8), page: (u8, u8, u8), strength: f32) -> (u8, u8, u8) {
    let s = strength.clamp(0., 1.);
    let mix = |c: u8, p: u8| (f32::from(p) + (f32::from(c) - f32::from(p)) * s).round() as u8;
    (
        mix(colour.0, page.0),
        mix(colour.1, page.1),
        mix(colour.2, page.2),
    )
}

/// The colour of the line of a picture that is not the one in use: the secondary text colour moved a third of the way toward the
/// primary one, which is what it takes for the line to be read on a light page (the secondary colour alone is 3:1 there) and costs
/// nothing on a dark one.
pub fn resting_ink(palette: &crate::theme::Palette) -> (u8, u8, u8) {
    dim(palette.text, palette.muted, 0.35)
}

/// The colour a mark is drawn in on a disc of `colour`: black or white, whichever is read better on it. One rule for every round
/// control of the header, so that none is drawn in a colour that cannot be seen on its own disc.
pub fn ink_on(colour: (u8, u8, u8)) -> (u8, u8, u8) {
    if crate::theme::contrast_ratio(colour, (0, 0, 0))
        >= crate::theme::contrast_ratio(colour, (255, 255, 255))
    {
        (0, 0, 0)
    } else {
        (255, 255, 255)
    }
}

/// The colour of the OUTLINE of a picture: `ink` when it can be told from the `page` it lies on, and black or white when it cannot. The
/// outline touches the page and nothing else.
pub fn line_on_page(ink: (u8, u8, u8), page: (u8, u8, u8)) -> (u8, u8, u8) {
    if crate::theme::contrast_ratio(ink, page) >= 3.0 {
        ink
    } else {
        ink_on(page)
    }
}

/// The colour of the DETAIL drawn inside a picture's shapes (an arrow in a tray, the dot of a question mark): the line's own colour when it
/// can be told from the `fill` it is drawn over, and black or white when it cannot. A detail in the colour of the shape under it vanishes,
/// which turned an arrow into a plain tray and a question mark into a plain disc.
pub fn detail_on(ink: (u8, u8, u8), fill: (u8, u8, u8)) -> (u8, u8, u8) {
    if crate::theme::contrast_ratio(ink, fill) >= 3.0 {
        ink
    } else {
        ink_on(fill)
    }
}

/// The size of a picture beside a name in a list.
pub const LIST: f32 = 22.;
/// The size of a picture alone in a narrow bar.
pub const BAR: f32 = 24.;
/// The size of the mark on a window button. The marks are drawn on a 26-unit grid laid over the whole disc; their files show only
/// the 14-unit square at its centre, so drawn at this size each mark sits on the disc exactly where the grid puts it.
pub const WINDOW: f32 = 14. * 32. / 26.;
/// The size of the magnifier on the round search button of Settings: large enough to be found at a glance and hit with a thumb.
pub const SEARCH: f32 = 22.;

/// The machine-translation mark beside a language name.
pub const LANGUAGE_MARK: f32 = 16.;

#[cfg(test)]
mod tests {
    use super::*;

    fn text(bytes: &[u8]) -> &str {
        std::str::from_utf8(bytes).expect("an SVG file is text")
    }

    /// The grid a picture is drawn on, read from its `viewBox`.
    fn grid(svg: &str) -> &str {
        let start = svg.find("viewBox=\"").expect("an SVG with a viewBox") + "viewBox=\"".len();
        &svg[start..start + svg[start..].find('"').expect("a closed viewBox")]
    }

    /// Every file the application draws, with its name, the line first and then each layer.
    fn files() -> Vec<(String, &'static [u8])> {
        let mut all: Vec<(String, &'static [u8])> = ALL
            .iter()
            .map(|(name, bytes)| (name.to_string(), *bytes))
            .collect();
        for name in LAYERED {
            let layers = layers_of(name);
            for (suffix, bytes) in [
                ("tint", layers.tint),
                ("soft", layers.soft),
                ("cut", layers.cut),
            ] {
                if let Some(bytes) = bytes {
                    all.push((format!("{name}-{suffix}"), bytes));
                }
            }
        }
        all
    }

    #[test]
    fn every_file_takes_its_colour_from_the_theme_and_has_none_of_its_own() {
        for (name, bytes) in files() {
            let svg = text(bytes);
            assert!(
                svg.contains("currentColor"),
                "{name}: has no way to take the theme's colour"
            );
            // A colour written into a file would ignore the theme, in every one of them.
            assert!(
                !svg.contains("fill=\"#") && !svg.contains("stroke=\"#"),
                "{name}: has a colour of its own"
            );
            assert!(
                !svg.to_lowercase().contains("rgb("),
                "{name}: has a colour of its own"
            );
            for word in ["black", "white"] {
                assert!(
                    !svg.contains(&format!("=\"{word}\"")),
                    "{name}: has the colour {word}"
                );
            }
        }
    }

    #[test]
    fn the_layers_of_a_picture_lie_on_the_same_grid_as_its_line() {
        for name in LAYERED {
            let line = grid(text(named(name)));
            let layers = layers_of(name);
            for (which, bytes) in [
                ("tint", layers.tint),
                ("soft", layers.soft),
                ("cut", layers.cut),
            ] {
                if let Some(bytes) = bytes {
                    assert_eq!(
                        grid(text(bytes)),
                        line,
                        "{name}-{which}: not on the grid of its line"
                    );
                }
            }
        }
    }

    #[test]
    fn no_picture_is_empty_and_no_two_are_the_same_drawing() {
        let all = files();
        for (name, bytes) in &all {
            assert!(bytes.len() > 120, "{name}: draws almost nothing");
        }
        // Two pictures may share an outline (a tray for Send and for Receive) but not what is drawn in it: compare the whole
        // of each picture, its line and every layer, and not one file at a time.
        let whole = |name: &str| -> Vec<&'static [u8]> {
            let layers = layers_of(name);
            let mut parts = vec![named(name)];
            parts.extend([layers.tint, layers.soft, layers.cut].into_iter().flatten());
            parts
        };
        for (i, a) in ALL.iter().enumerate() {
            for b in ALL.iter().skip(i + 1) {
                assert_ne!(
                    whole(a.0),
                    whole(b.0),
                    "{} and {} are the same drawing",
                    a.0,
                    b.0
                );
            }
        }
    }

    #[test]
    fn every_picture_of_a_place_has_a_main_shape_to_take_the_accent() {
        for name in LAYERED {
            assert!(
                layers_of(name).tint.is_some(),
                "{name}: nothing to colour with the accent"
            );
        }
    }

    #[test]
    fn the_second_shape_is_lighter_than_the_accent_on_a_dark_page_and_on_a_light_one() {
        let light = |c: (u8, u8, u8)| u32::from(c.0) + u32::from(c.1) + u32::from(c.2);
        for base in [crate::theme::DARK, crate::theme::LIGHT] {
            // The accents a person can choose, and the brand colour, each as the palette would hold it.
            for chosen in [
                [0xf4, 0x6b, 0x52],
                [0x5b, 0x9c, 0xe0],
                [0xe8, 0xba, 0x4c],
                [0xba, 0x84, 0xe8],
            ] {
                let palette = base.with_accent((chosen[0], chosen[1], chosen[2]));
                let soft = soft_of(palette.send);
                assert!(
                    light(soft) > light(palette.send),
                    "{soft:?} is not lighter than {:?}",
                    palette.send
                );
            }
        }
        // Even black has a lighter second shape, so no accent can make the two layers the same.
        assert!(light(soft_of((0, 0, 0))) > 0);
    }

    #[test]
    fn the_line_of_a_picture_not_in_use_can_be_read_on_a_dark_page_and_on_a_light_one() {
        for palette in [crate::theme::DARK, crate::theme::LIGHT] {
            for page in [palette.background, palette.sidebar, palette.surface] {
                let ratio = crate::theme::contrast_ratio(resting_ink(&palette), page);
                assert!(
                    ratio >= 4.5,
                    "the resting line gives only {ratio} on {page:?}"
                );
            }
        }
    }

    #[test]
    fn dim_goes_from_the_page_to_the_colour_and_stays_between() {
        let (colour, page) = ((200, 100, 50), (0, 0, 0));
        assert_eq!(dim(colour, page, 0.), page);
        assert_eq!(dim(colour, page, 1.), colour);
        assert_eq!(dim(colour, page, 0.5), (100, 50, 25));
        // Out of range is held at the ends, never past them.
        assert_eq!(dim(colour, page, -3.), page);
        assert_eq!(dim(colour, page, 9.), colour);
    }

    #[test]
    fn every_tab_has_its_own_picture() {
        for (i, a) in SettingsTab::ALL.iter().enumerate() {
            for b in SettingsTab::ALL.iter().skip(i + 1) {
                assert_ne!(
                    of_tab(*a),
                    of_tab(*b),
                    "{a:?} and {b:?} look alike among the tabs"
                );
            }
        }
    }

    #[test]
    fn the_mark_on_a_round_control_can_be_read_whatever_colour_the_disc_is() {
        // The accents a person can choose, and the colours of the three window buttons, on both themes.
        for palette in [crate::theme::DARK, crate::theme::LIGHT] {
            for disc in [
                palette.send,
                palette.minimise,
                palette.maximise,
                palette.close,
            ] {
                let ratio = crate::theme::contrast_ratio(ink_on(disc), disc);
                assert!(ratio >= 4.5, "the mark gives only {ratio} on {disc:?}");
            }
        }
    }

    #[test]
    fn the_outline_is_read_on_the_page_and_the_detail_inside_is_read_on_the_shape_it_is_drawn_over()
    {
        // What went wrong, twice: one colour for both. Chosen to read on the shape, the outline became black on a black page and the sidebar
        // emptied; chosen for the page, the detail became the colour of the shape and an arrow turned into a plain tray.
        for base in [crate::theme::DARK, crate::theme::LIGHT] {
            let rgb = |[r, g, b]: [u8; 3]| (r, g, b);
            // The brand's own pair, and every pair offered.
            let pairs = std::iter::once(base).chain(
                crate::theme::ACCENTS
                    .iter()
                    .map(|accent| base.with_accents(rgb(accent.send), rgb(accent.receive))),
            );
            for palette in pairs {
                for fill in [palette.send, palette.receive] {
                    for ink in [
                        palette.text,
                        resting_ink(&palette),
                        palette.active_icons,
                        fill,
                    ] {
                        let line = line_on_page(ink, palette.background);
                        let detail = detail_on(line, fill);
                        let outline = crate::theme::contrast_ratio(line, palette.background);
                        let inside = crate::theme::contrast_ratio(detail, fill);
                        assert!(
                            outline >= 3.0,
                            "{ink:?} outline on the page gives only {outline}"
                        );
                        assert!(
                            inside >= 2.9,
                            "{ink:?} detail over {fill:?} gives only {inside}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn an_outline_that_shows_on_its_page_is_left_as_it_is_and_one_that_does_not_is_moved() {
        assert_eq!(line_on_page((255, 255, 255), (0, 0, 0)), (255, 255, 255));
        assert_eq!(line_on_page((0, 0, 0), (255, 255, 255)), (0, 0, 0));
        for page in [(0, 0, 0), (255, 255, 255), (244, 107, 82)] {
            assert_ne!(
                line_on_page(page, page),
                page,
                "the colour of the page was kept as the outline on it"
            );
        }
    }

    #[test]
    fn the_sidebar_outline_keeps_its_colour_when_only_the_detail_inside_has_to_change() {
        // The real case that emptied the sidebar: a light grey outline on a black page, over a coral shape. The outline reads on the page, so it
        // stays; the detail inside does not read on the coral, so it changes. One rule for both would have moved the outline to black.
        let (fill, page) = ((0xf4, 0x6b, 0x52), (0, 0, 0));
        let ink = resting_ink(&crate::theme::DARK);
        assert_eq!(line_on_page(ink, page), ink);
        assert_ne!(detail_on(ink, fill), ink);
    }
}
