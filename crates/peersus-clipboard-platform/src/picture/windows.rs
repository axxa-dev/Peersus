//! Windows: the "PNG" format browsers and editors share, and the system's own bitmap, which a screenshot is and which every
//! program can paste.
use super::{MAX_PICTURE, MAX_PIXELS, limits, png_length, to_png};
use clipboard_win::{Clipboard, raw};
use std::io::Cursor;

/// The system's bitmap without a file's header (`CF_DIB`).
const BITMAP: u32 = 8;
/// What a file has before that.
const FILE_HEADER: usize = 14;
/// Another program can hold the clipboard for a moment.
const ATTEMPTS: usize = 10;

pub(crate) struct Pictures;

impl Pictures {
    pub(crate) fn open() -> Self {
        Self
    }

    pub(crate) fn read(&mut self) -> Option<Vec<u8>> {
        let take = |format: u32, most: usize| {
            let size = raw::size(format)?.get();
            let mut held = Vec::new();
            (size <= most && raw::get_vec(format, &mut held).is_ok()).then_some(held)
        };
        let clipboard = Clipboard::new_attempts(ATTEMPTS).ok()?;
        if let Some(mut png) =
            raw::register_format("PNG").and_then(|format| take(format.get(), MAX_PICTURE + 4096))
            && let Some(length) = png_length(&png)
        {
            png.truncate(length);
            return Some(png);
        }
        let bitmap = take(BITMAP, usize::try_from(MAX_PIXELS).ok()? * 4 + 4096)?;
        // Converting takes a while and needs nothing more from the clipboard: other programs can use it meanwhile.
        drop(clipboard);
        to_png(image::codecs::bmp::BmpDecoder::new_without_file_header(Cursor::new(&bitmap)).ok()?)
    }

    /// Whether what is on the clipboard now has a picture. `None` when nobody could say.
    pub(crate) fn offered(&mut self) -> Option<bool> {
        Some(
            raw::is_format_avail(BITMAP)
                || raw::register_format("PNG").is_some_and(|png| raw::is_format_avail(png.get())),
        )
    }

    /// Text and pictures are asked for by kind here, and only what was asked for comes.
    pub(crate) fn alone(&self) -> bool {
        false
    }

    pub(crate) fn write(&mut self, png: &[u8]) -> bool {
        let Some(bitmap) = bitmap(png) else {
            return false;
        };
        let (Some(format), Ok(_clipboard)) = (
            raw::register_format("PNG"),
            Clipboard::new_attempts(ATTEMPTS),
        ) else {
            return false;
        };
        raw::empty().is_ok()
            && raw::set_without_clear(format.get(), png).is_ok()
            && raw::set_without_clear(BITMAP, &bitmap[FILE_HEADER..]).is_ok()
    }

    /// The system counts every change of the clipboard; asking reads nothing of it.
    pub(crate) fn revision(&mut self) -> Option<u64> {
        raw::seq_num().map(|number| u64::from(number.get()))
    }
}

/// The same picture as a bitmap file, on white where it is transparent: the format has no transparency programs agree on.
fn bitmap(png: &[u8]) -> Option<Vec<u8>> {
    let mut reader = image::ImageReader::with_format(Cursor::new(png), image::ImageFormat::Png);
    reader.limits(limits());
    let picture = reader.decode().ok()?.into_rgba8();
    let (width, height) = picture.dimensions();
    let mut opaque = Vec::with_capacity(picture.len() / 4 * 3);
    for pixel in picture.pixels() {
        let [red, green, blue, alpha] = pixel.0.map(u32::from);
        for color in [red, green, blue] {
            opaque.push(((color * alpha + 255 * (255 - alpha)) / 255) as u8);
        }
    }
    drop(picture);
    let mut file = Vec::new();
    image::codecs::bmp::BmpEncoder::new(&mut file)
        .encode(&opaque, width, height, image::ExtendedColorType::Rgb8)
        .ok()?;
    (file.len() > FILE_HEADER).then_some(file)
}
