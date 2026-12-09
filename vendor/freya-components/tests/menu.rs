use freya::prelude::*;
use freya_core::elements::label::LabelElement;
use freya_testing::prelude::*;

#[test]
pub fn menu_basic_render() {
    fn menu_app() -> impl IntoElement {
        let mut show_menu = use_state(|| true);

        rect().maybe_child(show_menu().then(|| {
            Menu::new()
                .on_close(move |_| show_menu.set(false))
                .child(MenuButton::new().child("Open"))
                .child(MenuButton::new().child("Save"))
                .child(MenuButton::new().child("Close"))
        }))
    }

    let mut test = launch_test(menu_app);
    test.sync_and_update();

    // Find all menu button labels
    let labels = test.query(&find::element_type::<LabelElement>()).all();

    assert_eq!(labels.len(), 3);
    assert_eq!(
        Label::try_downcast(&*labels[0].element()).unwrap().text,
        "Open"
    );
    assert_eq!(
        Label::try_downcast(&*labels[1].element()).unwrap().text,
        "Save"
    );
    assert_eq!(
        Label::try_downcast(&*labels[2].element()).unwrap().text,
        "Close"
    );
}

#[test]
pub fn opening_a_menu_allows_immediate_keyboard_navigation() {
    let mut test = launch_test(|| {
        let mut open = use_state(|| false);
        let mut activated = use_state(|| false);
        rect()
            .child(
                Button::new()
                    .on_press(move |_| open.set(true))
                    .child("Open menu"),
            )
            .child(if activated() {
                "Activated"
            } else {
                "Not activated"
            })
            .maybe_child(open().then(|| {
                Menu::new().child(MenuButton::new().child("First")).child(
                    MenuButton::new()
                        .on_press(move |_| activated.set(true))
                        .child("Second"),
                )
            }))
    });
    test.sync_and_update();
    test.press_key(Key::Named(NamedKey::Tab));
    test.sync_and_update();
    test.press_key(Key::Named(NamedKey::Enter));
    test.sync_and_update();

    let items = test.query(&find::role(AccessibilityRole::MenuItem)).all();
    assert_eq!(items.len(), 2);
    let first_id = items[0].element().accessibility().a11y_id.unwrap();
    let second_id = items[1].element().accessibility().a11y_id.unwrap();
    assert_eq!(test.sync_and_update().focus, first_id);

    test.press_key(Key::Named(NamedKey::ArrowDown));
    assert_eq!(test.sync_and_update().focus, second_id);

    test.press_key(Key::Named(NamedKey::Enter));
    assert!(test.query(&find::text("Activated")).find().is_some());
}

#[test]
pub fn submenu_keyboard_navigation_moves_focus_between_items_and_triggers() {
    let mut test = launch_test(|| {
        Menu::new()
            .child(
                SubMenu::new().label("Options").child(
                    SubMenu::new()
                        .label("More options")
                        .child(MenuButton::new().child("Nested item")),
                ),
            )
            .child(MenuButton::new().child("Next item"))
    });
    test.sync_and_update();
    test.sync_and_update();

    let menu_item = find::role(AccessibilityRole::MenuItem);
    let trigger = test.query(&menu_item).first().unwrap();
    let trigger_id = trigger.element().accessibility().a11y_id.unwrap();
    assert_eq!(test.sync_and_update().focus, trigger_id);

    let nested_trigger_label = find::text("More options");
    let nested_label = find::text("Nested item");
    for (already_open, open_key, close_key) in [
        (false, NamedKey::ArrowRight, NamedKey::ArrowLeft),
        (true, NamedKey::Enter, NamedKey::Escape),
    ] {
        if already_open {
            test.move_cursor_to(trigger.center());
            assert_eq!(test.sync_and_update().focus, trigger_id);
            assert!(test.query(&nested_trigger_label).find().is_some());
        }

        test.press_key(Key::Named(open_key));
        test.sync_and_update();
        let submenu = test.query(&find::role(AccessibilityRole::Menu)).all();
        assert_eq!(submenu.len(), 2);
        let nested_trigger = submenu[1].query(&menu_item).get();
        let nested_trigger_id = nested_trigger.element().accessibility().a11y_id.unwrap();
        assert_eq!(test.sync_and_update().focus, nested_trigger_id);

        test.press_key(Key::Named(open_key));
        test.sync_and_update();
        let menus = test.query(&find::role(AccessibilityRole::Menu)).all();
        assert_eq!(menus.len(), 3);
        let nested_item = menus[2].query(&menu_item).get();
        let nested_id = nested_item.element().accessibility().a11y_id.unwrap();
        assert_eq!(test.sync_and_update().focus, nested_id);

        test.press_key(Key::Named(close_key));
        assert_eq!(test.sync_and_update().focus, nested_trigger_id);
        assert!(test.query(&nested_label).find().is_none());
        test.press_key(Key::Named(close_key));
        assert_eq!(test.sync_and_update().focus, trigger_id);
        assert!(test.query(&nested_trigger_label).find().is_none());
    }
}

