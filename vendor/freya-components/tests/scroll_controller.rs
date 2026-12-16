use std::time::Duration;

use freya::prelude::*;
use freya_core::prelude::Label;
use freya_testing::prelude::*;

fn reported_position(test: &TestingRunner) -> String {
    test.query(&find::text_matching(|text| text.starts_with("position")))
        .first()
        .map(|node| {
            Label::try_downcast(&*node.element())
                .unwrap()
                .text
                .to_string()
        })
        .unwrap()
}

fn end_config() -> ScrollConfig {
    ScrollConfig {
        default_vertical_position: ScrollPosition::End,
        ..Default::default()
    }
}

fn position_label(scroll_controller: ScrollController) -> impl IntoElement {
    let scrolled_y = scroll_controller.position().read().y;
    label()
        .height(Size::px(0.))
        .text(format!("position {scrolled_y}"))
}

#[test]
fn position_read_subscribes_but_peek_does_not() {
    for subscribe in [false, true] {
        let (mut test, mut controller) = TestingRunner::new(
            move || {
                let position = use_consume::<ScrollController>().position();
                let position = if subscribe {
                    position.read()
                } else {
                    position.peek()
                };
                label().text(format!("position {}", position.y))
            },
            (500., 500.).into(),
            |runner| runner.provide_root_context(|| ScrollController::new(0., 0.)),
            1.,
        );
        test.sync_and_update();
        assert_eq!(reported_position(&test), "position 0");

        let position = controller.position();
        controller.scroll_to_y(50.);
        test.sync_and_update();

        assert_eq!(*position.peek(), ScrollPoint::new(0., 50.));
        let expected = if subscribe {
            "position 50"
        } else {
            "position 0"
        };
        assert_eq!(reported_position(&test), expected);
    }
}

#[test]
fn smooth_scroll_settles_at_large_offsets() {
    for offset in [
        2_500_000_000.,
        25_000_000_000_000_000.,
        2_500_000_000_000_000_000.,
    ] {
        let start = ScrollPoint::new(0., offset);
        let target = ScrollPoint::new(0., offset + 1024.);
        let (mut test, mut controller) = TestingRunner::new(
            rect,
            (500., 500.).into(),
            |runner| runner.provide_root_context(|| ScrollController::new(start.x, start.y)),
            1.,
        );
        test.sync_and_update();

        test.run_in(|| {
            controller.animate_from(start);
            assert!(controller.scroll_to_y(target.y));
            assert_eq!(controller.animated_position(target), start);
        });

        // The fallback distinguishes completion from positions that round to the target.
        let fallback = ScrollPoint::zero();
        let mut previous_position = start.y;
        let mut settled = false;
        for _ in 0..120 {
            test.poll_n(Duration::from_millis(8), 1);
            let position = test.run_in(|| controller.animated_position(fallback));
            if position == fallback {
                settled = true;
                break;
            }
            assert!((previous_position..=target.y).contains(&position.y));
            previous_position = position.y;
        }

        assert!(settled, "scroll did not settle from {offset}");
        assert_eq!(test.run_in(|| controller.animated_position(target)), target);
    }
}

#[test]
fn follower_views_preserve_controller_bounds() {
    for virtual_follower in [false, true] {
        let (mut test, mut controller) = TestingRunner::new(
            move || {
                let controller = use_consume::<ScrollController>();
                rect()
                    .horizontal()
                    .child(
                        ScrollView::new()
                            .scroll_controller(controller)
                            .width(Size::px(400.))
                            .show_scrollbar(false)
                            .child(rect().width(Size::px(2000.)).height(Size::px(2000.))),
                    )
                    .child(if virtual_follower {
                        VirtualScrollView::new(|item, _| {
                            rect().key(item.index).height(Size::px(item.size))
                        })
                        .length(1usize)
                        .item_size(50.)
                        .width(Size::px(100.))
                        .show_scrollbar(false)
                        .follow_scroll_controller(controller)
                        .into_element()
                    } else {
                        ScrollView::new()
                            .width(Size::px(100.))
                            .show_scrollbar(false)
                            .follow_scroll_controller(controller)
                            .child(rect().height(Size::px(50.)))
                            .into_element()
                    })
            },
            (500., 500.).into(),
            |runner| runner.provide_root_context(|| ScrollController::new(0., 0.)),
            1.,
        );
        test.sync_and_update();
        let bounds = *controller.bounds.peek();
        assert_eq!(bounds, Some(((2000., 2000.).into(), (400., 500.).into())));

        controller.scroll_to_x(200.);
        controller.scroll_to_y(300.);
        test.sync_and_update();
        assert_eq!(*controller.position().peek(), (200., 300.).into());
        assert_eq!(*controller.bounds.peek(), bounds);

        test.scroll_at((450., 100.), (0., -100.));
        assert_eq!(*controller.position().peek(), (200., 400.).into());
        assert_eq!(*controller.bounds.peek(), bounds);

        test.scroll_at((450., 100.), (-100., 0.));
        assert_eq!(*controller.position().peek(), (300., 400.).into());
        assert_eq!(*controller.bounds.peek(), bounds);
    }
}

