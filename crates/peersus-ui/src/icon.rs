//! The sign of the application, see-through around itself: one drawing for every ground, the same the launchers show.

/// The sign at 512 pixels a side, drawn from `assets/icon/peersus-mark.svg`.
const PNG: &[u8] = include_bytes!("../../../assets/icon/peersus-mark.png");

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

/// The side, in pixels, the mark is kept at once decoded: the largest it is drawn (78 px on the practice's welcome) on a screen of up
/// to three pixels a point. The file is 512 pixels a side; kept whole, every place that drew the mark held a mebibyte of it.
const KEPT_SIDE: u32 = 256;

/// The mark's pixels, straight alpha, as a square of the returned side: what the window draws.
pub(crate) fn mark_pixels() -> Option<(u32, Vec<u8>)> {
    let picture = image::load_from_memory_with_format(PNG, image::ImageFormat::Png)
        .ok()?
        .into_rgba8();
    // Halved with a filter that never rings: what is transparent around the mark stays transparent.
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
    Some((picture.width(), picture.into_raw()))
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
    fn nothing_is_drawn_behind_the_letter_nor_in_the_open_eye() {
        let (side, mark) = mark_pixels().expect("the header mark must decode");
        let at = |x: u32, y: u32| mark[(((y * side + x) * 4) + 3) as usize];
        // Beside the stem, under the bowl and in both corners of the eye.
        let part = side / 64;
        for (x, y) in [
            (4, 32),
            (4, 60),
            (32, 52),
            (60, 52),
            (60, 60),
            (22, 21),
            (51, 21),
        ] {
            assert_eq!(at(x * part, y * part), 0, "at {x}, {y}");
        }
        // The stem and the seal in the eye are whole.
        assert_eq!(at(12 * part, 45 * part), 255);
        assert_eq!(at(36 * part, 21 * part), 255);
    }

    #[test]
    fn the_decoded_mark_is_bounded() {
        let (side, rgba) = mark_pixels().expect("the mark must decode");
        assert!(side <= KEPT_SIDE);
        assert_eq!(rgba.len(), (side * side * 4) as usize);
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
        // The point of the letter's flag lies close to the corner: no more than its faintest edge.
        assert!(alpha(0, 0) < 6, "the corner must stay see-through");
        assert_eq!(alpha(side - 1, side - 1), 0);
        assert!(alpha(12, 7) > 200, "the seal in the eye must be whole");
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
