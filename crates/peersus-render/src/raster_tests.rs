use super::{DisplayList, KEPT_LINE_BYTES, RenderError, Renderer, dl};
use std::{
    cell::Cell,
    time::{Duration, Instant},
};

fn begin(w: u32, h: u32, scale: u32) -> Vec<u8> {
    let mut out = b"PSD1\x01\x03map".to_vec();
    out.extend(1i32.to_le_bytes()); // canvas data handle
    out.extend(1u64.to_le_bytes()); // seq
    out.extend(7u64.to_le_bytes()); // settled
    for n in [w, h, scale] {
        out.extend(n.to_le_bytes());
    }
    let mut palette = [0; dl::PALETTE_BYTES];
    palette[24..28].copy_from_slice(&[40, 90, 220, 255]); // accent
    out.extend(palette);
    out
}

fn floats(out: &mut Vec<u8>, values: &[f32]) {
    for f in values {
        out.extend(f.to_le_bytes());
    }
}

fn path(out: &mut Vec<u8>, stroke: bool, color: &[u8], opacity: u8) {
    out.extend([dl::PATH, u8::from(stroke)]);
    out.extend(color);
    floats(out, &[2.]);
    out.extend([1, 1, opacity]); // round cap/join
    out.extend(5u16.to_le_bytes());
    for (verb, point) in [(0, [1., 1.]), (1, [9., 1.]), (1, [9., 8.]), (1, [1., 8.])] {
        out.push(verb);
        floats(out, &point);
    }
    out.push(4); // close
}

// A line in the accent colour, starting at `at`.
fn line(out: &mut Vec<u8>, text: &str, size: f32, at: [f32; 2]) {
    out.push(dl::TEXT);
    floats(out, &[size]);
    out.push(8);
    floats(out, &at);
    out.push(0);
    out.extend(u16::try_from(text.len()).unwrap().to_le_bytes());
    out.extend(text.as_bytes());
}

fn pixel(rgba: &[u8], width: usize, x: usize, y: usize) -> &[u8] {
    let i = (y * width + x) * 4;
    &rgba[i..i + 4]
}

#[test]
fn fill_clip_and_affine_transform_render_premultiplied_rgba() {
    let mut out = begin(32, 24, 2000);
    out.extend([dl::CLEAR, 1]); // transparent
    out.push(dl::CLIP_PUSH);
    floats(&mut out, &[0., 0., 10., 10.]);
    out.push(dl::TRANSFORM_PUSH);
    floats(&mut out, &[1., 0., 0., 1., 4., 0.]);
    path(&mut out, false, &[0, 200, 20, 10, 255], 128);
    out.extend([dl::TRANSFORM_POP, dl::CLIP_POP, dl::END]);
    let list = DisplayList::parse(&out).unwrap();
    assert_eq!(list.header().settled, 7);
    let mut renderer = Renderer::default();
    let bytes = render_fixture(&mut renderer, list).unwrap();
    assert_eq!(pixel(bytes, 32, 12, 8), [100, 10, 5, 128]);
    assert_eq!(pixel(bytes, 32, 21, 8), [0, 0, 0, 0]); // outside clip
    assert_eq!(pixel(bytes, 32, 6, 8), [0, 0, 0, 0]); // before translated start

    let mut empty = begin(32, 24, 1000);
    empty.push(dl::END);
    let bytes = render_fixture(&mut renderer, DisplayList::parse(&empty).unwrap()).unwrap();
    assert!(
        bytes.iter().all(|&v| v == 0),
        "reused buffers start transparent"
    );
}

#[test]
fn release_returns_the_raster_buffer_and_the_next_frame_still_renders() {
    let mut renderer = Renderer::default();
    let mut frame = begin(32, 24, 1000);
    path(&mut frame, false, &[0, 200, 20, 10, 255], 128);
    frame.push(dl::END);
    render_fixture(&mut renderer, DisplayList::parse(&frame).unwrap()).unwrap();
    assert!(renderer.pixels.capacity() >= 32 * 24 * 4);

    renderer.release();
    assert_eq!(renderer.pixels.capacity(), 0);
    assert!(renderer.text.is_none());

    let bytes = render_fixture(&mut renderer, DisplayList::parse(&frame).unwrap()).unwrap();
    assert_eq!(bytes.len(), 32 * 24 * 4);
}

