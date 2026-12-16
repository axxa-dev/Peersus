use std::time::Duration;

use freya::prelude::*;
use freya_core::elements::label::LabelElement;
use freya_testing::prelude::*;

#[test]
fn scroll_drag_only_cancels_press_when_content_overflows() {
    for (virtualized, length) in [(false, 1usize), (false, 20), (true, 1), (true, 20)] {
        let (mut test, (presses, controller)) = TestingRunner::new(
            move || {
                let mut presses = use_consume::<State<usize>>();
                let controller = use_consume::<ScrollController>();
                let button = move |index| {
                    Button::new()
                        .key(index)
                        .height(Size::px(150.))
                        .on_press(move |_| *presses.write() += 1)
                        .child(format!("Button {index}"))
                        .into_element()
                };

                if virtualized {
                    VirtualScrollView::new_controlled(move |item, _| button(item.index), controller)
                        .length(length)
                        .item_size(150.)
                        .into_element()
                } else {
                    ScrollView::new_controlled(controller)
                        .children((0..length).map(button))
                        .into_element()
                }
            },
            (500., 500.).into(),
            |runner| {
                let presses = runner.provide_root_context(|| State::create(0usize));
                let controller = runner.provide_root_context(|| ScrollController::new(0., 0.));
                (presses, controller)
            },
            1.,
        );
        test.sync_and_update();

        test.press_touch_at((40., 80.));
        test.move_touch_to((40., 50.));
        assert_eq!(
            test.run_in(|| controller.position().peek().y) > 0.,
            length > 1
        );
        test.release_touch_at((40., 50.));
        assert_eq!(*presses.peek(), usize::from(length == 1));
    }
}

#[test]
fn nested_scroll_drag_ownership() {
    for virtualized in [false, true] {
        for (direction, content, start, movement, inner_scrolls) in [
            (
                Direction::Horizontal,
                (200., 100.),
                (0, 0),
                (1., -10.),
                false,
            ),
            (
                Direction::Horizontal,
                (1500., 100.),
                (0, 0),
                (1., -10.),
                false,
            ),
            (
                Direction::Horizontal,
                (1500., 100.),
                (0, 0),
                (-10., -1.),
                true,
            ),
            (Direction::Vertical, (200., 1000.), (0, 0), (0., -10.), true),
            (
                Direction::Vertical,
                (200., 1000.),
                (200, 0),
                (0., 10.),
                false,
            ),
            (
                Direction::Vertical,
                (200., 1000.),
                (200, 900),
                (0., -10.),
                false,
            ),
            (
                Direction::Vertical,
                (200., 1000.),
                (200, 900),
                (0., 10.),
                true,
            ),
        ] {
            let (page_start, inner_start) = start;
            let (mut test, (mut page, mut inner)) = TestingRunner::new(
                move || {
                    let (page, inner) = use_consume::<(ScrollController, ScrollController)>();
                    let row = move |index| {
                        if index == 3 {
                            ScrollView::new_controlled(inner)
                                .key(index)
                                .direction(direction)
                                .width(Size::fill())
                                .height(Size::px(100.))
                                .child(
                                    rect()
                                        .width(Size::px(content.0))
                                        .height(Size::px(content.1)),
                                )
                                .into_element()
                        } else {
                            rect()
                                .key(index)
                                .width(Size::fill())
                                .height(Size::px(100.))
                                .into_element()
                        }
                    };
                    if virtualized {
                        VirtualScrollView::new_controlled(move |item, _| row(item.index), page)
                            .length(10usize)
                            .item_size(100.)
                            .into_element()
                    } else {
                        ScrollView::new_controlled(page)
                            .children((0..10).map(row))
                            .into_element()
                    }
                },
                (500., 500.).into(),
                |runner| {
                    runner.provide_root_context(|| {
                        (
                            ScrollController::new(0., page_start as f64),
                            ScrollController::new(0., inner_start as f64),
                        )
                    })
                },
                1.,
            );
            test.sync_and_update();
            test.sync_and_update();
            let position = |test: &TestingRunner, controller: ScrollController| {
                test.run_in(|| {
                    let position = *controller.position().read();
                    (position.x as i32, position.y as i32)
                })
            };

            assert_eq!(position(&test, page), (0, page_start));
            assert_eq!(position(&test, inner), (0, inner_start));

            let past_slop = |moved: f64, step: i32| {
                let moved = moved as i32 * step;
                moved.signum() * (moved.abs() - 8).max(0)
            };
            let press = (400., 350. - page_start as f64);
            test.press_touch_at(press);
            for step in 1..=3 {
                test.move_touch_to((
                    press.0 + movement.0 * step as f64,
                    press.1 + movement.1 * step as f64,
                ));
                let expected_inner = if !inner_scrolls {
                    (0, inner_start)
                } else if direction == Direction::Horizontal {
                    (-past_slop(movement.0, step), inner_start)
                } else {
                    (0, inner_start - past_slop(movement.1, step))
                };
                assert_eq!(position(&test, inner), expected_inner);
                assert_eq!(
                    position(&test, page),
                    (
                        0,
                        page_start
                            - if inner_scrolls {
                                0
                            } else {
                                past_slop(movement.1, step)
                            }
                    )
                );
            }
            test.release_touch_at((press.0 + movement.0 * 3., press.1 + movement.1 * 3.));

            test.run_in(|| {
                page.stop();
                inner.stop();
            });
            test.sync_and_update();

            // Start a new drag outside the inner view.
            let inner_before = position(&test, inner);
            let page_before = position(&test, page);
            test.press_touch_at((400., 450.));
            test.move_touch_to((370., 450.));
            assert_eq!(position(&test, inner), inner_before);
            assert_eq!(position(&test, page).0, page_before.0);
            test.move_touch_to((370., 420.));
            assert_eq!(position(&test, inner), inner_before);
            assert_eq!(position(&test, page).1, page_before.1 + 30 - 8);
            test.release_touch_at((370., 420.));
        }
    }
}

