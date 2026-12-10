use freya::prelude::*;
use freya_testing::prelude::*;

#[test]
fn switch_writable_setter_test() {
    fn app() -> impl IntoElement {
        let toggled = use_state(|| false);

        rect()
            .child(Switch::new(toggled.into_writable().into_writable_setter()))
            .child(format!("toggled={}", toggled.read()))
    }

    let mut test = launch_test(app);
    test.click_at((15., 15.));

    assert!(test.query(&find::text("toggled=true")).find().is_some());

    test.click_at((15., 15.));

    assert!(test.query(&find::text("toggled=false")).find().is_some());
}

#[test]
fn switch_callback_setter_test() {
    fn app() -> impl IntoElement {
        let mut toggled = use_state(|| false);
        let mut updates = use_state(|| 0);

        rect()
            .child(Switch::new(WritableSetter::new(toggled, move |value| {
                *updates.write() += 1;

                if *updates.peek() > 1 {
                    toggled.set(value);
                }
            })))
            .child(format!("{}:{}", toggled.read(), updates.read()))
    }

    let mut test = launch_test(app);
    test.click_at((15., 15.));

    assert!(test.query(&find::text("false:1")).find().is_some());

    test.click_at((15., 15.));

    assert!(test.query(&find::text("true:2")).find().is_some());
}
