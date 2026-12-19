use super::{DESK, Device, Window, devices, rest};
use crate::{native::App, view::View};
use peersus_core::config::Theme;
use xen::{Headless, KeyValue, Keystroke, NamedKey, Primitive, Role, Value};

const PHONE: (u32, u32) = (390, 830);

impl Device {
    pub(super) fn settings(&mut self) {
        self.press(Role::Button, "Settings");
        rest(&mut self.window);
    }

    pub(super) fn activate(&mut self, role: Role, name: &str) {
        let target = self.window.find(role, name).unwrap().target.unwrap();
        for _ in 0..=self.window.scene().controls().count() {
            if self.window.scene().feedback.focused == Some(target) {
                self.key(Keystroke::new(KeyValue::Named(NamedKey::Enter)));
                rest(&mut self.window);
                return;
            }
            self.key(Keystroke::new(KeyValue::Named(NamedKey::Tab)));
        }
        panic!("Tab could not reach {name}");
    }
}

fn selected(host: &Window, tab: &str) -> bool {
    host.find(Role::Tab, tab)
        .is_some_and(|r| r.value == Value::Selected(true))
}

fn painted_in(host: &Window, area: xen::Rect, words: &str) -> bool {
    let scene = host.scene();
    scene.primitives.iter().any(|primitive| {
        matches!(primitive,
            Primitive::Text { range, clip, .. } if scene.text.get(range.clone()) == Some(words)
                && area.intersect(*clip).h > 0. && area.intersect(*clip).w > 0.
        )
    })
}

fn controls_inside(host: &Window, (width, height): (u32, u32)) {
    let scene = host.scene();
    for region in scene.described().iter().filter(|r| r.target.is_some()) {
        let r = region.bounds;
        assert!(
            r.x >= 0.
                && r.y >= 0.
                && r.w > 0.
                && r.h > 0.
                && r.x + r.w <= width as f32 + 0.01
                && r.y + r.h <= height as f32 + 0.01,
            "{:?} outside {width}x{height}: {r:?}",
            region.target
        );
    }
}

fn visit_tabs(device: &mut Device, size: (u32, u32)) {
    for keyboard in [false, true] {
        for (page, role, control) in [
            ("RECEIVE", Role::TextField, "Paste the code"),
            ("PEERS", Role::Button, "Add device"),
            ("TRANSFERS", Role::TextField, "Search transfers"),
            ("SEND", Role::Button, "CHOOSE FILES"),
        ] {
            if keyboard {
                device.activate(Role::Tab, page);
            } else {
                device.tab(page);
            }
            assert!(selected(&device.window, page), "{page} not selected");
            let (x, y) = device.centre((role, control));
            // Xen clips descriptions to the viewport. A sliver could still be
            // described, so check the usable area and the actual painted caption.
            let tab = device.window.find(Role::Tab, page).unwrap().bounds;
            assert!(painted_in(&device.window, tab, page), "clipped {page}");
            let region = device.window.find(role, control).unwrap();
            let r = region.bounds;
            if size == DESK && role == Role::TextField {
                assert_eq!(r.h, 34., "clipped desktop editor: {r:?}");
                assert!(r.w >= 40. && r.y + r.h <= size.1 as f32);
            } else {
                assert!(r.h >= 40. && r.w >= 40., "clipped {control}: {r:?}");
            }
            if page == "SEND" {
                assert!((r.w - r.h).abs() < 1., "clipped portal: {r:?}");
            }
            assert_eq!(
                device.window.scene().target(x, y),
                Some(region.target.expect("control must be actionable")),
                "{control}"
            );
            controls_inside(&device.window, size);
        }
    }
}

#[test]
fn every_page_is_reachable_by_pointer_and_keyboard_before_and_after_phone_resize() {
    let [mut device] = devices(["Atlas"]);
    let bar = |d: &Device| d.window.find(Role::Tab, "SEND").unwrap().bounds;
    assert!(bar(&device).y < DESK.1 as f32 / 2.);
    assert!(device.has(Role::Button, "Close window"));
    visit_tabs(&mut device, DESK);
    device.window.resize(PHONE.0, PHONE.1);
    device.window.frame();
    rest(&mut device.window);
    assert!(bar(&device).y > PHONE.1 as f32 * 0.85);
    assert!(!device.has(Role::Button, "Close window"));
    visit_tabs(&mut device, PHONE);
}

