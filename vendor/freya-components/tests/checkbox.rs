use accesskit::{
    Toggled,
    TreeId,
};
use freya::prelude::*;
use freya_testing::prelude::*;

#[test]
fn accessibility_click_toggles_checkbox() {
    let mut test = launch_test(|| {
        let mut checked = use_state(|| false);
        let on_select = move |_| checked.toggle();

        Tile::new()
            .on_select(on_select)
            .leading(Checkbox::new().selected(checked()))
            .child("Checkbox")
    });

    let query = find::role(AccessibilityRole::CheckBox);
    for (before, after) in [
        (Toggled::False, Toggled::True),
        (Toggled::True, Toggled::False),
    ] {
        let checkbox = test.query(&query).get().element();
        let accessibility = checkbox.accessibility();
        assert!(
            accessibility
                .builder
                .supports_action(AccessibilityAction::Click)
        );
        assert_eq!(accessibility.builder.toggled(), Some(before));

        assert!(
            test.send_accessibility_action(AccessibilityActionEventData {
                action: AccessibilityAction::Click,
                target_tree: TreeId::ROOT,
                target_node: accessibility.a11y_id.unwrap(),
                data: None,
            })
        );
        test.sync_and_update();

        let checkbox = test.query(&query).get().element();
        assert_eq!(checkbox.accessibility().builder.toggled(), Some(after));
    }
}
