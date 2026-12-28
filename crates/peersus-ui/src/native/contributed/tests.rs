//! Run real page trees through the window's normal target, editor, focus and clipping paths.
use super::*;
use crate::{
    native::{
        App,
        tests::{named, rest, shot, shot_at},
    },
    view::tests::{peer, snapshot_with},
};
use peersus_api::{
    contributions::{Page as Declared, Surface},
    elements::{self as api, DeviceEntry, Presence, Refusal},
    manifest::{Execution, Manifest},
};
use peersus_core::model::{PageView, PluginStatus, Snapshot, Standing};
use serde_json::{Value as Json, json};
use xen::{Headless, KeyValue, Keystroke, NamedKey, Pointer, Primitive, Render, Value};
use xen_kit::motion::{Pull, Slide, Slime, Style};

pub(in crate::native) const DESKTOP: (u32, u32) = (1200, 780);
pub(in crate::native) const PHONE: (u32, u32) = (420, 900);
pub(in crate::native) const PAGE: &str = "panel";
const LABEL: &str = "Studio";
const LONG: &str = "A much longer caption than this area can hold";

pub(in crate::native) fn plugin() -> PluginId {
    PluginId::new("guest-fixture").unwrap()
}
pub(in crate::native) fn node(value: Json) -> Node {
    Node::parse(&value).expect("valid guest fixture")
}
pub(in crate::native) fn snapshot(tree: Node) -> Snapshot {
    let mut snapshot = snapshot_with(vec![peer("Desk", true)], vec![]);
    snapshot.settings.reduced_motion = true;
    snapshot.settings.device_name = "This laptop".into();
    let mut manifest = Manifest::new(Execution::Process);
    manifest.contributions.pages.push(Declared {
        id: PAGE.into(),
        label: LABEL.into(),
        placement: Placement::Primary,
        icon: None,
        source: None,
        surface: Some(Surface::Elements),
        needs_device: false,
        capability: None,
        platforms: vec![],
    });
    snapshot.plugins.push(PluginInfo {
        started_in_ms: None,
        id: plugin(),
        manifest,
        standing: Standing::Ready,
        status: PluginStatus::Running,
        grantable: Default::default(),
        program: None,
        package: None,
        agreed: true,
        from_store: false,
    });
    snapshot.page_views.push(PageView {
        plugin: plugin(),
        page: PAGE.into(),
        view: tree,
    });
    snapshot
}
pub(in crate::native) fn showing(snapshot: &Snapshot, size: (u32, u32)) -> Headless<App> {
    let mut app = App::showing(View::of(snapshot));
    app.page = Page::Contributed(tab_key(plugin().as_str(), PAGE));
    let mut host = Headless::new(app, size.0, size.1);
    host.frame();
    host
}
pub(in crate::native) fn host(tree: Node, size: (u32, u32)) -> Headless<App> {
    showing(&snapshot(tree), size)
}
pub(in crate::native) fn replace(host: &mut Headless<App>, tree: Node) {
    host.app_mut().view.as_mut().unwrap().page_views[0].view = tree;
    host.frame();
}
pub(in crate::native) fn region(host: &Headless<App>, role: Role, name: &str) -> Rect {
    host.find(role, name)
        .unwrap_or_else(|| panic!("missing {role:?} {name:?}: {:?}", named(host, role)))
        .bounds
}
pub(in crate::native) fn centre(r: Rect) -> (f32, f32) {
    (r.x + r.w / 2., r.y + r.h / 2.)
}
pub(in crate::native) fn pixel(host: &mut Headless<App>, size: (u32, u32), x: f32, y: f32) -> u32 {
    assert!(x >= 0. && y >= 0. && x < size.0 as f32 && y < size.1 as f32);
    host.pixels()[y as usize * size.0 as usize + x as usize] & 0xffffff
}
pub(in crate::native) fn capture(host: &mut Headless<App>, name: &str, size: (u32, u32)) {
    if size == DESKTOP {
        shot(host, &format!("guest-{name}"));
    } else {
        shot_at(host, &format!("guest-{name}-phone"), size);
    }
}
fn key(host: &mut Headless<App>, key: NamedKey) {
    host.key(Keystroke::new(KeyValue::Named(key)));
    host.frame();
}
fn words(host: &Headless<App>, value: &str) -> Option<(f32, f32, f32, u32)> {
    host.scene().primitives.iter().find_map(|p| match p {
        Primitive::Text {
            range,
            x,
            y,
            size,
            color,
            ..
        } if host.scene().text.get(range.clone()) == Some(value) => Some((*x, *y, *size, *color)),
        _ => None,
    })
}
fn content(host: &Headless<App>, needle: &str) -> bool {
    host.scene().primitives.iter().any(|p|matches!(p,Primitive::Text{range,..} if host.scene().text.get(range.clone()).is_some_and(|s|s.contains(needle))))
}
fn point_at(host: &mut Headless<App>, r: Rect) {
    let (x, y) = centre(r);
    host.move_to(Pointer::Mouse, x, y);
    host.frame();
}
fn selection(id: &str, option: &str) -> Event {
    Event::Select {
        id: id.into(),
        option: option.into(),
    }
}
fn choices(chosen: &str) -> Json {
    json!({"k":"choice","id":"format","chosen":chosen,"lead":{"k":"icon","name":"backspace","size":18},"options":[{"id":"one","label":"Original"},{"id":"two","label":"Compressed copy"},{"id":"three","label":"Small copy"}]})
}
fn segments(chosen: &str) -> Json {
    json!({"k":"segments","id":"range","chosen":chosen,"options":[{"id":"day","label":"Day"},{"id":"week","label":"Week"},{"id":"month","label":"Month"}]})
}
fn pull(chosen: &str, side: &str) -> Json {
    json!({"k":"pull_switch","id":"mode","side":side,"chosen":chosen,"options":[{"id":"a","label":"Inbox","count":0},{"id":"b","label":"Archive","count":125,"badge":3}]})
}
fn showroom() -> Node {
    node(
        json!({"k":"box","style":{"width":{"unit":"percent","value":10000},"padding":18,"gap":14,"background":"surface","border":true,"radius":[20,20,8,8]},"children":[
            {"k":"text","text":"Overview","tone":"title"},
            {"k":"text","text":"Choose an interval and an output format.","tone":"muted"},
            segments("week"),pull("a","right"),
            {"k":"row","children":[{"k":"text","text":"42","tone":"figure","size":36},{"k":"text","text":"Items queued for this device","lines":2}]},
            {"k":"divider"},choices("one"),
            {"k":"toggle","id":"live","on":true,"label":"Keep captions visible"},
            {"k":"field","id":"note","placeholder":"Add a note","height":46,"live":true},
            {"k":"tip","text":"Send the selected items","child":{"k":"button","id":"go","label":"Send now"}}
        ]}),
    )
}

#[test]
fn a_whole_page_keeps_its_controls_inside_the_screen_and_opens_the_choice_from_its_lead() {
    for size in [DESKTOP, PHONE] {
        let mut h = host(showroom(), size);
        assert_eq!(
            h.find(Role::Tab, "Week").unwrap().value,
            Value::Selected(true)
        );
        for (role, label) in [
            (Role::Button, "Original"),
            (Role::Button, "Send now"),
            (Role::Switch, "Keep captions visible"),
            (Role::TextField, "Add a note"),
        ] {
            let r = region(&h, role, label);
            assert!(
                r.x >= 0. && r.x + r.w <= size.0 as f32 && r.y + r.h <= size.1 as f32,
                "{label}: {r:?}"
            );
        }
        assert_eq!(words(&h, "42").unwrap().2, 36.);
        assert_eq!(words(&h, "Overview").unwrap().2, 22.);
        assert_eq!(
            words(&h, "Choose an interval and an output format.")
                .unwrap()
                .3,
            ink(h.app().palette().muted)
        );
        assert!(words(&h, "Original").is_some());
        capture(&mut h, "overview", size);
        let r = region(&h, Role::Button, "Original");
        h.click(r.x + 15., centre(r).1);
        h.frame();
        assert!(!h.click_on(Role::Button, "Send now"));
        assert_eq!(
            named(&h, Role::Button)
                .iter()
                .filter(|n| *n == "Original")
                .count(),
            1
        );
        let menu = region(&h, Role::List, "Original");
        assert!(menu.x >= 0. && menu.x + menu.w <= size.0 as f32);
        assert!(menu.y + menu.h <= r.y || menu.y >= r.y + r.h);
        capture(&mut h, "choice", size);
        assert!(h.click_on(Role::Button, "Compressed copy"));
        h.frame();
        assert_eq!(h.app().pages.said(), [selection("format", "two")]);
        assert!(h.find(Role::Button, "Original").is_some());
        assert!(h.find(Role::Button, "Compressed copy").is_none());
        assert!(h.click_on(Role::Switch, "Keep captions visible"));
        assert_eq!(
            h.app().pages.said().last(),
            Some(&Event::Toggle {
                id: "live".into(),
                on: false
            })
        );
    }
}

#[test]
fn a_toggle_sends_one_request_from_the_caption_or_track_and_waits_for_the_answer() {
    let toggle = |on| node(json!({"k":"toggle","id":"sound","label":"Sound","on":on}));
    let mut h = host(toggle(false), PHONE);
    let value = |h: &Headless<App>| h.find(Role::Switch, "Sound").unwrap().value;
    let (x, y, size, _) = words(&h, "Sound").unwrap();
    h.click(x + 2., y + size / 2.);
    h.frame();
    let request = |on| Event::Toggle {
        id: "sound".into(),
        on,
    };
    assert_eq!(h.app().pages.said(), [request(true)]);
    assert_eq!(value(&h), Value::On(false));
    replace(&mut h, toggle(true));
    assert_eq!(value(&h), Value::On(true));
    assert!(h.click_on(Role::Switch, "Sound"));
    assert_eq!(h.app().pages.said(), [request(true), request(false)]);
}

#[test]
fn a_choice_retains_option_identity_across_a_reordered_answer_and_a_removed_option_is_not_activated()
 {
    let mut h = host(node(choices("one")), DESKTOP);
    assert!(h.click_on(Role::Button, "Original"));
    h.frame();
    let old = h.find(Role::Button, "Compressed copy").unwrap();
    let (x, y) = centre(old.bounds);
    h.press(Pointer::Mouse, x, y);
    let mut new = node(choices("one"));
    if let Node::Choice { options, .. } = &mut new {
        options.swap(1, 2);
    }
    replace(&mut h, new);
    assert_eq!(
        h.find(Role::Button, "Compressed copy").unwrap().target,
        old.target
    );
    h.release(Pointer::Mouse, x, y);
    h.frame();
    assert_eq!(h.app().pages.said(), []);
    let r = region(&h, Role::Button, "Small copy");
    let (x, y) = centre(r);
    h.press(Pointer::Mouse, x, y);
    let mut new = node(choices("one"));
    if let Node::Choice { options, .. } = &mut new {
        options.pop();
    }
    replace(&mut h, new);
    h.release(Pointer::Mouse, x, y);
    h.frame();
    assert_eq!(h.app().pages.said(), []);
    assert!(h.find(Role::Button, "Small copy").is_none());
    h.click(800., 500.);
    h.frame();
    assert!(h.find(Role::List, "Original").is_none());
}