#[test]
pub fn virtual_scroll_view_starts_at_the_end() {
    fn app() -> impl IntoElement {
        let scroll_controller = use_scroll_controller(end_config);

        rect().child(position_label(scroll_controller)).child(
            VirtualScrollView::new_controlled(
                |item, _| {
                    label()
                        .key(item.index)
                        .height(Size::px(50.))
                        .text(format!("{} Hello, World!", item.index))
                },
                scroll_controller,
            )
            .length(30usize)
            .item_size(50.),
        )
    }

    let mut test = launch_test(app);
    test.sync_and_update();
    test.sync_and_update();

    let scrollview = test.query(&find::role(AccessibilityRole::ScrollView)).get();
    let content = scrollview.children()[0].children()[0].children();

    assert_eq!(
        Label::try_downcast(&*content[0].element()).unwrap().text,
        "20 Hello, World!"
    );
    assert_eq!(reported_position(&test), "position 1000");
}

#[test]
fn virtual_scroll_view_updates_bounds_when_offscreen_rows_are_appended() {
    let (mut test, (mut controller, mut row_count)) = TestingRunner::new(
        || {
            let (controller, row_count) = use_consume::<(ScrollController, State<usize>)>();
            VirtualScrollView::new_controlled(
                |item, _| {
                    label()
                        .key(item.index)
                        .height(Size::px(item.size))
                        .text(format!("Row {}", item.index + 1))
                },
                controller,
            )
            .length(*row_count.read())
            .item_size(|_| 25.)
        },
        (500., 500.).into(),
        |runner| {
            runner.provide_root_context(|| {
                (ScrollController::new(0., 2000.), State::create(100usize))
            })
        },
        1.,
    );
    test.sync_and_update();
    test.sync_and_update();
    assert!(test.query(&find::text("Row 100")).first().is_some());

    test.run_in(|| row_count.set(140));
    test.sync_and_update();
    assert_eq!(test.run_in(|| controller.position().peek().y), 2000.);
    test.scroll_at((100., 100.), (0., -2000.));
    assert!(test.query(&find::text("Row 140")).first().is_some());

    test.run_in(|| {
        row_count.set(180);
        controller.scroll_to(ScrollPosition::End, Direction::Vertical);
    });
    test.sync_and_update();
    assert_eq!(test.run_in(|| controller.position().peek().y), 4000.);
    assert!(test.query(&find::text("Row 180")).first().is_some());

    test.run_in(|| row_count.set(220));
    test.sync_and_update();
    assert_eq!(test.run_in(|| controller.position().peek().y), 4000.);
}

#[test]
pub fn controlled_scroll_view_clamps_programmatic_scrolls() {
    fn app() -> impl IntoElement {
        let mut scroll_controller = use_scroll_controller(ScrollConfig::default);
        let scroll_to_end = move |_| {
            scroll_controller.scroll_to_y(10_000.);
        };

        rect()
            .child(position_label(scroll_controller))
            .child(Button::new().on_press(scroll_to_end).child("Scroll"))
            .child(
                ScrollView::new_controlled(scroll_controller).children((0..30).map(|i| {
                    label()
                        .key(i)
                        .height(Size::px(50.))
                        .text(format!("{i} Hello, World!"))
                })),
            )
    }

    let mut test = launch_test(app);
    test.sync_and_update();
    test.click_at((10., 10.));
    test.sync_and_update();

    assert_ne!(reported_position(&test), "position 10000");
}

#[test]
pub fn scroll_view_starts_at_the_end() {
    fn app() -> impl IntoElement {
        let scroll_controller = use_scroll_controller(end_config);

        rect().child(position_label(scroll_controller)).child(
            ScrollView::new_controlled(scroll_controller).children((0..30).map(|i| {
                label()
                    .key(i)
                    .height(Size::px(50.))
                    .text(format!("{i} Hello, World!"))
            })),
        )
    }

    let mut test = launch_test(app);
    test.sync_and_update();
    test.sync_and_update();

    assert_eq!(reported_position(&test), "position 1000");
}
