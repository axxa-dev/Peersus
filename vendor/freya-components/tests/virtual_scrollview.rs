use std::time::Duration;

use freya::prelude::*;
use freya_core::prelude::Label;
use freya_testing::prelude::*;

#[test]
fn virtual_scroll_view_snap_to_end() {
    for direction in [Direction::Vertical, Direction::Horizontal] {
        let (mut test, mut length) = TestingRunner::new(
            move || {
                let length = use_consume::<State<usize>>();
                VirtualScrollView::new(|item, _| {
                    label()
                        .key(item.index)
                        .width(Size::px(item.size))
                        .height(Size::px(item.size))
                        .text(format!("Row {}", item.index + 1))
                })
                .direction(direction)
                .length(length())
                .item_size(50.)
                .show_scrollbar(false)
                .snap_to_end(true)
            },
            (500., 500.).into(),
            |runner| runner.provide_root_context(|| State::create(8usize)),
            1.,
        );
        let trailing_edge = |test: &TestingRunner, row| {
            let area = test
                .query(&find::text(&format!("Row {row}")))
                .get()
                .layout()
                .area;
            match direction {
                Direction::Vertical => area.max_y(),
                Direction::Horizontal => area.max_x(),
            }
        };
        let wheel = |delta| match direction {
            Direction::Vertical => (0., delta),
            Direction::Horizontal => (delta, 0.),
        };
        test.sync_and_update();
        assert_eq!(trailing_edge(&test, 8), 400.);

        test.run_in(|| length.set(16));
        test.sync_and_update();
        assert_eq!(trailing_edge(&test, 16), 500.);

        test.scroll_at((5., 5.), wheel(100.));
        assert_eq!(trailing_edge(&test, 14), 500.);
        test.run_in(|| length.set(20));
        test.sync_and_update();
        assert_eq!(trailing_edge(&test, 14), 500.);

        test.scroll_at((5., 5.), wheel(-1000.));
        assert_eq!(trailing_edge(&test, 20), 500.);
        test.run_in(|| length.set(24));
        test.sync_and_update();
        assert_eq!(trailing_edge(&test, 24), 500.);
    }
}

#[test]
fn virtual_scroll_view_large_offsets() {
    for length in [10_000_000usize, 100_000_000, 1_000_000_000_000_000] {
        let (mut test, mut controller) = TestingRunner::new(
            move || {
                VirtualScrollView::new_controlled(
                    |item, _| {
                        label()
                            .key(item.index)
                            .height(Size::px(item.size))
                            .text(item.index.to_string())
                    },
                    use_consume::<ScrollController>(),
                )
                .length(length)
                .item_size(25.)
            },
            (500., 500.).into(),
            |runner| runner.provide_root_context(|| ScrollController::new(0., 0.)),
            1.,
        );
        test.sync_and_update();

        let scrollview = test.query(&find::role(AccessibilityRole::ScrollView)).get();
        let end = length as f64 * 25. - 500.;

        if length <= 100_000_000 {
            test.run_in(|| controller.scroll_to_y(end - 1.));
            test.sync_and_update();

            for _ in 0..2 {
                test.scroll_at((5., 5.), (0., -0.5));
            }

            let children = scrollview.children()[0].children()[0].children();
            assert_eq!(children.len(), 20);
            assert_eq!(children[0].layout().area.min_y(), 0.);
            assert_eq!(
                Label::try_downcast(&*children[19].element()).unwrap().text,
                (length - 1).to_string()
            );
            assert_eq!(test.run_in(|| controller.position().peek().y), end);
        }

        let start = end - 4096.;
        test.run_in(|| controller.scroll_to_y(start));
        test.sync_and_update();

        for step in 1..=2 {
            test.send_event(PlatformEvent::Wheel {
                name: WheelEventName::Wheel,
                scroll: (0., -128.).into(),
                cursor: (5., 5.).into(),
                delta: WheelDelta::Line,
                source: WheelSource::Wheel,
                phase: TouchPhase::Moved,
            });
            test.sync_and_update();
            test.poll(Duration::from_millis(16), Duration::from_secs(1));

            test.run_in(|| {
                let target = *controller.position().peek();
                assert_eq!(target.y, start + step as f64 * 128.);
                assert_eq!(controller.animated_position(target), target);

                let probe = target - ScrollVector::new(0., 1024.);
                assert_eq!(controller.animated_position(probe), probe);
            });
        }
    }
}