#[test]
fn a_long_menu_flips_at_the_foot_and_only_scrolls_its_own_rows() {
    let options: Vec<_> = (0..peersus_api::contributions::MAX_CHOICES)
        .map(|i| json!({"id":format!("k{i}"),"label":format!("Item {i}")}))
        .collect();
    for (spacer, above) in [(0, false), (548, true)] {
        let mut h = host(
            node(
                json!({"k":"column","children":[{"k":"box","style":{"height":{"unit":"px","value":spacer}}},{"k":"choice","id":"disk","chosen":"k0","above":!above,"options":options}]}),
            ),
            DESKTOP,
        );
        let button = region(&h, Role::Button, "Item 0");
        assert!(h.click_on(Role::Button, "Item 0"));
        h.frame();
        let panel = region(&h, Role::List, "Item 0");
        assert_eq!(panel.y < button.y, above);
        assert!(panel.y >= 0. && panel.y + panel.h <= DESKTOP.1 as f32);
        let n = options.len() - 1;
        let last = format!("Item {n}");
        assert!(h.find(Role::Button, &last).is_none());
        let (x, y) = centre(panel);
        h.wheel(x, y, Scroll::End);
        h.frame();
        let lane = region(&h, Role::Slider, "Position");
        assert_eq!(lane.intersect(panel), lane);
        assert!(crate::native::tests::thumb(&h, lane).is_some());
        assert!(h.find(Role::Button, "Item 1").is_none());
        assert!(h.click_on(Role::Button, &last));
        h.frame();
        assert_eq!(h.app().pages.said(), [selection("disk", &format!("k{n}"))]);
        assert_eq!(region(&h, Role::Button, "Item 0"), button);
    }
}

fn devices(chosen: Option<&str>) -> Node {
    let mut n = node(
        json!({"k":"devices","id":"target","chosen":chosen,"this_device":true,"show":{"dot":true,"presence":true,"statuses":true}}),
    );
    let Node::Devices { entries, .. } = &mut n else {
        unreachable!()
    };
    for (device, name, presence, refused) in [
        ("a", "Desk", Presence::Online, None),
        ("b", "Guest", Presence::Sleeping, Some(Refusal::NotAllowed)),
        ("c", "Office", Presence::Offline, Some(Refusal::Presence)),
        ("d", "Studio PC", Presence::Online, Some(Refusal::NotThere)),
        ("e", "Slate", Presence::Online, Some(Refusal::NoStatus)),
        (
            "f",
            "Archive",
            Presence::Sleeping,
            Some(Refusal::StatusNotAllowed),
        ),
    ] {
        entries.push(DeviceEntry {
            device: device.into(),
            name: name.into(),
            presence,
            refused,
            statuses: if device == "a" {
                vec!["Available".into()]
            } else {
                vec![]
            },
        });
    }
    n
}
#[test]
fn owner_enriched_devices_offer_only_other_eligible_rows_and_return_none_for_this_device() {
    for size in [DESKTOP, PHONE] {
        let mut h = host(devices(None), size);
        assert!(h.click_on(Role::Button, "This laptop"));
        h.frame();
        assert!(h.find(Role::Button, "This laptop").is_none());
        for why in [
            "NOT ALLOWED",
            "OFFLINE",
            "NOT READY THERE",
            "NO STATUS",
            "STATUS NOT ALLOWED",
            "Available",
        ] {
            assert!(content(&h, why), "missing {why}");
        }
        capture(&mut h, "devices", size);
        assert!(!h.click_on(Role::Button, "Guest"));
        assert!(h.click_on(Role::Button, "Desk"));
        h.frame();
        assert_eq!(
            h.app().pages.said(),
            [Event::Choose {
                id: "target".into(),
                device: Some("a".into())
            }]
        );
        assert!(h.find(Role::Button, "This laptop").is_some());
        replace(&mut h, devices(Some("a")));
        assert!(h.click_on(Role::Button, "Desk"));
        h.frame();
        assert!(h.click_on(Role::Button, "This laptop"));
        h.frame();
        assert_eq!(
            h.app().pages.said().last(),
            Some(&Event::Choose {
                id: "target".into(),
                device: None
            })
        );
        replace(&mut h, node(json!({"k":"devices","id":"target"})));
        assert!(h.click_on(Role::Button, "Choose a device"));
        h.frame();
        assert!(content(&h, "No device is paired"));
        key(&mut h, NamedKey::Escape);
        assert!(!content(&h, "No device is paired"));
    }
}

#[test]
fn segments_accept_only_new_options_and_animate_the_answer_not_the_request() {
    let mut s = snapshot(node(segments("day")));
    s.settings.reduced_motion = false;
    let mut h = showing(&s, PHONE);
    rest(&mut h);
    assert!(h.click_on(Role::Tab, "Day"));
    assert_eq!(h.app().pages.said(), []);
    assert!(h.click_on(Role::Tab, "Month"));
    h.frame();
    assert_eq!(h.app().pages.said(), [selection("range", "month")]);
    assert_eq!(
        h.find(Role::Tab, "Day").unwrap().value,
        Value::Selected(true)
    );
    replace(&mut h, node(segments("month")));
    h.advance(Duration::from_millis(570));
    h.frame();
    assert_eq!(
        h.find(Role::Tab, "Month").unwrap().value,
        Value::Selected(true)
    );
    capture(&mut h, "segments-moving", PHONE);
    h.click_on(Role::Tab, "Week");
    assert_eq!(h.app().pages.said(), [selection("range", "month")]);
    h.advance(Duration::from_millis(620));
    h.frame();
    assert!(h.click_on(Role::Tab, "Week"));
    assert_eq!(
        h.app().pages.said().last(),
        Some(&selection("range", "week"))
    );
    let options: Vec<_> = (0..4)
        .map(|i| json!({"label":format!("Long label {i} on a phone"),"id":format!("s{i}")}))
        .collect();
    replace(
        &mut h,
        node(json!({"k":"segments","id":"four","chosen":"s0","options":options})),
    );
    for i in 0..4 {
        let r = region(&h, Role::Tab, &format!("Long label {i} on a phone"));
        assert!(r.x >= 0. && r.x + r.w <= PHONE.0 as f32);
    }
    assert!(content(&h, "…"));
    capture(&mut h, "segments-narrow", PHONE);
}

#[test]
fn pull_switch_keeps_the_chosen_seat_and_uses_the_free_option_for_taps_swipes_and_keys() {
    for side in ["left", "right"] {
        let mut h = host(node(pull("a", side)), PHONE);
        let name = named(&h, Role::Switch).pop().unwrap();
        assert!(
            name.contains("Inbox 0") && name.contains("Archive 125, 3"),
            "{name}"
        );
        let free = region(&h, Role::Switch, &name);
        let (x, y) = centre(free);
        let sign = if side == "left" { -1. } else { 1. };
        h.click(x + sign * free.w, y);
        h.press(Pointer::Mouse, x, y);
        h.move_to(Pointer::Mouse, x, y + 60.);
        h.release(Pointer::Mouse, x, y + 60.);
        assert_eq!(h.app().pages.said(), []);
        h.click(x, y);
        h.frame();
        assert_eq!(region(&h, Role::Switch, &name), free);
        h.press(Pointer::Mouse, x, y);
        h.release(Pointer::Mouse, x + sign * 32., y);
        assert_eq!(
            h.app().pages.said(),
            [selection("mode", "b"), selection("mode", "b")]
        );
        for _ in 0..24 {
            key(&mut h, NamedKey::Tab);
            if h.scene().feedback.focused == h.find(Role::Switch, &name).unwrap().target {
                break;
            }
        }
        key(&mut h, NamedKey::ArrowRight);
        assert_eq!(h.app().pages.said().len(), 3);
        replace(&mut h, node(pull("b", side)));
        let confirmed = named(&h, Role::Switch).pop().unwrap();
        assert!(confirmed.starts_with("Showing Archive"));
        assert_eq!(region(&h, Role::Switch, &confirmed), free);
        assert!(h.click_on(Role::Switch, &confirmed));
        assert_eq!(h.app().pages.said().last(), Some(&selection("mode", "a")));
    }
}

#[test]
fn a_pull_in_a_scrolling_page_gets_only_the_horizontal_gesture() {
    let page = |chosen: &str| {
        node(json!({"k":"box","children":[
            plain_box("before", 240, 150, "raised"),
            pull(chosen, "right"),
            plain_box("after", 240, 1000, "raised")
        ]}))
    };
    let mut h = host(page("a"), PHONE);
    rest(&mut h);
    let name = named(&h, Role::Switch).pop().unwrap();
    let free = region(&h, Role::Switch, &name);
    let (x, y) = centre(free);
    use xen::TouchPhase::{End, Move, Start};
    assert_eq!(h.scene().scroll_target(x, y), Some(Action::PageScroll));
    assert!(h.app().scroll.limit() >= 64.);
    h.touch(1, Start, x, y);
    h.touch(1, Move, x + 36., y - 10.);
    h.touch(1, End, x + 36., y - 10.);
    h.frame();
    assert_eq!(h.app().pages.said(), [selection("mode", "b")]);
    assert_eq!(h.app().scroll.offset(), 0.);
    assert_eq!(region(&h, Role::Switch, &name), free);
    replace(&mut h, page("b"));
    h.advance(Pull::DEFAULT.timing.duration);
    h.frame();
    let name = named(&h, Role::Switch).pop().unwrap();
    assert_eq!(h.find(Role::Switch, &name).unwrap().value, Value::On(true));
    assert_eq!(region(&h, Role::Switch, &name), free);
    h.touch(2, Start, x, y);
    h.touch(2, Move, x + 4., y - 64.);
    h.touch(2, End, x + 4., y - 64.);
    h.frame();
    let moved = region(&h, Role::Switch, &name);
    let travel = 64. - crate::view::TAP_SLOP;
    assert_eq!(h.app().scroll.offset(), travel);
    assert_eq!(moved.y, free.y - travel);
    assert_eq!(h.app().pages.said(), [selection("mode", "b")]);
    capture(&mut h, "pull-scrolled", PHONE);
}

fn switch_page(chosen: &str) -> Node {
    // A fitted page has no ancestor scroll registration: the kit owns this drag directly.
    node(json!({
        "k":"box", "style":{"width":{"unit":"percent","value":10000},
                           "height":{"unit":"percent","value":10000}},
        "children":[pull(chosen, "right")]
    }))
}

fn confirmed_pull(reduced: bool, style: Option<&'static dyn Style<Action>>) -> Headless<App> {
    let mut snapshot = snapshot(switch_page("a"));
    snapshot.settings.reduced_motion = reduced;
    let mut h = showing(&snapshot, PHONE);
    h.app_mut().pages.page.controls.pull_motion = style;
    rest(&mut h);
    let name = named(&h, Role::Switch).pop().unwrap();
    let free = region(&h, Role::Switch, &name);
    let (x, y) = centre(free);
    assert_eq!(h.scene().scroll_target(x, y), None);
    h.press(Pointer::Mouse, x, y);
    h.move_to(Pointer::Mouse, x + 24., y);
    assert_eq!(h.app().pages.said(), []);
    h.release(Pointer::Mouse, x + 24., y);
    h.frame();
    assert_eq!(h.app().pages.said(), [selection("mode", "b")]);
    assert_eq!(h.find(Role::Switch, &name).unwrap().value, Value::On(false));
    replace(&mut h, switch_page("b"));
    let name = named(&h, Role::Switch).pop().unwrap();
    assert_eq!(h.find(Role::Switch, &name).unwrap().value, Value::On(true));
    assert_eq!(region(&h, Role::Switch, &name), free);
    h
}

