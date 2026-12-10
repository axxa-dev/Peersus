use freya::prelude::*;
use freya_testing::prelude::*;

#[derive(Clone, Copy, Default, Debug)]
struct Dropped(Option<usize>);

fn drag_drop_app() -> impl IntoElement {
    let mut dropped = use_consume::<State<Dropped>>();

    rect()
        .child(
            DragZone::new(1usize).child(
                rect()
                    .width(Size::px(100.))
                    .height(Size::px(100.))
                    .background((125, 189, 25)),
            ),
        )
        .child(
            DropZone::new(move |data: usize| dropped.set(Dropped(Some(data)))).child(
                rect()
                    .width(Size::px(150.))
                    .height(Size::px(150.))
                    .background((25, 189, 125)),
            ),
        )
}

fn by_background(background: Color) -> Selector<'static> {
    find::predicate("rectangle background", move |_, element| {
        Rect::try_downcast(element)
            .is_some_and(|rect| rect.style.background == Fill::Color(background))
    })
}

fn drag_and_drop(
    press: fn(&mut TestingRunner, CursorPoint),
    move_to: fn(&mut TestingRunner, CursorPoint),
    release: fn(&mut TestingRunner, CursorPoint),
) {
    let (mut test, dropped) = TestingRunner::new(
        drag_drop_app,
        (500., 500.).into(),
        |runner| runner.provide_root_context(|| State::create(Dropped::default())),
        1.,
    );
    test.sync_and_update();

    let drag_center = test
        .query(&by_background(Color::from_rgb(125, 189, 25)))
        .get()
        .center();
    let drop_center = test
        .query(&by_background(Color::from_rgb(25, 189, 125)))
        .get()
        .center();

    press(&mut test, drag_center);
    move_to(&mut test, drop_center);
    release(&mut test, drop_center);

    assert_eq!(dropped.peek().0, Some(1));
}

#[test]
pub fn drag_drop_with_mouse() {
    drag_and_drop(
        TestingRunner::press_at,
        TestingRunner::move_cursor_to,
        TestingRunner::release_at,
    );
}

#[test]
pub fn drag_drop_with_touch() {
    drag_and_drop(
        TestingRunner::press_touch_at,
        TestingRunner::move_touch_to,
        TestingRunner::release_touch_at,
    );
}