#[test]
fn scroll_view_auto_hide_scrollbars() {
    for auto_hide_scrollbars in [true, false] {
        let mut test = launch_test(move || {
            ScrollView::new()
                .auto_hide_scrollbars(auto_hide_scrollbars)
                .scrollbar(move |context: ScrollBarContext| {
                    assert_eq!(context.auto_hide_scrollbars, auto_hide_scrollbars);
                    ScrollBar::new(context)
                })
                .child(rect().width(Size::px(1000.)).height(Size::px(1000.)))
        });
        test.sync_and_update();
        let scrollbars = test
            .query(&find::predicate("scrollbar layer", |_, element| {
                Rect::try_downcast(element).is_some_and(|rect| rect.relative_layer == 999.into())
            }))
            .all();
        assert_eq!(scrollbars.len(), 2);
        for scrollbar in &scrollbars {
            assert!(scrollbar.layout().area.width() > 0.);
            assert!(scrollbar.layout().area.height() > 0.);
        }

        test.poll(Duration::from_millis(20), Duration::from_millis(1000));

        for scrollbar in &scrollbars {
            assert_eq!(scrollbar.layout().area.width() > 0., !auto_hide_scrollbars);
            assert_eq!(scrollbar.layout().area.height() > 0., !auto_hide_scrollbars);
            assert_eq!(scrollbar.children().is_empty(), auto_hide_scrollbars);
        }
    }
}

#[test]
fn scroll_view_mixed_auto_hide_scrollbars() {
    fn app() -> impl IntoElement {
        rect()
            .child(
                ScrollView::new().height(Size::percent(50.)).child(
                    rect().spacing(6.).children(
                        (0..30).map(|_| rect().width(Size::fill()).height(Size::px(80.))),
                    ),
                ),
            )
            .child(
                ScrollView::new()
                    .auto_hide_scrollbars(false)
                    .height(Size::percent(50.))
                    .child(rect().horizontal().spacing(6.).children(
                        (0..30).map(|_| rect().width(Size::px(80.)).height(Size::fill())),
                    )),
            )
    }

    let mut test = launch_test(app);
    test.sync_and_update();
    let scrollbars = test
        .query(&find::predicate("scrollbar layer", |_, element| {
            Rect::try_downcast(element).is_some_and(|rect| rect.relative_layer == 999.into())
        }))
        .all();
    assert_eq!(scrollbars.len(), 2);
    test.move_cursor_to((495., 20.));
    test.sync_and_update();
    test.poll(Duration::from_millis(20), Duration::from_secs(2));
    for scrollbar in &scrollbars {
        assert!(scrollbar.layout().area.width() > 0.);
        assert!(!scrollbar.children().is_empty());
    }

    test.move_cursor_to((100., 100.));
    test.sync_and_update();
    test.poll(Duration::from_millis(20), Duration::from_secs(2));

    let visible_scrollbars = scrollbars
        .iter()
        .filter(|scrollbar| scrollbar.layout().area.width() > 0.)
        .collect::<Vec<_>>();
    for scrollbar in &scrollbars {
        if scrollbar.layout().area.width() == 0. {
            assert!(scrollbar.children().is_empty());
        }
    }
    assert_eq!(visible_scrollbars.len(), 1);
    assert!(visible_scrollbars[0].layout().area.width() > 20.);
    assert_eq!(visible_scrollbars[0].layout().area.height(), 20.);
}

