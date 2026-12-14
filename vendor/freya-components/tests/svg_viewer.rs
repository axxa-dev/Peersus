use freya::{
    elements::image::ImageElement,
    prelude::*,
};
use freya_testing::prelude::*;

#[test]
pub fn svg_viewer_rasterizes_and_renders() {
    fn app() -> impl IntoElement {
        SvgViewer::new(("ferris", include_bytes!("../../../examples/ferris.svg")))
            .width(Size::px(100.))
            .height(Size::px(100.))
            .async_rasterization(true)
    }

    let mut test = launch_test(app);
    test.sync_and_update();
    test.poll(
        std::time::Duration::from_millis(1),
        std::time::Duration::from_millis(120),
    );
    test.sync_and_update();

    assert!(
        test.query(&find::element_type::<ImageElement>())
            .first()
            .is_some(),
        "SVG should be rasterized into an image element"
    );
}

#[test]
pub fn svg_viewer_rasterizes_synchronously_by_default() {
    fn app() -> impl IntoElement {
        SvgViewer::new(("ferris", include_bytes!("../../../examples/ferris.svg")))
            .width(Size::px(100.))
            .height(Size::px(100.))
    }

    let mut test = launch_test(app);
    test.sync_and_update();

    assert!(
        test.query(&find::element_type::<ImageElement>())
            .first()
            .is_some(),
        "SVG without an explicit color should rasterize on the first pass"
    );
}

#[test]
pub fn svg_viewer_pixel_size_and_color_cache_on_first_render() {
    fn app() -> impl IntoElement {
        SvgViewer::new(("ferris", include_bytes!("../../../examples/ferris.svg")))
            .width(Size::px(100.))
            .height(Size::px(100.))
            .color(Color::BLACK)
    }

    let mut test = launch_test(app);
    test.sync_and_update();

    // With a known pixel size and an explicit color there is nothing to wait for,
    // so the asset must be Cached and rendered as an image in the very first pass.
    assert!(
        test.query(&find::element_type::<ImageElement>())
            .first()
            .is_some(),
        "SVG should go straight into the cached state, without polling or a second update"
    );
}

#[test]
pub fn svg_viewer_rasterizes_at_visible_size() {
    fn app() -> impl IntoElement {
        SvgViewer::new(("ferris", include_bytes!("../../../examples/ferris.svg")))
            .width(Size::px(100.))
            .height(Size::px(100.))
            .margin((0., 0., 0., 20.))
    }

    let mut test = launch_test(app);
    test.sync_and_update();
    test.sync_and_update();

    let dimensions = test
        .query(&find::element_type::<ImageElement>())
        .first()
        .and_then(|node| node.downcast::<ImageElement>())
        .map(|element| element.image_handle.image.dimensions());
    // The raster must match the element's visible size, margins excluded.
    assert_eq!(dimensions.map(|d| (d.width, d.height)), Some((100, 100)));
}

#[test]
pub fn svg_viewer_custom_error_renderer() {
    fn app() -> impl IntoElement {
        SvgViewer::new(std::path::PathBuf::from("/non/existent.svg"))
            .width(Size::px(100.))
            .height(Size::px(100.))
            .error_renderer(ElementCallback::new(|error| {
                label().text(format!("svg-error: {error}"))
            }))
    }

    let mut test = launch_test(app);
    test.sync_and_update();
    test.sync_and_update();

    let error_label = test
        .query(&find::text_matching(|text| text.starts_with("svg-error:")))
        .find();
    assert!(
        error_label.is_some(),
        "custom error renderer should run when the SVG fails to load"
    );
}
