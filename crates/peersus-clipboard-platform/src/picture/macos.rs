//! macOS: the pasteboard's PNG, or the TIFF some programs offer alone.
use super::{MAX_PICTURE, MAX_PIXELS, png_length, to_png};
use objc2::rc::autoreleasepool;
use objc2_app_kit::NSPasteboard;
use objc2_foundation::{NSData, NSString};
use std::io::Cursor;

const PNG: &str = "public.png";
const TIFF: &str = "public.tiff";

pub(crate) struct Pictures;

impl Pictures {
    pub(crate) fn open() -> Self {
        Self
    }

    pub(crate) fn read(&mut self) -> Option<Vec<u8>> {
        autoreleasepool(|_| {
            let board = NSPasteboard::generalPasteboard();
            let take = |kind: &str, most: usize| {
                board
                    .dataForType(&NSString::from_str(kind))
                    .filter(|held| held.len() <= most)
                    .map(|held| held.to_vec())
            };
            if let Some(mut png) = take(PNG, MAX_PICTURE)
                && let Some(length) = png_length(&png)
            {
                png.truncate(length);
                return Some(png);
            }
            let picture = take(TIFF, usize::try_from(MAX_PIXELS).ok()? * 4 + 1024 * 1024)?;
            to_png(image::codecs::tiff::TiffDecoder::new(Cursor::new(picture)).ok()?)
        })
    }

    /// Whether what is on the clipboard now has a picture. `None` when nobody could say.
    pub(crate) fn offered(&mut self) -> Option<bool> {
        // Asking reads it without waiting for anybody: one that was not read is not there.
        Some(false)
    }

    /// Text and pictures are asked for by kind here, and only what was asked for comes.
    pub(crate) fn alone(&self) -> bool {
        false
    }

    pub(crate) fn write(&mut self, png: &[u8]) -> bool {
        autoreleasepool(|_| {
            let board = NSPasteboard::generalPasteboard();
            board.clearContents();
            board.setData_forType(Some(&NSData::with_bytes(png)), &NSString::from_str(PNG))
        })
    }

    /// The pasteboard counts every change; asking reads nothing of it.
    pub(crate) fn revision(&mut self) -> Option<u64> {
        autoreleasepool(|_| u64::try_from(NSPasteboard::generalPasteboard().changeCount()).ok())
    }
}