#[test]
fn back_and_escape_close_a_quick_menu_before_leaving_the_underlying_page() {
    let [mut device] = devices(["Atlas"]);
    for key in [NamedKey::BrowserBack, NamedKey::Escape] {
        device.tab("TRANSFERS");
        let (x, y) = device.centre((Role::Button, "Settings"));
        assert!(device.window.secondary_click(x, y));
        device.window.frame();
        rest(&mut device.window);
        assert!(device.has(Role::Button, "Appearance"));
        assert!(!device.has(Role::Tab, "SEND"));
        device.key(Keystroke::new(KeyValue::Named(key)));
        rest(&mut device.window);
        assert!(!device.has(Role::Button, "Appearance"));
        assert!(selected(&device.window, "TRANSFERS"));
        device.key(Keystroke::new(KeyValue::Named(key)));
        assert!(selected(&device.window, "SEND"));
    }
    device.activate(Role::Button, "Settings");
    assert!(device.has(Role::Tab, "Overview") && device.shows("HOW THINGS STAND"));
    controls_inside(&device.window, DESK);
}

#[test]
fn compact_settings_closes_the_language_dialog_then_the_sheet_without_changing_pages() {
    let [device] = devices(["Atlas"]);
    // Compact Settings composes Network too. An attached window would ask the owner
    // to probe public relays even with relays off. Use its real snapshot read-only.
    let mut host = Headless::new(App::showing(View::of(&device.snapshot())), PHONE.0, PHONE.1);
    host.frame();
    for (role, name) in [
        (Role::Tab, "PEERS"),
        (Role::Button, "Settings"),
        (Role::Tab, "Device"),
        (Role::Button, "English"),
    ] {
        assert!(host.click_on(role, name), "missing {name}");
        host.frame();
        rest(&mut host);
        controls_inside(&host, PHONE);
    }
    assert!(host.find(Role::Dialog, "Language").is_some());
    host.key(Keystroke::new(KeyValue::Named(NamedKey::Escape)));
    host.frame();
    rest(&mut host);
    assert!(host.find(Role::Dialog, "Language").is_none());
    assert!(host.find(Role::TextField, "Device name").is_some());
    host.key(Keystroke::new(KeyValue::Named(NamedKey::BrowserBack)));
    host.frame();
    rest(&mut host);
    assert!(host.find(Role::TextField, "Device name").is_none());
    assert!(selected(&host, "PEERS"));
}

#[test]
fn device_name_independent_text_size_and_theme_survive_a_new_window_on_the_owner() {
    let [mut device] = devices(["Atlas"]);
    let new_name = "Writing desk";
    device.settings();
    device.tab("Device");
    device.press(Role::TextField, "Device name");
    device.shortcut("a");
    device.type_text(new_name);
    device.press(Role::Button, "Save");
    device.wait("renamed device in sidebar", |d| {
        d.has(Role::Button, new_name) && d.snapshot().settings.device_name == new_name
    });
    let separate = "Size text separately";
    assert!(!device.snapshot().settings.scale_text_separately);
    device.press(Role::Switch, separate);
    device.wait("separate text slider", |d| {
        d.has(Role::Slider, "Text size") && d.snapshot().settings.scale_text_separately
    });
    device.tab("Appearance");
    assert_ne!(device.snapshot().settings.theme, Theme::Dark);
    device.tab("Dark");
    device.wait("selected dark theme", |d| {
        selected(&d.window, "Dark") && d.snapshot().settings.theme == Theme::Dark
    });

    let mut device = device.rebuild();
    device.settings();
    assert!(device.has(Role::Button, new_name));
    device.tab("Device");
    let field = device
        .window
        .find(Role::TextField, "Device name")
        .unwrap()
        .bounds;
    assert!(painted_in(&device.window, field, new_name));
    assert_eq!(
        device.window.find(Role::Switch, separate).unwrap().value,
        Value::On(true)
    );
    assert!(device.has(Role::Slider, "Text size"));
    device.tab("Appearance");
    assert!(selected(&device.window, "Dark"));
    let owner = device.snapshot();
    assert_eq!(owner.settings.device_name, new_name);
    assert!(owner.settings.scale_text_separately);
    assert_eq!(owner.settings.theme, Theme::Dark);
}