#[test]
fn reduced_motion_keeps_inward_pulls_and_allows_an_immediate_return() {
    let mut h = confirmed_pull(true, None);
    let name = named(&h, Role::Switch).pop().unwrap();
    let (x, y) = centre(region(&h, Role::Switch, &name));
    h.press(Pointer::Mouse, x, y);
    h.release(Pointer::Mouse, x + 24., y);
    assert_eq!(
        h.app().pages.said(),
        [selection("mode", "b"), selection("mode", "a")]
    );
    replace(&mut h, switch_page("a"));
    let name = named(&h, Role::Switch).pop().unwrap();
    assert_eq!(h.find(Role::Switch, &name).unwrap().value, Value::On(false));
}

#[test]
fn changing_the_switch_painter_changes_pixels_not_requests_or_the_settle_window() {
    let mut pull = confirmed_pull(false, None);
    let mut slime = confirmed_pull(false, Some(&Slime::DEFAULT));
    let name = named(&pull, Role::Switch).pop().unwrap();
    let free = region(&pull, Role::Switch, &name);
    let midway = Slime::DEFAULT.timing.duration / 2;
    for (host, shot) in [(&mut pull, "pull-moving"), (&mut slime, "pull-slime")] {
        host.advance(midway);
        host.frame();
        capture(host, shot, PHONE);
    }
    let row = |y: f32| y as usize * PHONE.0 as usize;
    let band = row(free.y)..row(free.y + free.h);
    assert!(pull.pixels()[band.clone()] != slime.pixels()[band]);
    for host in [&mut pull, &mut slime] {
        let tick = Duration::from_millis(1);
        host.advance(Pull::DEFAULT.timing.duration - midway - tick);
        host.frame();
        assert!(host.click_on(Role::Switch, &name));
        assert_eq!(host.app().pages.said(), [selection("mode", "b")]);
        host.advance(tick);
        host.frame();
        assert!(host.click_on(Role::Switch, &name));
        assert_eq!(
            host.app().pages.said(),
            [selection("mode", "b"), selection("mode", "a")]
        );
    }
}

#[test]
fn a_reordered_row_tracks_the_pointer_while_its_sibling_eases_into_place() {
    let row = |id| {
        json!({"k":"box", "id":id, "observe":["press", "reorder"],
               "style":{"width":{"unit":"px","value":260}, "height":{"unit":"px","value":56}}})
    };
    let mut s = snapshot(node(json!({
        "k":"column", "children":[row("first"), row("last")]
    })));
    s.settings.reduced_motion = false;
    let mut h = showing(&s, DESKTOP);
    rest(&mut h);
    let first = region(&h, Role::Button, "first");
    let last = region(&h, Role::Button, "last");
    let (x, y) = centre(last);
    let to = centre(first).1 - 4.;
    h.press(Pointer::Mouse, x, y);
    h.move_to(Pointer::Mouse, x, to);
    h.frame();
    assert_eq!(centre(region(&h, Role::Button, "last")).1, to);
    assert_eq!(region(&h, Role::Button, "first"), first);
    let half = Slide::default().timing.duration / 2;
    h.advance(half);
    h.frame();
    let travelled = region(&h, Role::Button, "first").y - first.y;
    assert!((travelled - (last.y - first.y) * 0.875).abs() < 0.01);
    h.advance(half);
    h.frame();
    assert_eq!(region(&h, Role::Button, "first"), last);
    h.leave(Pointer::Mouse, x, to);
    assert_eq!(h.app().pages.said(), []);
}

#[test]
fn press_hold_back_and_reorder_do_not_leak_into_the_raw_parent() {
    let row = |id: &str| json!({"k":"box","id":id,"observe":["press","reorder"],"style":{"width":{"unit":"px","value":260},"height":{"unit":"px","value":50},"background":"raised","radius":[8,8,8,8],"center":true},"children":[{"k":"text","text":id}]});
    let tree = |ids: [&str; 3]| {
        node(
            json!({"k":"box","id":"outer","observe":["back"],"style":{"width":{"unit":"px","value":300},"height":{"unit":"px","value":320},"gap":6,"scroll":true},"children":[row(ids[0]),row(ids[1]),row(ids[2]),choices("one"),{"k":"box","id":"inner","observe":["back"]}]}),
        )
    };
    let mut h = host(tree(["first", "second", "third"]), DESKTOP);
    let first = region(&h, Role::Button, "first");
    let third = region(&h, Role::Button, "third");
    assert!(h.click_on(Role::Button, "first"));
    assert!(h.secondary_click(centre(first).0, centre(first).1));
    assert!(h.click_on(Role::Button, "Original"));
    h.frame();
    key(&mut h, NamedKey::Escape);
    assert_eq!(
        h.app().pages.said(),
        [
            Event::Press { id: "first".into() },
            Event::Hold { id: "first".into() }
        ]
    );
    key(&mut h, NamedKey::Escape);
    assert_eq!(
        h.app().pages.said().last(),
        Some(&Event::Back { id: "inner".into() })
    );
    let (x, y) = centre(third);
    h.press(Pointer::Mouse, x, y);
    h.move_to(Pointer::Mouse, x, first.y + 8.);
    h.frame();
    assert!(region(&h, Role::Button, "first").y > first.y + 45.);
    capture(&mut h, "reorder", DESKTOP);
    h.release(Pointer::Mouse, x, first.y + 8.);
    h.frame();
    assert_eq!(
        h.app().pages.said().last(),
        Some(&Event::Reorder {
            id: "third".into(),
            before: Some("first".into())
        })
    );
    replace(&mut h, tree(["third", "first", "second"]));
    h.frame();
    assert_eq!(region(&h, Role::Button, "third").y, first.y);
    h.press(Pointer::Mouse, x, first.y + 25.);
    h.move_to(Pointer::Mouse, x, y + 50.);
    h.release(Pointer::Mouse, x, y + 50.);
    h.frame();
    assert_eq!(
        h.app().pages.said().last(),
        Some(&Event::Reorder {
            id: "third".into(),
            before: None
        })
    );
    h.advance(Duration::from_millis(1600));
    h.frame();
    assert_eq!(region(&h, Role::Button, "third").y, first.y);
    h.press(Pointer::Mouse, x, first.y + 20.);
    h.move_to(Pointer::Mouse, x, y);
    h.leave(Pointer::Mouse, x, y);
    h.frame();
    assert_eq!(
        h.app().pages.said().len(),
        5,
        "cancel must not press, hold or reorder"
    );
}

#[test]
fn the_thirty_third_field_is_editable_and_submits_its_own_text() {
    let fields = (1..=33)
        .map(|i| {
            json!({
                "k":"field", "id":format!("field{i}"), "placeholder":format!("Write {i}")
            })
        })
        .collect::<Vec<_>>();
    let mut h = host(node(json!({"k":"column", "children":fields})), DESKTOP);
    let (x, y) = centre(region(&h, Role::TextField, "Write 1"));
    h.wheel(x, y, Scroll::End);
    h.frame();
    assert!(h.click_on(Role::TextField, "Write 33"));
    h.type_text("last");
    key(&mut h, NamedKey::Enter);
    assert_eq!(
        h.app().pages.said(),
        [Event::Submit {
            id: "field33".into(),
            text: "last".into()
        }]
    );
}

#[test]
fn separately_scaled_text_keeps_its_size_and_room_for_wrapped_lines() {
    let mut s = snapshot(node(
        json!({"k":"box", "style":{"width":{"unit":"px","value":112}},
        "children":[{"k":"text", "text":"Title", "size":20},
                    {"k":"text", "text":"Word Word Word", "size":20},
                    {"k":"button", "id":"end", "label":"End"}]}),
    ));
    s.settings.scale_text_separately = true;
    s.settings.text_scale = 1.5;
    let mut h = showing(&s, DESKTOP);
    assert!((words(&h, "Title").unwrap().2 - 30.).abs() < 0.1);
    // Start-aligned text is one multiline primitive in Xen, not a primitive per line.
    let (_, top, size, _) = words(&h, "Word\nWord\nWord").unwrap();
    assert!((size - 30.).abs() < 0.1);
    let end = region(&h, Role::Button, "End");
    let needed = h
        .app()
        .faces
        .regular
        .measure("Word\nWord\nWord", size)
        .height;
    assert!(top + needed <= end.y + 0.1);
    assert!(h.click_on(Role::Button, "End"));
    assert_eq!(h.app().pages.said(), [Event::Press { id: "end".into() }]);
}

#[test]
fn fields_take_only_changed_focus_keep_edits_and_reject_oversized_input() {
    let field = |focus: u32, live: bool| {
        node(
            json!({"k":"field","id":"entry","value":"Seed","placeholder":"Write","height":53,"focus":focus,"live":live}),
        )
    };
    let mut h = host(field(9, false), DESKTOP);
    assert_eq!(region(&h, Role::TextField, "Write").h, 53.);
    assert!(h.app_mut().editor().is_none());
    replace(&mut h, field(10, false));
    h.type_text("!");
    h.frame();
    assert_eq!(h.app_mut().editor().unwrap().1.text(), "Seed!");
    assert_eq!(h.app().pages.said(), []);
    replace(&mut h, field(10, true));
    assert_eq!(
        h.app().pages.said(),
        [Event::Edit {
            id: "entry".into(),
            text: "Seed!".into()
        }]
    );
    let (target, edit) = h.app_mut().editor().unwrap();
    edit.set("界".repeat(api::MAX_FIELD + 1));
    h.app_mut()
        .event(target, xen::Event::Input(xen::Input::Type));
    assert_eq!(h.app_mut().editor().unwrap().1.text(), "Seed!");
    h.frame();
    assert!(content(&h, INVALID));
    assert!(!content(&h, BUSY));
    key(&mut h, NamedKey::Enter);
    assert_eq!(
        h.app().pages.said().last(),
        Some(&Event::Submit {
            id: "entry".into(),
            text: "Seed!".into()
        })
    );
    assert_eq!(h.app_mut().editor().unwrap().1.text(), "");
    key(&mut h, NamedKey::Backspace);
    assert_eq!(
        h.app().pages.said().last(),
        Some(&Event::Erase { id: "entry".into() })
    );
    replace(&mut h, Node::Divider);
    assert!(h.app_mut().editor().is_none());
    replace(&mut h, field(10, true));
    assert!(h.app_mut().editor().is_none());
}

#[test]
fn tips_require_rest_dismiss_on_press_and_follow_keyboard_focus() {
    let mut h = host(
        node(
            json!({"k":"column","children":[{"k":"tip","text":"Keep the first copy","child":{"k":"button","label":"One","id":"one"}},{"k":"tip","text":"Keep the second copy","child":{"k":"button","label":"Two","id":"two"}}]}),
        ),
        DESKTOP,
    );
    let two = region(&h, Role::Button, "Two");
    point_at(&mut h, two);
    assert!(h.find(Role::Text, "Keep the second copy").is_none());
    h.advance(Duration::from_millis(480));
    h.frame();
    let tip = region(&h, Role::Text, "Keep the second copy");
    assert!(tip.y >= two.y + two.h);
    capture(&mut h, "tip", DESKTOP);
    assert!(h.click_on(Role::Button, "Two"));
    h.frame();
    assert!(h.find(Role::Text, "Keep the second copy").is_none());
    assert_eq!(h.app().pages.said(), [Event::Press { id: "two".into() }]);
    h.move_to(Pointer::Mouse, 800., 600.);
    h.frame();
    for _ in 0..30 {
        key(&mut h, NamedKey::Tab);
        if h.scene().feedback.focused == h.find(Role::Button, "One").unwrap().target {
            break;
        }
    }
    assert!(h.find(Role::Text, "Keep the first copy").is_some());
    assert!(h.find(Role::Text, "Keep the second copy").is_none());
}