#[test]
pub fn scroll_view_wheel() {
    fn scroll_view_wheel_app() -> impl IntoElement {
        ScrollView::new()
            .child(rect().height(Size::px(200.)).width(Size::px(200.)))
            .child(rect().height(Size::px(200.)).width(Size::px(200.)))
            .child(rect().height(Size::px(200.)).width(Size::px(200.)))
            .child(rect().height(Size::px(200.)).width(Size::px(200.)))
    }

    let mut test = launch_test(scroll_view_wheel_app);
    let scrollview = test.query(&find::role(AccessibilityRole::ScrollView)).get();
    let content = scrollview.children()[0].children()[0].children();

    // Only the first three items are visible
    // Scrollview height is 500 and the user hasn't scrolled yet
    assert!(content[0].is_visible()); // 1. 0   -> 200, 200 < 500
    assert!(content[1].is_visible()); // 2. 200 -> 400, 200 < 500
    assert!(content[2].is_visible()); // 3. 400 -> 600, 400 < 500
    assert!(!content[3].is_visible()); // 4. 600 -> 800, 600 is NOT < 500, which means it is not visible.

    test.scroll_at((5., 5.), (0., -300.));

    // Only the last three items are visible
    // Scrollview height is 500 but the user has scrolled 300 pixels
    assert!(!content[0].is_visible()); // 1. 0   -> 200, 200 is NOT > 300, which means it is not visible.
    assert!(content[1].is_visible()); // 2. 200 -> 400, 400 > 300
    assert!(content[2].is_visible()); // 3. 400 -> 600, 600 > 300
    assert!(content[3].is_visible()); // 4. 600 -> 800, 800 > 300
}

#[test]
fn shift_wheel_on_horizontal_scroll_views() {
    for virtualized in [false, true] {
        for (shift, invert, delta, movement, expected) in [
            (false, false, WheelDelta::Line, (0., -53.), 0.),
            (false, false, WheelDelta::Line, (-53., 0.), 53.),
            (true, false, WheelDelta::Line, (0., -53.), 53.),
            (true, false, WheelDelta::Line, (-53., 0.), 53.),
            (true, false, WheelDelta::Line, (-53., -26.), 53.),
            (true, false, WheelDelta::Custom, (0., -53.), 0.),
            (false, true, WheelDelta::Line, (0., -53.), 53.),
            (true, true, WheelDelta::Line, (0., -53.), 0.),
        ] {
            let (mut test, controller) = TestingRunner::new(
                move || {
                    let controller = use_consume::<ScrollController>();
                    let item = || rect().width(Size::px(200.)).height(Size::px(100.));
                    if virtualized {
                        VirtualScrollView::new_controlled(
                            move |_, _| item().into_element(),
                            controller,
                        )
                        .length(8usize)
                        .item_size(200.)
                        .horizontal()
                        .invert_scroll_wheel(invert)
                        .into_element()
                    } else {
                        ScrollView::new_controlled(controller)
                            .horizontal()
                            .invert_scroll_wheel(invert)
                            .children((0..8).map(|_| item()))
                            .into_element()
                    }
                },
                (500., 200.).into(),
                |runner| runner.provide_root_context(|| ScrollController::new(0., 0.)),
                1.,
            );
            test.sync_and_update();
            test.move_cursor_to((25., 25.));
            if shift {
                test.send_event(PlatformEvent::Keyboard {
                    name: KeyboardEventName::KeyDown,
                    key: Key::Named(NamedKey::Shift),
                    code: Code::ShiftLeft,
                    modifiers: Modifiers::SHIFT,
                });
                test.sync_and_update();
            }
            test.send_event(PlatformEvent::Wheel {
                name: WheelEventName::Wheel,
                scroll: movement.into(),
                cursor: (25., 25.).into(),
                delta,
                source: if delta == WheelDelta::Custom {
                    WheelSource::Unknown
                } else {
                    WheelSource::Wheel
                },
                phase: TouchPhase::Moved,
            });
            test.sync_and_update();
            assert_eq!(
                test.run_in(|| controller.position().peek().x),
                expected,
                "virtualized={virtualized}, shift={shift}, invert={invert}, delta={delta:?}, movement={movement:?}"
            );
        }
    }
}

#[test]
pub fn scroll_view_smooth_scrolling() {
    fn scroll_view_smooth_scrolling_app() -> impl IntoElement {
        ScrollView::new()
            .child(rect().height(Size::px(200.)).width(Size::px(200.)))
            .child(rect().height(Size::px(200.)).width(Size::px(200.)))
            .child(rect().height(Size::px(200.)).width(Size::px(200.)))
            .child(rect().height(Size::px(200.)).width(Size::px(200.)))
    }

    let mut test = launch_test(scroll_view_smooth_scrolling_app);
    let scrollview = test.query(&find::role(AccessibilityRole::ScrollView)).get();
    let content = scrollview.children()[0].children()[0].children();

    test.send_event(PlatformEvent::Wheel {
        name: WheelEventName::Wheel,
        scroll: (0., -300.).into(),
        cursor: (5., 5.).into(),
        delta: WheelDelta::Line,
        source: WheelSource::Wheel,
        phase: TouchPhase::Moved,
    });
    test.sync_and_update();

    // A line-based wheel scroll animates, so nothing has moved yet
    assert!(content[0].is_visible());
    assert!(!content[3].is_visible());

    test.poll(Duration::from_millis(16), Duration::from_secs(1));

    // The animation has settled on the destination
    assert!(!content[0].is_visible());
    assert!(content[3].is_visible());
}

