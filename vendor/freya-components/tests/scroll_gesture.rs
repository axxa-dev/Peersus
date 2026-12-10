use std::time::Duration;

use freya::prelude::*;
use freya_testing::prelude::*;

fn setup(virtualized: bool, platform: TargetPlatform) -> (TestingRunner, ScrollController) {
    let (mut test, controller) = TestingRunner::new(
        move || {
            let controller = use_consume::<ScrollController>();
            if virtualized {
                VirtualScrollView::new_controlled(
                    |item, _| rect().key(item.index).height(Size::px(50.)).into(),
                    controller,
                )
                .length(100usize)
                .item_size(50.)
                .into_element()
            } else {
                ScrollView::new_controlled(controller)
                    .child(rect().height(Size::px(5000.)))
                    .into_element()
            }
        },
        (500., 500.).into(),
        |runner| {
            runner.provide_root_context(|| platform);
            runner.provide_root_context(|| ScrollController::new(0., 0.))
        },
        1.,
    );
    test.sync_and_update();
    (test, controller)
}

fn wheel(test: &mut TestingRunner, phase: TouchPhase, delta: f64) {
    test.send_event(PlatformEvent::Wheel {
        name: WheelEventName::Wheel,
        scroll: (0., delta).into(),
        cursor: (5., 5.).into(),
        delta: WheelDelta::Pixel,
        source: WheelSource::Finger,
        phase,
    });
    test.sync_and_update();
}

fn position(test: &TestingRunner, controller: ScrollController) -> (f64, f64) {
    test.run_in(|| {
        let (horizontal, vertical): (f64, f64) = controller.into();
        let rendered = controller.animated_position((horizontal, vertical).into());
        (rendered.y, vertical)
    })
}

#[test]
fn linux_scroll_gesture_smoothing_momentum_and_interruption() {
    for virtualized in [false, true] {
        let (mut test, controller) = setup(virtualized, TargetPlatform::Linux);
        wheel(&mut test, TouchPhase::Started, -40.);
        let (rendered, target) = position(&test, controller);
        assert_eq!(rendered, 0.);
        assert_eq!(target, 40.);

        test.poll(Duration::from_millis(8), Duration::from_millis(32));
        wheel(&mut test, TouchPhase::Moved, -40.);
        test.poll(Duration::from_millis(8), Duration::from_millis(32));
        wheel(&mut test, TouchPhase::Moved, -40.);
        let (rendered, target) = position(&test, controller);
        assert!(rendered > 0. && rendered < target);
        wheel(&mut test, TouchPhase::Ended, 0.);
        assert!(position(&test, controller).1 > target);

        test.poll(Duration::from_millis(8), Duration::from_millis(32));
        wheel(&mut test, TouchPhase::Started, 0.);
        wheel(&mut test, TouchPhase::Cancelled, 0.);
        let stopped = position(&test, controller);
        test.poll(Duration::from_millis(8), Duration::from_millis(150));
        assert_eq!(position(&test, controller), stopped);
    }
}

#[test]
fn linux_scroll_gesture_pause_does_not_fling() {
    for virtualized in [false, true] {
        let (mut test, controller) = setup(virtualized, TargetPlatform::Linux);
        wheel(&mut test, TouchPhase::Started, -40.);
        test.poll(Duration::from_millis(8), Duration::from_millis(32));
        wheel(&mut test, TouchPhase::Moved, -40.);
        test.poll(Duration::from_millis(8), Duration::from_millis(150));
        let target = position(&test, controller).1;
        wheel(&mut test, TouchPhase::Ended, 0.);
        assert_eq!(position(&test, controller).1, target);
    }
}

#[test]
fn android_touch_fling() {
    for virtualized in [false, true] {
        for direction in [-1., 1.] {
            let (mut test, mut controller) = setup(virtualized, TargetPlatform::Android);
            controller.scroll_to_y(2250.);
            test.sync_and_update();

            test.press_touch_at((100., 250.));
            for step in 1..=3 {
                test.move_touch_to((100., 250. + direction * step as f64 * 10.));
            }
            let before_release = position(&test, controller).0;
            test.release_touch_at((100., 250. + direction * 30.));

            let (rendered, target) = position(&test, controller);
            assert_eq!(rendered, before_release);
            assert!(target > 0. && target < 4500.);
            assert!((target - rendered) * direction < 0.);

            test.poll_n(Duration::from_millis(8), 4);
            let animated = position(&test, controller).0;
            assert!((animated - rendered) * direction < 0.);
            assert!((target - animated) * direction < 0.);
        }
    }
}