#[test]
fn virtual_scroll_view_auto_hide_scrollbars() {
    for auto_hide_scrollbars in [true, false] {
        let mut test = launch_test(move || {
            VirtualScrollView::new(|item, _| rect().key(item.index).height(Size::px(50.)))
                .length(30usize)
                .item_size(50.)
                .auto_hide_scrollbars(auto_hide_scrollbars)
                .scrollbar(move |context: ScrollBarContext| {
                    assert_eq!(context.auto_hide_scrollbars, auto_hide_scrollbars);
                    ScrollBar::new(context)
                })
        });
        test.sync_and_update();
        let scrollbar = test
            .query(&find::predicate("scrollbar layer", |_, element| {
                Rect::try_downcast(element).is_some_and(|rect| rect.relative_layer == 999.into())
            }))
            .get();
        let area = scrollbar.layout().area;
        assert!(area.width() > 0.);
        assert!(area.height() > 0.);

        test.poll(Duration::from_millis(20), Duration::from_millis(1000));

        let area = scrollbar.layout().area;
        assert_eq!(area.width() > 0., !auto_hide_scrollbars);
        assert_eq!(area.height() > 0., !auto_hide_scrollbars);
        assert_eq!(scrollbar.children().is_empty(), auto_hide_scrollbars);
    }
}

#[test]
pub fn virtual_scroll_view_wheel() {
    fn virtual_scroll_view_wheel_app() -> impl IntoElement {
        fn row(item: VirtualItem, _: &()) -> Label {
            label()
                .key(item.index)
                .height(Size::px(50.))
                .text(format!("{} Hello, World!", item.index))
        }

        VirtualScrollView::new(row).length(30usize).item_size(50.)
    }

    let mut test = launch_test(virtual_scroll_view_wheel_app);
    test.sync_and_update();
    let scrollview = test.query(&find::role(AccessibilityRole::ScrollView)).get();
    let content = scrollview.children()[0].children()[0].children();

    assert_eq!(content.len(), 11);

    // Check that visible items are from indexes 0 to 10, because 500 / 50 = 10 + 1 (for smooth scrolling) = 11.
    for (n, i) in (0..11).enumerate() {
        let child = &content[n];
        assert_eq!(
            Label::try_downcast(&*child.element()).unwrap().text,
            format!("{i} Hello, World!").as_str()
        );
    }

    test.scroll_at((5., 5.), (0., -300.));

    let content = scrollview.children()[0].children()[0].children();
    assert_eq!(content.len(), 11);

    // It has scrolled 300 pixels, which equals to 6 items because 300 / 50 = 6
    // So we must start checking from 6 to +10, 16 in this case because 6 + 10 = 16 + 1 (for smooth scrolling) = 17.
    for (n, i) in (6..17).enumerate() {
        let child = &content[n];
        assert_eq!(
            Label::try_downcast(&*child.element()).unwrap().text,
            format!("{i} Hello, World!").as_str()
        );
    }
}

#[test]
pub fn virtual_scroll_view_smooth_scrolling() {
    fn virtual_scroll_view_smooth_app() -> impl IntoElement {
        VirtualScrollView::new(|item, _| {
            label()
                .key(item.index)
                .height(Size::px(50.))
                .text(format!("{} Hello, World!", item.index))
        })
        .length(30usize)
        .item_size(50.)
    }

    let mut test = launch_test(virtual_scroll_view_smooth_app);
    test.sync_and_update();
    let scrollview = test.query(&find::role(AccessibilityRole::ScrollView)).get();

    test.send_event(PlatformEvent::Wheel {
        name: WheelEventName::Wheel,
        scroll: (0., -300.).into(),
        cursor: (5., 5.).into(),
        delta: WheelDelta::Line,
        source: WheelSource::Wheel,
        phase: TouchPhase::Moved,
    });
    test.sync_and_update();

    // A line-based wheel scroll animates, so the first item is still rendered
    let content = scrollview.children()[0].children()[0].children();
    assert_eq!(
        Label::try_downcast(&*content[0].element()).unwrap().text,
        "0 Hello, World!"
    );

    test.poll(Duration::from_millis(16), Duration::from_secs(1));

    // The animation has settled, so the visible items start at 300 / 50 = 6
    let content = scrollview.children()[0].children()[0].children();
    assert_eq!(
        Label::try_downcast(&*content[0].element()).unwrap().text,
        "6 Hello, World!"
    );
}

