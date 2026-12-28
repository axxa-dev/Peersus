//! Views that other applications on this device lend, shown on an extension's own page: the terminal of one, the board of
//! another.
//!
//! WHO DOES WHAT. The extension names a view with [`SHOW`] and places it by id with [`crate::elements::Node::View`]. The
//! application borrows it: it has the person pair it with the one that lends, once and in both, and shows what the other composes
//! in a window that has the pointer and the keyboard for it. The other application keeps its process, its files and its say: it
//! asks the person too, and can end the view at any time. The person can split the view's place in two and have a second one
//! like it there, for which the other application is asked anew.
//!
//! WHAT THE EXTENSION LEARNS. Nothing: not what is seen or typed there, whether there are two, nor whether the other
//! application is there or agreed.
//! Whatever stands in the view's place until there is something to see is the application's, with [`Show::help`] under it.
//!
//! HOW LONG. The other application is asked when a page first shows the view. From then on it is kept, on a page or not, until
//! the extension forgets it, stops or is no longer allowed to, or the window is closed: whoever has several places one at a time.
//!
//! WHAT BOUNDS IT. An extension names at most [`MAX_SHOWN`] views; one more is refused and changes nothing.
use crate::{
    Error, Result, contributions,
    elements::{self, layer_id},
    name,
};
use serde::{Deserialize, Serialize};

pub const SERVICE: &str = "peersus.views";
/// Name one view, or replace the one named under that id.
pub const SHOW: &str = "show";
/// Let go of some views: each is given back.
pub const FORGET: &str = "forget";
/// The permission that guards both.
pub const CAPABILITY: &str = "views.show";

/// Most views one extension names at once.
pub const MAX_SHOWN: usize = 8;
/// Longest identity of an application, in characters.
pub const MAX_APPLICATION: usize = 64;
/// Longest name of a view, in characters.
pub const MAX_VIEW: usize = 32;

/// The arguments of `peersus.views` `show`: the view, under an `id` of the extension's own (the grammar of a kept layer's id),
/// by whose it is and what it is called there.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Show {
    pub id: String,
    /// What the application that lends it calls itself to others: `dev.example.board`.
    pub application: String,
    /// What the view is called there: `board`.
    pub view: String,
    /// What the person does in that application to have it lend, in the extension's words: shown while it does not.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub help: String,
}

impl Show {
    /// Read and check the arguments of a `show`.
    pub fn parse(value: &serde_json::Value) -> Result<Self> {
        let show = Self::deserialize(value).map_err(|_| Error::InvalidManifest)?;
        show.validate()?;
        Ok(show)
    }

    /// A sound id, an application and a view that may be called so, and a help that is one short text or none.
    pub fn validate(&self) -> Result<()> {
        let sound = layer_id(&self.id)
            && application(&self.application)
            && view(&self.view)
            && (self.help.is_empty() || name::text(&self.help, contributions::MAX_HELP));
        sound.then_some(()).ok_or(Error::InvalidManifest)
    }
}

/// The arguments of `peersus.views` `forget`: the same as a drawing layer's.
pub type Forget = elements::Forget;

/// Whether `text` is what an application may be called by others: three to [`MAX_APPLICATION`] small letters, digits, dots and
/// hyphens, with a letter or a digit at both ends and no two dots in a row.
fn application(text: &str) -> bool {
    let plain = |byte: &u8| byte.is_ascii_lowercase() || byte.is_ascii_digit();
    let bytes = text.as_bytes();
    (3..=MAX_APPLICATION).contains(&bytes.len())
        && bytes.first().is_some_and(plain)
        && bytes.last().is_some_and(plain)
        && bytes.iter().all(|b| plain(b) || matches!(b, b'.' | b'-'))
        && !text.contains("..")
}

/// Whether `text` is what a view may be called: small letters, digits and hyphens, at most [`MAX_VIEW`].
fn view(text: &str) -> bool {
    let sound = |b: u8| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-';
    (1..=MAX_VIEW).contains(&text.len()) && text.bytes().all(sound)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_view_is_named_by_a_sound_id_an_application_and_what_it_is_called_there() {
        let show = json!({"id":"shell","application":"dev.example.board","view":"board"});
        assert_eq!(Show::parse(&show).unwrap().help, "");
        for (field, wrong) in [
            ("id", "Shell"),
            ("application", "Board"),
            ("application", "dev..board"),
            ("application", ".board"),
            ("application", "/run/board"),
            ("view", ""),
            ("view", "two words"),
            ("help", "one\ntwo"),
        ] {
            let mut refused = show.clone();
            refused[field] = json!(wrong);
            assert!(Show::parse(&refused).is_err(), "{refused} was named");
        }
        let mut more = show;
        more["folder"] = json!("/home");
        assert!(Show::parse(&more).is_err());
    }
}
