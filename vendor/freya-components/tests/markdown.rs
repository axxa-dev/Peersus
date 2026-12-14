use std::collections::HashMap;

use freya::prelude::*;
use freya_core::elements::{
    label::LabelElement,
    paragraph::ParagraphElement,
};
use freya_testing::prelude::*;

#[test]
fn drag_selects_styled_text_across_an_inline_element() {
    let mut test = launch_test(|| {
        MarkdownViewer::new("This is **bold** <badge/> text.")
            .inline_element(|html: String| html.starts_with("<badge").then(|| "New"))
    });
    test.set_fonts(HashMap::from([(
        "NotoSans",
        include_bytes!("../../freya-edit/tests/NotoSans-Regular.ttf").as_slice(),
    )]));
    test.set_default_fonts(&["NotoSans".into()]);
    test.sync_and_update();

    test.query(&find::text("New")).get();

    let node = test.query(&find::text_includes("This is bold")).get();
    let area = node.layout().area;
    let drag_start = (f64::from(area.min_x()) + 1., node.center().y);
    let drag_end = (f64::from(area.max_x()) + 1., drag_start.1);
    test.press_at(drag_start);
    test.sync_and_update();
    test.move_cursor_to(drag_end);
    test.release_at(drag_end);

    let paragraph = node.downcast::<ParagraphElement>().unwrap();
    assert_eq!(
        paragraph.highlights,
        [(0, "This is bold   text.".len())],
        "selection after dragging from {drag_start:?} to {drag_end:?} in {area:?}"
    );
}

#[test]
fn unknown_inline_element_falls_back_to_raw_text() {
    let mut test = launch_test(|| MarkdownViewer::new("Before <unknown/> after"));
    test.sync_and_update();

    test.query(&find::text("Before <unknown/> after")).get();
}

#[test]
fn theme_font_sizes_applied() {
    let mut test = launch_test(|| {
        MarkdownViewer::new(
            "# H1\n\n## H2\n\nThis is **bold** and *italic* text.\n\n```rust\nlet x = 1;\n```\n\n- Item 1\n\n|H|C|\n|--|--|\n|Cell|Data|",
        )
        .heading_h1(40.)
        .heading_h2(36.)
        .paragraph_size(18.)
        .code_font_size(13.)
        .table_font_size(12.)
    });
    test.sync_and_update();

    for (selector, expected_size) in [
        (find::text("H1"), 40.),
        (find::text("H2"), 36.),
        (find::text("This is bold and italic text."), 18.),
        (find::text_includes("let x = 1;"), 13.),
        (find::text("H"), 12.),
    ] {
        let node = test.query(&selector).get();
        let paragraph = node.downcast::<ParagraphElement>().unwrap();
        assert_eq!(
            paragraph.text_style_data.font_size.map(f32::from),
            Some(expected_size),
            "font size for {:?}",
            node.text()
        );
    }

    let bullet = test
        .query(&find::text("•"))
        .get()
        .downcast::<LabelElement>()
        .unwrap();
    assert_eq!(bullet.text_style_data.font_size.map(f32::from), Some(18.));
}