#[test]
pub fn virtual_scroll_view_scrollbar() {
    fn virtual_scroll_view_scrollbar_app() -> impl IntoElement {
        VirtualScrollView::new(|item, _| {
            label()
                .key(item.index)
                .height(Size::px(50.))
                .text(format!("{} Hello, World!", item.index))
        })
        .length(30usize)
        .item_size(50.)
    }

    let mut test = launch_test(virtual_scroll_view_scrollbar_app);
    test.animation_clock().disable();
    test.sync_and_update();
    let scrollview = test.query(&find::role(AccessibilityRole::ScrollView)).get();
    let content = scrollview.children()[0].children()[0].children();

    assert_eq!(content.len(), 11);

    // Check that visible items are from indexes 0 to 10, because 500 / 50 = 10 + 1 (for smooth scrolling) = 11.
    for (n, i) in (0..11).enumerate() {
        let child = &content[n];
        assert_eq!(
            Label::try_downcast(&*child.element()).unwrap().text,
            format!("{i} Hello, World!").as_str()
        );
    }

    let focus_before_drag = test.sync_and_update().focus;
    test.move_cursor_to((495., 20.));
    test.sync_and_update();
    test.press_at((495., 20.));
    test.sync_and_update();
    test.move_cursor_to((495., 320.));
    test.sync_and_update();
    test.release_at((495., 320.));
    assert_eq!(test.sync_and_update().focus, focus_before_drag);

    let content = scrollview.children()[0].children()[0].children();
    assert_eq!(content.len(), 11);

    // It has dragged the scrollbar 300 pixels
    for (n, i) in (18..29).enumerate() {
        let child = &content[n];
        assert_eq!(
            Label::try_downcast(&*child.element()).unwrap().text,
            format!("{i} Hello, World!").as_str()
        );
    }

    let scrollview_id = scrollview.element().accessibility().a11y_id.unwrap();
    test.run_in(|| scrollview_id.request_focus());
    assert_eq!(test.sync_and_update().focus, scrollview_id);

    // Scroll up with arrows
    for _ in 0..11 {
        test.press_key(Key::Named(NamedKey::ArrowUp));
        test.poll_n(Duration::from_millis(1), 5);
    }

    let content = scrollview.children()[0].children()[0].children();
    assert_eq!(content.len(), 11);

    for (n, i) in (0..11).enumerate() {
        let child = &content[n];
        assert_eq!(
            Label::try_downcast(&*child.element()).unwrap().text,
            format!("{i} Hello, World!").as_str()
        );
    }

    // Scroll to the bottom with arrows
    test.press_key(Key::Named(NamedKey::End));
    test.poll_n(Duration::from_millis(1), 5);

    let content = scrollview.children()[0].children()[0].children();
    assert_eq!(content.len(), 10);

    for (n, i) in (20..30).enumerate() {
        let child = &content[n];
        assert_eq!(
            Label::try_downcast(&*child.element()).unwrap().text,
            format!("{i} Hello, World!").as_str()
        );
    }
}

#[test]
pub fn virtual_scroll_view_max_height() {
    fn virtual_scroll_view_max_height_app() -> impl IntoElement {
        VirtualScrollView::new(|item, _| {
            label()
                .key(item.index)
                .height(Size::px(item.size))
                .text(format!("{} Hello, World!", item.index))
        })
        .length(30usize)
        .item_size(50.)
        .max_height(Size::px(250.))
    }

    let mut test = launch_test(virtual_scroll_view_max_height_app);
    test.sync_and_update();
    let scrollview = test.query(&find::role(AccessibilityRole::ScrollView)).get();

    // Capped at 250 by max_height
    assert_eq!(scrollview.layout().area.height(), 250.);

    let content = scrollview.children()[0].children()[0].children();

    // 250 / 50 = 5 + 1 (for smooth scrolling) = 6
    assert_eq!(content.len(), 6);

    for (n, i) in (0..6).enumerate() {
        let child = &content[n];
        assert_eq!(
            Label::try_downcast(&*child.element()).unwrap().text,
            format!("{i} Hello, World!").as_str()
        );
    }

    test.scroll_at((5., 5.), (0., -300.));

    let content = scrollview.children()[0].children()[0].children();
    assert_eq!(content.len(), 6);

    // Scrolled 300 pixels, 300 / 50 = 6 items
    for (n, i) in (6..12).enumerate() {
        let child = &content[n];
        assert_eq!(
            Label::try_downcast(&*child.element()).unwrap().text,
            format!("{i} Hello, World!").as_str()
        );
    }
}

