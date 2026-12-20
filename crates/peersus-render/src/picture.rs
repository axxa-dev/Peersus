//! Decoding a picture inside an extension's helper process ([`peersus_api::pictures::DECODE_FUNCTION`]). The application never
//! runs this for an extension: a damaged or enormous picture costs only the process of the extension that asked.
use image::{
    DynamicImage, ImageDecoder, ImageFormat, ImageReader, RgbaImage, metadata::Orientation,
};
use peersus_api::pictures::{MAX_DECODE_EDGE, MAX_DECODE_INPUT, MAX_DECODE_PIXELS};
use std::io::Cursor;
use zune_jpeg::{
    JpegDecoder, JpegScale,
    zune_core::{bytestream::ZCursor, colorspace::ColorSpace, options::DecoderOptions},
};

/// Why a picture was not decoded.
#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum DecodeError {
    #[error("not a picture this decoder reads, or a damaged one")]
    Invalid,
    #[error("the picture or the request is past its bound")]
    TooLarge,
}

/// A decoded picture: `width * height * 4` bytes of unpremultiplied sRGB RGBA.
#[derive(Debug, PartialEq, Eq)]
pub struct Decoded {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

/// Decode `encoded` (PNG, JPEG, WebP, GIF's first frame or BMP), turn it upright as its EXIF orientation says, and make it no
/// larger than `max_edge` on its longest side, keeping its proportions; never enlarge it.
pub fn decode(encoded: &[u8], max_edge: u32) -> Result<Decoded, DecodeError> {
    if encoded.is_empty() {
        return Err(DecodeError::Invalid);
    }
    if encoded.len() > MAX_DECODE_INPUT || !(1..=MAX_DECODE_EDGE).contains(&max_edge) {
        return Err(DecodeError::TooLarge);
    }
    let upright = match image::guess_format(encoded).map_err(|_| DecodeError::Invalid)? {
        ImageFormat::Jpeg => jpeg(encoded, max_edge)?,
        format @ (ImageFormat::Png | ImageFormat::WebP | ImageFormat::Gif | ImageFormat::Bmp) => {
            whole(encoded, format)?
        }
        _ => return Err(DecodeError::Invalid),
    };
    let (width, height) = fit(upright.width(), upright.height(), max_edge);
    // A step down is an average of what each pixel covers rather than a sample of it.
    let small = if (width, height) == (upright.width(), upright.height()) {
        upright
    } else {
        upright.thumbnail_exact(width, height)
    };
    Ok(Decoded {
        width,
        height,
        rgba: small.into_rgba8().into_raw(),
    })
}

/// `Ok` when a picture of this many pixels may be decoded.
fn bounded(width: usize, height: usize) -> Result<(), DecodeError> {
    match (width as u64).checked_mul(height as u64) {
        Some(0) => Err(DecodeError::Invalid),
        Some(pixels) if pixels <= MAX_DECODE_PIXELS => Ok(()),
        _ => Err(DecodeError::TooLarge),
    }
}

/// A format that is decoded whole, turned upright.
fn whole(encoded: &[u8], format: ImageFormat) -> Result<DynamicImage, DecodeError> {
    let mut decoder = ImageReader::with_format(Cursor::new(encoded), format)
        .into_decoder()
        .map_err(|_| DecodeError::Invalid)?;
    let (width, height) = decoder.dimensions();
    bounded(width as usize, height as usize)?;
    let orientation = decoder.orientation().map_err(|_| DecodeError::Invalid)?;
    let mut picture = DynamicImage::from_decoder(decoder).map_err(|_| DecodeError::Invalid)?;
    picture.apply_orientation(orientation);
    Ok(picture)
}

/// A JPEG decodes smaller, by eighths, so a large photo never exists whole here: the smallest step that is still at least
/// `max_edge` on its longest side. A file that cannot be decoded smaller (a lossless one) is decoded whole.
fn jpeg(encoded: &[u8], max_edge: u32) -> Result<DynamicImage, DecodeError> {
    const STEPS: [JpegScale; 7] = [
        JpegScale::Eighth,
        JpegScale::Quarter,
        JpegScale::ThreeEighths,
        JpegScale::Half,
        JpegScale::FiveEighths,
        JpegScale::ThreeQuarters,
        JpegScale::SevenEighths,
    ];
    let options = DecoderOptions::default().jpeg_set_out_colorspace(ColorSpace::RGBA);
    let mut decoder = JpegDecoder::new_with_options(ZCursor::new(encoded), options);
    decoder.decode_headers().map_err(|_| DecodeError::Invalid)?;
    let full = decoder.dimensions().ok_or(DecodeError::Invalid)?;
    let smaller = STEPS.into_iter().find_map(|step| {
        let (width, height) = decoder.scaled_dimensions(step)?;
        (width.max(height) >= max_edge as usize).then_some((step, width, height))
    });
    let (width, height) = smaller.map_or(full, |(_, width, height)| (width, height));
    bounded(width, height)?;
    let mut rgba = vec![0; width * height * 4];
    match smaller {
        Some((step, ..)) => decoder.decode_scaled_into(step, &mut rgba),
        None => decoder.decode_into(&mut rgba),
    }
    .map_err(|_| DecodeError::Invalid)?;
    let orientation = decoder
        .exif()
        .and_then(|exif| Orientation::from_exif_chunk(exif));
    let picture = RgbaImage::from_raw(width as u32, height as u32, rgba);
    let mut picture = DynamicImage::ImageRgba8(picture.ok_or(DecodeError::Invalid)?);
    if let Some(orientation) = orientation {
        picture.apply_orientation(orientation);
    }
    Ok(picture)
}

/// `width` by `height` made no larger than `max_edge` on its longest side, proportions kept, never enlarged, never zero.
fn fit(width: u32, height: u32, max_edge: u32) -> (u32, u32) {
    let (width, height) = (u64::from(width.max(1)), u64::from(height.max(1)));
    let longest = width.max(height);
    let edge = u64::from(max_edge).min(longest);
    let side = |n: u64| ((n * edge + longest / 2) / longest).max(1) as u32;
    (side(width), side(height))
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{ImageEncoder, Rgb, RgbImage, codecs::jpeg::JpegEncoder, codecs::png::PngEncoder};

    /// A `width` by `height` picture, red on the left half and blue on the right, encoded as `format`. `orientation` is
    /// the EXIF value the file says it must be turned by; 1 is upright.
    fn encoded(width: u32, height: u32, format: ImageFormat, orientation: u8) -> Vec<u8> {
        let picture = RgbImage::from_fn(width, height, |x, _| {
            Rgb(if x < width / 2 {
                [255, 0, 0]
            } else {
                [0, 0, 255]
            })
        });
        // A TIFF header and one directory entry: tag 0x0112 (orientation), a short, one value.
        let mut exif = b"II*\0\x08\0\0\0\x01\0\x12\x01\x03\0\x01\0\0\0".to_vec();
        exif.extend([orientation, 0, 0, 0, 0, 0, 0, 0]);
        let mut out = Vec::new();
        let colour = image::ExtendedColorType::Rgb8;
        match format {
            ImageFormat::Png => {
                let mut encoder = PngEncoder::new(&mut out);
                encoder.set_exif_metadata(exif).unwrap();
                encoder.write_image(&picture, width, height, colour)
            }
            ImageFormat::Jpeg => {
                let mut encoder = JpegEncoder::new_with_quality(&mut out, 95);
                encoder.set_exif_metadata(exif).unwrap();
                encoder.write_image(&picture, width, height, colour)
            }
            other => panic!("no test encoder for {other:?}"),
        }
        .expect("the test picture encodes");
        out
    }

    #[test]
    fn a_photo_is_made_no_larger_than_the_edge_keeping_its_proportions_and_its_colours() {
        for format in [ImageFormat::Png, ImageFormat::Jpeg] {
            let picture = decode(&encoded(1200, 600, format, 1), 256).unwrap();
            assert_eq!((picture.width, picture.height), (256, 128), "{format:?}");
            assert_eq!(picture.rgba.len(), 256 * 128 * 4);
            let at = |x: usize, y: usize| &picture.rgba[(y * 256 + x) * 4..][..4];
            let (left, right) = (at(20, 64), at(236, 64));
            assert!(
                left[0] > 200 && left[2] < 60 && left[3] == 255,
                "{format:?} {left:?}"
            );
            assert!(right[2] > 200 && right[0] < 60, "{format:?} {right:?}");
        }
    }

    #[test]
    fn a_photo_taken_sideways_is_turned_upright_whichever_way_it_is_decoded() {
        // Orientation 6: the stored rows are the upright picture's columns, so red on the stored left is the upright top.
        for (format, width) in [
            (ImageFormat::Png, 64),
            (ImageFormat::Jpeg, 64),
            (ImageFormat::Jpeg, 1600), // decoded by eighths
        ] {
            let picture = decode(&encoded(width, width / 2, format, 6), 64).unwrap();
            assert_eq!((picture.width, picture.height), (32, 64), "{format:?}");
            let at = |x: usize, y: usize| &picture.rgba[(y * 32 + x) * 4..][..4];
            let (top, bottom) = (at(16, 8), at(16, 56));
            assert!(top[0] > 200 && top[2] < 60, "{format:?} {width} {top:?}");
            assert!(
                bottom[2] > 200 && bottom[0] < 60,
                "{format:?} {width} {bottom:?}"
            );
        }
    }

    #[test]
    fn a_large_photo_is_decoded_by_eighths_and_one_too_large_to_decode_whole_is_refused() {
        // 8000 by 8000 is past the bound as a whole picture and inside it at one eighth.
        let grey = image::GrayImage::from_pixel(8000, 8000, image::Luma([128]));
        let mut photo = Vec::new();
        JpegEncoder::new(&mut photo)
            .write_image(&grey, 8000, 8000, image::ExtendedColorType::L8)
            .unwrap();
        drop(grey);
        let picture = decode(&photo, 1000).unwrap();
        assert_eq!((picture.width, picture.height), (1000, 1000));
        assert!(
            picture.rgba[..4]
                .iter()
                .zip([128, 128, 128, 255])
                .all(|(a, b)| a.abs_diff(b) <= 2),
            "{:?}",
            &picture.rgba[..4]
        );
        // A bitmap is decoded whole. Its headers alone say how large it is: 14 bytes of file header, then 40 of
        // picture header with the width and the height.
        let mut bitmap = b"BM".to_vec();
        bitmap.extend([0; 8]);
        bitmap.extend(54u32.to_le_bytes());
        bitmap.extend(40u32.to_le_bytes());
        bitmap.extend(8000i32.to_le_bytes());
        bitmap.extend(8000i32.to_le_bytes());
        bitmap.extend([1, 0, 24, 0]); // one plane, 24 bits a pixel
        bitmap.extend([0; 24]);
        assert_eq!(decode(&bitmap, 1000), Err(DecodeError::TooLarge));
    }

    #[test]
    fn a_small_picture_is_never_enlarged() {
        let picture = decode(&encoded(40, 30, ImageFormat::Png, 1), 256).unwrap();
        assert_eq!((picture.width, picture.height), (40, 30));
    }

    #[test]
    fn what_is_not_a_picture_or_is_past_a_bound_is_refused_without_a_fault() {
        assert_eq!(decode(b"", 256), Err(DecodeError::Invalid));
        assert_eq!(
            decode(b"not a picture at all", 256),
            Err(DecodeError::Invalid)
        );
        let png = encoded(64, 64, ImageFormat::Png, 1);
        // Only the signature: refused. Half a picture is refused or shown as far as it goes, never a fault.
        assert_eq!(decode(&png[..12], 256), Err(DecodeError::Invalid));
        let _ = decode(&png[..png.len() / 2], 256);
        assert_eq!(decode(&png, 0), Err(DecodeError::TooLarge));
        assert_eq!(
            decode(&png, MAX_DECODE_EDGE + 1),
            Err(DecodeError::TooLarge)
        );
        assert_eq!(
            decode(&vec![0; MAX_DECODE_INPUT + 1], 256),
            Err(DecodeError::TooLarge)
        );
    }

    #[test]
    fn fitting_keeps_proportions_and_never_reaches_zero() {
        assert_eq!(fit(4000, 3000, 256), (256, 192));
        assert_eq!(fit(3000, 4000, 256), (192, 256));
        assert_eq!(fit(10_000, 1, 256), (256, 1));
        assert_eq!(fit(100, 50, 256), (100, 50));
    }
}