#[test]
pub fn scroll_view_hover_updates_on_scroll() {
    fn scroll_view_hover_app() -> impl IntoElement {
        let mut hovered = use_state(|| None::<usize>);

        rect()
            .child(
                label()
                    .height(Size::px(100.))
                    .text(format!("hovered {:?}", hovered())),
            )
            .child(
                ScrollView::new()
                    .height(Size::px(400.))
                    .children((0..4).map(|i| {
                        rect()
                            .key(i)
                            .height(Size::px(200.))
                            .width(Size::px(200.))
                            .on_pointer_enter(move |_| hovered.set(Some(i)))
                    })),
            )
    }

    let mut test = launch_test(scroll_view_hover_app);

    let hovered_label = |test: &TestingRunner| {
        test.query(&find::element_type::<LabelElement>())
            .first()
            .and_then(|node| node.text())
            .unwrap()
    };

    assert_eq!(hovered_label(&test), "hovered None");

    test.move_cursor_to((100., 350.));
    test.sync_and_update();
    assert_eq!(hovered_label(&test), "hovered Some(1)");

    // Scrolling moves the third item under the cursor
    test.scroll_at((100., 350.), (0., -300.));
    assert_eq!(hovered_label(&test), "hovered Some(2)");
}

#[test]
pub fn scroll_view_scrollbar() {
    fn scroll_view_scrollbar_app() -> impl IntoElement {
        ScrollView::new()
            .child(rect().height(Size::px(200.)).width(Size::px(200.)))
            .child(rect().height(Size::px(200.)).width(Size::px(200.)))
            .child(rect().height(Size::px(200.)).width(Size::px(200.)))
            .child(rect().height(Size::px(200.)).width(Size::px(200.)))
    }

    let mut test = launch_test(scroll_view_scrollbar_app);
    test.animation_clock().disable();
    let scrollview = test.query(&find::role(AccessibilityRole::ScrollView)).get();
    let content = scrollview.children()[0].children()[0].children();

    // Only the first three items are visible
    // Scrollview height is 500 and the user hasn't scrolled yet
    assert!(content[0].is_visible()); // 1. 0   -> 200, 200 < 500
    assert!(content[1].is_visible()); // 2. 200 -> 400, 200 < 500
    assert!(content[2].is_visible()); // 3. 400 -> 600, 400 < 500
    assert!(!content[3].is_visible()); // 4. 600 -> 800, 600 is NOT < 500, which means it is not visible.

    let focus_before_drag = test.sync_and_update().focus;
    test.move_cursor_to((495., 20.));
    test.sync_and_update();
    test.press_at((495., 20.));
    test.sync_and_update();
    test.move_cursor_to((495., 320.));
    test.sync_and_update();
    test.release_at((495., 320.));
    assert_eq!(test.sync_and_update().focus, focus_before_drag);

    // Only the last three items are visible
    // Scrollview height is 500 but the user has dragged the scrollbar 300 pixels
    assert!(!content[0].is_visible()); // 1. 0   -> 200, 200 is NOT > 300, which means it is not visible.
    assert!(content[1].is_visible()); // 2. 200 -> 400, 400 > 300
    assert!(content[2].is_visible()); // 3. 400 -> 600, 600 > 300
    assert!(content[3].is_visible()); // 4. 600 -> 800, 800 > 300

    let scrollview_id = scrollview.element().accessibility().a11y_id.unwrap();
    test.run_in(|| scrollview_id.request_focus());
    assert_eq!(test.sync_and_update().focus, scrollview_id);

    // Scroll up with arrows
    for _ in 0..5 {
        test.press_key(Key::Named(NamedKey::ArrowUp));
        test.poll_n(Duration::from_millis(1), 5);
    }

    assert!(content[0].is_visible());
    assert!(content[1].is_visible());
    assert!(content[2].is_visible());
    assert!(!content[3].is_visible());

    // Scroll to the bottom with arrows
    test.press_key(Key::Named(NamedKey::End));
    test.poll_n(Duration::from_millis(1), 5);

    assert!(!content[0].is_visible());
    assert!(content[1].is_visible());
    assert!(content[2].is_visible());
    assert!(content[3].is_visible());
}

