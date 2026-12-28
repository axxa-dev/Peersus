//! The themes that are offered, as the owner holds them: one file on the repository's `themes` branch, `themes/themes.json`,
//! which `cargo xtask themes-offer` makes out of one file for each theme.
//!
//! It is fetched when a person asks for it and never otherwise, through the same fetcher as the store, so the owner opens no
//! connection itself; what came stays on this device until they ask again. It is NOT signed: a theme changes colours and
//! nothing else. What comes is read within bounds before it is kept (see [`peersus_core::themes`]).
use crate::{
    catalog::Refusal,
    store_runtime::{LIMITED, StoreFetcher, read_bounded},
};
use peersus_core::{
    model::ThemesState,
    themes::{MAX_OFFER_BYTES, OFFER_FILE, read_offer},
};
use std::path::{Path, PathBuf};

/// Where a person shares a theme: an upload to the themes branch, which a maintainer looks at before it is offered. The
/// repository and the branch must stay those that `peersus-store-fetch` reads.
pub const SHARE_URL: &str = "https://github.com/axxa-dev/Peersus/upload/themes/themes";

const UNREACHABLE: Refusal = Refusal("The themes could not be fetched");
const INVALID: Refusal = Refusal("What the themes branch sent could not be read");
const NOT_OFFERED: Refusal = Refusal("No themes are offered yet");
const NOT_SAVED: Refusal = Refusal("The themes could not be saved");

/// The list that is offered now, checked for being one.
pub async fn fetch(fetcher: &dyn StoreFetcher) -> Result<Vec<u8>, Refusal> {
    let fetched = fetcher.fetch("themes".into(), MAX_OFFER_BYTES).await;
    // A limit is said as itself: "could not be fetched" would send a person to look at their network.
    let bytes = fetched.map_err(|refusal| match refusal {
        LIMITED => LIMITED,
        _ => UNREACHABLE,
    })?;
    // What the fetcher gives for a file that is not there.
    if bytes == b"null" {
        return Err(NOT_OFFERED);
    }
    let themes = read_offer(&bytes).ok_or(INVALID)?;
    if themes.is_empty() {
        return Err(NOT_OFFERED);
    }
    Ok(bytes)
}

/// The owner's themes.
pub struct Themes {
    file: PathBuf,
    state: ThemesState,
}

impl Themes {
    /// What `data` holds. It is read when somebody wants to see it.
    pub fn new(data: &Path) -> Self {
        let file = data.join(OFFER_FILE);
        let revision = u64::from(file.is_file());
        Self {
            file,
            state: ThemesState {
                revision,
                ..Default::default()
            },
        }
    }

    pub fn state(&self) -> ThemesState {
        self.state.clone()
    }

    /// A fetch began.
    pub fn began(&mut self) {
        self.state.fetching = true;
        self.state.error = None;
    }

    /// Keeps what a fetch brought. After one that failed, what was held stays.
    pub fn finish(&mut self, result: Result<Vec<u8>, Refusal>) {
        let kept = result.and_then(|bytes| {
            peersus_net::atomic::write(&self.file, &bytes).map_err(|_| NOT_SAVED)
        });
        self.state.fetching = false;
        match kept {
            Ok(()) => self.state.revision += 1,
            Err(refusal) => self.state.error = Some(refusal.0.to_owned()),
        }
    }

    /// The file, as held.
    pub fn text(&self) -> Result<String, &'static str> {
        read_bounded(&self.file, MAX_OFFER_BYTES)
            .ok()
            .and_then(|bytes| String::from_utf8(bytes).ok())
            .ok_or("There are no themes on this device yet")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store_runtime::fake::MapFetcher;
    use peersus_core::{
        config::{CustomTheme, NamedTheme},
        themes::{READ_ON, write_offer},
    };

    fn offer(names: &[&str]) -> Vec<u8> {
        let read = READ_ON
            .iter()
            .flat_map(|&(text, surface)| [(text, [0xee; 3]), (surface, [0x11; 3])]);
        let palette = CustomTheme {
            colors: read.collect(),
            ..Default::default()
        };
        let theme = |name: &&str| NamedTheme {
            name: (*name).to_owned(),
            palette: palette.clone(),
        };
        write_offer(names.iter().map(theme).collect())
            .unwrap()
            .into_bytes()
    }

    #[tokio::test]
    async fn what_a_person_asked_for_is_kept_until_they_ask_again_and_a_failure_takes_nothing_away()
    {
        let data = tempfile::tempdir().unwrap();
        let mut themes = Themes::new(data.path());
        assert_eq!(themes.state(), ThemesState::default());
        assert!(themes.text().is_err());

        let store = MapFetcher::default();
        store.put("themes", offer(&["Forest"]));
        themes.began();
        assert!(themes.state().fetching);
        themes.finish(fetch(&store).await);
        assert_eq!(
            (themes.state().fetching, themes.state().revision),
            (false, 1)
        );
        let held = themes.text().unwrap();
        assert_eq!(read_offer(held.as_bytes()).unwrap()[0].name, "Forest");

        // It is there after a restart, without asking anybody.
        assert_eq!(Themes::new(data.path()).state().revision, 1);
        assert_eq!(Themes::new(data.path()).text().unwrap(), held);

        // Nothing usable came: the reason is said, and what was held is still shown.
        for (sent, why) in [
            (Some(b"null".to_vec()), NOT_OFFERED),
            (Some(offer(&[])), NOT_OFFERED),
            (Some(b"<html>".to_vec()), INVALID),
            (Some(vec![b' '; MAX_OFFER_BYTES + 1]), UNREACHABLE),
            (None, UNREACHABLE),
        ] {
            let store = MapFetcher::default();
            if let Some(sent) = sent {
                store.put("themes", sent);
            }
            themes.began();
            themes.finish(fetch(&store).await);
            let state = themes.state();
            assert_eq!(state.error.as_deref(), Some(why.0));
            assert_eq!((state.fetching, state.revision), (false, 1));
            assert_eq!(themes.text().unwrap(), held);
        }

        store.put("themes", offer(&["Forest", "Sea"]));
        themes.began();
        assert_eq!(themes.state().error, None);
        themes.finish(fetch(&store).await);
        assert_eq!(themes.state().revision, 2);
    }
}