#[test]
fn unknown_targets_invalid_trees_and_event_floods_leave_the_host_responsive() {
    let valid = node(json!({"k":"button","id":"ok","label":"Press me"}));
    let mut h = host(valid.clone(), DESKTOP);
    assert!(
        !h.app_mut()
            .event(Action::Element(u16::MAX), xen::Event::Press)
    );
    assert_eq!(h.app().pages.said(), []);
    let old = h.find(Role::Button, "Press me").unwrap().target.unwrap();
    let mut nested = valid.clone();
    for _ in 0..api::MAX_DEPTH {
        nested = Node::Column {
            children: vec![nested],
        };
    }
    let bad_id = Node::Button {
        id: "bad id".into(),
        label: "Refuse".into(),
        overflow: Default::default(),
    };
    for invalid in [
        Node::Row {
            children: vec![Node::Divider; api::MAX_NODES],
        },
        nested,
        bad_id,
        Node::Column {
            children: vec![
                Node::Text {
                    text: "a".repeat(api::MAX_TEXT),
                    tone: Tone::Body,
                    size: None,
                    lines: None,
                    overflow: Default::default()
                };
                70
            ],
        },
    ] {
        replace(&mut h, invalid);
        assert!(content(&h, INVALID));
        assert!(!h.app_mut().event(old, xen::Event::Press));
        assert_eq!(h.app().pages.targets_len(), 0);
        assert_eq!(h.app().pages.said(), []);
    }
    replace(&mut h, valid);
    let action = h.find(Role::Button, "Press me").unwrap().target.unwrap();
    assert_ne!(action, old);
    for _ in 0..1000 {
        h.app_mut().event(action, xen::Event::Press);
    }
    h.frame();
    assert_eq!(
        h.app().pages.said().len(),
        peersus_app::page_views::MOST_PER_SECOND
    );
    assert!(content(&h, BUSY));
    h.advance(Duration::from_secs(3));
    h.frame();
    assert!(h.click_on(Role::Button, "Press me"));
    assert_eq!(
        h.app().pages.said().len(),
        peersus_app::page_views::MOST_PER_SECOND + 1
    );
    assert!(h.click_on(Role::Tab, "PEERS"));
    h.frame();
    assert_eq!(h.app().pages.said(), []);
    assert!(!h.app_mut().event(action, xen::Event::Press));
}

#[test]
fn visibility_and_size_coalesce_moves_until_input_and_a_missing_view_reopens_once() {
    let moving = |x: i32, size: u16| {
        node(
            json!({"k":"box","style":{"width":{"unit":"px","value":240},"height":{"unit":"px","value":100},"clip":true},"children":[{"k":"box","id":"item","observe":["visibility","size"],"style":{"width":{"unit":"px","value":size},"height":{"unit":"px","value":40},"at":[x,0],"background":"accent"}}]}),
        )
    };
    let mut h = host(moving(0, 100), DESKTOP);
    assert!(matches!(
        h.app().pages.said(),
        [
            Event::Open,
            Event::Visibility {
                visible: true,
                foreground: true,
                ..
            },
            Event::Size { width: 100000, .. }
        ]
    ));
    replace(&mut h, moving(25000, 100));
    assert_eq!(h.app().pages.said().len(), 3);
    let item = region(&h, Role::Group, "item");
    h.click(centre(item).0, centre(item).1);
    assert!(
        matches!(&h.app().pages.said()[3..],[Event::Size{x,..},Event::Pointer{phase:PointerPhase::Down,..},Event::Pointer{phase:PointerPhase::Up,..}] if *x==(item.x*1000.)as i32)
    );
    h.focus(false);
    h.frame();
    assert!(matches!(
        h.app().pages.said().last(),
        Some(Event::Visibility {
            visible: true,
            foreground: false,
            ..
        })
    ));
    h.focus(true);
    h.frame();
    replace(&mut h, moving(250000, 100));
    assert!(matches!(
        h.app().pages.said().last(),
        Some(Event::Visibility {
            visible: false,
            foreground: true,
            ..
        })
    ));
    replace(&mut h, Node::Divider);
    assert!(matches!(
        h.app().pages.said().last(),
        Some(Event::Visibility {
            visible: false,
            foreground: false,
            ..
        })
    ));
    h.app_mut().view.as_mut().unwrap().page_views.clear();
    h.frame();
    h.frame();
    assert!(content(&h, "Loading…"));
    assert_eq!(
        h.app()
            .pages
            .said()
            .iter()
            .filter(|e| **e == Event::Open)
            .count(),
        2
    );
}

#[test]
fn an_oscillating_measure_is_suppressed_but_resizing_and_real_input_break_the_cycle() {
    let panel = |width: u16| {
        node(
            json!({"k":"box","id":"graph","observe":["size"],"style":{"width":{"unit":"px","value":width},"height":{"unit":"px","value":50}}}),
        )
    };
    let mut h = host(panel(80), DESKTOP);
    for i in 0..32 {
        replace(&mut h, panel(if i % 2 == 0 { 90 } else { 80 }));
    }
    assert_eq!(h.app().pages.said().len(), 4);
    let (x, y) = centre(region(&h, Role::Group, "graph"));
    h.click(x, y);
    assert!(matches!(
        h.app().pages.said()[4],
        Event::Size { width: 80000, .. }
    ));
    replace(&mut h, panel(120));
    assert!(matches!(
        h.app().pages.said().last(),
        Some(Event::Size { width: 120000, .. })
    ));
}

fn plain_box(id: &str, w: u16, h: u16, colour: &str) -> Json {
    json!({"k":"box","id":id,"style":{"width":{"unit":"px","value":w},"height":{"unit":"px","value":h},"background":colour}})
}

#[test]
fn measured_grid_wraps_whole_chips_and_respects_corners_padding_gap_and_width_caps() {
    let chip = |id: &str| json!({"k":"box","id":id,"style":{"padding":8,"background":"surface","border":true,"radius":[10,10,10,10]},"children":[{"k":"text","text":id,"size":13}]});
    let tree = node(json!({"k":"column","children":[
        {"k":"box","id":"grid","style":{"width":{"unit":"px","value":172},"padding":10,"gap":8,"horizontal":true,"wrap":true,"background":"raised"},"children":[chip("surface"),chip("raised"),chip("border")]},
        {"k":"box","id":"card","style":{"width":{"unit":"px","value":520},"height":{"unit":"px","value":106},"background":"accent","radius":[26,0,26,0],"center":true},"children":[{"k":"text","text":"Centered"}]},
        {"k":"box","id":"tiers","style":{"width":{"unit":"px","value":520},"height":{"unit":"px","value":120},"gap":6,"padding":6,"bottom":true,"background":"surface"},"children":[{"k":"box","id":"caption","style":{"width":{"unit":"fill_minimum"},"height":{"unit":"px","value":25},"background":"raised"}},plain_box("width",210,24,"success")]}
    ]}));
    for size in [DESKTOP, PHONE] {
        let mut h = host(tree.clone(), size);
        let grid = region(&h, Role::Group, "grid");
        let a = region(&h, Role::Group, "surface");
        let b = region(&h, Role::Group, "raised");
        let c = region(&h, Role::Group, "border");
        assert_eq!((a.x, a.y), (grid.x + 10., grid.y + 10.));
        assert!((b.x - a.x - a.w - 8.).abs() < 0.1);
        assert_eq!(a.y, b.y);
        assert_eq!(c.x, a.x);
        assert!(c.y >= b.y + b.h + 7.9);
        for word in ["surface", "raised", "border"] {
            assert!(words(&h, word).is_some(), "chip split: {word}");
        }
        let card = region(&h, Role::Group, "card");
        assert!(card.w <= 520. && card.x + card.w <= size.0 as f32);
        let inked = ink(h.app().palette().receive);
        for (x, y, inside) in [
            (2., 2., false),
            (card.w - 2., 2., true),
            (card.w - 2., card.h - 2., false),
            (2., card.h - 2., true),
        ] {
            assert_eq!(
                pixel(&mut h, size, card.x + x, card.y + y) == inked,
                inside,
                "corner {x},{y}"
            );
        }
        let (x, y, _, _) = words(&h, "Centered").unwrap();
        assert!(x > card.x + card.w / 4. && y > card.y + 30.);
        let near = region(&h, Role::Group, "caption");
        let wide = region(&h, Role::Group, "width");
        let tiers = region(&h, Role::Group, "tiers");
        assert_eq!(near.w, wide.w);
        assert_eq!(wide.y, near.y + near.h + 6.);
        assert_eq!(wide.y + wide.h, tiers.y + tiers.h - 6.);
        capture(&mut h, "layout", size);
    }
}

#[test]
fn flex_percent_absolute_children_and_overlays_take_their_own_logical_room() {
    let tree = node(
        json!({"k":"box","id":"parent","style":{"width":{"unit":"px","value":320},"height":{"unit":"px","value":200},"padding":10,"horizontal":true,"gap":10,"clip":true},"children":[
            {"k":"box","id":"first","style":{"height":{"unit":"percent","value":5000},"width":{"unit":"flex","value":1},"background":"accent"}},
            {"k":"box","id":"second","style":{"height":{"unit":"percent","value":10000},"width":{"unit":"flex","value":3},"background":"raised"}},
            {"k":"box","id":"float","style":{"overlay":true,"at":[-20000,20000],"width":{"unit":"px","value":70},"height":{"unit":"px","value":45},"background":"danger"}}
        ]}),
    );
    let mut h = host(tree, DESKTOP);
    let p = region(&h, Role::Group, "parent");
    let a = region(&h, Role::Group, "first");
    let b = region(&h, Role::Group, "second");
    let layer = region(&h, Role::Group, "float");
    assert_eq!(a.w * 3., b.w);
    assert_eq!(b.x, a.x + a.w + 10.);
    assert_eq!(b.h, a.h * 2.);
    assert_eq!((layer.x, layer.y, layer.w), (p.x, p.y + 30., 60.));
    let red = ink(h.app().palette().bad);
    assert_eq!(pixel(&mut h, DESKTOP, p.x + 20., p.y + 35.), red);
    assert_ne!(pixel(&mut h, DESKTOP, p.x - 1., p.y + 35.), red);
    h.click(p.x + 20., p.y + 35.);
    assert!(
        matches!(h.app().pages.said(),[Event::Pointer{id,phase:PointerPhase::Down,..},Event::Pointer{phase:PointerPhase::Up,..}] if id=="float")
    );
}

#[test]
fn reveal_grows_and_fades_without_moving_after_settling_or_under_reduced_motion() {
    let tree = node(
        json!({"k":"column","children":[{"k":"box","id":"panel","style":{"width":{"unit":"px","value":240},"height":{"unit":"px","value":100},"background":"accent","padding":12,"reveal":true,"opacity":5000},"children":[{"k":"text","text":"Incoming","tone":"title"}]},plain_box("below",100,20,"raised")]}),
    );
    let mut s = snapshot(tree.clone());
    s.settings.reduced_motion = false;
    for size in [DESKTOP, PHONE] {
        let mut h = showing(&s, size);
        let start = region(&h, Role::Group, "below").y;
        h.advance(Duration::from_millis(90));
        h.frame();
        let during = region(&h, Role::Group, "below").y;
        assert!(start < during && during < start + 100.);
        capture(&mut h, "reveal-moving", size);
        let opening = region(&h, Role::Group, "panel");
        let dim = pixel(&mut h, size, opening.x + 215., opening.y + 25.);
        h.advance(Duration::from_millis(210));
        h.frame();
        let full = region(&h, Role::Group, "below").y;
        assert_eq!(full, start + 100.);
        let p = region(&h, Role::Group, "panel");
        let palette = h.app().palette();
        let blended = mixed(palette.receive, palette.background, 127.5);
        let actual = pixel(&mut h, size, p.x + 215., p.y + 25.);
        assert_ne!(dim, actual);
        capture(&mut h, "reveal", size);
        for (a, b) in [
            ((actual >> 16) as u8, blended.0),
            ((actual >> 8) as u8, blended.1),
            (actual as u8, blended.2),
        ] {
            assert!(a.abs_diff(b) <= 1);
        }
        let instant = host(tree.clone(), size);
        assert_eq!(region(&instant, Role::Group, "below").y, full);
    }
}