#[test]
fn draws_strokes_theme_text_and_an_inline_image() {
    let mut out = begin(96, 32, 1000);
    path(&mut out, true, &[8], 255); // theme accent
    out.push(dl::TEXT);
    floats(&mut out, &[18.]);
    out.push(8); // accent
    floats(&mut out, &[54., 23.]);
    out.push(1); // centered
    let text = b"Peersus";
    out.extend(u16::try_from(text.len()).unwrap().to_le_bytes());
    out.extend(text);
    out.push(dl::IMAGE_DATA);
    out.extend(7u32.to_le_bytes());
    out.extend(1u16.to_le_bytes());
    out.extend(1u16.to_le_bytes());
    out.extend([0, 240, 0, 255]);
    out.push(dl::IMAGE);
    out.extend(7u32.to_le_bytes());
    floats(&mut out, &[9., 14., 4., 4.]);
    out.push(dl::END);
    let mut renderer = Renderer::default();
    let bytes = render_fixture(&mut renderer, DisplayList::parse(&out).unwrap()).unwrap();
    assert_eq!(pixel(bytes, 96, 4, 1), [40, 90, 220, 255]);
    assert_eq!(pixel(bytes, 96, 4, 4), [0, 0, 0, 0]);
    assert_eq!(pixel(bytes, 96, 10, 16), [0, 240, 0, 255]);
    assert!((18..90).any(|x| (5..24).any(|y| pixel(bytes, 96, x, y)[3] > 127)));
    assert_eq!(pixel(bytes, 96, 2, 28), [0, 0, 0, 0]);
}

fn render_fixture<'a>(
    renderer: &'a mut Renderer,
    list: DisplayList<'_>,
) -> Result<&'a [u8], RenderError> {
    renderer.render_at(list, Instant::now())
}

fn render(bytes: &[u8]) -> Result<(), RenderError> {
    render_fixture(&mut Renderer::default(), DisplayList::parse(bytes)?)?;
    Ok(())
}

#[test]
fn refuses_incomplete_commands_unmatched_stacks_and_nonfinite_coordinates() {
    let mut valid = begin(8, 8, 1000);
    path(&mut valid, false, &[1], 255);
    valid.push(dl::END);
    for cut in 0..valid.len() {
        assert!(
            render(&valid[..cut]).is_err(),
            "sat through an incomplete list at {cut}"
        );
    }
    let invalid = |suffix: &[u8]| {
        let mut invalid = begin(8, 8, 1000);
        invalid.extend(suffix);
        assert!(
            render(&invalid).is_err(),
            "accepted an invalid command sequence"
        );
    };
    invalid(&[dl::CLIP_POP, dl::END]);
    invalid(&[dl::END, dl::END]);
    invalid(&[dl::IMAGE, 1, 0, 0, 0]);
    invalid(&[dl::TEXT, 0, 0, 0, 0]);
    invalid(&[100, dl::END]);
    for number in [f32::NAN, f32::INFINITY, 1e20] {
        let mut bad = vec![dl::TRANSFORM_PUSH];
        floats(&mut bad, &[1., 0., 0., 1., number, 0.]);
        bad.extend([dl::TRANSFORM_POP, dl::END]);
        invalid(&bad);
    }
}

#[test]
fn refuses_byte_dimension_operation_and_stack_limits() {
    assert!(matches!(
        DisplayList::parse(&vec![0; dl::MAX_DISPLAY_LIST_BYTES + 1]),
        Err(RenderError::Limit)
    ));
    assert!(DisplayList::parse(&begin(4096, 2049, 1000)).is_err());
    assert!(DisplayList::parse(&begin(8, 8, 0)).is_err());
    let mut out = begin(1, 1, 1000);
    for _ in 0..=dl::MAX_COMMANDS {
        out.extend([dl::CLEAR, 1]);
    }
    out.push(dl::END);
    assert!(matches!(render(&out), Err(RenderError::Limit)));

    let mut out = begin(1, 1, 1000);
    for _ in 0..=dl::MAX_STACK_DEPTH {
        out.push(dl::CLIP_PUSH);
        floats(&mut out, &[0., 0., 1., 1.]);
    }
    assert!(matches!(render(&out), Err(RenderError::Limit)));
}

#[test]
fn uses_system_fallback_when_quicksand_lacks_glyphs() {
    let system = xen_fonts::Fonts::system().into_fallback();
    if ['北', '京'].into_iter().any(|ch| {
        // A walk that is not finished yet is asked again; it ends with a face or with none.
        std::iter::repeat_with(|| system(ch))
            .find_map(|answer| match answer {
                std::task::Poll::Ready(face) => Some(face.is_none()),
                std::task::Poll::Pending => None,
            })
            .unwrap_or(true)
    }) {
        return; // An OS image without a CJK font cannot exercise its fallback.
    }

    let list = |text: &str| {
        let mut out = begin(32, 32, 1000);
        line(&mut out, text, 22., [3., 25.]);
        out.push(dl::END);
        out
    };
    let mut renderer = Renderer::default();
    let north = render_fixture(&mut renderer, DisplayList::parse(&list("北")).unwrap())
        .unwrap()
        .to_vec();
    let capital = render_fixture(&mut renderer, DisplayList::parse(&list("京")).unwrap()).unwrap();
    assert_ne!(
        north, capital,
        "different characters must not both render the missing-glyph box"
    );
    assert!(capital.as_chunks::<4>().0.iter().any(|rgba| rgba[3] == 255));
}