#[test]
fn other_platforms_keep_direct_pixel_scrolling() {
    for platform in [TargetPlatform::MacOs, TargetPlatform::Windows] {
        for virtualized in [false, true] {
            let (mut test, controller) = setup(virtualized, platform);
            wheel(&mut test, TouchPhase::Started, -40.);
            assert_eq!(position(&test, controller), (40., 40.));
            wheel(&mut test, TouchPhase::Moved, -40.);
            wheel(&mut test, TouchPhase::Ended, 0.);
            assert_eq!(position(&test, controller), (80., 80.));
        }
    }
}

fn send_touch(
    test: &mut TestingRunner,
    name: TouchEventName,
    finger_id: u64,
    location: (f64, f64),
) {
    let phase = match name {
        TouchEventName::TouchStart => TouchPhase::Started,
        TouchEventName::TouchMove => TouchPhase::Moved,
        TouchEventName::TouchEnd => TouchPhase::Ended,
        TouchEventName::TouchCancel => TouchPhase::Cancelled,
    };
    test.send_event(PlatformEvent::Touch {
        name,
        location: location.into(),
        finger_id,
        phase,
        force: None,
    });
    test.sync_and_update();
}

#[test]
fn touch_drag_follows_its_finger() {
    for virtualized in [false, true] {
        let (mut test, controller) = setup(virtualized, TargetPlatform::Android);
        test.press_touch_at((100., 400.));
        test.move_touch_to((100., 350.));
        let dragged = position(&test, controller).1;
        assert!(dragged > 0.);

        send_touch(&mut test, TouchEventName::TouchStart, 1, (100., 300.));
        send_touch(&mut test, TouchEventName::TouchMove, 1, (100., 200.));
        assert_eq!(
            position(&test, controller),
            (dragged, dragged),
            "a second finger must not scroll an active drag"
        );
        send_touch(&mut test, TouchEventName::TouchEnd, 1, (100., 200.));
        assert_eq!(position(&test, controller), (dragged, dragged));

        test.move_touch_to((100., 300.));
        let continued = position(&test, controller).1;
        assert_eq!(
            continued,
            dragged + 50.,
            "the first finger must keep its drag"
        );

        test.press_touch_at((100., 400.));
        test.move_touch_to((100., 350.));
        let restarted = position(&test, controller).1;
        assert!(restarted > continued, "a new press must restart the drag");

        send_touch(&mut test, TouchEventName::TouchCancel, 0, (100., 350.));
        send_touch(&mut test, TouchEventName::TouchStart, 1, (100., 400.));
        send_touch(&mut test, TouchEventName::TouchMove, 1, (100., 350.));
        assert!(
            position(&test, controller).1 > restarted,
            "another finger must be able to drag after cancellation"
        );
    }
}

#[test]
fn touch_drag_ends_when_its_view_is_removed() {
    let (mut test, (mut show_inner, page)) = TestingRunner::new(
        || {
            let (show_inner, page) = use_consume::<(State<bool>, ScrollController)>();
            ScrollView::new_controlled(page)
                .child(rect().height(Size::px(100.)))
                .maybe_child(show_inner().then(|| {
                    ScrollView::new()
                        .horizontal()
                        .height(Size::px(100.))
                        .child(rect().width(Size::px(1500.)).height(Size::px(100.)))
                }))
                .child(rect().height(Size::px(5000.)))
                .into_element()
        },
        (500., 500.).into(),
        |runner| {
            runner.provide_root_context(|| TargetPlatform::Android);
            runner.provide_root_context(|| (State::create(true), ScrollController::new(0., 0.)))
        },
        1.,
    );
    test.sync_and_update();

    test.press_touch_at((100., 150.));
    test.move_touch_to((50., 150.));
    show_inner.set(false);
    test.sync_and_update();

    send_touch(&mut test, TouchEventName::TouchStart, 1, (100., 400.));
    send_touch(&mut test, TouchEventName::TouchMove, 1, (100., 350.));
    assert!(position(&test, page).1 > 0.);
}