#[test]
pub fn menu_button_click() {
    fn menu_app() -> impl IntoElement {
        let mut show_menu = use_state(|| true);
        let mut clicked = use_state(|| false);

        rect()
            .child(label().text(format!("Clicked: {}", clicked())))
            .maybe_child(show_menu().then(|| {
                Menu::new()
                    .on_close(move |_| show_menu.set(false))
                    .child(
                        MenuButton::new()
                            .child("Open")
                            .on_press(move |_| clicked.set(true)),
                    )
                    .child(MenuButton::new().child("Save"))
            }))
    }

    let mut test = launch_test(menu_app);
    test.sync_and_update();

    let status_label = test
        .query(&find::text_matching(|text| text.starts_with("Clicked:")))
        .get();

    assert_eq!(
        Label::try_downcast(&*status_label.element()).unwrap().text,
        "Clicked: false"
    );

    // Click the "Open" button
    test.click_at((50.0, 35.0));

    let status_label = test
        .query(&find::text_matching(|text| text.starts_with("Clicked:")))
        .get();

    assert_eq!(
        Label::try_downcast(&*status_label.element()).unwrap().text,
        "Clicked: true"
    );
}

#[test]
pub fn menu_stays_open_after_dragging_from_an_item() {
    let mut test = launch_test(|| {
        let mut show_menu = use_state(|| true);
        let mut activated = use_state(|| false);
        rect()
            .child(format!("Activated: {}", activated()))
            .maybe_child(show_menu().then(|| {
                Menu::new()
                    .on_close(move |_| show_menu.set(false))
                    .child(
                        MenuButton::new()
                            .on_press(|event: Event<PressEventData>| event.prevent_default())
                            .child("First"),
                    )
                    .child(
                        MenuButton::new()
                            .on_press(move |_| activated.set(true))
                            .child("Second"),
                    )
            }))
    });
    test.sync_and_update();

    let first = find::text("First");
    let second = find::text("Second");
    let first_center = test.query(&first).get().center();
    let second_center = test.query(&second).get().center();
    let outside = (250., 250.).into();
    for (start, destination) in [
        (first_center, second_center),
        (first_center, outside),
        (outside, second_center),
    ] {
        test.press_at(start);
        test.move_cursor_to(destination);
        test.release_at(destination);
        assert!(test.query(&second).find().is_some());
        assert!(test.query(&find::text("Activated: false")).find().is_some());
    }

    test.click(&first);
    assert!(test.query(&second).find().is_some());

    test.click(&second);
    assert!(test.query(&find::text("Activated: true")).find().is_some());
    assert!(test.query(&second).find().is_none());
}

#[test]
pub fn menu_close_on_global_click() {
    fn menu_app() -> impl IntoElement {
        let mut show_menu = use_state(|| true);

        rect()
            .child(label().text(format!("Menu Open: {}", show_menu())))
            .maybe_child(show_menu().then(|| {
                Menu::new()
                    .on_close(move |_| show_menu.set(false))
                    .child(MenuButton::new().child("Item"))
            }))
    }

    let mut test = launch_test(menu_app);
    test.sync_and_update();

    let status_label = test
        .query(&find::text_matching(|text| text.starts_with("Menu Open:")))
        .get();

    assert_eq!(
        Label::try_downcast(&*status_label.element()).unwrap().text,
        "Menu Open: true"
    );

    // Press and release outside the menu to close it.
    test.move_cursor_to((400.0, 400.0));
    test.sync_and_update();
    test.press_at((400.0, 400.0));
    test.sync_and_update();
    test.release_at((400.0, 400.0));
    test.sync_and_update();

    let status_label = test
        .query(&find::text_matching(|text| text.starts_with("Menu Open:")))
        .get();

    assert_eq!(
        Label::try_downcast(&*status_label.element()).unwrap().text,
        "Menu Open: false"
    );
}

#[test]
pub fn menu_with_submenu() {
    fn menu_app() -> impl IntoElement {
        let mut show_menu = use_state(|| true);

        rect().maybe_child(show_menu().then(|| {
            Menu::new()
                .on_close(move |_| show_menu.set(false))
                .child(MenuButton::new().child("Open"))
                .child(
                    SubMenu::new()
                        .label("Export")
                        .child(MenuButton::new().child("PDF"))
                        .child(MenuButton::new().child("PNG")),
                )
                .child(MenuButton::new().child("Close"))
        }))
    }

    let mut test = launch_test(menu_app);
    test.sync_and_update();

    let pdf = find::text("PDF");
    let png = find::text("PNG");
    for item in ["Open", "Export", "Close"] {
        assert!(test.query(&find::text(item)).first().is_some(), "{item}");
    }
    assert!(test.query(&pdf).first().is_none());
    assert!(test.query(&png).first().is_none());

    test.move_cursor_to((50.0, 50.0));
    test.sync_and_update();
    assert!(test.query(&pdf).first().is_some());
    assert!(test.query(&png).first().is_some());

    test.move_cursor_to((50.0, 20.0));
    test.sync_and_update();
    assert!(test.query(&pdf).first().is_none());
    assert!(test.query(&png).first().is_none());
}