#[test]
fn arrows_scroll_the_nearest_scroll_view_around_focus() {
    let focused_child = AccessibilityId(100);
    let (mut test, (outer, inner)) = TestingRunner::new(
        move || {
            let (outer, inner) = use_consume::<(ScrollController, ScrollController)>();
            let on_key_down = |event: Event<KeyboardEventData>| match event.key {
                Key::Named(NamedKey::End) => event.stop_propagation(),
                Key::Named(NamedKey::ArrowUp) => event.prevent_default(),
                _ => {}
            };
            ScrollView::new_controlled(outer)
                .height(Size::px(200.))
                .child(
                    ScrollView::new_controlled(inner)
                        .height(Size::px(100.))
                        .child(
                            rect()
                                .height(Size::px(120.))
                                .on_key_down(on_key_down)
                                .child(
                                    rect()
                                        .height(Size::px(20.))
                                        .a11y_id(focused_child)
                                        .a11y_focusable(true),
                                ),
                        ),
                )
                .child(rect().height(Size::px(300.)))
        },
        (300., 240.).into(),
        |runner| {
            runner.provide_root_context(|| {
                (ScrollController::new(0., 0.), ScrollController::new(0., 0.))
            })
        },
        1.,
    );
    test.animation_clock().disable();
    test.sync_and_update();
    test.move_cursor_to((10., 50.));
    let positions = || (outer.position().peek().y, inner.position().peek().y);
    test.press_key(Key::Named(NamedKey::ArrowDown));
    assert_eq!(test.run_in(positions), (0., 0.));

    test.run_in(|| focused_child.request_focus());
    assert_eq!(test.sync_and_update().focus, focused_child);
    test.move_cursor_to((10., 230.));

    test.press_key(Key::Named(NamedKey::End));
    assert_eq!(test.run_in(positions), (0., 0.));
    test.press_key(Key::Named(NamedKey::ArrowDown));
    assert_eq!(test.run_in(positions), (0., 20.));

    test.press_key(Key::Named(NamedKey::ArrowDown));
    assert_eq!(test.run_in(positions), (40., 20.));

    test.press_key(Key::Named(NamedKey::ArrowUp));
    assert_eq!(test.run_in(positions), (40., 20.));
    assert_eq!(test.sync_and_update().focus, focused_child);
}

#[test]
fn arrows_scroll_the_last_clicked_view_when_focus_is_at_the_root() {
    let (mut test, (upper, lower)) = TestingRunner::new(
        || {
            let (upper, lower) = use_consume::<(ScrollController, ScrollController)>();
            rect()
                .child(
                    ScrollView::new_controlled(upper)
                        .height(Size::px(100.))
                        .child(rect().height(Size::px(300.)).on_pointer_down(
                            |event: Event<PointerEventData>| {
                                event.stop_propagation();
                            },
                        )),
                )
                .child(
                    ScrollView::new_controlled(lower)
                        .height(Size::px(100.))
                        .child(rect().height(Size::px(300.))),
                )
                .child(rect().height(Size::px(40.)))
        },
        (300., 240.).into(),
        |runner| {
            runner.provide_root_context(|| {
                (ScrollController::new(0., 0.), ScrollController::new(0., 0.))
            })
        },
        1.,
    );
    test.animation_clock().disable();
    let root_focus = test.sync_and_update().focus;
    let down = Key::Named(NamedKey::ArrowDown);
    let positions = || (upper.position().peek().y, lower.position().peek().y);

    test.click_at((10., 50.));
    test.move_cursor_to((10., 150.));
    test.press_key(down.clone());
    assert_eq!(test.run_in(positions), (20., 0.));
    assert_eq!(test.sync_and_update().focus, root_focus);

    test.click_at((10., 150.));
    test.press_key(down.clone());
    assert_eq!(test.run_in(positions), (20., 20.));

    test.click_at((10., 220.));
    test.press_key(down.clone());
    assert_eq!(test.run_in(positions), (20., 20.));

    test.click_at((10., 150.));
    test.press_key(Key::Named(NamedKey::Tab));
    assert_ne!(test.sync_and_update().focus, root_focus);
    test.press_key(down);
    assert_eq!(test.run_in(positions), (40., 20.));
}