#[test]
fn a_rounded_scroll_box_masks_each_visible_child_and_its_press_target() {
    let row = |id: &str, fill: &str| {
        json!({"k":"box","id":id,"observe":["press"],"style":{
            "width":{"unit":"px","value":260},"height":{"unit":"px","value":120},
            "background":fill
        }})
    };
    let tree = node(json!({"k":"box","id":"card","style":{
        "width":{"unit":"px","value":260},"height":{"unit":"px","value":120},
        "radius":[32,0,0,32],"scroll":true,"background":"surface"
    },"children":[row("first", "accent"), row("last", "success")]}));
    let mut h = host(tree, PHONE);
    rest(&mut h);
    let card = region(&h, Role::Group, "card");
    let palette = h.app().palette();
    let (x, y) = centre(card);
    let scroll = h.scene().scroll_target(x, y).unwrap();
    let bar = h.find(Role::Slider, "Position").unwrap();
    let lane = bar.bounds;
    for (name, colour) in [("first", palette.receive), ("last", palette.good)] {
        let target = h.find(Role::Button, name).unwrap().target;
        for y in [card.y + 2., card.y + card.h - 2.] {
            let left = card.x + 2.;
            let right = card.x + card.w - 2.;
            assert_eq!(pixel(&mut h, PHONE, left, y), ink(palette.background));
            assert_eq!(pixel(&mut h, PHONE, right, y), ink(colour));
            assert_ne!(h.scene().target(left, y), target);
            assert_ne!(h.scene().scroll_target(left, y), Some(scroll));
            // Inside the overlay a finger still reaches the precise child; a mouse
            // gets the bar, and just outside the lane both original hits survive.
            assert_eq!(
                h.scene()
                    .pointer_target(Pointer::Touch(1), right, y)
                    .map(|p| p.action),
                target
            );
            assert_eq!(h.scene().target(right, y), bar.target);
            assert_eq!(h.scene().scroll_target(right, y), bar.target);
            assert_eq!(h.scene().target(lane.x - 1., y), target);
            assert_eq!(h.scene().scroll_target(lane.x - 1., y), Some(scroll));
        }
        if name == "first" {
            h.wheel(x, y, Scroll::End);
            h.frame();
        }
    }
    capture(&mut h, "rounded-scroll", PHONE);
}

#[test]
fn a_clipped_raw_child_cannot_claim_a_contact_in_an_ancestors_cut_corner() {
    use xen::TouchPhase::{End, Start};
    let tree = node(json!({"k":"box","style":{"clip":true,"radius":[32,0,0,0]},
        "children":[plain_box("pad", 240, 150, "accent")]}));
    let mut h = host(tree, PHONE);
    let pad = region(&h, Role::Group, "pad");
    let (x, y) = (pad.x + 2., pad.y + 2.);
    assert!(!h.touch(1, Start, x, y));
    h.touch(1, End, x, y);
    assert_eq!(h.app().pages.said(), []);
    assert!(h.touch(2, Start, pad.x + 64., y));
    assert!(h.touch(2, End, x, y));
    assert!(matches!(
        h.app().pages.said(),
        [
            Event::Pointer {
                phase: PointerPhase::Down,
                ..
            },
            Event::Pointer {
                phase: PointerPhase::Up,
                ..
            }
        ]
    ));
}

fn vertical(rows: u16, bottom: bool) -> Node {
    let children:Vec<_>=(0..rows).map(|i|json!({"k":"box","id":format!("r{i}"),"observe":["press"],"style":{"width":{"unit":"percent","value":10000},"height":{"unit":"px","value":40},"background":if i+1==rows{"danger"}else{"surface"},"padding":8},"children":[{"k":"text","text":format!("Line {i}")}]})).collect();
    node(
        json!({"k":"box","id":"log","style":{"width":{"unit":"px","value":280},"height":{"unit":"px","value":180},"gap":4,"scroll":true,"bottom":bottom},"children":children}),
    )
}

#[test]
fn scrollbar_pages_and_drags_a_guest_box_without_pressing_a_row() {
    use crate::native::tests::thumb;
    for size in [DESKTOP, PHONE] {
        let mut h = host(vertical(2, false), size);
        assert!(h.find(Role::Slider, "Position").is_none());
        replace(&mut h, vertical(18, false));
        let log = region(&h, Role::Group, "log");
        let lane = region(&h, Role::Slider, "Position");
        assert_eq!(lane.intersect(log), lane);
        assert!(thumb(&h, lane).is_none());
        h.wheel(log.x + 10., log.y + 20., Scroll::Pixels(44.));
        h.frame();
        assert_eq!(region(&h, Role::Button, "r1").y, log.y);
        assert!(thumb(&h, lane).is_some());
        capture(&mut h, "scrollbar", size);
        let x = lane.x + lane.w / 2.;
        h.click(x, lane.y + lane.h - 12.);
        h.frame();
        let position = |h: &Headless<App>| match h.find(Role::Slider, "Position").unwrap().value {
            Value::Number { value, .. } => value,
            _ => panic!("missing numeric scroll range"),
        };
        assert_eq!(position(&h), 44. + log.h);
        let handle = thumb(&h, lane).unwrap();
        let y = handle.y + 5.;
        h.press(Pointer::Mouse, x, y);
        h.move_to(Pointer::Mouse, x, lane.y);
        h.release(Pointer::Mouse, x, lane.y);
        h.frame();
        assert_eq!(position(&h), 0.);
        assert_eq!(region(&h, Role::Button, "r0").y, log.y);
        assert!(h.app().pages.said().is_empty());
        h.wheel(x, log.y + 20., Scroll::Pixels(44.));
        h.frame();
        assert_eq!(position(&h), 44.);
        h.click(lane.x - 1., log.y + 20.);
        h.frame();
        assert_eq!(h.app().pages.said(), [Event::Press { id: "r1".into() }]);
        replace(&mut h, vertical(2, false));
        assert!(h.find(Role::Slider, "Position").is_none());
    }
}

#[test]
fn scrolling_follows_newest_only_at_the_end_and_drags_on_pressed_children_do_not_activate() {
    let mut h = host(vertical(2, true), PHONE);
    let log = region(&h, Role::Group, "log");
    assert_eq!(region(&h, Role::Button, "r1").y + 40., log.y + log.h);
    replace(&mut h, vertical(12, true));
    assert_eq!(region(&h, Role::Button, "r11").y + 40., log.y + log.h);
    replace(&mut h, vertical(13, true));
    assert_eq!(region(&h, Role::Button, "r12").y + 40., log.y + log.h);
    let (x, y) = centre(log);
    h.wheel(x, y, Scroll::Home);
    h.frame();
    assert_eq!(region(&h, Role::Button, "r0").y, log.y);
    replace(&mut h, vertical(15, true));
    assert_eq!(region(&h, Role::Button, "r0").y, log.y);
    let (x, y) = centre(region(&h, Role::Button, "r3"));
    h.press(Pointer::Mouse, x, y);
    h.move_to(Pointer::Mouse, x, y - 70.);
    h.release(Pointer::Mouse, x, y - 70.);
    h.frame();
    assert!(h.find(Role::Button, "r0").is_none());
    assert_eq!(h.app().pages.said(), []);
    capture(&mut h, "scrolled-log", PHONE);
    h.wheel(x, log.y + 50., Scroll::End);
    h.frame();
    let log = region(&h, Role::Group, "log");
    assert_eq!(region(&h, Role::Button, "r14").y + 40., log.y + log.h);
}
#[test]
fn horizontal_scroll_supports_wheel_drag_and_a_nested_vertical_viewport() {
    let tree = node(
        json!({"k":"box","id":"scroller","style":{"width":{"unit":"px","value":180},"height":{"unit":"px","value":140},"horizontal":true,"scroll":true,"gap":10},"children":[
            {"k":"button","id":"lead","label":"Beginning"},
            {"k":"box","style":{"width":{"unit":"px","value":200},"height":{"unit":"px","value":100},"background":"raised"}},
            {"k":"box","id":"inside","style":{"width":{"unit":"px","value":160},"height":{"unit":"px","value":130},"scroll":true},"children":[plain_box("top",160,120,"accent"),plain_box("end",160,120,"success")]}
        ]}),
    );
    let mut h = host(tree, PHONE);
    let r = region(&h, Role::Group, "scroller");
    let gear = region(&h, Role::Button, "Settings");
    let (x, y) = centre(r);
    assert!(h.find(Role::Group, "inside").is_none());
    h.wheel(x, y, Scroll::End);
    h.frame();
    assert!(h.find(Role::Button, "Beginning").is_none());
    let nested = region(&h, Role::Group, "inside");
    // Neither the horizontal strip nor its vertical child scrolls the page.
    assert_eq!(region(&h, Role::Group, "scroller"), r);
    assert_eq!(region(&h, Role::Button, "Settings"), gear);
    capture(&mut h, "nested-end", PHONE);
    h.wheel(x, y, Scroll::End);
    h.frame();
    assert!(
        h.find(Role::Group, "top")
            .is_none_or(|visible| visible.bounds.h <= 10.)
    );
    assert_eq!(region(&h, Role::Group, "end").h, 120.);
    assert_eq!(region(&h, Role::Group, "inside"), nested);
    assert_eq!(region(&h, Role::Button, "Settings"), gear);
    let now = region(&h, Role::Group, "scroller");
    h.wheel(now.x + 5., now.y + now.h - 4., Scroll::Home);
    h.frame();
    assert!(h.find(Role::Button, "Beginning").is_some());
    let now = region(&h, Role::Group, "scroller");
    let lane = region(&h, Role::Slider, "Position");
    assert_eq!(lane.y + lane.h, now.y + now.h);
    let y = lane.y - 4.;
    h.press(Pointer::Mouse, x, y);
    h.move_to(Pointer::Mouse, x - 350., y);
    h.release(Pointer::Mouse, x - 350., y);
    h.frame();
    capture(&mut h, "nested-drag", PHONE);
    assert_eq!(region(&h, Role::Group, "scroller"), r);
    assert_eq!(region(&h, Role::Group, "inside"), nested);
    assert_eq!(region(&h, Role::Button, "Settings"), gear);
    assert_eq!(region(&h, Role::Group, "end").h, 120.);
    // Grabbing the bottom thumb moves in the opposite direction to dragging content.
    let handle = crate::native::tests::thumb(&h, lane).unwrap();
    let (x, y) = centre(handle);
    h.press(Pointer::Mouse, x, y);
    h.move_to(Pointer::Mouse, lane.x, y);
    h.release(Pointer::Mouse, lane.x, y);
    h.frame();
    assert!(h.find(Role::Button, "Beginning").is_some());
    assert!(h.find(Role::Group, "inside").is_none());
    assert_eq!(region(&h, Role::Button, "Settings"), gear);
}