#[test]
pub fn menu_nested_submenus() {
    fn menu_app() -> impl IntoElement {
        let mut show_menu = use_state(|| true);

        rect().maybe_child(show_menu().then(|| {
            Menu::new()
                .on_close(move |_| show_menu.set(false))
                .child(
                    SubMenu::new()
                        .label("Options")
                        .child(MenuButton::new().child("Option 1"))
                        .child(
                            SubMenu::new()
                                .label("More Options")
                                .child(MenuButton::new().child("Option 2"))
                                .child(MenuButton::new().child("Option 3")),
                        ),
                )
                .child(MenuButton::new().child("Close"))
        }))
    }

    let mut test = launch_test(menu_app);
    test.sync_and_update();

    let option_one = find::text("Option 1");
    let option_two = find::text("Option 2");
    let option_three = find::text("Option 3");
    let more_options = find::text("More Options");

    assert!(test.query(&find::text("Options")).first().is_some());
    assert!(test.query(&option_one).first().is_none());
    assert!(test.query(&more_options).first().is_none());

    test.move_cursor_to((15.0, 15.0));
    test.sync_and_update();
    assert!(test.query(&option_one).first().is_some());
    assert!(test.query(&more_options).first().is_some());
    assert!(test.query(&option_two).first().is_none());
    assert!(test.query(&option_three).first().is_none());

    test.move_cursor_to((150.0, 20.0));
    test.press_at((150.0, 20.0));
    test.move_cursor_to((150.0, 60.0));
    assert!(test.query(&option_two).first().is_some());
    test.release_at((150.0, 60.0));
    assert!(test.query(&option_two).first().is_some());
    assert!(test.query(&option_three).first().is_some());

    test.move_cursor_to((150.0, 20.0));
    test.sync_and_update();
    assert!(test.query(&option_two).first().is_none());
    assert!(test.query(&option_three).first().is_none());
    assert!(test.query(&option_one).first().is_some());

    test.move_cursor_to((20.0, 50.0));
    test.sync_and_update();
    assert!(test.query(&option_one).first().is_none());
    assert!(test.query(&more_options).first().is_none());

    test.move_cursor_to((15., 15.));
    test.move_cursor_to((150., 20.));
    test.move_cursor_to((150., 60.));
    test.click(&option_two);
    assert!(test.query(&find::text("Options")).first().is_none());
}

#[test]
pub fn menu_container_standalone() {
    fn menu_app() -> impl IntoElement {
        let mut activated = use_state(|| false);
        MenuContainer::new()
            .layer(0)
            .child(
                MenuItem::new()
                    .on_press(move |_| activated.set(true))
                    .child(label().text(if activated() { "Activated" } else { "Item 1" })),
            )
            .child(MenuItem::new().child(label().text("Item 2")))
            .child(MenuItem::new().child(label().text("Item 3")))
    }

    let mut test = launch_test(menu_app);
    test.sync_and_update();

    let labels = test.query(&find::element_type::<LabelElement>()).all();

    assert_eq!(labels.len(), 3);
    assert_eq!(
        Label::try_downcast(&*labels[0].element()).unwrap().text,
        "Item 1"
    );
    assert_eq!(
        Label::try_downcast(&*labels[1].element()).unwrap().text,
        "Item 2"
    );
    assert_eq!(
        Label::try_downcast(&*labels[2].element()).unwrap().text,
        "Item 3"
    );

    let menu = test.query(&find::role(AccessibilityRole::Menu)).get();
    let menu_id = menu.element().accessibility().a11y_id.unwrap();
    let first_item = test
        .query(&find::role(AccessibilityRole::MenuItem))
        .first()
        .unwrap();
    let first_item_id = first_item.element().accessibility().a11y_id.unwrap();

    test.press_key(Key::Named(NamedKey::Tab));
    assert_eq!(test.sync_and_update().focus, menu_id);
    test.press_key(Key::Named(NamedKey::ArrowDown));
    assert_eq!(test.sync_and_update().focus, first_item_id);
    test.press_key(Key::Named(NamedKey::Enter));
    assert!(test.query(&find::text("Activated")).find().is_some());
}
