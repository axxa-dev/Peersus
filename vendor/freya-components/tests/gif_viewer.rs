use std::time::Duration;

use freya::prelude::*;
use freya_core::elements::image::ImageElement;
use freya_engine::prelude::{
    SkColor,
    SkImage,
};
use freya_testing::prelude::*;

#[test]
fn gif_viewer_plays_and_reuses_decoded_frames() {
    fn viewer(source_id: &'static str) -> GifViewer {
        GifViewer::new((
            source_id,
            include_bytes!("../../../examples/frog_typing.gif"),
        ))
        .a11y_alt(source_id)
        .width(Size::px(100.))
        .height(Size::px(100.))
    }

    fn app() -> impl IntoElement {
        let mut show_second = use_state(|| false);
        let mut first_source = use_state(|| "Typing frog");

        let on_show_second = move |_: Event<PressEventData>| show_second.set(true);
        let on_switch_first = move |_: Event<PressEventData>| first_source.set("New GIF source");

        rect()
            .child(Button::new().on_press(on_show_second).child("Show second"))
            .child(
                Button::new()
                    .on_press(on_switch_first)
                    .child("Switch first"),
            )
            .child(viewer(*first_source.read()).key("first"))
            .maybe(*show_second.read(), |element| {
                element.child(viewer("Typing frog").key("second"))
            })
    }

    let mut test = launch_test(app);
    let image = find::role_and_name(AccessibilityRole::Image, "Typing frog");
    test.wait_until(Duration::from_secs(6), |test| {
        test.query(&image).find().is_some()
    });

    let frame = test.query(&image).get().downcast::<ImageElement>().unwrap();
    test.wait_until(Duration::from_secs(6), |test| {
        test.query(&image)
            .get()
            .downcast::<ImageElement>()
            .is_some_and(|next| next.image_handle != frame.image_handle)
    });

    test.click(&find::text("Show second"));
    assert_eq!(test.query(&image).all().len(), 2);

    test.click(&find::text("Switch first"));
    let new_image = find::role_and_name(AccessibilityRole::Image, "New GIF source");
    test.wait_until(Duration::from_secs(6), |test| {
        test.query(&new_image).find().is_some()
    });
    assert_eq!(test.query(&image).all().len(), 1);
}

#[test]
fn gif_viewer_preserves_aspect_ratio_unless_stretching_is_requested() {
    fn app() -> impl IntoElement {
        let source = use_hook(|| {
            let mut bytes = Vec::new();
            gif::Encoder::new(&mut bytes, 2, 1, &[255, 0, 0, 0, 0, 0])
                .unwrap()
                .write_frame(&gif::Frame::from_indexed_pixels(2, 1, vec![0, 0], None))
                .unwrap();
            GifSource::from(("red-gif", bytes::Bytes::from(bytes)))
        });

        let viewer = || {
            GifViewer::new(source.clone())
                .a11y_alt("Red rectangle")
                .width(Size::px(80.))
                .height(Size::px(80.))
        };

        rect()
            .horizontal()
            .child(viewer())
            .child(viewer().aspect_ratio(AspectRatio::None))
    }

    let mut test = launch_test(app);
    let image = find::role_and_name(AccessibilityRole::Image, "Red rectangle");
    test.wait_until(Duration::from_secs(6), |test| {
        test.query(&image).all().len() == 2
    });

    let snapshot = SkImage::from_encoded(test.render())
        .and_then(|image| image.make_raster_image(None, None))
        .unwrap();
    let pixels = snapshot.peek_pixels().unwrap();
    assert_eq!(pixels.get_color((40, 20)), SkColor::RED);
    assert_eq!(pixels.get_color((40, 60)), SkColor::WHITE);
    assert_eq!(pixels.get_color((120, 60)), SkColor::RED);
}
