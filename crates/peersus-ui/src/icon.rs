//! The transparent in-app brand mark. The operating system's launcher uses separate plated artwork.
use freya::{elements::image::ImageHandle, engine::prelude::AlphaType, prelude::*};

/// The mark for a dark or light surface, without the launcher plate.
const PNG: &[u8] = include_bytes!("../../../assets/icon/peersus-transparent-dark-preview.png");
const PNG_LIGHT: &[u8] =
    include_bytes!("../../../assets/icon/peersus-transparent-light-preview.png");

/// Decode the icon into straight RGBA, with its side in pixels.
#[cfg(test)]
fn decode() -> Option<(u32, Vec<u8>)> {
    let picture = image::load_from_memory_with_format(PNG, image::ImageFormat::Png).ok()?;
    let rgba = picture.to_rgba8();
    Some((rgba.width(), rgba.into_raw()))
}

/// The icon as straight RGBA, `side` pixels square, reduced with a filter that keeps its edges
/// (a picture of 512 pixels brought to a few dozen would otherwise be a smear). `None` for a
/// size of nothing or if the icon cannot be decoded.
pub fn scaled(side: u32) -> Option<Vec<u8>> {
    if side == 0 {
        return None;
    }
    let picture = image::load_from_memory_with_format(PNG, image::ImageFormat::Png).ok()?;
    let reduced = image::imageops::resize(
        &picture.to_rgba8(),
        side,
        side,
        image::imageops::FilterType::Lanczos3,
    );
    Some(reduced.into_raw())
}

/// Whether the mark for a light ground is the one to draw on a header of the colour `ground`: the mark is dark on a light ground,
/// as it is light on a dark one.
pub fn for_light(ground: (u8, u8, u8)) -> bool {
    let luminance =
        0.299 * f32::from(ground.0) + 0.587 * f32::from(ground.1) + 0.114 * f32::from(ground.2);
    luminance > 140.
}

/// The side, in pixels, the mark is kept at once decoded: the largest it is drawn (78 px on the practice's welcome) on a screen of up
/// to three pixels a point. The file is 512 pixels a side; kept whole, every place that drew the mark held a mebibyte of it.
const KEPT_SIDE: u32 = 256;

thread_local! {
    /// The mark decoded for a dark ground and for a light one: once for the window, whoever draws it.
    static PICTURES: std::cell::RefCell<[Option<ImageHandle>; 2]> =
        const { std::cell::RefCell::new([None, None]) };
}

/// The icon for a light ground or a dark one, or `None` if the file cannot be decoded. Decoded once, at [`KEPT_SIDE`], and shared:
/// whoever draws the mark at a size that changes keeps this and asks [`drawn`] for each size.
pub fn picture(for_light: bool) -> Option<ImageHandle> {
    PICTURES.with(|kept| {
        let slot = &mut kept.borrow_mut()[usize::from(for_light)];
        if slot.is_none() {
            *slot = decoded(for_light);
        }
        slot.clone()
    })
}

fn decoded(for_light: bool) -> Option<ImageHandle> {
    let bytes = if for_light { PNG_LIGHT } else { PNG };
    let picture = image::load_from_memory_with_format(bytes, image::ImageFormat::Png)
        .ok()?
        .into_rgba8();
    // Halved with a filter that never rings: what is transparent around the mark stays transparent (a sharper filter left a faint
    // halo where the launcher's plate is cut away).
    let picture = if picture.width() > KEPT_SIDE || picture.height() > KEPT_SIDE {
        image::imageops::resize(
            &picture,
            KEPT_SIDE,
            KEPT_SIDE,
            image::imageops::FilterType::Triangle,
        )
    } else {
        picture
    };
    let side = picture.width();
    // The picture has transparent corners, so its colours are not premultiplied by the decoder.
    ImageHandle::from_rgba(
        side,
        side,
        Bytes::from(picture.into_raw()),
        AlphaType::Unpremul,
    )
}

/// A decoded icon as an element `size` pixels square.
pub fn drawn(picture: ImageHandle, size: f32) -> Element {
    image(picture)
        .sampling_mode(SamplingMode::Trilinear)
        .width(Size::px(size))
        .height(Size::px(size))
        .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_shipped_icon_decodes_to_a_square_with_four_bytes_per_pixel() {
        let (side, rgba) = decode().expect("the icon must decode");
        assert!(side > 0);
        assert_eq!(rgba.len() as u32, side * side * 4);
    }

    #[test]
    fn the_icon_has_transparent_corners() {
        // The brand mark is drawn over the surrounding UI, not over its own background.
        let (_, rgba) = decode().unwrap();
        assert_eq!(rgba[3], 0);
    }

    #[test]
    fn the_header_mark_leaves_the_plate_area_transparent_in_both_themes() {
        for for_light in [false, true] {
            let mark = picture(for_light).expect("the header mark must decode");
            let width = mark.image.width() as usize;
            let height = mark.image.height() as usize;
            // A band of the row through the middle inside the launcher plate but outside the brand mark, which begins at about
            // an eighth of the width. The plate is opaque; the artwork itself is clear there but for a faint soft edge (alpha
            // under 40 in the file, a row below the middle), which a picture kept at half the file's size blends in.
            for x in width / 32..width / 10 {
                let alpha = mark.bytes[(height / 2 * width + x) * 4 + 3];
                assert!(
                    alpha < 48,
                    "launcher plate leaked into the header at {x}: {alpha}"
                );
            }
            assert!(mark.bytes.chunks_exact(4).any(|pixel| pixel[3] == 255));
        }
    }

    #[test]
    fn the_mark_is_decoded_once_for_each_ground_and_kept_no_larger_than_it_is_drawn() {
        let light = picture(true).expect("the mark must decode");
        assert!(
            light == picture(true).expect("the mark must decode"),
            "a second place that draws the mark decoded it again"
        );
        assert!(light != picture(false).expect("the mark must decode"));
        assert!(
            light.image.width() as u32 <= KEPT_SIDE && light.image.height() as u32 <= KEPT_SIDE
        );
    }

    #[test]
    fn the_icon_scaled_down_has_exactly_the_size_asked_for() {
        for side in [21u32, 24, 48] {
            let rgba = scaled(side).expect("the icon must scale");
            assert_eq!(rgba.len() as u32, side * side * 4);
        }
    }

    #[test]
    fn the_icon_scaled_down_keeps_its_transparent_corners_and_its_colour() {
        let side = 21u32;
        let rgba = scaled(side).unwrap();
        let alpha = |x: u32, y: u32| rgba[((y * side + x) * 4 + 3) as usize];
        assert_eq!(alpha(0, 0), 0, "the corner must stay see-through");
        assert!(alpha(side / 2, side / 2) > 200, "the middle must be opaque");
        // And it is not blank: somewhere there is a pixel that is neither black nor white.
        assert!(
            rgba.chunks(4).any(|p| p[3] > 200 && p[0] != p[1]),
            "no colour left"
        );
    }

    #[test]
    fn asking_for_no_size_gives_nothing() {
        assert_eq!(scaled(0), None);
    }
}