#[test]
fn a_raw_guest_contact_in_the_gap_does_not_take_a_contact_on_the_header() {
    use xen::TouchPhase::{End, Move, Start};
    let panel = node(json!({"k":"column","children":[
        plain_box("touch", 380, 160, "accent"),
        plain_box("more", 380, 1150, "surface"),
    ]}));
    let mut h = host(panel, PHONE);
    let y = region(&h, Role::Group, "touch").y;
    h.wheel(200., y + 40., Scroll::Pixels(y + 20.));
    h.frame();
    h.wheel(200., y + 40., Scroll::Pixels(-20.));
    h.frame();
    let gear = region(&h, Role::Button, "Settings");
    let (x, y) = centre(gear);
    assert!(region(&h, Role::Group, "touch").contains(x, y));
    assert!(h.touch(1, Start, 200., y));
    // A drag already claimed by the page keeps its owner over a piece.
    assert!(h.touch(1, Move, x, y));
    assert!(h.touch(1, End, x, y));
    assert!(
        matches!(h.app().pages.said(), [Event::Pointer { id, phase: PointerPhase::Down, .. }, Event::Pointer { phase: PointerPhase::Move, .. }, Event::Pointer { phase: PointerPhase::Up, .. }] if id == "touch")
    );
    // Hide the guest with one more contact still down.
    assert!(h.touch(3, Start, 200., y));
    assert!(!h.touch(2, Start, x, y));
    assert!(!h.touch(2, End, x, y));
    h.frame();
    assert!(h.app().chrome.sheet());
    assert!(h.app().pages.page.input.boxes.is_empty());
    h.touch(3, End, 200., y);
    assert!(h.click_on(Role::Tab, LABEL));
    h.frame();
    let (x, y) = centre(region(&h, Role::Group, "touch"));
    assert!(h.touch(3, Start, x, y));
    assert!(h.touch(3, End, x, y));
    assert!(matches!(
        h.app().pages.said(),
        [
            Event::Pointer {
                phase: PointerPhase::Down,
                ..
            },
            Event::Pointer {
                phase: PointerPhase::Up,
                ..
            }
        ]
    ));
}

#[test]
fn the_document_scrolls_a_tall_intrinsic_column_and_the_page_sized_scroll_root() {
    for wrapped in [true, false] {
        let children: Vec<_> = (0..16)
            .map(|i| plain_box(&format!("card{i}"), 300, 100, "surface"))
            .collect();
        let tree = if wrapped {
            json!({"k":"tip","text":"Document","child":{"k":"box","style":{"width":{"unit":"percent","value":10000},"height":{"unit":"flex","value":1},"scroll":true},"children":children}})
        } else {
            json!({"k":"column","children":children})
        };
        let mut h = host(node(tree), PHONE);
        let (x, y) = centre(region(&h, Role::Group, "card0"));
        assert!(h.find(Role::Group, "card15").is_none());
        if !wrapped {
            // A guest's outer document shares the ordinary phone page clip.
            let first = region(&h, Role::Group, "card0");
            let mark = region(&h, Role::Image, "Peersus");
            assert!(first.y > mark.y + mark.h);
            let point = (x, mark.y + mark.h / 2.);
            let blank = pixel(&mut h, PHONE, point.0, point.1);
            h.wheel(x, y, Scroll::Pixels(first.y + 20.));
            h.frame();
            assert!(h.find(Role::Image, "Peersus").is_none());
            h.wheel(x, y, Scroll::Pixels(-20.));
            h.frame();
            assert_eq!(region(&h, Role::Image, "Peersus"), mark);
            assert_eq!(region(&h, Role::Group, "card0").y, mark.y);
            assert_ne!(pixel(&mut h, PHONE, point.0, point.1), blank);
            assert_eq!(
                h.scene().scroll_target(point.0, point.1),
                Some(Action::PageScroll)
            );
            capture(&mut h, "under-corners", PHONE);
        }
        h.wheel(x, y, Scroll::End);
        h.frame();
        assert!(h.find(Role::Group, "card0").is_none());
        assert_eq!(region(&h, Role::Group, "card15").h, 100.);
    }
}

fn tick_count(h: &Headless<App>, name: &str) -> usize {
    h.app()
        .pages
        .said()
        .iter()
        .filter(|e| matches!(e,Event::Tick{id,..} if id==name))
        .count()
}
fn clock(cadence: u16) -> Node {
    node(
        json!({"k":"box","id":"timer-list","style":{"width":{"unit":"px","value":210},"height":{"unit":"px","value":100},"scroll":true},"children":[
            {"k":"interval","id":"boxed","milliseconds":cadence,"child":plain_box("clock",200,60,"accent")},
            {"k":"interval","id":"plain","milliseconds":cadence,"child":{"k":"text","text":"Always mounted"}},
            plain_box("long",200,420,"raised")
        ]}),
    )
}
#[test]
fn timers_track_partial_clips_cadence_window_size_and_activity_but_not_keyboard_focus() {
    use crate::link::Activity;
    let mut h = host(clock(100), DESKTOP);
    let (x, y) = centre(region(&h, Role::Group, "timer-list"));
    assert_eq!((tick_count(&h, "boxed"), tick_count(&h, "plain")), (1, 1));
    h.focus(false);
    h.advance(Duration::from_millis(110));
    h.frame();
    assert_eq!(tick_count(&h, "boxed"), 2);
    h.wheel(x, y, Scroll::Pixels(170.));
    h.frame();
    h.advance(Duration::from_millis(120));
    h.frame();
    assert_eq!((tick_count(&h, "boxed"), tick_count(&h, "plain")), (2, 3));
    h.wheel(x, y, Scroll::Pixels(-140.));
    h.frame();
    assert_eq!(region(&h, Role::Group, "clock").h, 30.);
    assert_eq!(tick_count(&h, "boxed"), 3);
    replace(&mut h, clock(1000));
    h.advance(Duration::from_millis(500));
    h.frame();
    assert_eq!(tick_count(&h, "boxed"), 3);
    replace(&mut h, clock(100));
    h.advance(Duration::from_millis(100));
    h.frame();
    assert_eq!(tick_count(&h, "boxed"), 4);
    let awake = Activity {
        resumed: true,
        screen_on: true,
    };
    let (tx, rx) = tokio::sync::watch::channel(awake);
    h.app_mut().pages.activity(Some(rx));
    for state in [
        Activity {
            resumed: false,
            ..awake
        },
        Activity {
            screen_on: false,
            ..awake
        },
    ] {
        let before = tick_count(&h, "boxed");
        tx.send_replace(state);
        h.frame();
        h.advance(Duration::from_secs(2));
        h.frame();
        assert_eq!(tick_count(&h, "boxed"), before);
        tx.send_replace(awake);
        h.frame();
        assert_eq!(tick_count(&h, "boxed"), before + 1);
    }
    let before = tick_count(&h, "boxed");
    h.resize(0, 0);
    h.frame();
    h.advance(Duration::from_secs(1));
    h.frame();
    assert_eq!(tick_count(&h, "boxed"), before);
    h.resize(DESKTOP.0, DESKTOP.1);
    h.frame();
    assert_eq!(tick_count(&h, "boxed"), before + 1);
    replace(&mut h, Node::Divider);
    h.advance(Duration::from_secs(1));
    h.frame();
    assert_eq!(tick_count(&h, "boxed"), before + 1);
}

#[test]
fn scroll_and_glide_reveal_long_text_then_respect_manual_input_focus_and_reduced_motion() {
    let line = |overflow: &str| {
        node(
            json!({"k":"box","id":"room","style":{"width":{"unit":"px","value":136}},"children":[{"k":"text","text":LONG,"overflow":overflow,"lines":1}]}),
        )
    };
    let mut s = snapshot(line("scroll"));
    s.settings.reduced_motion = false;
    let mut h = showing(&s, PHONE);
    let r = region(&h, Role::Group, "room");
    assert!(content(&h, "…"));
    assert!(words(&h, LONG).is_none());
    point_at(&mut h, r);
    let start = words(&h, LONG).unwrap().0;
    h.advance(Duration::from_millis(300));
    h.frame();
    assert_eq!(words(&h, LONG).unwrap().0, start);
    h.advance(Duration::from_millis(2700));
    h.frame();
    assert!(words(&h, LONG).unwrap().0 < start - 5.);
    let (x, y) = centre(r);
    let before = words(&h, LONG).unwrap().0;
    assert!(h.wheel_by(x, y, (0., 36.), true));
    h.frame();
    let manual = words(&h, LONG).unwrap().0;
    assert_eq!(manual, before - 36.);
    assert!(h.find(Role::Slider, "Position").is_none());
    h.advance(Duration::from_secs(4));
    h.frame();
    assert_eq!(
        region(&h, Role::Group, "room"),
        r,
        "a line wheel cannot move the whole page"
    );
    assert_eq!(words(&h, LONG).unwrap().0, manual);
    h.move_to(Pointer::Mouse, 390., 800.);
    h.frame();
    assert!(words(&h, LONG).is_none());
    replace(&mut h, line("glide"));
    let origin = words(&h, LONG).unwrap().0;
    h.advance(Duration::from_secs(4));
    h.frame();
    assert!(words(&h, LONG).unwrap().0 < origin);
    h.focus(false);
    h.frame();
    let still = words(&h, LONG).unwrap().0;
    h.advance(Duration::from_secs(3));
    h.frame();
    assert_eq!(words(&h, LONG).unwrap().0, still);
    h.focus(true);
    h.app_mut().view.as_mut().unwrap().settings.reduced_motion = true;
    h.frame();
    h.advance(Duration::from_secs(5));
    h.frame();
    assert_eq!(words(&h, LONG).unwrap().0, origin);
    h.wheel(x, y, Scroll::Pixels(32.));
    h.frame();
    assert_eq!(words(&h, LONG).unwrap().0, origin - 32.);
}

#[test]
fn a_touch_runs_one_trip_and_reduced_motion_wraps_only_while_the_finger_is_down() {
    use xen::TouchPhase::{End, Start};
    let tree = node(
        json!({"k":"box","id":"room","style":{"width":{"unit":"px","value":136}},"children":[{"k":"text","text":LONG,"overflow":"scroll"}]}),
    );
    let mut snap = snapshot(tree);
    snap.settings.reduced_motion = false;
    let mut h = showing(&snap, PHONE);
    let r = region(&h, Role::Text, LONG);
    let (x, y) = centre(r);
    assert!(h.scene().control_at(x, y).is_none());
    h.touch(7, Start, x, y);
    h.frame();
    h.touch(7, End, x, y);
    h.frame();
    assert_eq!(words(&h, LONG).unwrap().0, r.x);
    h.advance(Duration::from_secs(3));
    h.frame();
    assert!(words(&h, LONG).unwrap().0 < r.x);
    h.advance(Duration::from_secs(32));
    h.frame();
    assert!(words(&h, LONG).is_none() && content(&h, "…"));
    h.app_mut().view.as_mut().unwrap().settings.reduced_motion = true;
    h.frame();
    h.touch(9, Start, x, y);
    h.frame();
    assert!(!content(&h, "…") && content(&h, "hold"));
    assert!(h.scene().primitives.iter().any(|primitive|matches!(primitive,
        Primitive::Text{range,y,size,clip,..} if h.scene().text.get(range.clone()).is_some_and(|s|s.contains("hold"))
        && *y>=clip.y && *y+*size<=clip.y+clip.h && clip.y+clip.h>=r.y+3.*r.h
    )),"the final word is not visible inside the real paint clip");
    capture(&mut h, "line-held", PHONE);
    h.touch(9, End, x, y);
    h.frame();
    assert!(content(&h, "…") && !content(&h, "hold"));
}