#[test]
pub fn virtual_scroll_view_min_height() {
    fn virtual_scroll_view_min_height_app() -> impl IntoElement {
        rect().width(Size::fill()).height(Size::px(100.)).child(
            VirtualScrollView::new(|item, _| {
                label()
                    .key(item.index)
                    .height(Size::px(item.size))
                    .text(format!("{} Hello, World!", item.index))
            })
            .length(30usize)
            .item_size(50.)
            .min_height(Size::px(300.)),
        )
    }

    let mut test = launch_test(virtual_scroll_view_min_height_app);
    test.sync_and_update();
    let scrollview = test.query(&find::role(AccessibilityRole::ScrollView)).get();

    // Grown to 300 by min_height despite the 100 from the parent
    assert_eq!(scrollview.layout().area.height(), 300.);

    let content = scrollview.children()[0].children()[0].children();

    // 300 / 50 = 6 + 1 (for smooth scrolling) = 7
    assert_eq!(content.len(), 7);

    for (n, i) in (0..7).enumerate() {
        let child = &content[n];
        assert_eq!(
            Label::try_downcast(&*child.element()).unwrap().text,
            format!("{i} Hello, World!").as_str()
        );
    }
}

#[test]
pub fn virtual_scroll_view_max_height_window_percent() {
    fn app() -> impl IntoElement {
        VirtualScrollView::new(|item, _| {
            label()
                .key(item.index)
                .height(Size::px(item.size))
                .text(format!("{} Hello, World!", item.index))
        })
        .length(30usize)
        .item_size(100.)
        .height(Size::fill())
        .max_height(Size::window_percent(50.))
    }

    let mut test = launch_test(app);
    test.sync_and_update();
    let scrollview = test.query(&find::role(AccessibilityRole::ScrollView)).get();

    // Capped at half of the 500 window
    assert_eq!(scrollview.layout().area.height(), 250.);

    let content = scrollview.children()[0].children()[0].children();
    // Built items must cover the whole viewport
    assert!(content.len() * 100 >= 250);

    // Scroll to the end, last item must be reachable
    test.scroll_at((5., 5.), (0., -10000.));
    let content = scrollview.children()[0].children()[0].children();
    assert_eq!(
        Label::try_downcast(&*content[content.len() - 1].element())
            .unwrap()
            .text,
        "29 Hello, World!"
    );
}

#[test]
pub fn virtual_scroll_view_controlled() {
    fn virtual_scroll_view_controlled_app() -> impl IntoElement {
        let scroll_controller = use_scroll_controller(ScrollConfig::default);

        rect()
            .horizontal()
            .content(Content::Flex)
            .child(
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
                .item_size(50.)
                .width(Size::flex(1.)),
            )
            .child(
                VirtualScrollView::new_controlled(
                    |item, _| {
                        label()
                            .key(item.index)
                            .height(Size::px(50.))
                            .text(format!("{} Second View", item.index))
                    },
                    scroll_controller,
                )
                .length(30usize)
                .item_size(50.)
                .width(Size::flex(1.)),
            )
    }

    let mut test = launch_test(virtual_scroll_view_controlled_app);
    test.sync_and_update();

    let scrollviews = test.query(&find::role(AccessibilityRole::ScrollView)).all();
    let scrollview1 = &scrollviews[0];
    let scrollview2 = &scrollviews[1];

    let content1 = scrollview1.children()[0].children()[0].children();
    let content2 = scrollview2.children()[0].children()[0].children();

    // Both views should start at the same position
    assert_eq!(
        Label::try_downcast(&*content1[0].element()).unwrap().text,
        "0 Hello, World!"
    );
    assert_eq!(
        Label::try_downcast(&*content2[0].element()).unwrap().text,
        "0 Second View"
    );

    // Scroll the first view
    test.scroll_at((100., 100.), (0., -300.));

    let content1 = scrollview1.children()[0].children()[0].children();
    let content2 = scrollview2.children()[0].children()[0].children();

    // Both views should have scrolled together (controlled)
    // 300 pixels / 50 per item = 6 items scrolled
    assert_eq!(
        Label::try_downcast(&*content1[0].element()).unwrap().text,
        "6 Hello, World!"
    );
    assert_eq!(
        Label::try_downcast(&*content2[0].element()).unwrap().text,
        "6 Second View"
    );

    // Scroll the second view
    test.scroll_at((400., 100.), (0., -150.));

    let content1 = scrollview1.children()[0].children()[0].children();
    let content2 = scrollview2.children()[0].children()[0].children();

    // Both views should have scrolled together again
    // Additional 150 pixels / 50 per item = 3 more items = 9 total
    assert_eq!(
        Label::try_downcast(&*content1[0].element()).unwrap().text,
        "9 Hello, World!"
    );
    assert_eq!(
        Label::try_downcast(&*content2[0].element()).unwrap().text,
        "9 Second View"
    );
}