/// A flick that reverses a running fling throws the page the way the finger went, even when the reversal is one movement long:
/// the momentum caught from the fling counts only toward the same direction.
#[test]
fn android_reversed_flick_flings_with_the_finger() {
    for virtualized in [false, true] {
        let (mut test, mut controller) = setup(virtualized, TargetPlatform::Android);
        controller.scroll_to_y(2250.);
        test.sync_and_update();

        // Finger up: a fling toward the end, still running when the finger comes back.
        test.press_touch_at((100., 250.));
        for step in 1..=3 {
            test.move_touch_to((100., 250. - step as f64 * 30.));
        }
        test.release_touch_at((100., 160.));
        test.poll_n(Duration::from_millis(8), 2);

        // Finger down, once: the page goes toward the start, with the finger, not back the way the fling went.
        test.press_touch_at((100., 250.));
        test.move_touch_to((100., 270.));
        let before_release = position(&test, controller).0;
        test.release_touch_at((100., 270.));
        let (rendered, target) = position(&test, controller);
        assert_eq!(rendered, before_release);
        assert!(target < rendered, "flung to {target} from {rendered}");
    }
}

/// Scrolled content is laid out at whole device pixels at any scale, whatever fraction the scroll position has, so its text moves by
/// an integer translation from frame to frame and is not shaped and cached again at every frame of a scroll.
#[test]
fn scrolled_content_moves_by_whole_device_pixels() {
    for scale in [1., 1.25, 1.5, 2.] {
        let (mut test, mut controller) = TestingRunner::new(
            || {
                let controller = use_consume::<ScrollController>();
                ScrollView::new_controlled(controller)
                    .child(label().text("Row").height(Size::px(5000.)))
                    .into_element()
            },
            (500., 500.).into(),
            |runner| runner.provide_root_context(|| ScrollController::new(0., 0.)),
            scale,
        );
        test.sync_and_update();
        for y in [10.3, 10.6, 333.33, 1234.567] {
            controller.scroll_to_y(y);
            test.sync_and_update();
            let row = test
                .find(|node, element| Label::try_downcast(element).map(move |_| node))
                .unwrap();
            let top = row.layout().area.min_y();
            assert_eq!(top, top.round(), "row at {top} for {y} at scale {scale}");
        }
    }
}

fn setup_buttons(virtualized: bool) -> (TestingRunner, State<usize>, ScrollController) {
    let (mut test, (presses, controller)) = TestingRunner::new(
        move || {
            let mut presses = use_consume::<State<usize>>();
            let controller = use_consume::<ScrollController>();
            let button = move |index| {
                let on_press = move |_: Event<PressEventData>| *presses.write() += 1;

                Button::new()
                    .key(index)
                    .height(Size::px(150.))
                    .on_press(on_press)
                    .child(format!("Button {index}"))
                    .into_element()
            };
            if virtualized {
                VirtualScrollView::new_controlled(move |item, _| button(item.index), controller)
                    .length(20usize)
                    .item_size(150.)
                    .into_element()
            } else {
                ScrollView::new_controlled(controller)
                    .children((0..20).map(button))
                    .into_element()
            }
        },
        (500., 500.).into(),
        |runner| {
            runner.provide_root_context(|| TargetPlatform::Android);
            let presses = runner.provide_root_context(|| State::create(0usize));
            let controller = runner.provide_root_context(|| ScrollController::new(0., 0.));
            (presses, controller)
        },
        1.,
    );
    test.sync_and_update();
    (test, presses, controller)
}

#[test]
fn touch_tap_wobble_presses_without_scrolling() {
    for virtualized in [false, true] {
        let (mut test, presses, controller) = setup_buttons(virtualized);
        test.press_touch_at((40., 75.));
        test.move_touch_to((42., 70.));
        test.release_touch_at((42., 70.));
        assert_eq!(*presses.peek(), 1);
        assert_eq!(position(&test, controller), (0., 0.));
    }
}

#[test]
fn touch_drag_starts_from_the_slop() {
    for virtualized in [false, true] {
        let (mut test, controller) = setup(virtualized, TargetPlatform::Android);
        test.press_touch_at((100., 250.));
        test.move_touch_to((100., 240.));
        assert_eq!(position(&test, controller).1, 2.);
        test.move_touch_to((100., 200.));
        assert_eq!(position(&test, controller).1, 42.);
        test.release_touch_at((100., 200.));
    }
}
