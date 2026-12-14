use freya::{
    elements::rect::RectElement,
    prelude::*,
};
use freya_testing::prelude::*;

#[test]
fn theme_references_follow_variable_updates_but_fixed_overrides_do_not() {
    const BUTTON_BACKGROUND: &str = "app.button_background";

    fn custom_theme(background: Color) -> Theme {
        let mut theme = light_theme();
        theme.set_var(BUTTON_BACKGROUND, background);
        let mut colors = theme
            .get_theme::<ButtonColorsThemePreference>("filled_button")
            .unwrap()
            .clone();
        colors.background = Preference::Reference(BUTTON_BACKGROUND);
        theme.set_theme("filled_button", colors);
        theme
    }

    fn app() -> impl IntoElement {
        rect().child(Button::new().filled().child("Themed")).child(
            Button::new()
                .filled()
                .background(Color::BLUE)
                .child("Fixed"),
        )
    }

    let (mut test, mut theme) = TestingRunner::new(
        app,
        (500., 500.).into(),
        |runner| runner.provide_root_context(|| State::create(custom_theme(Color::RED))),
        1.,
    );

    let backgrounds = |test: &TestingRunner| {
        test.query(&find::element_type::<RectElement>())
            .all()
            .into_iter()
            .filter_map(
                |node| match node.downcast::<RectElement>()?.style.background {
                    Fill::Color(color) if color != Color::TRANSPARENT => Some(color),
                    _ => None,
                },
            )
            .collect::<Vec<_>>()
    };

    assert_eq!(backgrounds(&test), [Color::RED, Color::BLUE]);
    let updated = test.run_in(|| custom_theme(Color::GREEN));
    theme.set_if_modified(updated);
    test.sync_and_update();
    assert_eq!(backgrounds(&test), [Color::GREEN, Color::BLUE]);
}