#[test]
fn touch_reorders_only_after_the_hold_and_never_activates_a_dragged_row() {
    use xen::TouchPhase::{End, Move, Start};
    let row = |id: &str| json!({"k":"box","id":id,"observe":["press","reorder"],"style":{"width":{"unit":"px","value":220},"height":{"unit":"px","value":58},"background":"raised"}});
    let tree = node(json!({"k":"column","children":[row("first"),row("last")]}));
    let mut h = host(tree, DESKTOP);
    let (x, y) = centre(region(&h, Role::Button, "first"));
    let down = region(&h, Role::Button, "last").y + 53.;
    h.touch(1, Start, x, y);
    h.touch(1, Move, x, down);
    h.touch(1, End, x, down);
    h.frame();
    assert_eq!(h.app().pages.said(), []);
    h.touch(2, Start, x, y);
    h.advance(xen::HOLD);
    h.frame();
    h.touch(2, End, x, y);
    h.frame();
    assert_eq!(h.app().pages.said(), [Event::Hold { id: "first".into() }]);
    h.touch(3, Start, x, y);
    h.advance(xen::HOLD);
    h.frame();
    h.touch(3, Move, x, down);
    h.frame();
    h.touch(3, End, x, down);
    h.frame();
    assert_eq!(
        &h.app().pages.said()[1..],
        [Event::Reorder {
            id: "first".into(),
            before: None
        }]
    );
}

#[test]
fn caption_wrapping_limits_and_font_override_are_visible_without_stealing_button_or_toggle_presses()
{
    let captions = |mode: &str| {
        node(
            json!({"k":"box","style":{"width":{"unit":"px","value":164},"gap":10},"children":[
                {"k":"button","id":"go","label":LONG,"overflow":mode},
                {"k":"toggle","id":"sound","label":LONG,"on":false,"overflow":mode},
                {"k":"text","text":format!("{LONG} plus a third line that cannot fit"),"lines":2},
                {"k":"text","text":"Small","tone":"muted","size":9},
                {"k":"text","text":"Big","tone":"muted","size":34}
            ]}),
        )
    };
    let mut h = host(captions("ellipsis"), PHONE);
    // The accessible switch and pointer target both span the wrapped caption.
    let switch_row = |host: &Headless<App>| {
        let switch = host.find(Role::Switch, LONG).unwrap();
        let (x, y) = centre(switch.bounds);
        let (action, row) = host.scene().target_with_bounds(x, y).unwrap();
        assert_eq!(Some(action), switch.target);
        assert_eq!(switch.bounds, row);
        row
    };
    let plain = (region(&h, Role::Button, LONG).h, switch_row(&h).h);
    let small = words(&h, "Small").unwrap();
    let big = words(&h, "Big").unwrap();
    assert_eq!((small.2, big.2), (9., 34.));
    assert_eq!(small.3, big.3);
    capture(&mut h, "caption-wrapped", PHONE);
    let switch = switch_row(&h);
    let clipped: Vec<_> = h
        .scene()
        .primitives
        .iter()
        .filter_map(|p| {
            if let Primitive::Text { range, y, .. } = p
                && *y > switch.y + switch.h
                && *y < small.1
            {
                h.scene().text.get(range.clone())
            } else {
                None
            }
        })
        .collect();
    let lines = clipped.join("\n");
    assert!(
        lines.starts_with("A much longer") && lines.ends_with('…') && lines.lines().count() == 2,
        "caption={clipped:?}"
    );
    replace(&mut h, captions("scroll"));
    let pressed = region(&h, Role::Button, LONG);
    let toggle = switch_row(&h);
    assert!(pressed.h < plain.0 && toggle.h < plain.1);
    point_at(&mut h, pressed);
    assert!(h.click_on(Role::Button, LONG));
    h.frame();
    h.click(toggle.x + 5., centre(toggle).1);
    assert_eq!(
        h.app().pages.said(),
        [
            Event::Press { id: "go".into() },
            Event::Toggle {
                id: "sound".into(),
                on: true
            }
        ]
    );
    replace(&mut h, captions("glide"));
    assert_eq!(region(&h, Role::Button, LONG).h, pressed.h);
    capture(&mut h, "overflow", PHONE);
}

#[test]
fn a_lost_or_replaced_tree_does_not_inherit_the_capture_or_registered_field() {
    let panel = |id: &str| node(plain_box(id, 220, 130, "raised"));
    let mut h = host(panel("old"), DESKTOP);
    let (x, y) = centre(region(&h, Role::Group, "old"));
    h.press(Pointer::Mouse, x, y);
    replace(&mut h, panel("new"));
    h.release(Pointer::Mouse, x, y);
    assert!(
        matches!(h.app().pages.said(),[Event::Pointer{id,phase:PointerPhase::Down,..},Event::Pointer{id:cancel,phase:PointerPhase::Cancel,..}] if id=="old" && cancel==id)
    );
    for n in 0..300 {
        replace(&mut h, panel(&format!("id{n}")));
    }
    assert_eq!(h.app().pages.targets_len(), 1);
    h.click(x, y);
    assert!(
        matches!(h.app().pages.said().last(),Some(Event::Pointer{id,phase:PointerPhase::Up,..}) if id=="id299")
    );
}

#[test]
fn wheel_handlers_cover_only_the_intersection_with_every_ancestor_clip() {
    let tree = node(
        json!({"k":"box","id":"view","style":{"width":{"unit":"px","value":160},"height":{"unit":"px","value":100},"clip":true},"children":[
            {"k":"box","id":"zoom","observe":["wheel"],"style":{"at":[80000,0],"width":{"unit":"px","value":160},"height":{"unit":"px","value":100},"background":"raised"}}
        ]}),
    );
    for size in [PHONE, DESKTOP] {
        let mut h = host(tree.clone(), size);
        let r = region(&h, Role::Group, "view");
        let y = centre(r).1;
        assert_eq!(region(&h, Role::Group, "zoom").w, 80.);
        assert!(!h.wheel_by(r.x + 35., y, (9., 0.), true));
        assert!(!h.wheel_by(r.x + 175., y, (9., 0.), true));
        assert!(h.wheel_by(r.x + 110., y, (9., 0.), true));
        assert!(matches!(h.app().pages.said(),[Event::Wheel{id,dx:9000,dy:0,..}] if id=="zoom"));
    }
}

#[test]
fn observed_and_unobserved_boxes_do_not_leak_wheels_or_contacts_to_each_other() {
    let tree = node(
        json!({"k":"row","children":[plain_box("plain",150,100,"surface"),{"k":"box","id":"mouse","observe":["wheel"],"style":{"width":{"unit":"px","value":150},"height":{"unit":"px","value":100},"background":"accent"}}]}),
    );
    let mut h = host(tree, DESKTOP);
    use xen::TouchPhase::{End, Move, Start};
    let p = centre(region(&h, Role::Group, "plain"));
    let q = centre(region(&h, Role::Group, "mouse"));
    assert!(!h.wheel_by(p.0, p.1, (1., 0.), true));
    assert_eq!(h.app().pages.said(), []);
    assert!(h.wheel_by(q.0, q.1, (2.25, -1.25), true));
    assert!(matches!(h.app().pages.said(),[Event::Wheel{id,dx:2250,dy:-1250,..}] if id=="mouse"));
    for (id, phase, point) in [
        (2, Start, p),
        (3, Start, q),
        (3, End, q),
        (2, Move, q),
        (2, End, q),
    ] {
        assert!(h.touch(id, phase, point.0, point.1));
    }
    let pointers: Vec<_> = h
        .app()
        .pages
        .said()
        .iter()
        .filter_map(|e| {
            if let Event::Pointer { id, phase, .. } = e {
                Some((id.as_str(), *phase))
            } else {
                None
            }
        })
        .collect();
    assert_eq!(
        pointers,
        [
            ("plain", PointerPhase::Down),
            ("mouse", PointerPhase::Down),
            ("mouse", PointerPhase::Up),
            ("plain", PointerPhase::Move),
            ("plain", PointerPhase::Up)
        ]
    );
}

#[test]
fn a_box_placed_with_at_keeps_its_turn_and_only_an_overlay_is_raised() {
    let full = json!({"unit":"percent","value":10000});
    // A probe of the whole page, placed before what the page shows: it measures and must take nothing.
    let page = |over: Json| {
        node(
            json!({"k":"box","style":{"width":full,"height":full},"children":[
                {"k":"box","id":"probe","observe":["size"],"style":{"at":[0,0],"width":full,"height":full}},
                {"k":"box","style":{"width":full,"height":full,"clip":true,"background":"surface"},"children":[
                    {"k":"button","id":"new","label":"New"},
                    {"k":"box","id":"row","observe":["press"],"style":{"width":full,"height":{"unit":"px","value":60}}}
                ]},
                over
            ]}),
        )
    };
    let covers = |raise: bool| json!({"k":"box","id":"cover","observe":["press"],"style":{"at":[0,0],"overlay":raise,"width":full,"height":full}});
    let pressed = |tree: Node, role: Role, id: &str| {
        let mut h = host(tree, DESKTOP);
        let (x, y) = centre(region(&h, role, id));
        h.click(x, y);
        h.app()
            .pages
            .said()
            .iter()
            .filter(|event| !matches!(event, Event::Size { .. }))
            .cloned()
            .collect::<Vec<_>>()
    };
    let nothing = || json!({"k":"divider"});
    let press = |id: &str| vec![Event::Press { id: id.into() }];
    assert_eq!(pressed(page(nothing()), Role::Button, "New"), press("new"));
    assert_eq!(pressed(page(nothing()), Role::Button, "row"), press("row"));
    assert_eq!(
        pressed(page(covers(false)), Role::Button, "row"),
        press("cover")
    );

    // Named first, only the one that asks to be raised lies over what follows it.
    let before = |raise: bool| {
        node(
            json!({"k":"box","style":{"width":full,"height":full},"children":[
                covers(raise),
                {"k":"box","id":"row","observe":["press"],"style":{"width":full,"height":{"unit":"px","value":60}}}
            ]}),
        )
    };
    assert_eq!(pressed(before(false), Role::Button, "row"), press("row"));
    assert_eq!(pressed(before(true), Role::Button, "row"), press("cover"));
}

#[test]
fn a_sample_flood_is_bounded_and_does_not_consume_the_release_or_an_ordinary_action() {
    let mut h = host(
        node(
            json!({"k":"column","children":[plain_box("pad",250,150,"surface"),{"k":"button","id":"exit","label":"Exit"}]}),
        ),
        DESKTOP,
    );
    let (x, y) = centre(region(&h, Role::Group, "pad"));
    h.press(Pointer::Mouse, x, y);
    for i in 0..2000 {
        h.move_to(Pointer::Mouse, x + (i % 60) as f32, y);
    }
    h.release(Pointer::Mouse, x, y);
    assert!(h.click_on(Role::Button, "Exit"));
    let said = h.app().pages.said();
    assert_eq!(
        said.iter()
            .filter(|e| matches!(
                e,
                Event::Pointer {
                    phase: PointerPhase::Move,
                    ..
                }
            ))
            .count(),
        peersus_app::page_views::MOST_SAMPLES_PER_SECOND
    );
    assert!(
        matches!(&said[said.len()-2..],[Event::Pointer{phase:PointerPhase::Up,..},Event::Press{id}] if id=="exit")
    );
}

