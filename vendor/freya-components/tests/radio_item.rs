use accesskit::{
    Toggled,
    TreeId,
};
use freya::prelude::*;
use freya_testing::prelude::*;

#[test]
fn accessibility_click_selects_radio_item() {
    let mut test = launch_test(|| {
        let mut selected = use_state(|| false);
        let on_select = move |_| selected.set(true);

        Tile::new()
            .on_select(on_select)
            .leading(RadioItem::new().selected(selected()))
            .child("Radio item")
    });

    let query = find::role(AccessibilityRole::RadioButton);
    let radio_item = test.query(&query).get().element();
    let accessibility = radio_item.accessibility();
    assert!(
        accessibility
            .builder
            .supports_action(AccessibilityAction::Click)
    );
    assert_eq!(accessibility.builder.toggled(), Some(Toggled::False));

    assert!(
        test.send_accessibility_action(AccessibilityActionEventData {
            action: AccessibilityAction::Click,
            target_tree: TreeId::ROOT,
            target_node: accessibility.a11y_id.unwrap(),
            data: None,
        })
    );
    test.sync_and_update();

    let radio_item = test.query(&query).get().element();
    assert_eq!(
        radio_item.accessibility().builder.toggled(),
        Some(Toggled::True)
    );
}
