//! A theme as text: what a person exports and gives to somebody else, and the file with the themes that are offered.
//!
//! Both come from outside. They are read within bounds, and what is not understood is refused: a text that is one theme as a
//! whole, a list theme by theme, so that one that is broken takes no other with it.
use crate::config::{CustomTheme, NamedTheme, ThemeColor, valid_theme_name};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

/// The largest theme, in bytes.
pub const MAX_THEME_BYTES: usize = 64 * 1024;
/// The largest list of themes, in bytes.
pub const MAX_OFFER_BYTES: usize = 512 * 1024;
/// The most themes of a list.
pub const MAX_OFFERED: usize = 500;
/// The list, beside the files it is made of on the `themes` branch, and on a device that fetched it.
pub const OFFER_FILE: &str = "themes.json";
const VERSION: u8 = 1;

/// Text and what it is read on. Only pairs that are always drawn together: a palette may be as odd as its maker likes
/// anywhere else.
pub const READ_ON: [(ThemeColor, ThemeColor); 6] = [
    (ThemeColor::Text, ThemeColor::Background),
    (ThemeColor::Text, ThemeColor::Surface),
    (ThemeColor::Text, ThemeColor::Raised),
    (ThemeColor::PortalText, ThemeColor::Portal),
    (ThemeColor::ButtonText, ThemeColor::Button),
    (ThemeColor::Warning, ThemeColor::WarningBackground),
];
/// The least contrast at which ordinary text is still read, as the accessibility guidelines put it.
pub const READABLE: f32 = 4.5;

/// Contrast ratio of two colours (1 to 21), as the accessibility guidelines define it.
pub fn contrast(a: [u8; 3], b: [u8; 3]) -> f32 {
    let channel = |v: u8| {
        let v = f32::from(v) / 255.;
        if v <= 0.039_28 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    };
    let luminance =
        |[r, g, b]: [u8; 3]| 0.2126 * channel(r) + 0.7152 * channel(g) + 0.0722 * channel(b);
    let (x, y) = (luminance(a), luminance(b));
    (x.max(y) + 0.05) / (x.min(y) + 0.05)
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Document {
    version: u8,
    name: String,
    palette: CustomTheme,
}

/// Why something is not read, or not written, as a theme.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refused {
    TooLarge,
    /// It is something else, or has a colour or a field this version does not know.
    NotATheme,
    Version,
    Name,
}

impl Document {
    fn theme(self) -> Result<NamedTheme, Refused> {
        if self.version != VERSION {
            return Err(Refused::Version);
        }
        if !valid_theme_name(&self.name) {
            return Err(Refused::Name);
        }
        Ok(NamedTheme {
            name: self.name,
            palette: self.palette,
        })
    }
}

impl From<NamedTheme> for Document {
    fn from(theme: NamedTheme) -> Self {
        Self {
            version: VERSION,
            name: theme.name,
            palette: theme.palette,
        }
    }
}

/// One theme as text.
pub fn write(theme: NamedTheme) -> Result<String, Refused> {
    if !valid_theme_name(&theme.name) {
        return Err(Refused::Name);
    }
    serde_json::to_string_pretty(&Document::from(theme)).map_err(|_| Refused::NotATheme)
}

/// Reads one theme.
pub fn read(bytes: &[u8]) -> Result<NamedTheme, Refused> {
    if bytes.len() > MAX_THEME_BYTES {
        return Err(Refused::TooLarge);
    }
    serde_json::from_slice::<Document>(bytes)
        .map_err(|_| Refused::NotATheme)?
        .theme()
}

/// The list of `themes` as text.
pub fn write_offer(themes: Vec<NamedTheme>) -> Result<String, Refused> {
    let themes: Vec<Document> = themes.into_iter().map(Document::from).collect();
    serde_json::to_string_pretty(&serde_json::json!({ "themes": themes }))
        .map_err(|_| Refused::NotATheme)
}

/// Reads a list, at most [`MAX_OFFERED`] of its themes. One that is no theme, whose words could not be read ([`unfit`]) or
/// that has the name of one before it is passed over. `None` when it is no list.
pub fn read_offer(bytes: &[u8]) -> Option<Vec<NamedTheme>> {
    #[derive(Deserialize)]
    struct Offer {
        themes: Vec<serde_json::Value>,
    }
    if bytes.len() > MAX_OFFER_BYTES {
        return None;
    }
    let offer: Offer = serde_json::from_slice(bytes).ok()?;
    let mut names = BTreeSet::new();
    Some(
        offer
            .themes
            .into_iter()
            .filter_map(|one| serde_json::from_value::<Document>(one).ok()?.theme().ok())
            .filter(|theme| unfit(&theme.palette).is_none() && names.insert(theme.name.clone()))
            .take(MAX_OFFERED)
            .collect(),
    )
}