#[test]
pub fn virtual_scroll_view_closure_item_size() {
    fn virtual_scroll_view_closure_app() -> impl IntoElement {
        VirtualScrollView::new(|item, _| {
            label()
                .key(item.index)
                .height(Size::px(item.size))
                .text(format!("{}:{}", item.index, item.size))
        })
        .length(30usize)
        .item_size(|index: usize| if index.is_multiple_of(2) { 100. } else { 50. })
    }

    let mut test = launch_test(virtual_scroll_view_closure_app);
    test.sync_and_update();
    let scrollview = test.query(&find::role(AccessibilityRole::ScrollView)).get();
    let content = scrollview.children()[0].children()[0].children();

    // Heights accumulate as 100, 150, 250, 300, 400, 450, 550, so the 7th item
    // is the one that crosses the 500px viewport. The closure size also reaches the builder.
    assert_eq!(content.len(), 7);

    let expected = ["0:100", "1:50", "2:100", "3:50", "4:100", "5:50", "6:100"];
    for (child, text) in content.iter().zip(expected) {
        assert_eq!(Label::try_downcast(&*child.element()).unwrap().text, text);
    }

    // Scrolling 300 pixels lands on index 4, since 100 + 50 + 100 + 50 = 300.
    test.scroll_at((5., 5.), (0., -300.));

    let content = scrollview.children()[0].children()[0].children();
    assert_eq!(content.len(), 7);
    assert_eq!(
        Label::try_downcast(&*content[0].element()).unwrap().text,
        "4:100"
    );
}

#[test]
pub fn virtual_scroll_view_closure_item_size_horizontal() {
    fn virtual_scroll_view_closure_horizontal_app() -> impl IntoElement {
        VirtualScrollView::new(|item, _| {
            label()
                .key(item.index)
                .width(Size::px(item.size))
                .text(format!("{}:{}", item.index, item.size))
        })
        .length(30usize)
        .item_size(|index: usize| if index.is_multiple_of(2) { 120. } else { 60. })
        .direction(Direction::Horizontal)
    }

    let mut test = launch_test(virtual_scroll_view_closure_horizontal_app);
    test.sync_and_update();
    let scrollview = test.query(&find::role(AccessibilityRole::ScrollView)).get();
    let content = scrollview.children()[0].children()[0].children();

    // Widths accumulate as 120, 180, 300, 360, 480, 540, so 6 items cover the 500px viewport.
    assert_eq!(content.len(), 6);

    let expected = ["0:120", "1:60", "2:120", "3:60", "4:120", "5:60"];
    for (child, text) in content.iter().zip(expected) {
        assert_eq!(Label::try_downcast(&*child.element()).unwrap().text, text);
    }
}

