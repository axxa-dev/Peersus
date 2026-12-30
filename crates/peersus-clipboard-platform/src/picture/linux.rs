//! Linux: the compositor's data-control protocol where it has one, the X11 selection otherwise (GNOME mirrors it). The same
//! choice, in the same order, for text, for pictures and for the news that something was copied.
use super::MAX_PICTURE;
use crate::{
    MAX_TEXT,
    x11::{self, Holder},
};
use std::{
    io::Read,
    os::fd::AsFd,
    time::{Duration, Instant},
};
use wl_clipboard_rs::{
    copy,
    paste::{self, ClipboardType, Seat},
};

const PNG: &str = "image/png";
/// A program that copied something hands it over within it, or not at all: whoever asked waits no longer than this either.
const HANDED_OVER: Duration = Duration::from_secs(6);

/// What a program writes into `pipe` until it closes it: at most `most` bytes and one more, and nothing when it stands still.
fn drain(mut pipe: impl Read + AsFd, most: usize, limit: Duration) -> Option<Vec<u8>> {
    use rustix::event::{PollFd, PollFlags, Timespec, poll};
    let deadline = Instant::now() + limit;
    let mut held = Vec::new();
    let mut piece = vec![0; 64 * 1024];
    while held.len() <= most {
        let left = deadline.checked_duration_since(Instant::now())?;
        let left = Timespec::try_from(left).ok()?;
        match poll(&mut [PollFd::new(&pipe, PollFlags::IN)], Some(&left)) {
            Ok(0) => return None,
            Ok(_) => {}
            Err(rustix::io::Errno::INTR) => continue,
            Err(_) => return None,
        }
        // Something is there, or the end is: this read does not wait.
        match pipe.read(&mut piece) {
            Ok(0) => return Some(held),
            Ok(count) => held.extend_from_slice(&piece[..count]),
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => {}
            Err(_) => return None,
        }
    }
    Some(held)
}

pub(crate) enum Pictures {
    Wayland,
    /// What we copied is offered by a thread of its own, made at the first one and kept while the clipboard is.
    X11(Option<Holder>),
}

/// Offer through the holder there is, and through a new one when there is none or its session ended.
fn offer(holder: &mut Option<Holder>, contents: &[u8], text: bool) -> bool {
    if holder
        .as_ref()
        .is_some_and(|holder| holder.offer(contents, text))
    {
        return true;
    }
    *holder = Holder::start();
    holder
        .as_ref()
        .is_some_and(|holder| holder.offer(contents, text))
}

impl Pictures {
    pub(crate) fn open() -> Self {
        match paste::get_mime_types(ClipboardType::Regular, Seat::Unspecified) {
            Ok(_)
            | Err(
                paste::Error::NoSeats | paste::Error::ClipboardEmpty | paste::Error::NoMimeType,
            ) => Self::Wayland,
            Err(_) => Self::X11(None),
        }
    }

    pub(crate) fn read(&mut self) -> Option<Vec<u8>> {
        let mut picture = match self {
            Self::X11(_) => x11::read_png(MAX_PICTURE)?,
            Self::Wayland => {
                let (pipe, _) = paste::get_contents(
                    ClipboardType::Regular,
                    Seat::Unspecified,
                    paste::MimeType::Specific(PNG),
                )
                .ok()?;
                drain(pipe, MAX_PICTURE, HANDED_OVER)?
            }
        };
        picture.truncate(super::png_length(&picture)?);
        Some(picture)
    }

    /// Whether what is on the clipboard now has a picture. `None` when nobody could say.
    pub(crate) fn offered(&mut self) -> Option<bool> {
        match self {
            Self::X11(_) => x11::offers_png(),
            Self::Wayland => match paste::get_mime_types(ClipboardType::Regular, Seat::Unspecified)
            {
                Ok(kinds) => Some(kinds.contains(PNG)),
                Err(paste::Error::ClipboardEmpty | paste::Error::NoMimeType) => Some(false),
                Err(_) => None,
            },
        }
    }

    /// Whether there is a clipboard here to reach at all.
    pub(crate) fn reachable(&self) -> bool {
        matches!(self, Self::Wayland) || x11::window().is_some()
    }

    pub(crate) fn text(&mut self) -> Option<String> {
        match self {
            Self::X11(_) => x11::read_text(MAX_TEXT),
            Self::Wayland => {
                let (pipe, _) = paste::get_contents(
                    ClipboardType::Regular,
                    Seat::Unspecified,
                    paste::MimeType::Text,
                )
                .ok()?;
                String::from_utf8(drain(pipe, MAX_TEXT, HANDED_OVER)?).ok()
            }
        }
    }

    pub(crate) fn set_text(&mut self, text: &str) -> bool {
        match self {
            Self::Wayland => copy::Options::new()
                .copy(
                    copy::Source::Bytes(text.as_bytes().into()),
                    copy::MimeType::Text,
                )
                .is_ok(),
            Self::X11(holder) => offer(holder, text.as_bytes(), true),
        }
    }

    pub(crate) fn write(&mut self, png: &[u8]) -> bool {
        match self {
            Self::Wayland => copy::Options::new()
                .copy(
                    copy::Source::Bytes(png.into()),
                    copy::MimeType::Specific(PNG.to_owned()),
                )
                .is_ok(),
            Self::X11(holder) => offer(holder, png, false),
        }
    }

    /// Both ways announce each copy as it is made (`watch`), so nothing is counted.
    pub(crate) fn revision(&mut self) -> Option<u64> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn a_program_that_stops_handing_over_holds_nobody() {
        let (reader, mut writer) = std::io::pipe().unwrap();
        writer.write_all(b"half").unwrap();
        let begun = Instant::now();
        assert_eq!(drain(reader, 100, Duration::from_millis(100)), None);
        assert!(begun.elapsed() < Duration::from_secs(5));
        drop(writer);
    }

    #[test]
    fn what_is_handed_over_whole_is_taken_and_what_is_too_large_is_seen_to_be() {
        let hand = |bytes: usize| {
            let (reader, mut writer) = std::io::pipe().unwrap();
            let writing = std::thread::spawn(move || {
                let _ = writer.write_all(&vec![7; bytes]);
            });
            let taken = drain(reader, 100_000, Duration::from_secs(5)).unwrap();
            writing.join().unwrap();
            taken.len()
        };
        assert_eq!(hand(100_000), 100_000);
        assert!(hand(400_000) > 100_000);
    }
}