#[test]
fn scroll_views_page_and_jump_along_the_scrollable_axis() {
    for virtualized in [false, true] {
        for horizontal in [false, true] {
            let direction = if horizontal {
                Direction::Horizontal
            } else {
                Direction::Vertical
            };
            let (mut test, controller) = TestingRunner::new(
                move || {
                    let controller = use_consume::<ScrollController>();
                    if virtualized {
                        VirtualScrollView::new_controlled(
                            move |item, _| {
                                rect()
                                    .key(item.index)
                                    .width(if horizontal {
                                        Size::px(item.size)
                                    } else {
                                        Size::fill()
                                    })
                                    .height(if horizontal {
                                        Size::fill()
                                    } else {
                                        Size::px(item.size)
                                    })
                            },
                            controller,
                        )
                        .length(12usize)
                        .item_size(60.)
                        .direction(direction)
                        .into_element()
                    } else {
                        ScrollView::new_controlled(controller)
                            .child(
                                rect()
                                    .width(if horizontal {
                                        Size::px(720.)
                                    } else {
                                        Size::fill()
                                    })
                                    .height(if horizontal {
                                        Size::fill()
                                    } else {
                                        Size::px(720.)
                                    }),
                            )
                            .into_element()
                    }
                },
                (300., 200.).into(),
                |runner| runner.provide_root_context(|| ScrollController::new(0., 0.)),
                1.,
            );
            test.animation_clock().disable();
            test.sync_and_update();

            let scrollview = test.query(&find::role(AccessibilityRole::ScrollView)).get();
            let scrollview_id = scrollview.element().accessibility().a11y_id.unwrap();
            test.press_key(Key::Named(NamedKey::Tab));
            assert_eq!(test.sync_and_update().focus, scrollview_id);

            let (arrow, line, page) = if horizontal {
                (NamedKey::ArrowRight, 60., 300.)
            } else {
                (NamedKey::ArrowDown, 40., 200.)
            };
            let end = 720. - page;
            let space = Key::Character(" ".into());
            let no_modifiers = Modifiers::empty();
            for (key, modifiers, offset) in [
                (Key::Named(arrow), no_modifiers, line),
                (Key::Named(NamedKey::PageDown), no_modifiers, line + page),
                (Key::Named(NamedKey::PageUp), no_modifiers, line),
                (space.clone(), no_modifiers, line + page),
                (space.clone(), Modifiers::CONTROL, line + page),
                (space, Modifiers::SHIFT, line),
                (Key::Named(NamedKey::End), no_modifiers, end),
                (Key::Named(NamedKey::PageDown), no_modifiers, end),
                (Key::Named(NamedKey::Home), no_modifiers, 0.),
            ] {
                test.send_event(PlatformEvent::Keyboard {
                    name: KeyboardEventName::KeyDown,
                    key,
                    code: Code::Unidentified,
                    modifiers,
                });
                test.sync_and_update();
                let expected = if horizontal {
                    (offset, 0.)
                } else {
                    (0., offset)
                };
                assert_eq!(
                    test.run_in(|| *controller.position().peek()),
                    expected.into()
                );
            }
        }
    }
}

#[test]
pub fn scroll_view_drag_scrolling() {
    fn scroll_view_drag_scrolling_app() -> impl IntoElement {
        ScrollView::new()
            .drag_scrolling(true)
            .child(rect().height(Size::px(200.)).width(Size::px(200.)))
            .child(rect().height(Size::px(200.)).width(Size::px(200.)))
            .child(rect().height(Size::px(200.)).width(Size::px(200.)))
            .child(rect().height(Size::px(200.)).width(Size::px(200.)))
    }

    let mut test = launch_test(scroll_view_drag_scrolling_app);
    let scrollview = test.query(&find::role(AccessibilityRole::ScrollView)).get();
    let content = scrollview.children()[0].children()[0].children();

    // Initial state: first three items visible
    assert!(content[0].is_visible());
    assert!(content[1].is_visible());
    assert!(content[2].is_visible());
    assert!(!content[3].is_visible());

    // Simulate a touch drag: press down on content, drag upward (scroll down)
    test.press_touch_at((100., 400.));
    test.move_touch_to((100., 100.));
    test.release_touch_at((100., 100.));

    // After dragging 300px upward, first item should be hidden and last visible
    assert!(!content[0].is_visible());
    assert!(content[1].is_visible());
    assert!(content[2].is_visible());
    assert!(content[3].is_visible());
}

#[test]
pub fn scroll_view_drag_scrolling_release_stops() {
    fn scroll_view_drag_release_app() -> impl IntoElement {
        ScrollView::new()
            .drag_scrolling(true)
            .child(rect().height(Size::px(200.)).width(Size::px(200.)))
            .child(rect().height(Size::px(200.)).width(Size::px(200.)))
            .child(rect().height(Size::px(200.)).width(Size::px(200.)))
            .child(rect().height(Size::px(200.)).width(Size::px(200.)))
    }

    let mut test = launch_test(scroll_view_drag_release_app);
    let scrollview = test.query(&find::role(AccessibilityRole::ScrollView)).get();
    let content = scrollview.children()[0].children()[0].children();

    // Drag down a small amount, then release
    test.press_touch_at((100., 300.));
    test.move_touch_to((100., 200.));
    test.release_touch_at((100., 200.));

    // Scrolled 100px: all four items partially in view since content is 800px, viewport 500px
    assert!(content[0].is_visible());
    assert!(content[1].is_visible());
    assert!(content[2].is_visible());
    assert!(!content[3].is_visible());

    // Move touch further after releasing, should NOT scroll further
    test.move_touch_to((100., 50.));

    // Visibility should remain unchanged since drag ended on release
    assert!(content[0].is_visible());
    assert!(content[1].is_visible());
    assert!(content[2].is_visible());
    assert!(!content[3].is_visible());
}