#[test]
fn a_valid_frame_expires_at_the_render_deadline() {
    let mut bytes = begin(1, 1, 1000);
    bytes.extend([dl::CLEAR, 1, dl::END]);
    let list = DisplayList::parse(&bytes).unwrap();
    let budget = Duration::from_millis(dl::MAX_RENDER_MILLIS);
    let started = Instant::now();
    for elapsed in [budget - Duration::from_nanos(1), budget] {
        let first_check = Cell::new(started);
        let mut renderer = Renderer::default();
        let result = renderer.render_with_clock(list, || first_check.replace(started + elapsed));
        if elapsed < budget {
            assert_eq!(result.unwrap(), &[0; 4]);
        } else {
            assert_eq!(result, Err(RenderError::Limit));
        }
    }
}

#[test]
fn a_line_that_stands_is_kept_as_drawn_and_one_left_out_is_dropped() {
    let frame = |text: &str, stretch: f32| {
        let mut out = begin(96, 48, 1500);
        out.push(dl::TRANSFORM_PUSH);
        floats(&mut out, &[1., 0., 0., stretch, 0., 0.]);
        line(&mut out, text, 18., [4., 20.]);
        out.extend([dl::TRANSFORM_POP, dl::END]);
        out
    };
    let mut renderer = Renderer::default();
    let mut draw = |bytes: &[u8]| {
        render_fixture(&mut renderer, DisplayList::parse(bytes).unwrap())
            .unwrap()
            .to_vec()
    };
    let first = draw(&frame("Peersus", 1.));
    assert!(first.as_chunks::<4>().0.iter().any(|rgba| rgba[3] == 255));
    assert_eq!(
        draw(&frame("Peersus", 1.)),
        first,
        "drawn from what was kept"
    );
    // A map stretched by a hair is filled, not kept: the same picture to within what the edges can tell.
    let filled = draw(&frame("Peersus", 1.0001));
    let apart = first.iter().zip(&filled).map(|(a, b)| a.abs_diff(*b)).max();
    assert!(
        apart <= Some(24),
        "the kept line differs by {apart:?} levels"
    );

    let kept = |renderer: &Renderer| {
        let text = renderer.text.as_ref().unwrap();
        let lines: Vec<_> = text
            .lines
            .values()
            .map(|line| line.text.to_string())
            .collect();
        (lines, text.bytes)
    };
    assert_eq!(
        kept(&renderer).0,
        [""; 0],
        "the filled frame left the line out"
    );
    render_fixture(
        &mut renderer,
        DisplayList::parse(&frame("Peersus", 1.)).unwrap(),
    )
    .unwrap();
    render_fixture(
        &mut renderer,
        DisplayList::parse(&frame("Xen", 1.)).unwrap(),
    )
    .unwrap();
    let (lines, bytes) = kept(&renderer);
    assert_eq!(lines, ["Xen"]);
    assert!(bytes > 3 && bytes < 96 * 48);
}

#[test]
fn lines_past_the_budget_are_drawn_and_not_kept() {
    let names: Vec<String> = (0..24).map(|n| format!("Peersus {n}")).collect();
    let mut out = begin(64, 64, 1000);
    for name in &names {
        out.extend([dl::CLEAR, 1]); // transparent: the frame ends showing the last line alone
        line(&mut out, name, 120., [2., 60.]);
    }
    out.push(dl::END);
    let mut renderer = Renderer::default();
    let crowded = render_fixture(&mut renderer, DisplayList::parse(&out).unwrap())
        .unwrap()
        .to_vec();
    let text = renderer.text.as_ref().unwrap();
    assert!(
        (1..names.len()).contains(&text.lines.len()),
        "{}",
        text.lines.len()
    );
    assert!(text.bytes <= KEPT_LINE_BYTES);
    assert_eq!(
        text.bytes,
        text.lines.values().map(super::Line::bytes).sum::<usize>()
    );

    assert!(text.lines.values().all(|line| *line.text != *names[23]));

    // The last line was past the budget: it is the same line a renderer that keeps it draws.
    let mut last = begin(64, 64, 1000);
    line(&mut last, &names[23], 120., [2., 60.]);
    last.push(dl::END);
    let alone = render_fixture(&mut Renderer::default(), DisplayList::parse(&last).unwrap())
        .unwrap()
        .to_vec();
    assert!(alone.as_chunks::<4>().0.iter().any(|rgba| rgba[3] == 255));
    assert_eq!(crowded, alone);
}
