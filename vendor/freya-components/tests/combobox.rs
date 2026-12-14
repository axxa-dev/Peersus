use freya::{
    elements::paragraph::ParagraphElement,
    prelude::*,
};
use freya_testing::prelude::*;

fn app() -> impl IntoElement {
    ComboBox::new(
        use_consume::<State<String>>(),
        |query| {
            let query = query.to_lowercase();
            ["Rust🦀", "Ruby", "Python"]
                .into_iter()
                .filter(|option| option.to_lowercase().contains(&query))
                .map(String::from)
                .collect()
        },
        |option, highlighted, on_press| {
            MenuItem::new()
                .selected(highlighted)
                .on_press(on_press)
                .child(option)
        },
    )
    .placeholder("Language")
}

fn assert_cursor_at_end(runner: &TestingRunner, text: &str) {
    let cursor = runner
        .query(&find::element_type::<ParagraphElement>())
        .all()
        .into_iter()
        .filter(|node| node.text().as_deref() == Some(text))
        .find_map(|node| node.downcast::<ParagraphElement>()?.cursor_index);
    assert_eq!(cursor, Some(text.encode_utf16().count()));
}

#[test]
fn combobox_uses_its_own_input_and_dropdown_colors() {
    let (mut test, _) = TestingRunner::new(
        app,
        (400., 400.).into(),
        |runner| {
            runner.provide_root_context(|| {
                let mut theme = light_theme();
                let mut combobox = theme
                    .get_theme::<ComboBoxThemePreference>("combobox")
                    .unwrap()
                    .clone();
                combobox.background = Color::RED.into();
                combobox.list_background = Color::BLUE.into();
                theme.set_theme("combobox", combobox);
                State::create(theme)
            });
            runner.provide_root_context(|| State::create(String::new()))
        },
        1.,
    );
    let has_background = |test: &TestingRunner, color| {
        test.query(&find::predicate("rectangle background", |_, element| {
            Rect::try_downcast(element)
                .is_some_and(|rect| rect.style.background == Fill::Color(color))
        }))
        .first()
        .is_some()
    };

    assert!(has_background(&test, Color::RED));
    assert!(!has_background(&test, Color::BLUE));

    test.click_at((15., 15.));
    for _ in 0..4 {
        test.sync_and_update();
    }
    assert!(has_background(&test, Color::BLUE));
}

#[test]
fn keyboard_filters_and_commits_a_suggestion() {
    let (mut test, mut value) = TestingRunner::new(
        app,
        (400., 400.).into(),
        |runner| runner.provide_root_context(|| State::create(String::new())),
        1.,
    );
    test.sync_and_update();
    test.press_key(Key::Named(NamedKey::Tab));
    for _ in 0..4 {
        test.sync_and_update();
    }
    let python = find::role_and_name(AccessibilityRole::MenuItem, "Python");
    let rust = find::role_and_name(AccessibilityRole::MenuItem, "Rust🦀");
    let ruby = find::role_and_name(AccessibilityRole::MenuItem, "Ruby");
    assert!(test.query(&python).find().is_some());
    test.press_key(Key::Named(NamedKey::Escape));
    assert!(test.query(&python).find().is_none());

    test.write_text("rU");

    assert_eq!(*value.peek(), "");
    assert!(test.query(&rust).find().is_some());
    assert!(test.query(&ruby).find().is_some());
    assert!(test.query(&python).find().is_none());

    test.press_key(Key::Named(NamedKey::ArrowDown));
    test.press_key(Key::Named(NamedKey::Enter));
    test.sync_and_update();
    assert_eq!(*value.peek(), "Rust🦀");
    assert!(test.query(&rust).find().is_none());
    assert_cursor_at_end(&test, "Rust🦀");

    test.write_text(" unmatched");
    assert_eq!(*value.peek(), "Rust🦀");
    test.press_key(Key::Named(NamedKey::Escape));
    test.sync_and_update();
    assert_cursor_at_end(&test, "Rust🦀");

    value.set("Ruby".to_string());
    test.sync_and_update();
    test.press_key(Key::Named(NamedKey::ArrowDown));
    assert!(test.query(&ruby).find().is_some());
    assert!(test.query(&rust).find().is_none());
}

#[test]
fn custom_filter_and_menu_items_commit_the_option_value() {
    let (mut test, mut value) = TestingRunner::new(
        || {
            ComboBox::new(
                use_consume::<State<String>>(),
                |query| match query.as_str() {
                    "" => vec!["Rust".to_string(), "Ruby".to_string()],
                    "RS" => vec!["Rust".to_string()],
                    _ => Vec::new(),
                },
                |option, highlighted, on_press| {
                    let label = match (option.as_str(), highlighted) {
                        ("Rust", true) => "Highlighted Ferris",
                        ("Rust", false) => "Ferris",
                        _ => "Gem",
                    };
                    MenuItem::new()
                        .key(&option)
                        .selected(highlighted)
                        .on_press(on_press)
                        .child(label)
                },
            )
        },
        (400., 400.).into(),
        |runner| runner.provide_root_context(|| State::create(String::new())),
        1.,
    );
    test.sync_and_update();
    test.click_at((15., 15.));
    for _ in 0..4 {
        test.sync_and_update();
    }

    let ferris = find::role_and_name(AccessibilityRole::MenuItem, "Ferris");
    let gem = find::role_and_name(AccessibilityRole::MenuItem, "Gem");
    assert!(test.query(&ferris).find().is_some());
    assert!(test.query(&gem).find().is_some());

    test.write_text("RS");
    assert!(test.query(&ferris).find().is_some());
    assert!(test.query(&gem).find().is_none());

    test.press_key(Key::Named(NamedKey::ArrowDown));
    let highlighted_ferris = find::role_and_name(AccessibilityRole::MenuItem, "Highlighted Ferris");
    assert!(test.query(&highlighted_ferris).find().is_some());

    test.press_key(Key::Named(NamedKey::Enter));
    assert_eq!(*value.peek(), "Rust");
    assert!(test.query(&highlighted_ferris).find().is_none());

    value.set(String::new());
    test.sync_and_update();
    test.click_at((15., 15.));
    for _ in 0..4 {
        test.sync_and_update();
    }
    test.click(&gem);
    assert_eq!(*value.peek(), "Ruby");
    assert!(test.query(&gem).find().is_none());
}

#[test]
fn pointer_selects_a_suggestion_and_dismisses_the_dropdown() {
    let (mut test, value) = TestingRunner::new(
        app,
        (400., 400.).into(),
        |runner| runner.provide_root_context(|| State::create(String::new())),
        1.,
    );
    test.sync_and_update();
    let ruby = find::role_and_name(AccessibilityRole::MenuItem, "Ruby");
    assert!(test.query(&ruby).find().is_none());

    test.click_at((15., 15.));
    for _ in 0..4 {
        test.sync_and_update();
    }
    test.click(&ruby);
    assert_eq!(*value.peek(), "Ruby");
    assert!(test.query(&ruby).find().is_none());
    assert_cursor_at_end(&test, "Ruby");

    test.click_at((245., 20.));
    for _ in 0..4 {
        test.sync_and_update();
    }
    assert!(test.query(&ruby).find().is_some());

    let outside = (350., 350.);
    test.press_at((15., 15.));
    test.move_cursor_to(outside);
    test.release_at(outside);
    assert!(test.query(&ruby).find().is_some());

    test.click_at(outside);
    assert!(test.query(&ruby).find().is_none());
    assert_eq!(*value.peek(), "Ruby");
}