#[test]
pub fn scroll_view_drag_scrolling_horizontal() {
    fn scroll_view_drag_horizontal_app() -> impl IntoElement {
        ScrollView::new()
            .drag_scrolling(true)
            .horizontal()
            .child(rect().height(Size::px(200.)).width(Size::px(200.)))
            .child(rect().height(Size::px(200.)).width(Size::px(200.)))
            .child(rect().height(Size::px(200.)).width(Size::px(200.)))
            .child(rect().height(Size::px(200.)).width(Size::px(200.)))
    }

    let mut test = launch_test(scroll_view_drag_horizontal_app);
    let scrollview = test.query(&find::role(AccessibilityRole::ScrollView)).get();
    let content = scrollview.children()[0].children()[0].children();

    // Initial state: first three items visible (viewport 500px wide, items 200px each)
    assert!(content[0].is_visible());
    assert!(content[1].is_visible());
    assert!(content[2].is_visible());
    assert!(!content[3].is_visible());

    // Drag left (scroll right) by 300px
    test.press_touch_at((400., 100.));
    test.move_touch_to((100., 100.));
    test.release_touch_at((100., 100.));

    // After dragging 300px, first item hidden, last item visible
    assert!(!content[0].is_visible());
    assert!(content[1].is_visible());
    assert!(content[2].is_visible());
    assert!(content[3].is_visible());
}

#[test]
pub fn scroll_view_scrollbar_smaller_than_thumb() {
    fn small_scroll_view_app() -> impl IntoElement {
        rect()
            .height(Size::px(48.))
            .width(Size::px(200.))
            .child(ScrollView::new().children((0..30).map(|i| {
                label()
                    .key(i)
                    .height(Size::px(20.))
                    .text(format!("Row {i}"))
            })))
    }

    let mut test = launch_test(small_scroll_view_app);
    test.sync_and_update();

    test.move_cursor_to((100., 24.));
    test.sync_and_update();
    test.scroll_at((100., 24.), (0., -20.));
    test.sync_and_update();

    let scrollview = test.query(&find::role(AccessibilityRole::ScrollView)).get();
    let scrolled_before = scrollview.children()[0].children()[0].children()[0]
        .layout()
        .area
        .min_y();

    test.move_cursor_to((192., 5.));
    test.sync_and_update();
    test.press_at((192., 5.));
    test.sync_and_update();
    test.move_cursor_to((192., 30.));
    test.sync_and_update();
    test.release_at((192., 30.));
    test.sync_and_update();

    let scrolled_after = scrollview.children()[0].children()[0].children()[0]
        .layout()
        .area
        .min_y();
    assert_eq!(scrolled_before, scrolled_after);
}

#[test]
pub fn scroll_view_snap_to_end() {
    fn app() -> impl IntoElement {
        let items = use_consume::<State<usize>>();
        let controller = use_scroll_controller(|| ScrollConfig {
            default_vertical_position: ScrollPosition::End,
            ..Default::default()
        });
        ScrollView::new_controlled(controller)
            .snap_to_end(true)
            .show_scrollbar(false)
            .children((0..items()).map(|i| {
                rect()
                    .key(i)
                    .height(Size::px(50.))
                    .width(Size::fill())
                    .into_element()
            }))
    }

    let (mut test, mut items) = TestingRunner::new(
        app,
        (500., 500.).into(),
        |runner| runner.provide_root_context(|| State::create(20usize)),
        1.,
    );
    for _ in 0..3 {
        test.sync_and_update();
    }

    let last_bottom = |test: &TestingRunner| {
        let scrollview = test.query(&find::role(AccessibilityRole::ScrollView)).get();
        let content = scrollview.children()[0].children()[0].children();
        content.last().unwrap().layout().area.max_y()
    };
    assert_eq!(last_bottom(&test), 500.);

    // The very first layout after the content grows keeps its end in view
    *items.write() += 1;
    test.sync_and_update();
    assert_eq!(last_bottom(&test), 500.);
    test.sync_and_update();
    assert_eq!(last_bottom(&test), 500.);

    // Scrolled away from the end, growing content stays where it is
    test.scroll_at((5., 5.), (0., 100.));
    let before = last_bottom(&test);
    assert!(before > 500.);
    *items.write() += 1;
    test.sync_and_update();
    test.sync_and_update();
    assert_eq!(last_bottom(&test), before + 50.);

    // Back at the end, it sticks again
    test.scroll_at((5., 5.), (0., -1000.));
    assert_eq!(last_bottom(&test), 500.);
    *items.write() += 1;
    test.sync_and_update();
    assert_eq!(last_bottom(&test), 500.);
}