#[cfg(not(target_os = "android"))]
pub(super) fn local_owner(
    tree: Node,
) -> (
    std::sync::Arc<crate::link::Session>,
    peersus_app::runtime::LocalCommands,
) {
    let (_source, receiver) = tokio::sync::watch::channel(std::sync::Arc::new(snapshot(tree)));
    let (client, commands) = peersus_app::runtime::Client::local(receiver);
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap();
    (crate::link::Session::over(client, runtime), commands)
}

#[cfg(not(target_os = "android"))]
#[test]
fn dropped_and_pasted_file_paths_only_reach_the_owner_and_text_still_goes_to_the_field() {
    use peersus_app::runtime::Reply;
    use std::path::PathBuf;
    let tree = node(
        json!({"k":"box","id":"file-destination","observe":["file"],"style":{"width":{"unit":"px","value":300},"height":{"unit":"px","value":180}},"children":[{"k":"field","id":"message","placeholder":"Message"},choices("one")]}),
    );
    let (owner, mut commands) = local_owner(tree.clone());
    let link = owner.link.as_ref().unwrap();
    let mut h = host(tree, DESKTOP);
    assert!(!h.app().pages.drop_wanted(None));
    assert!(h.app().pages.drop_wanted(Some(link)));
    h.app_mut().session = Some(owner.clone());
    h.frame();
    // The first linked frame announces the window to the owner, independently of the page.
    // Acknowledge it before any drop so it cannot race the page's dispatch task.
    link.executor().block_on(async {
        let opened = tokio::time::timeout(
            Duration::from_secs(2),
            commands.answer_next(|cmd| {
                assert!(
                    matches!(cmd, Command::WindowOpened {}),
                    "unexpected command at startup: {cmd:?}"
                );
                Some(Ok(Reply::Applied))
            }),
        )
        .await
        .unwrap();
        assert!(opened);
    });
    // The box declares a *page-wide* destination, not a local hit rectangle.
    let (x, y) = (810., 430.);
    assert!(!region(&h, Role::Group, "file-destination").contains(x, y));
    assert!(h.files_hover(Some((x, y))));
    h.files_hover(None);
    let mut next = |expected: &str| {
        let received = link.executor().block_on(async {
            tokio::time::timeout(
                Duration::from_secs(2),
                commands.answer_next(|cmd| {
                    let Command::PageFile {
                        plugin: who,
                        page,
                        id,
                        paths,
                    } = cmd
                    else {
                        panic!("expected a page file for {expected}, got {cmd:?}")
                    };
                    assert_eq!(
                        (who, page.as_str(), id.as_str(), paths),
                        (
                            plugin(),
                            PAGE,
                            "file-destination",
                            vec![PathBuf::from(expected)]
                        )
                    );
                    Some(Ok(Reply::Applied))
                }),
            )
            .await
            .unwrap()
        });
        assert!(received);
    };
    assert!(h.drop_files(&["drop.txt".into()], x, y));
    next("drop.txt");
    assert!(h.drop_files(&["one".into(), "two".into()], x, y));
    h.frame();
    assert!(content(&h, "one file at a time"));
    h.advance(Duration::from_secs(3));
    h.frame();
    let paste = || Keystroke::new(KeyValue::Character("v")).modifiers(xen::Modifiers::CONTROL);
    h.app_mut().pages.delivery.clipboard_files = Some(vec!["first.txt".into()]);
    h.key(paste());
    next("first.txt");
    assert!(h.click_on(Role::TextField, "Message"));
    h.frame();
    h.type_text("draft");
    h.frame();
    h.app_mut().pages.delivery.clipboard_files = Some(vec![]);
    assert!(xen::clipboard::write(" text"));
    h.key(paste());
    h.frame();
    assert_eq!(h.app_mut().editor().unwrap().1.text(), "draft text");
    h.app_mut().pages.delivery.clipboard_files = Some(vec!["field.txt".into()]);
    h.key(paste());
    next("field.txt");
    assert_eq!(h.app_mut().editor().unwrap().1.text(), "draft text");
    assert!(h.click_on(Role::Button, "Original"));
    h.frame();
    assert!(!h.app().pages.drop_wanted(Some(link)));
    replace(&mut h, Node::Divider);
    assert!(!h.app().pages.drop_wanted(Some(link)));
}

#[test]
fn icons_avatars_and_the_empty_picture_leave_their_requested_room_above_a_divider() {
    let tree = node(
        json!({"k":"box","id":"profile","style":{"width":{"unit":"px","value":210},"background":"raised","gap":4},"children":[
            {"k":"avatar","device":"desktop","name":"Desk","size":36},
            {"k":"icon","name":"backspace","size":30},
            {"k":"picture","id":"photo","width":100,"height":58,"radius":12},
            {"k":"divider"},plain_box("footer",100,18,"surface")
        ]}),
    );
    let mut h = host(tree, PHONE);
    let profile = region(&h, Role::Group, "profile");
    let footer = region(&h, Role::Group, "footer");
    assert_eq!(footer.y - profile.y, 36. + 30. + 58. + 1. + 16.);
    let p = h.app().palette();
    assert_ne!(
        pixel(&mut h, PHONE, profile.x + 12., profile.y + 18.),
        ink(p.raised)
    );
    assert!(h.scene().primitives.iter().any(|prim|matches!(prim,Primitive::Shape{rect,..} if rect.y>=profile.y+40.&&rect.y<profile.y+70.)));
    assert_eq!(
        pixel(&mut h, PHONE, profile.x + 20., profile.y + 85.),
        ink(p.raised)
    );
    assert_eq!(
        pixel(&mut h, PHONE, footer.x + 30., footer.y - 5.),
        ink(p.border)
    );
}

#[test]
fn one_or_many_pages_follow_the_grouping_setting_and_only_eligible_surfaces_join_the_bar() {
    let mut snap = snapshot(node(json!({"k":"text","text":"First page"})));
    let tabs = |snapshot: &Snapshot, size: (u32, u32)| {
        let mut h = Headless::new(App::showing(View::of(snapshot)), size.0, size.1);
        h.frame();
        named(&h, Role::Tab)
    };
    for size in [DESKTOP, PHONE] {
        let base = ["SEND", "RECEIVE", "PEERS", "TRANSFERS"];
        snap.plugins[0].agreed = false;
        assert_eq!(tabs(&snap, size), base);
        snap.plugins[0].agreed = true;
        snap.settings.extension_pages_together = true;
        assert_eq!(tabs(&snap, size)[4..], [LABEL]);
        let mut second = snap.plugins[0].manifest.contributions.pages[0].clone();
        second.id = "notes".into();
        second.label = "Notes".into();
        snap.plugins[0].manifest.contributions.pages.push(second);
        snap.page_views.push(PageView {
            plugin: plugin(),
            page: "notes".into(),
            view: node(json!({"k":"button","id":"new-note","label":"New note"})),
        });
        assert_eq!(tabs(&snap, size)[4..], ["EXTENSIONS"]);
        let mut h = Headless::new(App::showing(View::of(&snap)), size.0, size.1);
        h.frame();
        assert!(h.click_on(Role::Tab, "EXTENSIONS"));
        h.frame();
        assert!(content(&h, "First page"));
        assert!(h.click_on(Role::Tab, LABEL));
        h.frame();
        assert!(h.click_on(Role::Button, "Notes"));
        h.frame();
        assert!(h.click_on(Role::Button, "New note"));
        assert_eq!(
            h.app().pages.said(),
            [Event::Press {
                id: "new-note".into()
            }]
        );
        assert!(!content(&h, "First page"));
        snap.settings.extension_pages_together = false;
        assert_eq!(tabs(&snap, size)[4..], [LABEL, "Notes"]);
        snap.plugins[0].manifest.contributions.pages[1].surface = None;
        assert_eq!(tabs(&snap, size)[4..], [LABEL]);
        snap.plugins[0].manifest.contributions.pages.pop();
        snap.page_views.pop();
    }
}

#[test]
fn the_room_filling_canvas_reopens_on_each_visit_and_stays_fixed_at_either_dock_edge() {
    use peersus_core::config::DesktopBarPosition::{Bottom, Top};
    let mut snap = snapshot(node(
        json!({"k":"canvas","id":"map","style":{"width":{"unit":"percent","value":10000},"height":{"unit":"percent","value":10000},"background":"raised"}}),
    ));
    for edge in [Top, Bottom] {
        snap.settings.desktop_bar_position = edge;
        let mut h = showing(&snap, DESKTOP);
        for _ in 0..3 {
            let r = region(&h, Role::Image, "map");
            assert!(r.h > DESKTOP.1 as f32 * 0.75 && r.y >= 0. && r.y + r.h <= DESKTOP.1 as f32);
            let bar = region(&h, Role::Tab, LABEL);
            assert!(r.y + r.h <= bar.y || r.y >= bar.y + bar.h);
            assert_eq!(h.app().pages.said(), [Event::Open]);
            let (x, y) = centre(r);
            h.wheel(x, y, Scroll::End);
            h.frame();
            assert_eq!(region(&h, Role::Image, "map"), r);
            h.click(x, y);
            assert!(matches!(
                h.app().pages.said().last(),
                Some(Event::Pointer {
                    phase: PointerPhase::Up,
                    ..
                })
            ));
            assert!(h.click_on(Role::Tab, "PEERS"));
            h.frame();
            assert_eq!(h.app().pages.canvases.count(), 0);
            assert!(h.click_on(Role::Tab, LABEL));
            h.frame();
        }
    }
}

#[test]
fn field_focus_reveals_the_editor_in_a_clipped_card_and_back_closes_only_the_top_menu() {
    let tree = |focus: u32| {
        node(
            json!({"k":"box","id":"card","style":{"width":{"unit":"px","value":340},"height":{"unit":"px","value":160},"gap":10,"padding":8,"scroll":true,"background":"surface"},"observe":["back"],"children":[
                plain_box("space",260,300,"raised"),
                {"k":"choice","id":"disk","chosen":"short","lead":{"k":"picture","width":16,"height":16,"id":"logo"},"options":[{"id":"short","label":"md0"},{"id":"long","label":"External backup volume"}]},
                {"k":"field","id":"target","height":43,"placeholder":"Find a drive","focus":focus}
            ]}),
        )
    };
    let mut h = host(tree(1), (315, 780));
    let r = region(&h, Role::Group, "card");
    assert!(r.w < 315.);
    assert!(h.find(Role::TextField, "Find a drive").is_none());
    replace(&mut h, tree(2));
    h.frame();
    let field = region(&h, Role::TextField, "Find a drive");
    assert_eq!(field.h, 43.);
    assert!(field.y + field.h <= r.y + r.h);
    let anchor = region(&h, Role::Button, "md0");
    let x = words(&h, "md0").unwrap().0;
    h.click(x - 12., centre(anchor).1);
    h.frame();
    assert!(words(&h, "External backup volume").is_some());
    let list = region(&h, Role::List, "md0");
    assert!(list.w > anchor.w && list.x >= 0. && list.x + list.w <= 315.);
    key(&mut h, NamedKey::Escape);
    assert!(h.find(Role::List, "md0").is_none());
    assert_eq!(h.app().pages.said(), []);
    key(&mut h, NamedKey::BrowserBack);
    assert_eq!(h.app().pages.said(), [Event::Back { id: "card".into() }]);
}