#[test]
pub fn virtual_scroll_view_keyboard_navigation() {
    fn virtual_scroll_view_keyboard_app() -> impl IntoElement {
        VirtualScrollView::new(|item, _| {
            label()
                .key(item.index)
                .height(Size::px(50.))
                .text(format!("{} Hello, World!", item.index))
        })
        .length(30usize)
        .item_size(50.)
    }

    let mut test = launch_test(virtual_scroll_view_keyboard_app);
    test.animation_clock().disable();
    test.sync_and_update();

    let scrollview = test.query(&find::role(AccessibilityRole::ScrollView)).get();
    let content = scrollview.children()[0].children()[0].children();

    assert_eq!(content.len(), 11);

    // Check initial position
    assert_eq!(
        Label::try_downcast(&*content[0].element()).unwrap().text,
        "0 Hello, World!"
    );

    let root_focus = test.sync_and_update().focus;
    test.click_at((10., 10.));
    assert_eq!(test.sync_and_update().focus, root_focus);

    let content = scrollview.children()[0].children()[0].children();
    assert_eq!(
        Label::try_downcast(&*content[0].element()).unwrap().text,
        "0 Hello, World!"
    );

    // Press ArrowDown multiple times
    for _ in 0..5 {
        test.press_key(Key::Named(NamedKey::ArrowDown));
    }
    test.poll(Duration::from_millis(1), Duration::from_millis(20));

    let content = scrollview.children()[0].children()[0].children();

    // Should have scrolled down
    assert_eq!(
        Label::try_downcast(&*content[0].element()).unwrap().text,
        "10 Hello, World!"
    );

    // Press ArrowUp to scroll back up
    for _ in 0..3 {
        test.press_key(Key::Named(NamedKey::ArrowUp));
    }
    test.poll(Duration::from_millis(1), Duration::from_millis(20));

    let content = scrollview.children()[0].children()[0].children();

    assert_eq!(
        Label::try_downcast(&*content[0].element()).unwrap().text,
        "4 Hello, World!"
    );

    // Press End to jump to bottom
    test.press_key(Key::Named(NamedKey::End));
    test.poll(Duration::from_millis(1), Duration::from_millis(20));

    let content = scrollview.children()[0].children()[0].children();

    // At the end, should show last items
    assert_eq!(
        Label::try_downcast(&*content[content.len() - 1].element())
            .unwrap()
            .text,
        "29 Hello, World!"
    );

    // Press Home to jump to top
    test.press_key(Key::Named(NamedKey::Home));
    test.poll(Duration::from_millis(1), Duration::from_millis(20));

    let content = scrollview.children()[0].children()[0].children();

    assert_eq!(
        Label::try_downcast(&*content[0].element()).unwrap().text,
        "0 Hello, World!"
    );
}

#[test]
pub fn virtual_scroll_view_keyboard_navigation_horizontal() {
    fn virtual_scroll_view_horizontal_app() -> impl IntoElement {
        VirtualScrollView::new(|item, _| {
            label()
                .key(item.index)
                .width(Size::px(50.))
                .text(format!("{}", item.index))
        })
        .length(30usize)
        .item_size(50.)
        .horizontal()
    }

    let mut test = launch_test(virtual_scroll_view_horizontal_app);
    test.animation_clock().disable();
    test.sync_and_update();

    let scrollview = test.query(&find::role(AccessibilityRole::ScrollView)).get();
    let content = scrollview.children()[0].children()[0].children();

    assert_eq!(content.len(), 11);

    // Check initial position
    assert_eq!(
        Label::try_downcast(&*content[0].element()).unwrap().text,
        "0"
    );

    let scrollview_id = scrollview.element().accessibility().a11y_id.unwrap();
    test.run_in(|| scrollview_id.request_focus());
    assert_eq!(test.sync_and_update().focus, scrollview_id);

    let content = scrollview.children()[0].children()[0].children();

    // Should still be at the start
    assert_eq!(
        Label::try_downcast(&*content[0].element()).unwrap().text,
        "0"
    );

    // Press ArrowRight multiple times
    for _ in 0..5 {
        test.press_key(Key::Named(NamedKey::ArrowRight));
    }
    test.poll_n(Duration::from_millis(1), 5);

    let content = scrollview.children()[0].children()[0].children();

    // Should have scrolled right
    assert_eq!(
        Label::try_downcast(&*content[0].element()).unwrap().text,
        "10"
    );

    // Press ArrowLeft to scroll back
    for _ in 0..3 {
        test.press_key(Key::Named(NamedKey::ArrowLeft));
    }
    test.poll_n(Duration::from_millis(1), 5);

    let content = scrollview.children()[0].children()[0].children();

    assert_eq!(
        Label::try_downcast(&*content[0].element()).unwrap().text,
        "4"
    );

    // Press End to jump to the right
    test.press_key(Key::Named(NamedKey::End));
    test.poll_n(Duration::from_millis(1), 5);

    let content = scrollview.children()[0].children()[0].children();

    assert_eq!(
        Label::try_downcast(&*content[content.len() - 1].element())
            .unwrap()
            .text,
        "29"
    );

    // Press Home to jump to the left
    test.press_key(Key::Named(NamedKey::Home));
    test.poll_n(Duration::from_millis(1), 5);

    let content = scrollview.children()[0].children()[0].children();

    assert_eq!(
        Label::try_downcast(&*content[0].element()).unwrap().text,
        "0"
    );
}
