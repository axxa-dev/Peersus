use std::time::Duration;

use freya::prelude::OverflowedContent;
use freya_core::{
    elements::rect::RectElement,
    prelude::*,
};
use freya_testing::prelude::*;
use torin::size::Size;

#[test]
pub fn overflowed_content() {
    fn app() -> impl IntoElement {
        OverflowedContent::new()
            .duration(Duration::from_millis(50))
            .width(Size::px(50.))
            .child(label().text("123456789123456789"))
    }

    let mut test = launch_test(app);
    let rects = find::element_type::<RectElement>();

    assert!(test.query(&rects).first().is_some());

    test.poll(Duration::from_millis(1), Duration::from_millis(25));
    assert!(test.query(&rects).first().is_some());

    test.poll(Duration::from_millis(1), Duration::from_millis(50));
    assert!(test.query(&rects).first().is_some());
}

#[test]
pub fn overflowed_content_left_to_right() {
    fn app() -> impl IntoElement {
        OverflowedContent::new()
            .duration(Duration::from_millis(50))
            .width(Size::px(50.))
            .left_to_right()
            .child(label().text("123456789123456789"))
    }

    let mut test = launch_test(app);
    let rects = find::element_type::<RectElement>();

    assert!(test.query(&rects).first().is_some());

    test.poll(Duration::from_millis(1), Duration::from_millis(25));
    assert!(test.query(&rects).first().is_some());

    test.poll(Duration::from_millis(1), Duration::from_millis(50));
    assert!(test.query(&rects).first().is_some());
}

#[test]
pub fn overflowed_content_start_visible() {
    fn app() -> impl IntoElement {
        OverflowedContent::new()
            .duration(Duration::from_millis(50))
            .width(Size::px(50.))
            .start_visible()
            .child(label().text("123456789123456789"))
    }

    let mut test = launch_test(app);
    let rects = find::element_type::<RectElement>();

    assert!(test.query(&rects).first().is_some());

    test.poll(Duration::from_millis(1), Duration::from_millis(25));
    assert!(test.query(&rects).first().is_some());

    test.poll(Duration::from_millis(1), Duration::from_millis(50));
    assert!(test.query(&rects).first().is_some());
}