#[test]
fn snap_to_end_tracks_smooth_scroll_target_during_growth() {
    for virtualized in [false, true] {
        let (mut test, (mut controller, mut items)) = TestingRunner::new(
            move || {
                let (controller, items) = use_consume::<(ScrollController, State<usize>)>();
                if virtualized {
                    VirtualScrollView::new_controlled(
                        |item, _| rect().key(item.index).height(Size::px(item.size)),
                        controller,
                    )
                    .item_size(50.)
                    .length(items())
                    .snap_to_end(true)
                    .into_element()
                } else {
                    ScrollView::new_controlled(controller)
                        .snap_to_end(true)
                        .children((0..items()).map(|index| rect().key(index).height(Size::px(50.))))
                        .into_element()
                }
            },
            (500., 500.).into(),
            |runner| {
                runner.provide_root_context(|| {
                    (ScrollController::new(0., 500.), State::create(20usize))
                })
            },
            1.,
        );
        test.sync_and_update();
        test.sync_and_update();
        // Leave the size event from the previous append queued.
        test.run_in(|| items.set(21));
        test.sync_and_update();
        test.run_in(|| {
            let start = *controller.position().peek();
            assert_eq!(start.y, if virtualized { 550. } else { 500. });
            controller.animate_from(start);
            controller.scroll_to_y(400.);
            assert_eq!(
                controller.animated_position(*controller.position().peek()),
                start
            );
            items.set(22);
        });
        test.sync_and_update();
        test.sync_and_update();
        assert_eq!(test.run_in(|| controller.position().peek().y), 400.);

        test.run_in(|| {
            controller.stop();
            controller.scroll_to_y(400.);
        });
        test.sync_and_update();
        test.send_event(PlatformEvent::Wheel {
            name: WheelEventName::Wheel,
            scroll: (0., -300.).into(),
            cursor: (5., 5.).into(),
            delta: WheelDelta::Line,
            source: WheelSource::Wheel,
            phase: TouchPhase::Moved,
        });
        test.sync_and_update();
        assert_eq!(test.run_in(|| controller.position().peek().y), 600.);
        test.run_in(|| items.set(23));
        test.sync_and_update();
        test.sync_and_update();
        assert_eq!(test.run_in(|| controller.position().peek().y), 650.);
    }
}

#[test]
fn scroll_view_follows_from_first_overflow() {
    let (mut test, mut items) = TestingRunner::new(
        || {
            let items = use_consume::<State<usize>>();
            ScrollView::new()
                .snap_to_end(true)
                .show_scrollbar(false)
                .children((0..items()).map(|index| rect().key(index).height(Size::px(50.))))
                .child(label().height(Size::px(50.)).text("Footer"))
        },
        (500., 500.).into(),
        |runner| runner.provide_root_context(|| State::create(7usize)),
        1.,
    );
    let footer_bottom = |test: &TestingRunner| {
        test.query(&find::text("Footer"))
            .get()
            .layout()
            .area
            .max_y()
    };
    test.sync_and_update();
    assert_eq!(footer_bottom(&test), 400.);

    test.run_in(|| items.set(11));
    test.sync_and_update();
    test.sync_and_update();
    assert_eq!(footer_bottom(&test), 500.);

    test.run_in(|| items.set(12));
    test.sync_and_update();
    assert_eq!(footer_bottom(&test), 500.);
}

#[test]
pub fn scroll_view_snap_to_end_horizontal() {
    fn app() -> impl IntoElement {
        let items = use_consume::<State<usize>>();
        let controller = use_scroll_controller(|| ScrollConfig {
            default_horizontal_position: ScrollPosition::End,
            ..Default::default()
        });
        ScrollView::new_controlled(controller)
            .horizontal()
            .snap_to_end(true)
            .show_scrollbar(false)
            .children((0..items()).map(|i| {
                rect()
                    .key(i)
                    .width(Size::px(50.))
                    .height(Size::fill())
                    .into_element()
            }))
    }

    let (mut test, mut items) = TestingRunner::new(
        app,
        (500., 500.).into(),
        |runner| runner.provide_root_context(|| State::create(20usize)),
        1.,
    );
    for _ in 0..3 {
        test.sync_and_update();
    }

    let last_end = |test: &TestingRunner| {
        let scrollview = test.query(&find::role(AccessibilityRole::ScrollView)).get();
        let content = scrollview.children()[0].children()[0].children();
        content.last().unwrap().layout().area.max_x()
    };
    assert_eq!(last_end(&test), 500.);

    *items.write() += 1;
    test.sync_and_update();
    assert_eq!(last_end(&test), 500.);
}
