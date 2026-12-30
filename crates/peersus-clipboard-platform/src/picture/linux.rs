//! Linux: the compositor's data-control protocol where it has one, the X11 selection otherwise (GNOME mirrors it). The same
//! choice, in the same order, for text, for pictures and for the news that something was copied.
use super::MAX_PICTURE;
use crate::{
    MAX_TEXT,
    x11::{self, Holder},
};
use std::io::Read;
use wl_clipboard_rs::{
    copy,
    paste::{self, ClipboardType, Seat},
};

const PNG: &str = "image/png";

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
                let mut picture = Vec::new();
                pipe.take(MAX_PICTURE as u64 + 1)
                    .read_to_end(&mut picture)
                    .ok()?;
                picture
            }
        };
        picture.truncate(super::png_length(&picture)?);
        Some(picture)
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
                let mut text = Vec::new();
                pipe.take(MAX_TEXT as u64 + 1).read_to_end(&mut text).ok()?;
                String::from_utf8(text).ok()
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