/// What keeps a theme from being offered to everybody: its text cannot be read, or it does not say the colours that decide it.
pub fn unfit(palette: &CustomTheme) -> Option<String> {
    READ_ON.iter().find_map(|(text, surface)| {
        let colour = |role| palette.colors.get(role).copied();
        let (Some(a), Some(b)) = (colour(text), colour(surface)) else {
            return Some(format!("it has to say both {text:?} and {surface:?}"));
        };
        let contrast = contrast(a, b);
        (contrast < READABLE).then(|| {
            format!("{text:?} on {surface:?} has a contrast of {contrast:.1}, and {READABLE} is the least")
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::ThemeBase;

    fn theme(name: &str) -> NamedTheme {
        let read = READ_ON
            .iter()
            .flat_map(|&(text, surface)| [(text, [1, 2, 3]), (surface, [0xf0; 3])]);
        NamedTheme {
            name: name.into(),
            palette: CustomTheme {
                base: ThemeBase::Light,
                colors: read.collect(),
            },
        }
    }

    #[test]
    fn a_theme_comes_back_from_its_text_with_its_name_base_and_exact_colours() {
        assert_eq!(
            read(write(theme("Forest")).unwrap().as_bytes()),
            Ok(theme("Forest"))
        );
        assert_eq!(write(theme(" Forest")), Err(Refused::Name));
        assert_eq!(
            read(&vec![b' '; MAX_THEME_BYTES + 1]),
            Err(Refused::TooLarge)
        );
    }

    #[test]
    fn a_text_with_something_unknown_in_it_is_no_theme() {
        let good = serde_json::json!({
            "version": 1, "name": "x", "palette": {"base": "dark", "colors": {"text": [1, 2, 3]}}
        });
        assert!(read(good.to_string().as_bytes()).is_ok());
        for (path, value, why) in [
            ("/version", serde_json::json!(2), Refused::Version),
            ("/name", serde_json::json!(" x"), Refused::Name),
            (
                "/palette/colors/text",
                serde_json::json!([256, 0, 0]),
                Refused::NotATheme,
            ),
            (
                "/palette/colors/text",
                serde_json::json!([1, 2]),
                Refused::NotATheme,
            ),
        ] {
            let mut document = good.clone();
            *document.pointer_mut(path).unwrap() = value;
            assert_eq!(read(document.to_string().as_bytes()), Err(why), "{path}");
        }
        for (place, field) in [("", "download_folder"), ("/palette/colors", "glow")] {
            let mut document = good.clone();
            document.pointer_mut(place).unwrap()[field] = serde_json::json!([1, 2, 3]);
            assert_eq!(
                read(document.to_string().as_bytes()),
                Err(Refused::NotATheme),
                "{field}"
            );
        }
    }

    #[test]
    fn a_broken_theme_of_a_list_takes_no_other_with_it() {
        let text = write_offer(vec![theme("One"), theme("Two")]).unwrap();
        assert_eq!(
            read_offer(text.as_bytes()),
            Some(vec![theme("One"), theme("Two")])
        );
        let mut list: serde_json::Value = serde_json::from_str(&text).unwrap();
        let themes = list["themes"].as_array_mut().unwrap();
        themes.insert(0, serde_json::json!("not one"));
        themes[1]["palette"]["colors"]["glow"] = serde_json::json!([1, 2, 3]);
        themes.push(themes[2].clone());
        // One whose words nobody could read: the buttons that take it back are drawn in its colours too.
        themes.push(serde_json::to_value(Document::from(theme("Three"))).unwrap());
        themes[4]["palette"]["colors"]["raised"] = serde_json::json!([1, 2, 3]);
        assert_eq!(
            read_offer(list.to_string().as_bytes()),
            Some(vec![theme("Two")])
        );
        for text in ["", "null", "[]", "{}", r#"{"themes":{}}"#] {
            assert_eq!(read_offer(text.as_bytes()), None, "{text}");
        }
    }

    #[test]
    fn a_list_is_read_up_to_its_bounds_and_not_past_them() {
        let many = (0..=MAX_OFFERED).map(|n| theme(&n.to_string())).collect();
        let text = write_offer(many).unwrap();
        assert!(text.len() < MAX_OFFER_BYTES);
        assert_eq!(read_offer(text.as_bytes()).unwrap().len(), MAX_OFFERED);
        let padded = text + &" ".repeat(MAX_OFFER_BYTES);
        assert_eq!(read_offer(padded.as_bytes()), None);
    }

    #[test]
    fn only_a_theme_whose_text_can_be_read_is_fit_to_be_offered() {
        let mut palette = CustomTheme::default();
        assert!(unfit(&palette).unwrap().contains("has to say"));
        for (text, surface) in READ_ON {
            palette.colors.insert(text, [0xee; 3]);
            palette.colors.insert(surface, [0x11; 3]);
        }
        assert_eq!(unfit(&palette), None);
        palette.colors.insert(ThemeColor::ButtonText, [0x22; 3]);
        assert!(unfit(&palette).unwrap().contains("ButtonText on Button"));
    }
}
