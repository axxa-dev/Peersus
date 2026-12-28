//! Which picture stands for which place, how large pictures are drawn and in what colours. One definition for the whole application,
//! so the sidebar, the tabs and the header never choose different pictures for the same thing, and a size is never a number typed
//! into a screen. The pictures are `crate::signs`.

use crate::{signs, view::SettingsTab};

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

/// The picture an extension named, when the application has one by that name, or the generic picture of an extension: a name it
/// does not know is never a failure.
pub fn known_or_generic(name: Option<&str>) -> &'static str {
    name.and_then(signs::named)
        .map_or("plugins", |sign| signs::ALL[sign].name)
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
/// The size of the mark on a window button, whose disc is 32 units wide.
pub const WINDOW: f32 = 14. * 32. / 26.;
/// The size of the magnifier on the round search button of Settings: large enough to be found at a glance and hit with a thumb.
pub const SEARCH: f32 = 22.;

/// The machine-translation mark beside a language name.
pub const LANGUAGE_MARK: f32 = 16.;

#[cfg(test)]
mod tests {
    use super::*;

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
    fn every_tab_has_its_own_picture_and_a_name_nobody_knows_has_the_one_of_an_extension() {
        let mut seen = std::collections::HashSet::new();
        for tab in SettingsTab::ALL {
            let sign = signs::named(name_of_tab(tab)).expect("a picture of that name");
            assert!(seen.insert(sign), "{tab:?} looks like another tab");
        }
        assert_eq!(known_or_generic(Some("chat")), "chat");
        assert_eq!(known_or_generic(Some("no such picture")), "plugins");
        assert_eq!(known_or_generic(None), "plugins");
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
