//! One picture on the system clipboard, always as PNG: that is what the systems and their programs share, and what leaves this
//! crate and enters it. On Linux the bytes pass as they are, never decoded: a picture another program offers costs its size and
//! not what it unpacks to. Windows and macOS keep some pictures only in formats of their own; those are converted within
//! [`MAX_PIXELS`].
use std::hash::{DefaultHasher, Hasher};

#[cfg(all(unix, not(any(target_os = "macos", target_os = "android"))))]
#[path = "picture/linux.rs"]
mod system;
#[cfg(target_os = "macos")]
#[path = "picture/macos.rs"]
mod system;
#[cfg(windows)]
#[path = "picture/windows.rs"]
mod system;
#[cfg(not(target_os = "android"))]
pub(crate) use system::Pictures;

/// Most bytes of one PNG taken from a clipboard or put on it.
pub const MAX_PICTURE: usize = 32 * 1024 * 1024;
/// Most pixels of one picture, whatever its bytes: what a program that pastes it has to unpack.
pub const MAX_PIXELS: u64 = 8192 * 6144;

/// How many of `bytes` are one PNG within the limits: its header, its parts one after another, its end. `None` when they are
/// not one. The pixels are not looked at.
pub fn png_length(bytes: &[u8]) -> Option<usize> {
    let mut at = 8;
    if bytes.get(..at)? != b"\x89PNG\r\n\x1a\n" {
        return None;
    }
    let number = |at: usize| {
        let four = bytes.get(at..at.checked_add(4)?)?;
        Some(u32::from_be_bytes(four.try_into().ok()?))
    };
    let mut first = true;
    loop {
        let length = usize::try_from(number(at)?).ok()?;
        let kind = bytes.get(at + 4..at + 8)?;
        if first {
            let pixels = u64::from(number(at + 8)?) * u64::from(number(at + 12)?);
            if kind != b"IHDR" || length != 13 || pixels == 0 || pixels > MAX_PIXELS {
                return None;
            }
            first = false;
        }
        // The length, the kind and the checksum around the data.
        let next = at.checked_add(12)?.checked_add(length)?;
        if next > bytes.len() || next > MAX_PICTURE {
            return None;
        }
        if kind == b"IEND" {
            return Some(next);
        }
        at = next;
    }
}

/// Whether `bytes` are exactly one PNG within the limits.
pub fn is_png(bytes: &[u8]) -> bool {
    png_length(bytes) == Some(bytes.len())
}

/// What tells a picture from another without keeping it: only compared, never shown or sent.
pub(crate) fn identity(png: &[u8]) -> u64 {
    let mut hasher = DefaultHasher::new();
    hasher.write(png);
    hasher.finish()
}

/// A picture decoded and written again as PNG, for a system that has it in another format. Bounded while it decodes.
#[cfg(any(windows, target_os = "macos"))]
fn to_png(mut decoder: impl image::ImageDecoder) -> Option<Vec<u8>> {
    let (width, height) = decoder.dimensions();
    if u64::from(width) * u64::from(height) > MAX_PIXELS {
        return None;
    }
    decoder.set_limits(limits()).ok()?;
    let picture = image::DynamicImage::from_decoder(decoder).ok()?;
    let mut png = std::io::Cursor::new(Vec::new());
    picture.write_to(&mut png, image::ImageFormat::Png).ok()?;
    Some(png.into_inner()).filter(|png| png.len() <= MAX_PICTURE)
}

#[cfg(any(windows, target_os = "macos"))]
fn limits() -> image::Limits {
    let mut limits = image::Limits::default();
    limits.max_alloc = Some(MAX_PIXELS * 8);
    limits
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A PNG by its shape alone: nothing here looks at pixels, so the data is filler and the checksums are zero.
    pub(crate) fn png(width: u32, height: u32, filler: &[u8]) -> Vec<u8> {
        let mut bytes = b"\x89PNG\r\n\x1a\n".to_vec();
        let mut header = Vec::new();
        header.extend(width.to_be_bytes());
        header.extend(height.to_be_bytes());
        header.extend([8, 6, 0, 0, 0]);
        for (kind, data) in [
            (b"IHDR", header.as_slice()),
            (b"IDAT", filler),
            (b"IEND", &[]),
        ] {
            bytes.extend(u32::try_from(data.len()).unwrap().to_be_bytes());
            bytes.extend(kind);
            bytes.extend(data);
            bytes.extend([0; 4]);
        }
        bytes
    }

    #[test]
    fn a_picture_is_exactly_one_bounded_png() {
        let good = png(4, 3, b"pixels");
        assert!(is_png(&good));
        for cut in 0..good.len() {
            assert!(!is_png(&good[..cut]), "cut at {cut}");
        }
        let mut padded = good.clone();
        padded.extend([0; 5]);
        assert!(!is_png(&padded));
        assert_eq!(
            png_length(&padded),
            Some(good.len()),
            "a system pads what it holds"
        );
        assert!(!is_png(&png(0, 3, b"")));
        assert!(is_png(&png(8192, 6144, b"")));
        assert!(!is_png(&png(8193, 6144, b"")));
        assert!(!is_png(&png(u32::MAX, u32::MAX, b"")));
        let mut endless = good;
        endless[8 + 25..8 + 29].copy_from_slice(&u32::MAX.to_be_bytes());
        assert!(!is_png(&endless), "a part that says it is longer than all");
        assert!(!is_png(b"\xff\xd8\xff\xe0 a photograph in another format"));
    }
}
