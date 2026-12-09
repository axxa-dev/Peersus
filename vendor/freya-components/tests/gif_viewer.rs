use freya::prelude::*;
use freya_components::gif_viewer::GifElement;
use freya_testing::prelude::*;

#[test]
pub fn gif_viewer_load_and_render() {
    fn gif_viewer_app() -> impl IntoElement {
        let source: GifSource = (
            "test-gif",
            include_bytes!("../../../examples/frog_typing.gif"),
        )
            .into();

        GifViewer::new(source)
            .width(Size::px(300.))
            .height(Size::px(300.))
    }

    let mut test = launch_test(gif_viewer_app);
    test.sync_and_update();

    // Initially should show a loading indicator (CircularLoader)
    let loader_rect = test
        .query(&find::predicate("centered rectangle", |_, element| {
            Rect::try_downcast(element)
                .is_some_and(|rect| rect.layout.main_alignment == Alignment::Center)
        }))
        .first();

    assert!(
        loader_rect.is_some(),
        "Should show loading indicator initially"
    );

    let gif = find::element_type::<GifElement>();
    test.wait_until(std::time::Duration::from_secs(6), |test| {
        test.query(&gif).find().is_some()
    });
}
