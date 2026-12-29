use crate::{
    Page,
    native::{
        Action,
        tests::{casters, darker, rgb, shot, shot_at, window},
    },
    view::SettingsTab,
};
use std::time::Duration;
use xen::{KeyValue, Keystroke, NamedKey, Role};

#[test]
fn gear_opens_settings_and_secondary_opens_the_named_tab() {
    let mut host = window(&[]);
    host.advance(Duration::from_secs(1));
    host.frame();
    shot(&mut host, "chrome-desktop");
    let gear = host.find(Role::Button, "Settings").unwrap().bounds;
    assert!(host.secondary_click(gear.x + 10., gear.y + 10.));
    host.frame();
    host.advance(Duration::from_millis(220));
    host.frame();
    shot(&mut host, "chrome-quick");
    assert!(host.click_on(Role::Button, "Appearance"));
    host.frame();
    assert_eq!(host.app().page, Page::Settings);
    assert_eq!(host.app().settings.tab, SettingsTab::Appearance);
    host.key(Keystroke::new(KeyValue::Named(NamedKey::Escape)));
    host.frame();
    assert_eq!(host.app().page, Page::Send);
    host.resize(390, 830);
    host.frame();
    host.advance(Duration::from_secs(1));
    host.frame();
    let peers = host.find(Role::Tab, "PEERS").unwrap();
    assert_eq!(peers.target, Some(Action::Open(Page::Peers)));
    assert!(peers.bounds.y > 740.);
    shot_at(&mut host, "chrome-phone", (390, 830));
    assert!(host.click_on(Role::Button, "Settings"));
    host.frame();
    host.advance(Duration::from_millis(250));
    host.frame();
    assert!(host.app().chrome.sheet());
    shot_at(&mut host, "chrome-sheet", (390, 830));
}

use super::Act;
use crate::{
    link::Session,
    native::App,
    view::{self, View, tests::empty_snapshot},
};
use peersus_core::{
    bindings::{AppAction, BindTarget},
    config::{DesktopBarPosition, Theme, WindowButtons, WindowButtonsSide},
    model::Command,
};
use std::sync::Arc;
use xen::{Headless, Modifiers, Pointer, Render, Scroll, Value, WindowCommand};

fn surface(w: u32, h: u32, change: impl FnOnce(&mut View)) -> Headless<App> {
    let mut view = View::of(&empty_snapshot());
    view.settings.reduced_motion = true;
    change(&mut view);
    let mut host = Headless::new(App::showing(view), w, h);
    host.frame();
    host
}
fn key(host: &mut Headless<App>, which: NamedKey) {
    host.key(Keystroke::new(KeyValue::Named(which)));
    host.frame();
}
#[track_caller]
fn press(host: &mut Headless<App>, role: Role, name: &str) {
    assert!(host.click_on(role, name), "could not press {name}");
    host.frame();
}
fn after(host: &mut Headless<App>, ms: u64) {
    host.advance(Duration::from_millis(ms));
    host.frame();
}
fn words(host: &Headless<App>, text: &str) -> bool {
    host.scene().text.contains(text)
}

#[test]
fn quick_menu_rows_grow_together_from_the_corner_at_the_gear() {
    for dock in [DesktopBarPosition::Top, DesktopBarPosition::Bottom] {
        let mut host = surface(1200, 780, |v| {
            v.settings.desktop_bar_position = dock;
            v.settings.reduced_motion = false;
        });
        after(&mut host, 600);
        let gear = host.find(Role::Button, "Settings").unwrap().bounds;
        assert!(host.secondary_click(gear.x + 10., gear.y + 10.));
        host.frame();
        after(&mut host, view::Popup::DURATION_MS / 4);
        let row = host.find(Role::Button, "Appearance").unwrap();
        let moving = row.bounds;
        let y = moving.y + moving.h / 2.;
        assert_eq!(host.scene().target(moving.x + 2., y), row.target);
        assert_ne!(host.scene().target(moving.x - 2., y), row.target);
        if dock == DesktopBarPosition::Top {
            shot(&mut host, "chrome-quick-arriving");
        }
        after(&mut host, view::Popup::DURATION_MS);
        let full = host.find(Role::Button, "Appearance").unwrap().bounds;
        let motion = view::Popup::at(0.25);
        assert!((moving.w - full.w * motion.scale).abs() < 0.01);
        assert!((moving.x - full.x - (full.w + 6.) * (1. - motion.scale)).abs() < 0.01);
        assert_eq!(
            moving.y - motion.lift < full.y,
            dock == DesktopBarPosition::Top
        );
    }
}

#[test]
fn mirrored_bottom_bar_flips_controls_menu_and_keeps_captions() {
    let mut host = surface(800, 600, |v| {
        v.settings.desktop_bar_position = DesktopBarPosition::Bottom;
        v.settings.window_buttons_side = WindowButtonsSide::Left;
    });
    let close = host.find(Role::Button, "Close window").unwrap().bounds;
    let min = host.find(Role::Button, "Minimise window").unwrap().bounds;
    assert!(close.x < min.x && close.x < 50. && close.y > 520.);
    for name in ["SEND", "RECEIVE", "PEERS", "TRANSFERS"] {
        let tab = host.find(Role::Tab, name).unwrap();
        let r = tab.bounds;
        assert!(r.y > 520.);
        // Dense desktop rows abbreviate in place. With motion reduced, a
        // hover must still expose the entire caption without moving the tab.
        host.move_to(Pointer::Mouse, r.x + r.w / 2., r.y + r.h / 2.);
        host.frame();
        after(&mut host, 500);
        assert!(words(&host, name), "missing full caption: {name}");
        assert_eq!(host.find(Role::Tab, name).unwrap().bounds, r);
    }
    shot_at(&mut host, "chrome-dense-bottom", (800, 600));
    let gear = host.find(Role::Button, "Settings").unwrap().bounds;
    assert!(host.secondary_click(gear.x + 10., gear.y + 10.));
    host.frame();
    assert!(host.find(Role::Button, "About").unwrap().bounds.y < gear.y);
    shot_at(&mut host, "chrome-dense-menu", (800, 600));
    press(&mut host, Role::Button, "About");
    assert_eq!(host.app().settings.tab, SettingsTab::About);
    assert!(
        host.scene()
            .described()
            .iter()
            .filter(|r| r.role == Role::Tab && matches!(r.target, Some(Action::Open(_))))
            .all(|r| r.value == Value::Selected(false))
    );
}

#[test]
fn approach_requires_guard_then_pins_and_closes_with_back() {
    let mut host = surface(1200, 780, |v| {
        v.settings.window_buttons = WindowButtons::OnApproach
    });
    assert!(host.find(Role::Button, "Close window").is_none());
    let trigger = host.find(Role::Button, "Window controls").unwrap().bounds;
    host.move_to(Pointer::Mouse, trigger.x - 7., trigger.y + 7.);
    host.frame();
    let close = host.find(Role::Button, "Close window").unwrap().bounds;
    host.click(close.x + 10., close.y + 10.);
    host.frame();
    assert_eq!(host.app_mut().take_window_command(), None);
    after(&mut host, view::WindowBatch::PRESS_GUARD_MS + 1);
    press(&mut host, Role::Button, "Minimise window");
    assert_eq!(
        host.app_mut().take_window_command(),
        Some(WindowCommand::Minimize)
    );
    press(&mut host, Role::Button, "Window controls");
    host.move_to(Pointer::Mouse, 290., 420.);
    host.frame();
    after(&mut host, view::WindowBatch::GRACE_MS + 1);
    assert!(host.find(Role::Button, "Settings").is_some());
    shot(&mut host, "chrome-approach");
    key(&mut host, NamedKey::Escape);
    assert!(host.find(Role::Button, "Close window").is_none());
}

#[test]
fn the_active_desktop_mark_glows_but_neither_the_whole_tab_nor_its_neighbours_do() {
    let size = (1200, 780);
    let mut host = surface(size.0, size.1, |_| {});
    let send = host.find(Role::Tab, "SEND").unwrap().bounds;
    let receive = host.find(Role::Tab, "RECEIVE").unwrap().bounds;
    let mark = send.at((send.w - 24.) / 2., send.h - 6., 24., 3.);
    assert_eq!(casters(&host, 5.), [mark]);
    let y = mark.y + mark.h + 1.;
    let glow = rgb(&mut host, size, mark.x + 12., y);
    let flat = rgb(&mut host, size, mark.x - 12., y);
    assert!(glow[0] > flat[0] + 8 && glow[0] > glow[2]);
    let inactive = rgb(&mut host, size, receive.x + receive.w / 2., y);
    let beside = rgb(&mut host, size, receive.x + receive.w / 2. + 24., y);
    assert_eq!(inactive, beside);
    shot(&mut host, "chrome-tab-glow");
}

#[test]
fn phone_navigation_uses_only_the_inner_edge_and_the_button_of_settings_shows_its_sign() {
    use crate::{glyph, native::shell::ink};
    for (width, height) in [(390, 844), (844, 390)] {
        let mut host = surface(width, height, |_| {});
        host.app_mut().chrome.held = true;
        host.frame();
        let p = host.app().palette();
        let gear = host.find(Role::Button, "Settings").unwrap().bounds;
        let send = host.find(Role::Tab, "SEND").unwrap().bounds;
        assert!(casters(&host, 5.).is_empty());
        let scene = host.scene();
        let centre = (gear.x + gear.w / 2., gear.y + gear.h / 2.);
        assert_eq!(
            scene.target(centre.0, centre.1),
            Some(Action::Chrome(Act::Gear))
        );
        let picture = scene
            .primitives
            .iter()
            .find_map(|primitive| match primitive {
                xen::Primitive::Shape { rect, .. }
                    if rect.w == glyph::BAR && send.contains(rect.x, rect.y) =>
                {
                    Some(*rect)
                }
                _ => None,
            })
            .unwrap();
        let caption = scene
            .primitives
            .iter()
            .find_map(|primitive| match primitive {
                xen::Primitive::Text { range, x, y, .. }
                    if scene.text.get(range.clone()) == Some("SEND") && send.contains(*x, *y) =>
                {
                    Some(*y)
                }
                _ => None,
            })
            .unwrap();
        assert!((caption - picture.y - picture.h - 4.).abs() < 0.1);
        let pixel = |x: f32, y: f32| y as usize * width as usize + x as usize;
        let pixels = host.pixels();
        let mark = ink(glyph::ink_on(p.send));
        // What the person sees, not only that something was drawn.
        let visible = (gear.y as usize..(gear.y + gear.h) as usize).any(|row| {
            let start = row * width as usize + gear.x as usize;
            pixels[start..start + gear.w as usize]
                .iter()
                .any(|pixel| pixel & 0xffffff == mark)
        });
        assert!(visible, "the button shows no sign");
        let edge = if width > height {
            pixel(send.x + send.w - 2., send.y + 2.)
        } else {
            pixel(send.x + 2., send.y + 1.)
        };
        assert_eq!(pixels[edge] & 0xffffff, ink(p.send));
        assert_eq!(
            pixels[pixel(send.x + 5., send.y + 6.)] & 0xffffff,
            ink(p.background)
        );
        host.touch(1, xen::TouchPhase::Start, centre.0, centre.1);
        host.touch(1, xen::TouchPhase::End, centre.0, centre.1);
        host.frame();
        assert!(host.app().chrome.sheet());
        assert_ne!(
            host.scene().target(centre.0, centre.1),
            Some(Action::Chrome(Act::Gear))
        );
    }
}

/// The sign of the place at `place` of a wide window as it is drawn `ms` later, and when the window wants its next frame.
fn sign_seen(host: &mut Headless<App>, place: xen::Rect, ms: u64) -> (Vec<u32>, Option<Duration>) {
    host.advance(Duration::from_millis(ms));
    let next = host.frame();
    let (x, y) = (place.x as usize, place.y as usize);
    let rows = y..y + place.h as usize;
    let pixels = host.pixels();
    let sign = rows
        .flat_map(|row| pixels[row * 1200 + x..row * 1200 + x + 60].to_vec())
        .collect();
    (sign, next)
}

/// Turned off and on again, motion shows nothing of what became of a sign meanwhile.
#[test]
fn a_sign_left_while_motion_was_reduced_does_not_close_once_more_afterwards() {
    let mut host = surface(1200, 780, |v| v.settings.reduced_motion = false);
    after(&mut host, 7000);
    let reduce = |host: &mut Headless<App>, on| {
        let view = host.app_mut().view.as_mut().unwrap();
        view.settings.reduced_motion = on;
    };
    let place = host.find(Role::Tab, "PEERS").unwrap().bounds;
    let (rest, _) = sign_seen(&mut host, place, 0);
    host.move_to(Pointer::Mouse, place.x + 30., place.y + place.h / 2.);
    sign_seen(&mut host, place, 0);
    let (open, _) = sign_seen(&mut host, place, 1000);
    assert!(open != rest);
    reduce(&mut host, true);
    assert!(sign_seen(&mut host, place, 16).0 == open);
    reduce(&mut host, false);
    assert!(
        sign_seen(&mut host, place, 16).0 == open,
        "open all the while"
    );
    reduce(&mut host, true);
    sign_seen(&mut host, place, 16);
    host.move_to(Pointer::Mouse, 600., 700.);
    assert!(sign_seen(&mut host, place, 16).0 == rest);
    reduce(&mut host, false);
    assert!(sign_seen(&mut host, place, 16).0 == rest);
}

/// The pointer comes to a place and its sign opens, and closes once it has gone. A window somebody only looks at draws nothing for it,
/// and with reduced motion the sign is open or it is not.
#[test]
fn a_sign_opens_once_and_then_asks_for_no_frame() {
    for reduced in [false, true] {
        let mut host = surface(1200, 780, |v| v.settings.reduced_motion = reduced);
        // The light around the portal has gone out.
        after(&mut host, 7000);
        after(&mut host, 7000);
        assert!(!host.needs_frame());
        let place = host.find(Role::Tab, "PEERS").unwrap().bounds;
        let seen = |host: &mut Headless<App>, ms| sign_seen(host, place, ms);
        let (rest, _) = seen(&mut host, 0);
        host.move_to(Pointer::Mouse, place.x + 30., place.y + place.h / 2.);
        let (first, asks) = seen(&mut host, 0);
        let (later, _) = seen(&mut host, 120);
        let (open, _) = seen(&mut host, 400);
        let (still, idle) = seen(&mut host, 1000);
        assert_eq!(first == later, reduced, "it moves unless motion is reduced");
        assert_eq!(asks.is_some(), !reduced);
        assert!(
            open == still && idle.is_none(),
            "open, it asks for {idle:?}"
        );
        assert!(open != rest);
        host.move_to(Pointer::Mouse, 600., 700.);
        seen(&mut host, 0);
        let (closed, _) = seen(&mut host, 300);
        let (_, idle) = seen(&mut host, 1000);
        assert!(
            closed == rest && idle.is_none(),
            "closed, it asks for {idle:?}"
        );
    }
}

#[test]
fn sheet_blur_tracks_the_presenter_and_linear_entrance() {
    use xen::{Backend, Primitive, RendererStatus};
    let active = |active, software_adapter| RendererStatus {
        active,
        software_adapter,
        failures: Vec::new(),
    };
    let sigma = |host: &Headless<App>| {
        host.scene().primitives.iter().find_map(|p| match p {
            Primitive::BackdropBlur { blur, .. } => Some(blur.sigma),
            _ => None,
        })
    };
    let (w, h) = (390, 844);
    let mut host = surface(w, h, |v| v.settings.reduced_motion = false);
    after(&mut host, 600);
    press(&mut host, Role::Button, "Settings");
    assert_eq!(sigma(&host), None);
    after(&mut host, view::Motion::DURATION_MS / 4);
    assert_eq!(sigma(&host), None);
    // Measure contrast only on the part of the background still below the panel.
    let contrast = |host: &mut Headless<App>| -> u64 {
        host.pixels()
            .chunks_exact(w as usize)
            .skip(500)
            .take(200)
            .map(|row| {
                row.windows(2)
                    .map(|p| u64::from((p[0] & 255).abs_diff(p[1] & 255)))
                    .sum::<u64>()
            })
            .sum()
    };
    let sharp = contrast(&mut host);
    host.app_mut()
        .renderer_changed(active(Backend::Vulkan, false));
    host.frame();
    assert_eq!(sigma(&host), Some(view::TopSheet::BLUR / 4.));
    assert!(contrast(&mut host) < sharp);
    shot_at(&mut host, "chrome-sheet-blurred", (w, h));
    for (backend, adapter) in [(Backend::Software, false), (Backend::OpenGl, true)] {
        host.app_mut().renderer_changed(active(backend, adapter));
        host.frame();
        assert_eq!(sigma(&host), None);
        assert_eq!(contrast(&mut host), sharp);
    }
    shot_at(&mut host, "chrome-sheet-scrim", (w, h));
    let mut reduced = surface(w, h, |_| {});
    reduced
        .app_mut()
        .renderer_changed(active(Backend::OpenGl, false));
    press(&mut reduced, Role::Button, "Settings");
    assert_eq!(sigma(&reduced), Some(view::TopSheet::BLUR));
    key(&mut reduced, NamedKey::GoBack);
    assert_eq!(sigma(&reduced), None);
}

#[test]
fn phone_sheet_scrolls_from_the_top_between_fixed_group_marks_and_search() {
    for (width, height) in [(390, 844), (844, 390)] {
        let mut host = surface(width, height, |_| {});
        host.app_mut().chrome.held = true;
        host.frame();
        let under = host
            .find(Role::Button, "CHOOSE FILES")
            .unwrap()
            .target
            .unwrap();
        let gear = host.find(Role::Button, "Settings").unwrap().target.unwrap();
        press(&mut host, Role::Button, "Settings");
        let page = host.find(Role::Tab, "SEND").unwrap().bounds;
        let first = host.find(Role::Tab, "Overview").unwrap().bounds;
        let pill = host.find(Role::Button, "Search settings").unwrap().bounds;
        let scene = host.scene();
        assert!(
            !scene
                .controls()
                .any(|action| action == gear || action == under)
        );
        let sheet = scene
            .primitives
            .iter()
            .find_map(|primitive| match primitive {
                xen::Primitive::Quad { rect, radii, .. } if radii.0 == [0., 0., 20., 20.] => {
                    Some(*rect)
                }
                _ => None,
            })
            .unwrap();
        assert_eq!(first.y, sheet.y + 3.);
        assert_eq!(first.w, 32.);
        assert!(first.x >= pill.x + pill.w);
        assert!(sheet.intersect(page).w == 0. || sheet.intersect(page).h == 0.);
        let x = sheet.x + sheet.w / 2.;
        assert!(matches!(
            scene.scroll_target(x, sheet.y + 2.),
            Some(Action::Settings(_))
        ));
        assert!(matches!(
            scene.scroll_target(x, sheet.y + sheet.h - 2.),
            Some(Action::Settings(_))
        ));
        let foot = sheet.y + sheet.h - 2.;
        for corner in [sheet.x + 2., sheet.x + sheet.w - 2.] {
            assert_eq!(scene.scroll_target(corner, foot), None);
            assert_eq!(scene.target(corner, foot), Some(Action::Chrome(Act::Sheet)));
        }
        shot_at(
            &mut host,
            &format!("chrome-overview-{width}"),
            (width, height),
        );
        host.wheel(x, sheet.y + 2., Scroll::End);
        host.frame();
        assert_eq!(
            host.find(Role::Button, "Search settings").unwrap().bounds,
            pill
        );
        assert_eq!(
            host.find(Role::Tab, "About").unwrap().value,
            Value::Selected(true)
        );
        press(&mut host, Role::Tab, "SEND");
        assert!(!host.app().chrome.sheet());
    }
}

#[test]
fn split_phone_has_safe_insets_and_sideways_bar_and_preserves_page_under_sheet() {
    let mut host = surface(830, 390, |_| {});
    host.app_mut().chrome.held = true;
    host.app_mut().chrome.safe = view::SafeArea {
        top: 12.,
        left: 28.,
        bottom: 16.,
        right: 18.,
    };
    host.frame();
    let peers = host.find(Role::Tab, "PEERS").unwrap().bounds;
    assert!(peers.x >= 28. && peers.x + peers.w <= 105.);
    assert!(host.find(Role::Button, "Close window").is_none());
    press(&mut host, Role::Tab, "PEERS");
    press(&mut host, Role::Button, "Settings");
    after(&mut host, 200);
    assert!(host.app().chrome.sheet());
    assert_eq!(
        host.find(Role::Tab, "PEERS").unwrap().value,
        Value::Selected(false)
    );
    shot_at(&mut host, "chrome-side-sheet", (830, 390));
    press(&mut host, Role::Tab, "TRANSFERS");
    assert!(!host.app().chrome.sheet());
    assert_eq!(host.app().page, Page::Transfers);
    shot_at(&mut host, "chrome-side", (830, 390));
}

#[test]
fn global_down_retracts_the_name_without_stealing_brand_or_gear_activation() {
    for (width, height, pointer) in [(1200, 780, Pointer::Mouse), (390, 844, Pointer::Touch(1))] {
        let mut host = surface(width, height, |_| {});
        assert!(words(&host, view::NAME));
        let blank = (12., height as f32 / 2.);
        assert_eq!(host.scene().target(blank.0, blank.1), None);
        host.press(pointer, blank.0, blank.1);
        host.frame();
        assert!(!words(&host, view::NAME));
        host.release(pointer, blank.0, blank.1);
        host.frame();
        for expected in [true, false, true] {
            let mark = host.find(Role::Image, "Peersus").unwrap().bounds;
            let (x, y) = (mark.x + 36., mark.y + mark.h / 2.);
            host.press(pointer, x, y);
            host.frame();
            assert!(!words(&host, view::NAME));
            host.release(pointer, x, y);
            host.frame();
            assert_eq!(words(&host, view::NAME), expected);
        }
        // Painted, inert padding at the edge of the mark has no control.
        let mark = host.find(Role::Image, "Peersus").unwrap().bounds;
        let y = mark.y + mark.h / 2.;
        assert!(host.app().chrome.in_piece((mark.x + 2., y)));
        assert_eq!(host.scene().target(mark.x + 2., y), None);
        host.press(pointer, mark.x + 2., y);
        host.frame();
        assert!(!words(&host, view::NAME));
        host.release(pointer, mark.x + 2., y);
        host.frame();
        let gear = host.find(Role::Button, "Settings").unwrap().bounds;
        host.press(pointer, gear.x + 16., gear.y + 16.);
        host.frame();
        assert!(!host.app().chrome.sheet() && host.app().page == Page::Send);
        host.release(pointer, gear.x + 16., gear.y + 16.);
        host.frame();
        if width > height {
            assert_eq!(host.app().page, Page::Settings);
        } else {
            assert!(host.app().chrome.sheet());
        }
    }
}

#[test]
fn pinned_window_controls_keep_their_own_presses_and_close_on_empty_down() {
    for edge in [DesktopBarPosition::Top, DesktopBarPosition::Bottom] {
        let mut host = surface(1200, 780, |v| {
            v.settings.desktop_bar_position = edge;
            v.settings.window_buttons = WindowButtons::OnApproach;
        });
        press(&mut host, Role::Button, "Window controls");
        after(&mut host, view::WindowBatch::PRESS_GUARD_MS + 1);
        assert!(host.app().chrome.bar.pinned);
        let button = host.find(Role::Button, "Minimise window").unwrap().bounds;
        host.press(Pointer::Mouse, button.x + 16., button.y + 16.);
        host.frame();
        assert!(host.app().chrome.bar.pinned);
        assert_eq!(host.app_mut().take_window_command(), None);
        host.release(Pointer::Mouse, button.x + 16., button.y + 16.);
        host.frame();
        assert_eq!(
            host.app_mut().take_window_command(),
            Some(WindowCommand::Minimize)
        );
        assert!(host.app().chrome.bar.pinned);
        press(&mut host, Role::Button, "Window controls");
        assert!(!host.app().chrome.bar.pinned);
        press(&mut host, Role::Button, "Window controls");
        after(&mut host, view::WindowBatch::PRESS_GUARD_MS + 1);
        assert_eq!(host.scene().target(12., 400.), None);
        host.press(Pointer::Mouse, 12., 400.);
        host.frame();
        assert!(host.find(Role::Button, "Minimise window").is_none());
        host.release(Pointer::Mouse, 12., 400.);
        host.frame();
        assert_eq!(host.app_mut().take_window_command(), None);
        press(&mut host, Role::Button, "Window controls");
        after(&mut host, view::WindowBatch::PRESS_GUARD_MS + 1);
        let gear = host.find(Role::Button, "Settings").unwrap().bounds;
        host.press(Pointer::Mouse, gear.x + 16., gear.y + 16.);
        host.frame();
        assert!(host.app().chrome.bar.pinned);
        host.release(Pointer::Mouse, gear.x + 16., gear.y + 16.);
        host.frame();
        assert_eq!(host.app().page, Page::Settings);
        assert!(!host.app().chrome.bar.pinned);
    }
}

#[test]
fn brand_writes_retracts_and_tooltips_wait_only_for_the_pointer() {
    let mut host = window(&[]);
    after(&mut host, view::NAME_WRITTEN_MS + 10);
    assert!(words(&host, view::NAME));
    press(&mut host, Role::Tab, "PEERS");
    after(&mut host, view::NAME_WRITTEN_MS + 10);
    assert!(!words(&host, view::NAME));
    press(&mut host, Role::Image, "Peersus");
    after(&mut host, view::NAME_WRITTEN_MS + 10);
    assert!(words(&host, view::NAME));
    let close = host.find(Role::Button, "Close window").unwrap().bounds;
    host.move_to(Pointer::Mouse, close.x + 15., close.y + 15.);
    host.frame();
    assert!(host.find(Role::Text, "Close window").is_none());
    after(&mut host, 451);
    assert!(host.find(Role::Text, "Close window").is_some());
    shot(&mut host, "chrome-tooltip");
    host.leave(Pointer::Mouse, close.x, close.y);
    host.frame();
    assert!(host.find(Role::Text, "Close window").is_none());
}

#[test]
fn rotating_a_portrait_window_does_not_change_the_desktop_body_face() {
    let mut host = surface(1200, 780, |_| {});
    for (width, height, wanted) in [(1200, 780, 500), (390, 844, 400), (1200, 780, 500)] {
        host.resize(width, height);
        host.frame();
        let scene = host.scene();
        let weight = scene
            .primitives
            .iter()
            .find_map(|primitive| match primitive {
                xen::Primitive::Text { range, weight, .. }
                    if scene.text[range.clone()].starts_with("One action.") =>
                {
                    Some(*weight)
                }
                _ => None,
            });
        assert_eq!(weight, Some(wanted));
    }
}

#[test]
fn a_narrow_landscape_phone_keeps_room_for_both_the_title_and_the_portal() {
    let mut host = surface(510, 390, |_| {});
    host.app_mut().chrome.held = true;
    host.frame();
    let disc = host.find(Role::Button, "CHOOSE FILES").unwrap().bounds;
    let scene = host.scene();
    for line in ["Make files", "fly."] {
        assert!(scene.primitives.iter().any(|primitive| matches!(primitive,
            xen::Primitive::Text { range, clip, .. } if scene.text.get(range.clone()) == Some(line)
                && clip.w > 0. && clip.x + clip.w <= disc.x)));
    }
    let title_size = |line| {
        scene
            .primitives
            .iter()
            .find_map(|primitive| match primitive {
                xen::Primitive::Text { range, size, .. }
                    if scene.text.get(range.clone()) == Some(line) =>
                {
                    Some(*size)
                }
                _ => None,
            })
            .unwrap()
    };
    assert_eq!(title_size("CHOOSE FILES"), title_size("TO SEND"));
    shot_at(&mut host, "chrome-narrow-side", (510, 390));
}

#[test]
fn the_phone_scroll_indicator_only_lives_while_the_page_moves_and_for_its_timeout() {
    let mut host = phone_peers(390, 844, true);
    let bar = host.find(Role::Slider, "Position").unwrap();
    let lane = bar.bounds;
    assert_eq!(
        host.scene()
            .pointer_target(Pointer::Mouse, lane.x + 10., 320.)
            .map(|hit| hit.action),
        bar.target
    );
    assert_ne!(
        host.scene()
            .pointer_target(Pointer::Touch(1), lane.x + 10., 320.)
            .map(|hit| hit.action),
        bar.target
    );
    let thumb = |host: &Headless<App>| crate::native::tests::thumb(host, lane).is_some();
    assert!(!thumb(&host));
    host.wheel(190., 320., Scroll::Pixels(48.));
    host.frame();
    assert!(thumb(&host));
    after(&mut host, 799);
    assert!(thumb(&host));
    host.wheel(190., 320., Scroll::Pixels(24.));
    host.frame();
    after(&mut host, 799);
    assert!(thumb(&host));
    after(&mut host, 1);
    assert!(!thumb(&host));
    let before = host.app().scroll.offset();
    host.press(Pointer::Touch(1), lane.x + 10., 420.);
    host.move_to(Pointer::Touch(1), lane.x + 10., 330.);
    host.release(Pointer::Touch(1), lane.x + 10., 330.);
    host.frame();
    assert!(host.app().scroll.offset() > before);
}

fn phone_peers(width: u32, height: u32, reduced: bool) -> Headless<App> {
    use crate::view::tests::{peer, snapshot_with};
    let peers = (0..23).map(|i| peer(&format!("Desk {i}"), true)).collect();
    let mut view = View::of(&snapshot_with(peers, vec![]));
    view.settings.reduced_motion = reduced;
    let mut app = App::showing(view);
    app.chrome.held = true;
    app.chrome.safe = view::SafeArea {
        top: 24.,
        left: 8.,
        right: 8.,
        bottom: 12.,
    };
    let mut host = Headless::new(app, width, height);
    host.frame();
    press(&mut host, Role::Tab, "PEERS");
    after(&mut host, 600);
    host
}

#[test]
fn phone_corners_cover_the_page_but_their_gap_paints_and_takes_page_presses() {
    for (width, height) in [(390, 844), (844, 390)] {
        let mut host = phone_peers(width, height, true);
        let mark = host.find(Role::Image, "Peersus").unwrap().bounds;
        let gear = host.find(Role::Button, "Settings").unwrap().bounds;
        let connect = host.find(Role::Button, "Connect").unwrap();
        assert_eq!(mark.y, host.app().chrome.safe.top);
        let scene = host.scene();
        assert!(scene.primitives.iter().any(|primitive| {
            matches!(primitive, xen::Primitive::Text { range, y, .. }
                if scene.text.get(range.clone()) == Some("Peers") && *y >= mark.y + mark.h)
        }));
        assert_eq!(host.scene().window_outline_radii(), None);
        let x = connect.bounds.x + connect.bounds.w * 0.4;
        let y = mark.y + mark.h / 2.;
        let gear_x = gear.x + gear.w / 2.;
        let pixel = |y: f32| y as usize * width as usize + x as usize;
        let blank = host.pixels()[pixel(y)];
        assert_eq!(host.pixels()[pixel(mark.y)], blank);
        assert_eq!(host.pixels()[pixel(mark.y + mark.h - 1.)], blank);
        assert_eq!(host.scene().scroll_target(x, y), Some(Action::PageScroll));

        // Move Connect just past the corners, then bring them back over it.
        let by = connect.bounds.y + connect.bounds.h / 2. - y;
        host.wheel(x, y, Scroll::Pixels(by + view::HeaderHide::TURN));
        host.frame();
        assert!(host.find(Role::Image, "Peersus").is_none());
        assert_eq!(host.scene().target(gear_x, y), connect.target);
        host.wheel(x, y, Scroll::Pixels(-view::HeaderHide::TURN));
        host.frame();
        assert_ne!(host.pixels()[pixel(y)], blank);
        assert_eq!(host.scene().target(x, y), connect.target);
        assert_eq!(
            host.scene().target(gear_x, y),
            Some(Action::Chrome(Act::Gear))
        );
        assert_eq!(host.scene().target(gear.x - 6., y), None);
        assert_eq!(host.scene().target(x, mark.y - 1.), None);
        assert_eq!(host.scene().scroll_target(x, mark.y - 1.), None);
        shot_at(&mut host, &format!("chrome-gap-{width}"), (width, height));

        host.press(Pointer::Touch(1), x, y);
        host.release(Pointer::Touch(1), x, y);
        host.frame();
        assert!(host.find(Role::TextField, "Paste the code").is_some());
        press(&mut host, Role::Button, "Settings");
        assert!(host.app().chrome.sheet());
    }
}

#[test]
fn phone_header_moves_on_its_own_clock_without_moving_the_document() {
    let mut host = phone_peers(390, 844, false);
    let row = |h: &Headless<App>| h.find(Role::Button, "Connect").unwrap().bounds.y;
    let before = row(&host);
    let mark = host.find(Role::Image, "Peersus").unwrap().bounds;
    let turn = view::HeaderHide::TURN;
    host.wheel(190., 320., Scroll::Pixels(turn - 1.));
    host.frame();
    after(&mut host, 300);
    assert_eq!(host.find(Role::Image, "Peersus").unwrap().bounds, mark);
    host.wheel(190., 320., Scroll::Pixels(1.));
    host.frame();
    after(&mut host, view::Motion::duration_ms(0., 1., false) / 2);
    let sliding = host.find(Role::Image, "Peersus").unwrap().bounds;
    assert_eq!(sliding.y, mark.y);
    assert!(sliding.h < mark.h);
    assert_eq!(row(&host), before - turn);
    assert_eq!(host.scene().target(mark.x + 12., mark.y - 1.), None);
    after(&mut host, 300);
    assert!(host.find(Role::Image, "Peersus").is_none());
    assert_eq!(row(&host), before - turn);
    host.wheel(190., 320., Scroll::Home);
    host.frame();
    after(&mut host, 300);
    assert_eq!(host.find(Role::Image, "Peersus").unwrap().bounds, mark);
    assert_eq!(row(&host), before);
}

#[test]
fn scroll_hides_then_restores_the_phone_header_and_navigation_resets_it() {
    let mut host = phone_peers(390, 830, true);
    host.wheel(190., 380., Scroll::Pixels(300.));
    host.frame();
    assert!(host.find(Role::Button, "Settings").is_none());
    shot_at(&mut host, "chrome-scrolled", (390, 830));
    host.wheel(190., 380., Scroll::Pixels(-24.));
    host.frame();
    assert!(host.find(Role::Button, "Settings").is_some());
    host.wheel(190., 380., Scroll::Pixels(100.));
    host.frame();
    press(&mut host, Role::Tab, "RECEIVE");
    assert!(host.find(Role::Button, "Settings").is_some());
}

#[test]
fn shortcuts_prefer_the_layout_letter_and_keep_shifted_digits_and_non_latin_keys() {
    use xen::KeyCode;
    let mut host = surface(1200, 780, |v| {
        for chord in ["ctrl+shift+1", "ctrl+r", "ctrl+a"] {
            v.settings.bindings.insert(
                chord.parse().unwrap(),
                BindTarget::App {
                    action: AppAction::ShowReceive,
                },
            );
        }
    });
    for (text, code, mods) in [
        ("!", KeyCode::Digit1, Modifiers::CONTROL | Modifiers::SHIFT),
        ("к", KeyCode::KeyR, Modifiers::CONTROL),
        ("a", KeyCode::KeyQ, Modifiers::CONTROL),
    ] {
        host.key(
            Keystroke::new(KeyValue::Character(text))
                .code(code)
                .modifiers(mods),
        );
        host.frame();
        assert_eq!(host.app().page, Page::Receive);
        key(&mut host, NamedKey::Escape);
        assert_eq!(host.app().page, Page::Send);
    }
    host.key(
        Keystroke::new(KeyValue::Character("!")).modifiers(Modifiers::CONTROL | Modifiers::SHIFT),
    );
    host.frame();
    assert_eq!(host.app().page, Page::Send);
}

#[test]
fn only_the_root_requests_a_scale_correction_and_renderer_changes_schedule_a_draw() {
    use xen::{Rect, Scene};
    let mut host = surface(1200, 780, |_| {});
    let app = host.app_mut();
    let bounds = Rect::new(0., 0., 900., 650.);
    let mut scene = Scene::default();
    scene.ui_scale = 1.25;
    app.chrome.practice = true;
    app.prepare(&mut scene, bounds);
    assert_ne!(scene.next_frame(), Some(Duration::ZERO));
    app.chrome.practice = false;
    app.prepare(&mut scene, bounds);
    assert_eq!(scene.next_frame(), Some(Duration::ZERO));
    scene.ui_scale = 1.;
    scene.reset_at(bounds, scene.now());
    app.view.as_mut().unwrap().settings.renderer = peersus_core::config::Renderer::Software;
    app.chrome.updated(app.view.as_ref());
    app.prepare(&mut scene, bounds);
    assert_eq!(scene.next_frame(), Some(Duration::ZERO));
    assert_eq!(
        app.take_renderer_change(),
        Some(xen::Renderer::Prefer(xen::Backend::Software))
    );
    scene.reset_at(bounds, scene.now());
    app.prepare(&mut scene, bounds);
    assert_ne!(scene.next_frame(), Some(Duration::ZERO));
}

#[test]
fn shortcuts_are_deduplicated_zoom_is_local_and_sizes_cap_at_the_display() {
    let mut host = surface(1200, 780, |v| {
        v.settings.bindings.insert(
            "ctrl+r".parse().unwrap(),
            BindTarget::App {
                action: AppAction::ShowReceive,
            },
        );
        v.settings.scale = 1.25;
        v.settings.scale_text_separately = true;
        v.settings.text_scale = 1.5;
    });
    assert_eq!(host.scene().ui_scale, 1.25);
    assert_eq!(host.scene().text_scale, 1.2);
    let ctrl = |s| Keystroke::new(KeyValue::Character(s)).modifiers(Modifiers::CONTROL);
    let press_time = host.scene().now() + Duration::from_secs(60);
    host.app_mut().chrome.key_event_time = Some(press_time);
    host.key(ctrl("r"));
    host.frame();
    assert_eq!(host.app().page, Page::Receive);
    key(&mut host, NamedKey::Escape);
    assert_eq!(host.app().page, Page::Send);
    // The portal reports the focused press just after the first post-idle paint.
    host.advance(Duration::from_secs(60));
    host.frame();
    host.app_mut().chrome.key_event_time = Some(press_time + Duration::from_millis(10));
    host.key(ctrl("R"));
    host.frame();
    assert_eq!(host.app().page, Page::Send);
    // A genuinely new press needs no intervening frame.
    host.app_mut().chrome.key_event_time = Some(press_time + Duration::from_millis(301));
    host.key(ctrl("R"));
    host.frame();
    assert_eq!(host.app().page, Page::Receive);
    host.key(ctrl("+"));
    host.frame();
    assert_eq!(host.scene().ui_scale, 1.30);
    host.key(ctrl("0"));
    host.frame();
    assert_eq!(host.scene().ui_scale, 1.25);
    host.resize(330, 690);
    host.frame();
    assert_eq!(host.scene().ui_scale, 1.10);
    assert_eq!(host.app().view.as_ref().unwrap().settings.scale, 1.25);
}

#[test]
fn icon_rail_opens_a_specific_tab_and_global_appearance_updates_live() {
    let mut host = surface(1200, 780, |v| {
        v.settings.collapse_to_icons = true;
        v.settings.theme = Theme::Dark;
    });
    let rail = host.find(Role::Button, "Network").unwrap().bounds;
    assert!(rail.x < 60.);
    let before = host.app().palette();
    let pixel = host.pixels()[1200 * 730 + 1130];
    host.app_mut().view.as_mut().unwrap().settings.theme = Theme::Light;
    host.app_mut().view.as_mut().unwrap().settings.accent = [35, 122, 230];
    host.frame();
    assert_ne!(before, host.app().palette());
    assert_ne!(pixel, host.pixels()[1200 * 730 + 1130]);
    shot(&mut host, "chrome-icons-light");
    press(&mut host, Role::Button, "Network");
    assert_eq!(host.app().settings.tab, SettingsTab::Network);
    assert_eq!(host.app().page, Page::Settings);
}

#[test]
fn short_desktop_rail_menu_and_settings_sidebar_scroll_independently() {
    use crate::native::{
        settings,
        tests::{bar, thumb},
    };
    let mut host = surface(1200, 360, |v| v.settings.collapse_to_icons = true);
    let scroll = |host: &mut Headless<App>, action| {
        let (lane, _, _) = bar(host, action);
        host.wheel(lane.x + lane.w / 2., lane.y + lane.h / 2., Scroll::End);
        host.frame();
        let (lane, value, limit) = bar(host, action);
        assert_eq!(value, limit);
        assert!(thumb(host, lane).is_some());
    };
    scroll(&mut host, Action::Chrome(Act::RailScroll));
    assert!(host.find(Role::Button, "About").is_some());
    let gear = host.find(Role::Button, "Settings").unwrap().bounds;
    assert!(host.secondary_click(gear.x + 10., gear.y + 10.));
    host.frame();
    scroll(&mut host, Action::Chrome(Act::MenuScroll));
    press(&mut host, Role::Button, "About");
    let document = host.app().chrome.bar.page_offset;
    let action = Action::Settings(settings::Act::SideScroll);
    let (lane, _, _) = bar(&host, action);
    host.wheel(lane.x + 10., lane.y + 10., Scroll::Home);
    host.frame();
    assert_eq!(bar(&host, action).1, 0.);
    scroll(&mut host, action);
    assert_eq!(host.app().chrome.bar.page_offset, document);
}

#[test]
fn a_notice_and_its_shadow_fade_as_one_layer() {
    let size = (1200, 780);
    let mut host = surface(size.0, size.1, |v| {
        v.settings.theme = Theme::Light;
        v.settings.reduced_motion = false;
    });
    after(&mut host, 1000);
    host.app_mut().chrome.notice("New event".into());
    host.frame();
    assert!(casters(&host, 16.).is_empty());
    let fade = view::Motion::DURATION_MS;
    after(&mut host, fade / 4);
    let [card]: [_; 1] = casters(&host, 16.).try_into().unwrap();
    let y = card.y + card.h / 2.;
    let at = |h: &mut Headless<App>, x| f32::from(rgb(h, size, card.x + x, y)[0]);
    let ground = at(&mut host, -24.);
    let during = at(&mut host, -2.);
    after(&mut host, fade);
    let full = at(&mut host, -2.);
    assert!(ground > during && during > full);
    let ratio = (ground - during) / (ground - full);
    assert!(
        (ratio - view::Popup::at(0.25).opacity).abs() < 0.04,
        "{ratio}"
    );
}

#[test]
fn a_scrolling_stack_only_casts_shadows_for_visible_cards() {
    let mut host = surface(1200, 360, |v| {
        v.notifications = (1..=3)
            .map(|id| view::NotificationCard {
                id,
                from: None,
                text: format!("Card {id}: {}", "A line of details. ".repeat(26)),
                buttons: Vec::new(),
                warning: false,
                opens: true,
            })
            .collect();
    });
    for pass in 0..2 {
        let visible: Vec<_> = host
            .scene()
            .described()
            .iter()
            .filter_map(|d| match d.target {
                Some(Action::Chrome(Act::Open(id))) => Some(id),
                _ => None,
            })
            .collect();
        assert_eq!(casters(&host, 16.).len(), visible.len());
        assert!(visible.len() < 3);
        if pass == 0 {
            assert_eq!(visible.first(), Some(&1));
            host.wheel(980., 200., Scroll::End);
            host.frame();
            let (lane, value, limit) =
                crate::native::tests::bar(&host, Action::Chrome(Act::NoticesScroll));
            assert_eq!(value, limit);
            assert!(crate::native::tests::thumb(&host, lane).is_some());
        } else {
            assert_eq!(visible.last(), Some(&3));
        }
    }
}

#[test]
fn messages_are_bounded_expire_and_the_bell_closes_without_clearing() {
    let mut host = surface(1200, 780, |v| {
        v.settings.theme = Theme::Light;
        v.errors = vec!["Already shown".into()];
        v.errors_said = 1;
        v.kept = vec![view::KeptCard {
            id: 42,
            from: Some("Practice".into()),
            text: "An earlier event".into(),
            count: 3,
            own: false,
        }];
        v.notifications = vec![view::NotificationCard {
            id: 12,
            from: Some("Practice".into()),
            text: "Read now?".into(),
            buttons: vec![peersus_api::notification::Button {
                id: "read".into(),
                label: "Read".into(),
            }],
            warning: false,
            opens: true,
        }];
    });
    assert!(!words(&host, "Already shown"));
    for text in ["First event", "Second event", "Third event", "Fourth event"] {
        host.app_mut().chrome.notice(text.into());
    }
    host.frame();
    assert!(
        !words(&host, "First event")
            && words(&host, "Second event")
            && words(&host, "Fourth event")
    );
    let answer = host.find(Role::Button, "Read").unwrap().target.unwrap();
    assert_eq!(answer, Action::Chrome(Act::Answer(12, 0)));
    assert!(
        matches!(host.app().notification_command(Act::Answer(12,0)),Some(Command::AnswerNotification{id:12,button:Some(id)}) if id=="read")
    );
    assert!(
        host.app()
            .notification_command(Act::Answer(12, 1))
            .is_none()
    );
    assert!(matches!(
        host.app().notification_command(Act::Open(12)),
        Some(Command::OpenNotification { id: 12 })
    ));
    shot(&mut host, "chrome-toast");
    let size = (1200, 780);
    let cards = casters(&host, 16.);
    assert_eq!(cards.len(), 4, "three toasts and one posted message");
    assert_eq!(
        cards[3],
        host.find(Role::Button, "Read now?").unwrap().bounds
    );
    for r in cards {
        let y = r.y + r.h / 2.;
        darker(
            rgb(&mut host, size, r.x - 2., y),
            rgb(&mut host, size, r.x - 20., y),
        );
    }
    let bell = host
        .find(Role::Button, "Notifications: 1")
        .unwrap()
        .bounds
        .inset(4., 4.);
    assert_eq!(casters(&host, 20.), [bell]);
    let x = bell.x + bell.w / 2.;
    darker(
        rgb(&mut host, size, x, bell.y + bell.h + 3.),
        rgb(&mut host, size, x, bell.y + bell.h + 28.),
    );
    after(&mut host, 7001);
    assert!(!words(&host, "Fourth event") && words(&host, "Read now?"));
    press(&mut host, Role::Button, "Notifications: 1");
    assert!(words(&host, "An earlier event"));
    shot(&mut host, "chrome-kept");
    let panel = host.find(Role::List, "Notifications").unwrap().bounds;
    assert_eq!(casters(&host, 20.), [panel]);
    assert_eq!(
        casters(&host, 16.).len(),
        1,
        "kept rows are not floating cards"
    );
    let x = panel.x + panel.w - 40.;
    darker(
        rgb(&mut host, size, x, panel.y + panel.h + 3.),
        rgb(&mut host, size, x, panel.y + panel.h + 30.),
    );
    let row = host
        .find(Role::ListItem, "An earlier event")
        .unwrap()
        .bounds;
    let (r, g, b) = host.app().palette().raised;
    assert_eq!(
        rgb(&mut host, size, row.x - 3., row.y + row.h / 2.),
        [r, g, b]
    );
    key(&mut host, NamedKey::Escape);
    assert!(!words(&host, "An earlier event"));
    press(&mut host, Role::Button, "Notifications: 1");
    after(&mut host, view::KeptList::IDLE_MS + 1);
    assert!(!words(&host, "An earlier event"));
    assert_eq!(host.app().view.as_ref().unwrap().kept[0].id, 42);
}

#[test]
fn stopped_owner_keeps_recovery_live_and_requires_explicit_identity_confirmation() {
    let mut app = App::over(None, None).unwrap();
    app.chrome.stopped = true;
    let mut host = Headless::new(app, 1200, 780);
    host.frame();
    assert!(host.find(Role::Button, "Restart").is_some());
    assert!(host.find(Role::Tab, "PEERS").is_none());
    assert!(host.find(Role::Button, "Generate a new identity").is_none());
    shot(&mut host, "chrome-offline");
    host.app_mut().chrome.identity = true;
    host.frame();
    assert!(host.find(Role::Button, "Request unlock").is_some());
    press(&mut host, Role::Button, "Generate a new identity");
    assert!(
        host.find(
            Role::Button,
            "Yes, delete the previous identity and generate a new one"
        )
        .is_some()
    );
    assert!(!host.app().chrome.busy);
    shot(&mut host, "chrome-confirm");
    host.resize(540, 220);
    host.frame();
    let (lane, _, _) = crate::native::tests::bar(&host, Action::PageScroll);
    host.wheel(lane.x + 10., lane.y + lane.h / 2., Scroll::End);
    host.frame();
    assert!(crate::native::tests::thumb(&host, lane).is_some());
    assert!(!host.app().chrome.busy);
}

fn owner(
    tutorial_seen: bool,
) -> (
    Arc<Session>,
    tokio::sync::watch::Sender<Arc<peersus_core::model::Snapshot>>,
    std::sync::mpsc::Receiver<Command>,
) {
    let mut first = empty_snapshot();
    first.settings.device_name = "Test window".into();
    first.settings.tutorial_seen = tutorial_seen;
    first.settings.reduced_motion = true;
    let (snapshots, receiver) = tokio::sync::watch::channel(Arc::new(first));
    let (client, mut commands) = peersus_app::runtime::Client::local(receiver);
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap();
    let (tx, rx) = std::sync::mpsc::channel();
    runtime.spawn(async move {
        while commands
            .answer_next(|command| {
                let _ = tx.send(command);
                Some(Ok(peersus_app::runtime::Reply::Applied))
            })
            .await
        {}
    });
    (Session::over(client, runtime), snapshots, rx)
}

#[test]
fn system_theme_wakes_the_window_and_two_back_keys_hint_then_leave() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    let (mut owner, _snapshots, _) = owner(true);
    let (theme, rx) = tokio::sync::watch::channel(Some(true));
    let hints = Arc::new(AtomicUsize::new(0));
    let leaves = hints.clone();
    let session = Arc::get_mut(&mut owner).unwrap();
    session.system_theme = rx;
    let seen = hints.clone();
    session.platform.back = Some(crate::link::BackControl {
        hint: Arc::new(move |_| {
            seen.fetch_add(1, Ordering::SeqCst);
        }),
        leave: Arc::new(move || {
            leaves.fetch_add(10, Ordering::SeqCst);
        }),
    });
    let mut host = Headless::new(App::new(owner).unwrap(), 390, 830);
    host.frame();
    let before = host.app().palette();
    theme.send_replace(Some(false));
    let limit = std::time::Instant::now() + Duration::from_secs(2);
    while !host.needs_frame() && std::time::Instant::now() < limit {
        std::thread::yield_now();
    }
    assert!(host.needs_frame());
    host.frame();
    assert_ne!(before, host.app().palette());
    let back = host
        .scene()
        .key_target(xen::Key::Back)
        .expect("system Back");
    assert!(host.app_mut().event(back, xen::Event::Press));
    assert_eq!(hints.load(Ordering::SeqCst), 1);
    after(&mut host, 100);
    key(&mut host, NamedKey::GoBack);
    assert_eq!(hints.load(Ordering::SeqCst), 11);
}

#[test]
fn back_uses_each_press_time_even_without_an_intervening_frame() {
    use view::BackStep::{Again, Leave};

    let (mut owner, _snapshots, _) = owner(true);
    let (leave, effects) = std::sync::mpsc::channel();
    let hint = leave.clone();
    Arc::get_mut(&mut owner).unwrap().platform.back = Some(crate::link::BackControl {
        hint: Arc::new(move |_| hint.send(Again).unwrap()),
        leave: Arc::new(move || leave.send(Leave).unwrap()),
    });
    let mut host = Headless::new(App::new(owner).unwrap(), 390, 830);
    host.frame();
    let back = host
        .scene()
        .key_target(xen::Key::Back)
        .expect("system Back");
    let first = host.scene().now() + Duration::from_secs(60);
    let window = Duration::from_millis(view::LEAVE_AGAIN_MS);
    for (at, expected) in [
        (first, Again),
        (first + window - Duration::from_millis(1), Leave),
        (first + 2 * window, Again),
        (first + 3 * window, Again),
    ] {
        host.app_mut().chrome.key_event_time = Some(at);
        assert!(host.app_mut().event(back, xen::Event::Press));
        assert_eq!(effects.try_recv(), Ok(expected));
    }
    assert!(effects.try_recv().is_err());
}

#[test]
fn the_intro_sign_grows_but_not_its_button() {
    let (owner, snapshots, _commands) = owner(false);
    snapshots.send_modify(|current| Arc::make_mut(current).settings.reduced_motion = false);
    let mut host = Headless::new(App::new(owner).unwrap(), 1200, 780);
    host.frame();
    let scale = |host: &Headless<App>| {
        host.scene().primitives.iter().find_map(|p| match p {
            xen::Primitive::Transform(t) if t.scale < 1. => Some(t.scale),
            _ => None,
        })
    };
    let start = host.find(Role::Button, "Start").unwrap().bounds;
    assert_eq!(scale(&host), Some(0.55));
    after(&mut host, view::Popup::DURATION_MS / 4);
    let expected = 0.55 + 0.45 * view::Popup::at(0.25).opacity;
    assert!((scale(&host).unwrap() - expected).abs() < 0.001);
    shot(&mut host, "chrome-intro-arriving");
    after(&mut host, view::Popup::DURATION_MS * 3 / 4);
    assert_eq!(scale(&host), None);
    assert_eq!(host.find(Role::Button, "Start").unwrap().bounds, start);
}

#[test]
fn tutorial_uses_a_local_owner_and_only_commits_the_name_and_seen_flag() {
    let (owner, _snapshots, commands) = owner(false);
    let mut host = Headless::new(App::new(owner).unwrap(), 1200, 780);
    host.frame();
    assert!(words(&host, "Make files fly."));
    shot(&mut host, "chrome-intro");
    let size = (1200, 780);
    assert!(
        casters(&host, 32.).is_empty() && casters(&host, 14.).is_empty(),
        "the sign stands on the dialog itself, without a plate or a glow"
    );
    host.resize(540, 230);
    host.frame();
    let panel = host.find(Role::Dialog, "Tutorial").unwrap().bounds;
    let lane = host.find(Role::Slider, "Position").unwrap().bounds;
    assert_eq!(lane.intersect(panel), lane);
    host.wheel(lane.x + 10., lane.y + 15., Scroll::End);
    host.frame();
    assert!(crate::native::tests::thumb(&host, lane).is_some());
    host.resize(size.0, size.1);
    host.frame();
    assert!(host.find(Role::Slider, "Position").is_none());
    press(&mut host, Role::Button, "Start");
    press(&mut host, Role::TextField, "Device name");
    host.key(Keystroke::new(KeyValue::Character("a")).modifiers(Modifiers::CONTROL));
    host.type_text("Practice desk");
    host.frame();
    shot(&mut host, "chrome-name");
    assert!(casters(&host, 32.).is_empty());
    assert!(
        casters(&host, 14.).is_empty(),
        "the plain dialog has no shadow"
    );
    host.app_mut().view.as_mut().unwrap().settings.theme = Theme::Light;
    press(&mut host, Role::Button, "Show the tutorial");
    let saved = commands.recv_timeout(Duration::from_secs(2)).unwrap();
    assert!(
        matches!(saved,Command::PatchSettings{patch} if patch.device_name.as_deref()==Some("Practice desk") && patch.tutorial_seen.is_none())
    );
    until(&mut host, |host| words(host, "Press the circle"));
    shot(&mut host, "chrome-choose");
    let note = host
        .find(Role::Text, "Press the circle to choose what to send.")
        .unwrap()
        .bounds;
    assert_eq!(casters(&host, 14.), [note]);
    let x = note.x + note.w - 40.;
    darker(
        rgb(&mut host, size, x, note.y + note.h + 3.),
        rgb(&mut host, size, x, note.y + note.h + 22.),
    );
    circle(&mut host, false);
    until(&mut host, |host| {
        host.find(Role::Button, "vacation.svg").is_some()
    });
    press(&mut host, Role::Button, "vacation.svg");
    assert!(words(&host, "QR code"));
    shot(&mut host, "chrome-make-code");
    key(&mut host, NamedKey::Escape);
    assert!(host.find(Role::Button, "vacation.svg").is_some());
    press(&mut host, Role::Button, "Skip tutorial");
    let saved = commands.recv_timeout(Duration::from_secs(2)).unwrap();
    assert!(
        matches!(saved,Command::PatchSettings{patch} if patch.device_name.is_none() && patch.tutorial_seen==Some(true))
    );
    until(&mut host, |host| host.app().chrome.tour.is_none());
    assert!(!words(&host, "vacation.svg"));
}
#[track_caller]
fn until(host: &mut Headless<App>, ready: impl Fn(&Headless<App>) -> bool) {
    let limit = std::time::Instant::now() + Duration::from_secs(3);
    while !ready(host) && std::time::Instant::now() < limit {
        host.frame();
        std::thread::yield_now();
    }
    assert!(
        ready(host),
        "missing tutorial control; page: {:?}",
        host.app().page
    );
}

#[test]
fn a_private_editor_owns_typing_without_opening_search_or_logging() {
    use peersus_api::{
        contributions::{ActionInput, Source},
        manifest::{Execution, Export, Manifest, Member},
    };
    use peersus_core::{
        model::{PluginInfo, PluginStatus, Standing},
        plugins::PluginId,
    };
    use std::sync::atomic::{AtomicUsize, Ordering};
    struct Events(Arc<AtomicUsize>);
    impl tracing::Subscriber for Events {
        fn enabled(&self, _: &tracing::Metadata<'_>) -> bool {
            true
        }
        fn new_span(&self, _: &tracing::span::Attributes<'_>) -> tracing::span::Id {
            self.0.fetch_add(1, Ordering::Relaxed);
            tracing::span::Id::from_u64(1)
        }
        fn record(&self, _: &tracing::span::Id, _: &tracing::span::Record<'_>) {
            self.0.fetch_add(1, Ordering::Relaxed);
        }
        fn record_follows_from(&self, _: &tracing::span::Id, _: &tracing::span::Id) {}
        fn event(&self, _: &tracing::Event<'_>) {
            self.0.fetch_add(1, Ordering::Relaxed);
        }
        fn enter(&self, _: &tracing::span::Id) {}
        fn exit(&self, _: &tracing::span::Id) {}
    }
    let mut manifest = Manifest::new(Execution::Process);
    manifest.exports.push(Export {
        service: "example".into(),
        description: "Operations".into(),
        version: 1,
        consumers: Default::default(),
        events: Default::default(),
        methods: [(
            "run".into(),
            Member {
                capability: None,
                description: "Run the selected operation".into(),
            },
        )]
        .into(),
    });
    manifest
        .contributions
        .actions
        .push(peersus_api::contributions::Action {
            id: "start".into(),
            label: "Run operation".into(),
            short_label: None,
            input: ActionInput::SecretText,
            accepts: None,
            target: Source {
                service: "example".into(),
                method: "run".into(),
            },
            capability: None,
            needs_device: false,
            destructive: false,
            timeout_ms: 2000,
            chord: None,
            help: None,
        });
    manifest.validate().unwrap();
    let mut snapshot = empty_snapshot();
    snapshot.settings.reduced_motion = true;
    snapshot.plugins.push(PluginInfo {
        id: PluginId::new("actions").unwrap(),
        manifest,
        status: PluginStatus::Running,
        started_in_ms: Some(12),
        standing: Standing::Ready,
        grantable: Default::default(),
        program: None,
        package: None,
        agreed: true,
        from_store: true,
    });
    let mut app = App::showing(View::of(&snapshot));
    app.page = Page::Settings;
    app.settings.tab = SettingsTab::Extensions;
    let mut host = Headless::new(app, 1200, 780);
    host.frame();
    press(&mut host, Role::TextField, "Run operation");
    let count = Arc::new(AtomicUsize::new(0));
    tracing::subscriber::with_default(Events(count.clone()), || host.type_text("Synthetic draft"));
    host.frame();
    assert_eq!(count.load(Ordering::Relaxed), 0);
    assert!(
        matches!(host.app_mut().editor(),Some((Action::Manage(_),field)) if field.kind==xen::InputKind::Password && field.reveal && field.text()=="Synthetic draft")
    );
    let field = host.find(Role::TextField, "Run operation").unwrap().bounds;
    let scene = host.scene();
    assert!(scene.primitives.iter().any(|primitive| matches!(primitive,
        xen::Primitive::Text{ range, clip, .. } if scene.text.get(range.clone()) == Some("Synthetic draft") && field.intersect(*clip).h > 0.
    )));
    assert!(
        host.scene()
            .described()
            .iter()
            .all(|r| !host.scene().name(r).contains("Synthetic draft"))
    );
    assert!(host.find(Role::TextField, "Search settings").is_none());
    host.focus(false);
    host.frame();
    assert!(!words(&host, "Synthetic draft"));
    // The inactive mask must not reveal the length of the rejected draft either.
    let field = host.find(Role::TextField, "Run operation").unwrap().bounds;
    let scene = host.scene();
    assert!(scene.primitives.iter().any(|primitive| matches!(primitive,
        xen::Primitive::Text{ range, clip, .. } if scene.text.get(range.clone()) == Some("••••••") && field.intersect(*clip).h > 0.
    )));
    host.focus(true);
    host.frame();
    press(&mut host, Role::Button, "Search settings");
    assert!(
        host.app_mut()
            .settings
            .editor()
            .is_some_and(|(_, field)| field.text().is_empty())
    );
}

fn circle(host: &mut Headless<App>, hold: bool) {
    let target = Action::Send(crate::native::send::Act::Portal);
    until(host, |h| {
        h.scene()
            .described()
            .iter()
            .any(|r| r.target == Some(target) && !r.blocked)
    });
    let rect = host
        .scene()
        .described()
        .iter()
        .find(|r| r.target == Some(target))
        .unwrap()
        .bounds;
    let (x, y) = (rect.x + rect.w / 2., rect.y + rect.h / 2.);
    assert_eq!(host.scene().target(x, y), Some(target));
    host.press(Pointer::Mouse, x, y);
    if hold {
        // The portal starts its fill on the first frame with the pointer down.
        host.frame();
        after(host, view::CONFIRM_MS + 110);
    } else {
        host.advance(Duration::from_millis(view::MIN_TOUCH_MS + 10));
    }
    host.release(Pointer::Mouse, x, y);
    host.frame();
}

#[test]
fn every_practice_scene_uses_real_controls_and_never_asks_the_owner_to_transfer() {
    for (width, height, screen) in [(1200, 780, "desktop"), (390, 830, "phone")] {
        let (owner, _snapshots, commands) = owner(false);
        let mut host = Headless::new(App::new(owner).unwrap(), width, height);
        host.frame();
        let capture = |h: &mut Headless<App>, state: &str| {
            let scene = h.scene();
            let bar = scene
                .described()
                .iter()
                .find(|r| r.role == Role::Group && scene.name(r).starts_with("Step "))
                .unwrap()
                .bounds;
            for note in scene
                .described()
                .iter()
                .filter(|r| r.role == Role::Text && r.bounds.w > 250.)
            {
                let crossed = bar.intersect(note.bounds);
                assert!(
                    crossed.w == 0. || crossed.h == 0.,
                    "{screen} {state}: coach covered the instructions"
                );
            }
            shot_at(h, &format!("chrome-tour-{screen}-{state}"), (width, height))
        };
        capture(&mut host, "intro");
        press(&mut host, Role::Button, "Start");
        capture(&mut host, "name");
        press(&mut host, Role::Button, "Show the tutorial");
        capture(&mut host, "choose");
        circle(&mut host, false);
        until(&mut host, |h| {
            h.find(Role::Button, "vacation.svg").is_some()
        });
        capture(&mut host, "picker");
        press(&mut host, Role::Button, "vacation.svg");
        capture(&mut host, "make-code");
        circle(&mut host, false);
        until(&mut host, |h| {
            h.app()
                .chrome
                .tour
                .as_ref()
                .is_some_and(|p| p.scene_is("show"))
        });
        capture(&mut host, "code");
        after(&mut host, 1150);
        assert!(words(&host, "Code read"));
        capture(&mut host, "scan");
        after(&mut host, 2600);
        capture(&mut host, "sent-code");
        press(&mut host, Role::Button, "Continue");
        until(&mut host, |h| {
            ["Ana’s phone", "Laptop", "Mihai’s phone"]
                .into_iter()
                .all(|name| h.find(Role::Button, name).is_some_and(|r| r.bounds.h > 40.))
        });
        capture(&mut host, "choose-peer");
        press(&mut host, Role::Button, "Laptop");
        circle(&mut host, false);
        assert!(words(&host, "HOLD TO SEND"));
        let circle_bounds = host
            .scene()
            .described()
            .iter()
            .find(|r| r.target == Some(Action::Send(crate::native::send::Act::Portal)))
            .unwrap()
            .bounds;
        assert!(
            (circle_bounds.w - circle_bounds.h).abs() < 1.,
            "{screen}: hold portal was clipped: {circle_bounds:?}"
        );
        capture(&mut host, "hold");
        circle(&mut host, true);
        until(&mut host, |h| {
            h.app()
                .chrome
                .tour
                .as_ref()
                .is_some_and(|p| p.scene_is("send"))
        });
        capture(&mut host, "sending");
        after(&mut host, 700);
        capture(&mut host, "sent-direct");
        press(&mut host, Role::Button, "Continue");
        until(&mut host, |h| h.find(Role::Button, "Accept").is_some());
        press(&mut host, Role::Tab, "PEERS");
        press(&mut host, Role::Button, "Cancel");
        until(&mut host, |h| words(h, "In practice the offer"));
        capture(&mut host, "offer");
        press(&mut host, Role::Button, "Accept");
        until(&mut host, |h| {
            h.app()
                .chrome
                .tour
                .as_ref()
                .is_some_and(|p| p.scene_is("receive"))
        });
        after(&mut host, 700);
        capture(&mut host, "receive");
        press(&mut host, Role::Tab, "PEERS");
        until(&mut host, |h| h.find(Role::Button, "Add device").is_some());
        capture(&mut host, "add-peer");
        press(&mut host, Role::Button, "Add device");
        until(&mut host, |h| h.find(Role::Button, "Refuse").is_some());
        let (correct, wrong) = host.app().chrome.tour.as_ref().unwrap().pair_choices();
        assert_ne!(correct, wrong);
        capture(&mut host, "pair");
        press(&mut host, Role::Button, &wrong.to_string());
        until(&mut host, |h| words(h, "You chose"));
        let (retry, _) = host.app().chrome.tour.as_ref().unwrap().pair_choices();
        assert_ne!(retry, correct);
        assert!(host.find(Role::Button, &retry.to_string()).is_some());
        assert!(host.find(Role::Button, &correct.to_string()).is_none());
        capture(&mut host, "pair-retry");
        press(&mut host, Role::Button, &retry.to_string());
        until(&mut host, |h| words(h, "Tablet is paired"));
        capture(&mut host, "paired");
        press(&mut host, Role::Tab, "TRANSFERS");
        until(&mut host, |h| h.find(Role::Button, "Cancel").is_some());
        capture(&mut host, "transfers");
        press(&mut host, Role::Button, "Cancel");
        until(&mut host, |h| words(h, "Cancelled stays"));
        capture(&mut host, "cancelled");
        press(&mut host, Role::Tab, "EXTENSIONS");
        capture(&mut host, "chat");
        press(&mut host, Role::Tab, "Chat");
        capture(&mut host, "chooser");
        press(&mut host, Role::Button, "Back");
        assert!(host.find(Role::Button, "Location").is_none());
        press(&mut host, Role::Tab, "Chat");
        press(&mut host, Role::Button, "Location");
        assert!(words(&host, "A map of devices"));
        capture(&mut host, "location");
        press(&mut host, Role::Tab, "Location");
        capture(&mut host, "extensions");
        press(&mut host, Role::Button, "Tutorial");
        assert!(words(&host, "Practice fireworks"));
        capture(&mut host, "fireworks");
        after(&mut host, 700);
        capture(&mut host, "switched");
        host.app_mut().chrome.held = width < height;
        press(&mut host, Role::Button, "Continue");
        capture(&mut host, "done");
        if width < height {
            let [disc]: [_; 1] = casters(&host, 28.).try_into().unwrap();
            assert_eq!(casters(&host, 0.), [disc]);
            let y = disc.y + disc.h / 2.;
            let rim = rgb(&mut host, (width, height), disc.x - 1., y);
            let halo = rgb(&mut host, (width, height), disc.x - 10., y);
            assert!(rim[0] > rim[2] && halo[2] > halo[0]);
        } else {
            assert!(casters(&host, 28.).is_empty());
        }
        press(&mut host, Role::Button, "Done");
        until(&mut host, |h| h.app().chrome.tour.is_none());
        assert!(
            matches!(commands.recv_timeout(Duration::from_secs(2)).unwrap(),Command::PatchSettings{patch} if patch.tutorial_seen==Some(true) && patch.device_name.is_none())
        );
        assert_eq!(host.app().page, Page::Send);
        assert!(!words(&host, "Laptop"));
    }
}

#[test]
fn startup_refuses_unrelated_arguments_and_opens_actual_settings_targets() {
    use super::startup::address;
    assert_eq!(address(&[]), Ok(None));
    let url = format!("{}practice", peersus_core::model::STORE_LINK);
    assert_eq!(address(std::slice::from_ref(&url)), Ok(Some(url.clone())));
    assert!(address(&[format!("{url}?other")]).is_err());
    assert!(address(&[url.clone(), "--demo".into()]).is_err());
    let (mut owner, _snapshots, _) = owner(true);
    let session = Arc::get_mut(&mut owner).unwrap();
    session.start = crate::page_named("appearance");
    session.platform.opened_with = Some(url);
    let app = App::new(owner).unwrap();
    assert_eq!(app.settings.tab, SettingsTab::Appearance);
    let mut host = Headless::new(app, 390, 830);
    host.frame();
    assert_eq!(host.app().settings.tab, SettingsTab::Extensions);
    assert!(host.app().chrome.sheet());
    key(&mut host, NamedKey::BrowserBack);
    host.frame();
    assert!(!host.app().chrome.sheet());
}

fn romanian(view: &mut View, tag: &str, text: &str) {
    use peersus_core::model::{HeldLanguage, LanguageFile};
    let language = crate::i18n::fixture::language(tag);
    view.languages.shown = language;
    view.languages.shown_file = Some(HeldLanguage {
        file: LanguageFile {
            language,
            name: "Română".into(),
            translated: 1,
            bytes: text.len() as u64,
            machine: false,
        },
        release: None,
    });
    crate::i18n::take_text(&view.languages, text);
}

#[test]
fn both_portal_titles_show_an_italic_accent_but_keep_the_first_line_upright() {
    for (page, first, last) in [
        (Page::Send, "Make files", "fly."),
        (Page::Receive, "Ready when", "you are."),
    ] {
        let mut host = surface(390, 844, |_| {});
        host.app_mut().page = page;
        host.frame();
        let line = |text| {
            host.scene()
                .primitives
                .iter()
                .find_map(|p| match p {
                    xen::Primitive::Text {
                        range,
                        y,
                        size,
                        slant,
                        ..
                    } if host.scene().text.get(range.clone()) == Some(text) => {
                        let start = (*y + 3.) as usize * 390;
                        Some((*slant, start..start + (*size as usize - 4) * 390))
                    }
                    _ => None,
                })
                .unwrap()
        };
        let (plain, upright) = line(first);
        let (angle, slanted) = line(last);
        assert_eq!((plain, angle), (0., 12.));
        let first = host.pixels()[upright.clone()].to_owned();
        let accent = host.pixels()[slanted.clone()].to_owned();
        if page == Page::Receive {
            shot_at(&mut host, "chrome-receive-title", (390, 844));
        }
        host.app_mut().faces.emphasis = host.app().faces.bold.clone();
        host.frame();
        assert!(host.pixels()[upright] == first);
        assert!(host.pixels()[slanted] != accent);
    }
}

#[test]
fn the_translated_phone_headline_and_portal_each_keep_two_complete_lines() {
    // Keep this longer reference copy off the shared, deliberately partial ro fixture.
    let mut catalog =
        include_str!("../../i18n/fixtures/ro.po").replacen("Language: ro", "Language: ro-RO", 1);
    catalog.push_str(
        r#"
msgid "Make files"
msgstr "Fă fișierele"

msgid "fly."
msgstr "să zboare."

msgid "One action. One destination. Move files between your devices without a labyrinth of menus."
msgstr "O acțiune. O destinație. Mută fișiere între dispozitive fără un labirint de meniuri."

msgid "THE TRANSFER PORTAL"
msgstr "PORTALUL DE TRANSFER"

msgid "CHOOSE FILES"
msgstr "ALEGE FIȘIERE"

msgid "TO SEND"
msgstr "DE TRIMIS"

msgid "tap to choose files"
msgstr "atinge pentru a alege fișiere"

msgid "OR PICK A SAVED DEVICE"
msgstr "SAU ALEGE UN DISPOZITIV SALVAT"
"#,
    );
    for (width, height, density, scale) in [(1116, 2480, 3.325, 1.), (390, 844, 1., 1.5)] {
        let mut view = View::of(&crate::view::tests::snapshot_with(
            vec![crate::view::tests::peer("Studio", true)],
            vec![],
        ));
        romanian(&mut view, "ro-RO", &catalog);
        view.settings.reduced_motion = true;
        view.settings.scale_text_separately = true;
        view.settings.text_scale = scale;
        let mut app = App::showing(view);
        app.chrome.held = true;
        app.chrome.safe.top = 30.;
        let mut host = Headless::new(app, width, height).with_scale(density);
        host.frame();
        let scene = host.scene();
        let mut last = 0.;
        for line in ["Fă fișierele", "să zboare.", "ALEGE FIȘIERE", "DE TRIMIS"] {
            let (x, y, size, slant, clip) = scene
                .primitives
                .iter()
                .find_map(|primitive| match primitive {
                    xen::Primitive::Text {
                        range,
                        x,
                        y,
                        size,
                        slant,
                        clip,
                        ..
                    } if scene.text.get(range.clone()) == Some(line) => {
                        Some((*x, *y, *size, *slant, *clip))
                    }
                    _ => None,
                })
                .unwrap_or_else(|| panic!("missing {line} at {width}"));
            assert!(y >= last && clip.h >= size);
            let (face, angle) = if line == "să zboare." {
                (&host.app().faces.emphasis, 12.)
            } else {
                (&host.app().faces.bold, 0.)
            };
            assert_eq!(slant, angle);
            assert!(x >= clip.x - 0.1 && x + face.width(line, size) <= clip.x + clip.w + 0.1);
            last = y + size;
        }
        shot_at(
            &mut host,
            &format!("chrome-translated-{width}"),
            (width, height),
        );
        if width == 390 {
            let portal = host.find(Role::Button, "ALEGE FIȘIERE").unwrap();
            let nav = host.find(Role::Tab, "SEND").unwrap().bounds;
            // Beside the sign and the name, where the page itself is under the pointer.
            let name = host.find(Role::Image, "Peersus").unwrap().bounds;
            host.wheel(name.x + name.w + 4., 50., Scroll::End);
            host.frame();
            let moved = host.find(Role::Button, "ALEGE FIȘIERE").unwrap();
            assert!(moved.bounds.y < portal.bounds.y);
            let (x, y) = (
                moved.bounds.x + moved.bounds.w / 2.,
                moved.bounds.y + moved.bounds.h / 2.,
            );
            assert_eq!(host.scene().target(x, y), portal.target);
            let last = host.find(Role::Button, "Studio").unwrap();
            assert!(
                last.bounds.y + last.bounds.h + view::Form::Compact.page_vertical_padding()
                    <= nav.y + 0.1
            );
            assert_eq!(
                host.scene()
                    .target(last.bounds.x + 10., last.bounds.y + 10.),
                last.target
            );
        }
    }
}

#[test]
fn owner_messages_follow_the_active_language_but_extension_text_stays_verbatim() {
    let mut host = surface(390, 830, |view| {
        romanian(view, "ro", include_str!("../../i18n/fixtures/ro.po"));
        view.notifications = vec![view::NotificationCard {
            id: 1,
            from: Some("Practice".into()),
            text: "Battery".into(),
            buttons: vec![],
            warning: false,
            opens: false,
        }];
    });
    host.app_mut().chrome.notice("Battery".into());
    host.frame();
    assert!(words(&host, "Baterie") && words(&host, "Battery"));
    let toast = host
        .scene()
        .described()
        .iter()
        .find(|r| matches!(r.target, Some(Action::Chrome(Act::Dismiss(_)))))
        .unwrap()
        .bounds;
    host.click(toast.x + 8., toast.y + 8.);
    host.frame();
    assert!(!words(&host, "Baterie") && words(&host, "Battery"));
}

#[test]
fn backdrop_tracks_the_root_fill_across_theme_changes_and_resize() {
    let mut host = surface(390, 830, |v| v.settings.theme = Theme::Light);
    let background = |h: &Headless<App>| crate::native::shell::ink(h.app().palette().background);
    let light = background(&host);
    assert_eq!(host.scene().window_backdrop_color(), light);
    host.resize(830, 390);
    host.frame();
    assert_eq!(host.scene().window_backdrop_color(), light);
    host.app_mut().view.as_mut().unwrap().settings.theme = Theme::Dark;
    host.frame();
    assert_ne!(background(&host), light);
    assert_eq!(host.scene().window_backdrop_color(), background(&host));
}

#[test]
fn custom_colours_and_a_text_preview_do_not_change_owner_settings() {
    let mut host = surface(1200, 780, |v| v.settings.theme = Theme::Dark);
    let original = host.app().view.as_ref().unwrap().settings.clone();
    let custom = peersus_core::config::CustomTheme::default();
    host.app_mut().settings.preview_theme = Some(custom.clone());
    host.app_mut().settings.preview_sizes = Some((1., Some(1.5)));
    host.frame();
    assert_eq!(host.app().palette(), crate::theme::Palette::custom(&custom));
    assert_eq!(host.scene().text_scale, 1.5);
    assert_eq!(host.app().view.as_ref().unwrap().settings, original);
    host.app_mut().settings.preview_theme = None;
    host.app_mut().settings.preview_sizes = None;
    host.frame();
    assert_eq!(host.scene().text_scale, 1.);
    assert_eq!(
        host.app().palette(),
        crate::theme::Palette::of_choice(Theme::Dark, true, original.accent)
    );
}

#[test]
fn quick_menu_reverses_at_back_even_between_painted_frames() {
    let mut host = surface(1200, 780, |v| v.settings.reduced_motion = false);
    let gear = host.find(Role::Button, "Settings").unwrap().bounds;
    assert!(host.secondary_click(gear.x + 10., gear.y + 10.));
    host.frame();
    // Back arrives a quarter of the way through opening, before the next paint.
    let elapsed = view::Popup::DURATION_MS / 4;
    host.advance(Duration::from_millis(elapsed));
    key(&mut host, NamedKey::BrowserBack);
    assert!(host.find(Role::Tab, "SEND").is_some());
    after(&mut host, elapsed - 1);
    assert!(words(&host, "Appearance"));
    after(&mut host, 1);
    assert!(!words(&host, "Appearance"));
}

#[test]
fn quick_menu_shields_navigation_and_back_only_closes_the_topmost_layer() {
    let mut host = surface(1200, 780, |_| {});
    press(&mut host, Role::Tab, "TRANSFERS");
    let gear = host.find(Role::Button, "Settings").unwrap().bounds;
    host.secondary_click(gear.x + 10., gear.y + 10.);
    host.frame();
    assert!(host.find(Role::Tab, "SEND").is_none());
    key(&mut host, NamedKey::BrowserBack);
    assert_eq!(host.app().page, Page::Transfers);
    assert!(host.find(Role::Tab, "SEND").is_some());
    key(&mut host, NamedKey::BrowserBack);
    assert_eq!(host.app().page, Page::Send);
}

#[test]
fn raw_two_finger_tap_opens_settings_but_a_pinch_does_not() {
    use xen::TouchPhase::*;
    let mut host = surface(390, 830, |v| v.settings.two_finger_settings = true);
    host.touch(2, Start, 115., 210.);
    host.advance(Duration::from_millis(10));
    host.touch(8, Start, 205., 225.);
    host.touch(8, Move, 320., 255.);
    host.touch(2, End, 115., 210.);
    host.touch(8, Cancel, 320., 255.);
    host.frame();
    assert!(!host.app().chrome.sheet());
    host.advance(Duration::from_millis(350));
    host.touch(2, Start, 115., 210.);
    host.advance(Duration::from_millis(35));
    host.touch(8, Start, 205., 225.);
    host.advance(Duration::from_millis(35));
    host.touch(2, End, 115., 210.);
    host.touch(8, End, 205., 225.);
    host.frame();
    assert!(host.app().chrome.sheet());
}

#[test]
fn drops_are_shielded_by_menus_then_fall_back_to_the_send_draft() {
    let mut host = surface(1200, 780, |_| {});
    let sample = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/vacation.svg");
    press(&mut host, Role::Tab, "PEERS");
    let gear = host.find(Role::Button, "Settings").unwrap().bounds;
    host.secondary_click(gear.x + 10., gear.y + 10.);
    host.frame();
    let point = (510., 330.);
    assert!(!host.files_hover(Some(point)));
    assert!(!host.drop_files(std::slice::from_ref(&sample), point.0, point.1));
    assert!(!host.wheel_by(point.0, point.1, (0., 1.), true));
    key(&mut host, NamedKey::Escape);
    assert!(!host.files_hover(Some((-1., 0.))));
    assert!(host.files_hover(Some(point)));
    assert!(!host.files_hover(None));
    assert_eq!(host.app().page, Page::Peers);
    assert!(host.drop_files(&[sample], point.0, point.1));
    host.frame();
    assert_eq!(host.app().page, Page::Send);
    assert!(words(&host, "vacation.svg"));
}

#[test]
fn a_new_owner_message_wakes_an_idle_window_and_starts_a_fresh_lifetime() {
    let (owner, snapshots, commands) = owner(true);
    let mut host = Headless::new(App::new(owner).unwrap(), 1200, 780);
    host.frame();
    assert!(matches!(
        commands.recv_timeout(Duration::from_secs(2)).unwrap(),
        Command::WindowOpened {}
    ));
    after(&mut host, 1000);
    host.advance(Duration::from_secs(60));
    snapshots.send_modify(|current| {
        let next = Arc::make_mut(current);
        next.errors.push("An error after idle".into());
        next.errors_said += 1;
    });
    let end = std::time::Instant::now() + Duration::from_secs(3);
    while std::time::Instant::now() < end && !words(&host, "An error after idle") {
        if host.needs_frame() {
            host.frame();
        } else {
            std::thread::yield_now();
        }
    }
    assert!(words(&host, "An error after idle"));
    after(&mut host, 6900);
    assert!(words(&host, "An error after idle"));
    host.advance(Duration::from_millis(101));
    assert!(host.needs_frame());
    host.frame();
    assert!(!words(&host, "An error after idle"));
    snapshots.send_modify(|current| Arc::make_mut(current).errors_said += 1);
    until(&mut host, |h| words(h, "An error after idle"));
    assert!(commands.try_recv().is_err());
}

#[test]
fn kept_notifications_scroll_locally_pause_on_touch_and_remove_only_through_the_owner() {
    use peersus_core::model::{KeptNotification, NotificationSource};
    let (owner, snapshots, commands) = owner(true);
    snapshots.send_modify(|current| {
        let next = Arc::make_mut(current);
        next.settings.desktop_bar_position = DesktopBarPosition::Bottom;
        next.kept = (1..=24)
            .map(|id| KeptNotification {
                id,
                source: NotificationSource::App,
                text: format!("Event number {id}"),
                count: 1,
            })
            .collect();
    });
    let mut host = Headless::new(App::new(owner).unwrap(), 1200, 780);
    host.frame();
    assert!(matches!(
        commands.recv_timeout(Duration::from_secs(2)).unwrap(),
        Command::WindowOpened {}
    ));
    let bell = host.find(Role::Button, "Notifications: 24").unwrap().bounds;
    assert!(
        host.scene()
            .primitives
            .iter()
            .any(|primitive| matches!(primitive,
        xen::Primitive::Shape { rect, .. } if *rect == bell.inset(14., 14.)))
    );
    assert!(bell.y > 600.);
    press(&mut host, Role::Button, "Notifications: 24");
    let list = host.find(Role::List, "Notifications").unwrap().bounds;
    assert!(list.y < bell.y && list.y >= 0. && list.y + list.h <= 780.);
    assert!(host.find(Role::ListItem, "Event number 24").is_some());
    assert!(host.find(Role::ListItem, "Event number 1").is_none());
    after(&mut host, view::KeptList::IDLE_MS - 100);
    host.move_to(Pointer::Mouse, list.x + 54., list.y + 42.);
    after(&mut host, 200);
    assert!(host.find(Role::List, "Notifications").is_some());
    after(&mut host, view::KeptList::IDLE_MS - 300);
    host.wheel(list.x + 36., list.y + 42., Scroll::End);
    after(&mut host, 200);
    assert!(host.find(Role::ListItem, "Event number 1").is_some());
    let (lane, value, limit) = crate::native::tests::bar(&host, Action::Chrome(Act::KeepScroll));
    assert_eq!(value, limit);
    assert!(crate::native::tests::thumb(&host, lane).is_some());
    assert!(host.find(Role::ListItem, "Event number 24").is_none());
    shot(&mut host, "chrome-bottom-list");
    let last = host
        .scene()
        .described()
        .iter()
        .find(|r| r.target == Some(Action::Chrome(Act::Remove(1))))
        .unwrap()
        .bounds;
    host.click(last.x + 15., last.y + 15.);
    host.frame();
    assert!(matches!(
        commands.recv_timeout(Duration::from_secs(2)).unwrap(),
        Command::AnswerNotification {
            id: 1,
            button: None
        }
    ));
    press(&mut host, Role::Button, "Clear all");
    assert!(matches!(
        commands.recv_timeout(Duration::from_secs(2)).unwrap(),
        Command::ClearNotifications {}
    ));
    assert!(host.find(Role::ListItem, "Event number 1").is_some());
    host.click(60., 250.);
    host.frame();
    assert!(host.find(Role::List, "Notifications").is_none());
    assert!(host.find(Role::Button, "Notifications: 24").is_some());
    snapshots.send_modify(|current| Arc::make_mut(current).kept.clear());
    until(&mut host, |h| {
        h.find(Role::Button, "Notifications: 24").is_none()
    });
}

#[test]
fn desktop_scroll_thumb_takes_a_drag_and_disappears_after_activity() {
    let mut host = surface(760, 560, |view| {
        view.settings.desktop_bar_position = DesktopBarPosition::Bottom;
        view.devices = View::of(&view::tests::snapshot_with(
            (0..60)
                .map(|i| view::tests::peer(&format!("Desk {i}"), true))
                .collect(),
            vec![],
        ))
        .devices;
    });
    let bar = host.find(Role::Slider, "Position").unwrap();
    let lane = bar.bounds;
    let Value::Number { max, .. } = bar.value else {
        panic!("expected a fitted range")
    };
    let thumb = |host: &Headless<App>| crate::native::tests::thumb(host, lane);
    host.wheel(250., 320., Scroll::Pixels(5.));
    host.frame();
    assert_eq!(host.scene().target(750., 20.), bar.target);
    let before = host.app().chrome.bar.page_offset;
    assert_eq!(before, 5.);
    let height = thumb(&host).unwrap().h;
    host.press(Pointer::Mouse, 750., 20.);
    let scale = max / (lane.h - 6. - height);
    host.move_to(Pointer::Mouse, 750., 80.);
    host.move_to(Pointer::Mouse, 750., 130.);
    host.release(Pointer::Mouse, 750., 130.);
    host.frame();
    assert!((host.app().chrome.bar.page_offset - before - 110. * scale).abs() < 0.1);
    host.move_to(Pointer::Mouse, 230., 125.);
    host.frame();
    after(&mut host, 801);
    assert!(thumb(&host).is_none());
    after(&mut host, 1000);
    host.move_to(Pointer::Mouse, 240., 125.);
    host.frame();
    assert!(thumb(&host).is_some());
    after(&mut host, 700);
    host.wheel(240., 125., Scroll::Pixels(15.));
    host.frame();
    after(&mut host, 799);
    assert!(thumb(&host).is_some());
    after(&mut host, 1);
    assert!(thumb(&host).is_none());
    host.app_mut()
        .view
        .as_mut()
        .unwrap()
        .settings
        .reduced_motion = false;
    host.move_to(Pointer::Mouse, lane.x + 10., lane.y + 20.);
    host.frame();
    assert_eq!(thumb(&host).unwrap().w, 5.);
    after(&mut host, 207);
    let handle = thumb(&host).unwrap();
    assert_eq!(handle.w, 8.);
    assert_eq!(handle.x + handle.w + 3., lane.x + lane.w);
    assert!(
        host.scene()
            .primitives
            .iter()
            .any(|primitive| matches!(primitive,
        xen::Primitive::Quad { rect, opacity, .. } if rect.x == handle.x && rect.h == lane.h - 6.
            && (*opacity - 220. / 255.).abs() < 0.001))
    );
    let shade = |host: &Headless<App>| {
        host.scene()
            .primitives
            .iter()
            .find_map(|p| {
                if let xen::Primitive::Quad { rect, color, .. } = p
                    && *rect == handle
                {
                    Some(*color)
                } else {
                    None
                }
            })
            .unwrap()
    };
    let idle = shade(&host);
    let (x, y) = (handle.x + 4., handle.y + 4.);
    host.move_to(Pointer::Mouse, x, y);
    host.frame();
    let hover = shade(&host);
    assert_ne!(hover, idle);
    shot_at(&mut host, "scroll-hover", (760, 560));
    host.press(Pointer::Mouse, x, y);
    host.frame();
    assert_ne!(shade(&host), hover);
    host.release(Pointer::Mouse, x, y);
}

#[test]
fn floating_desktop_dock_leaves_both_gaps_to_the_page_and_clears_the_last_card() {
    use crate::view::tests::{peer, snapshot_with};
    for (width, height) in [(760, 560), (1200, 780)] {
        for dock in [DesktopBarPosition::Top, DesktopBarPosition::Bottom] {
            let mut view = View::of(&snapshot_with(
                (1..=72).map(|n| peer(&format!("Desk {n}"), true)).collect(),
                vec![],
            ));
            view.settings.reduced_motion = true;
            view.settings.desktop_bar_position = dock;
            let mut host = Headless::new(App::showing(view), width, height);
            host.frame();
            let list = host.find(Role::List, "SEND").unwrap().bounds;
            let (_, bottom) = view::Form::Wide.window_bar(dock).clearance();
            assert_eq!(list, xen::Rect::new(0., 0., width as f32, height as f32));
            press(&mut host, Role::Tab, "SEND");
            let [left, right, places] = host.app().chrome.bar.pieces;
            let y = places.y + places.h / 2.;
            let gap = (left.x + left.w + places.x) / 2.;
            let other = (places.x + places.w + right.x) / 2.;
            let pixel = y as usize * width as usize + gap as usize;
            host.wheel(gap, y, Scroll::End);
            host.frame();
            let last = host
                .scene()
                .described()
                .iter()
                .filter(|r| {
                    matches!(
                        r.target,
                        Some(Action::Send(crate::native::send::Act::Device(_)))
                    )
                })
                .map(|r| r.bounds.y + r.bounds.h)
                .fold(0., f32::max);
            assert!(
                (last + view::Form::Wide.page_vertical_padding() + bottom - list.h).abs() < 0.1
            );
            let card = host
                .scene()
                .described()
                .iter()
                .find(|r| {
                    matches!(
                        r.target,
                        Some(Action::Send(crate::native::send::Act::Device(_)))
                    ) && r.bounds.contains(gap, r.bounds.y + 1.)
                        && r.bounds.y > list.h / 2.
                })
                .unwrap();
            // Start from the middle of the document, then put a whole card
            // across the left gap and behind the first place at either edge.
            let card_height = card.bounds.h;
            host.wheel(gap, y, Scroll::Pixels(-list.h));
            host.frame();
            let card = host
                .scene()
                .described()
                .iter()
                .find(|r| {
                    matches!(
                        r.target,
                        Some(Action::Send(crate::native::send::Act::Device(_)))
                    ) && r.bounds.contains(gap, r.bounds.y + 1.)
                        && (r.bounds.y - list.h / 2.).abs() < card_height
                })
                .unwrap();
            let target = card.target;
            let by = card.bounds.y + card.bounds.h / 2. - y;
            host.wheel(gap, y, Scroll::Pixels(by));
            host.frame();
            assert_eq!(host.scene().target(gap, y), target);
            assert!(!host.app().chrome.in_piece((gap, y)));
            let tab = host.find(Role::Tab, "SEND").unwrap();
            let x = tab.bounds.x + tab.bounds.w / 2.;
            assert_eq!(host.scene().target(x, y), tab.target);
            assert!(host.app().chrome.in_piece((x, y)));
            assert_eq!(host.scene().scroll_target(x, y), None);
            let drag = places.x + 3.;
            assert!(host.scene().window_drag_at(drag, y));
            assert_eq!(host.scene().target(drag, y), None);
            let pixels = host.pixels();
            assert_ne!(pixels[pixel], pixels[pixel - gap as usize + 8]);
            press(&mut host, Role::Tab, "PEERS");
            let send = host.find(Role::Tab, "SEND").unwrap().bounds;
            for x in [gap, other] {
                assert_eq!(host.scene().scroll_target(x, y), Some(Action::PageScroll));
                host.wheel(x, y, Scroll::Pixels(50.));
                host.frame();
                assert_eq!(host.find(Role::Tab, "SEND").unwrap().bounds, send);
                assert!(host.app_mut().scroll.scroll(Scroll::Home));
                host.frame();
            }
            shot_at(
                &mut host,
                &format!("chrome-dock-{dock:?}-{width}"),
                (width, height),
            );
        }
    }
}

#[test]
fn separate_text_size_keeps_rendered_dock_captions_whole() {
    for (width, height) in [(1200, 780), (760, 560), (390, 830)] {
        let mut host = surface(width, height, |v| {
            v.settings.desktop_bar_position = DesktopBarPosition::Bottom;
            v.settings.scale_text_separately = true;
            v.settings.text_scale = 1.5;
        });
        press(&mut host, Role::Button, "Settings");
        if width == 1200 {
            press(&mut host, Role::Tab, "Device");
        }
        let scene = host.scene();
        assert_eq!(scene.text_scale, 1.5);
        for caption in ["SEND", "RECEIVE", "PEERS", "TRANSFERS"] {
            let tab = host.find(Role::Tab, caption).unwrap().bounds;
            assert!(scene.primitives.iter().any(|primitive| {
                matches!(primitive, xen::Primitive::Text{ range, clip, .. } if scene.text.get(range.clone()) == Some(caption) && tab.intersect(*clip).h > 0.)
            }), "{width}: clipped {caption}");
        }
        shot_at(
            &mut host,
            &format!("chrome-text-150-{width}"),
            (width, height),
        );
    }
}

#[test]
fn native_frame_follows_both_caption_edges_and_the_actual_maximise_state() {
    for edge in [DesktopBarPosition::Top, DesktopBarPosition::Bottom] {
        let mut host = surface(1200, 780, |v| v.settings.desktop_bar_position = edge);
        let gear = host.find(Role::Button, "Settings").unwrap().bounds;
        let (x, y) = (gear.x + 16., gear.y + 16.);
        let scene = host.scene();
        assert_eq!(scene.window_outline_radii(), Some(12.0.into()));
        assert_eq!(scene.window_border(), 6.);
        assert!(!scene.window_drag_at(x, y));
        assert_eq!(scene.cursor_at(x, y), Some(xen::Cursor::Pointer));
        assert!(scene.window_drag_at(x - 50., y));
        assert_eq!(scene.cursor_at(x - 50., y), Some(xen::Cursor::Grab));
        assert!(!scene.window_drag_at(x - 50., 780. - y));
        press(&mut host, Role::Button, "Maximise window");
        assert_eq!(
            host.app_mut().take_window_command(),
            Some(WindowCommand::ToggleMaximize)
        );
        assert!(host.find(Role::Button, "Restore window").is_none());
        let mut window = xen::WindowState::new((1200., 780.), 1.);
        window.focused = true;
        window.maximized = true;
        host.window(window);
        host.frame();
        assert_eq!(host.scene().window_outline_radii(), None);
        assert_eq!(host.scene().window_border(), 0.);
        assert!(host.find(Role::Button, "Restore window").is_some());
        if edge == DesktopBarPosition::Bottom {
            shot(&mut host, "chrome-maximised");
        }
        window.maximized = false;
        window.fullscreen = true;
        host.window(window);
        host.frame();
        assert_eq!(host.scene().window_outline_radii(), None);
        assert_eq!(host.scene().window_border(), 0.);
        // Half of the screen: square corners, and the edge that is free can still be drawn wider.
        window.fullscreen = false;
        window.tiled.left = true;
        host.window(window);
        host.frame();
        assert_eq!(host.scene().window_outline_radii(), None);
        assert_eq!(host.scene().window_border(), 6.);
        window.tiled.left = false;
        window.minimized = true;
        window.focused = false;
        host.window(window);
        host.frame();
        assert!(!host.app().chrome.focused && !host.app().chrome.visible);
        window.minimized = false;
        window.focused = true;
        host.window(window);
        host.frame();
        assert!(host.app().chrome.focused && host.app().chrome.visible);
        assert_eq!(host.scene().window_outline_radii(), Some(12.0.into()));
        assert!(host.find(Role::Button, "Maximise window").is_some());
        host.press(Pointer::Mouse, x, y);
        // A little travel is still a hold in this app, including the last pixel
        // between the host default and Peersus' own slop.
        host.move_to(Pointer::Mouse, x + view::TAP_SLOP - 0.5, y);
        after(&mut host, view::HOLD_MS - 1);
        assert!(host.find(Role::Button, "About").is_none());
        host.advance(Duration::from_millis(1));
        host.frame();
        host.release(Pointer::Mouse, x, y);
        host.frame();
        assert_eq!(host.app().page, Page::Send);
        assert!(host.find(Role::Button, "About").is_some());
        assert_eq!(host.scene().window_border(), 6.);
        assert!(!host.scene().window_drag_at(x - 50., y));
    }
}

#[test]
fn large_type_and_landscape_reveal_the_last_recipient_and_back_restores_the_choice() {
    let assert_clear = |host: &Headless<App>, target: xen::Rect, note: &str| {
        for area in [
            host.find(Role::Text, note).unwrap().bounds,
            host.find(Role::Button, "Skip tutorial").unwrap().bounds,
        ] {
            let shared = area.intersect(target);
            assert!(
                shared.w == 0. || shared.h == 0.,
                "Coach {area:?} obscures {target:?}"
            );
        }
    };
    for (width, height, size) in [(346, 768, 1.75), (915, 412, 1.)] {
        let (owner, snapshots, commands) = owner(false);
        snapshots.send_modify(|current| {
            let settings = &mut Arc::make_mut(current).settings;
            settings.scale_text_separately = true;
            settings.text_scale = size;
        });
        let mut app = App::new(owner).unwrap();
        app.chrome.held = true;
        let mut host = Headless::new(app, width, height);
        host.frame();
        assert_eq!(host.scene().window_outline_radii(), None);
        press(&mut host, Role::Button, "Start");
        press(&mut host, Role::Button, "Show the tutorial");
        circle(&mut host, false);
        until(&mut host, |h| {
            h.find(Role::Button, "vacation.svg").is_some()
        });
        press(&mut host, Role::Button, "vacation.svg");
        circle(&mut host, false);
        until(&mut host, |h| {
            h.app()
                .chrome
                .tour
                .as_ref()
                .is_some_and(|p| p.scene_is("show"))
        });
        after(&mut host, 1150);
        after(&mut host, 2600);
        press(&mut host, Role::Button, "Continue");
        until(&mut host, |h| {
            h.find(Role::Button, "Mihai’s phone")
                .is_some_and(|r| r.bounds.h > 40.)
        });
        shot_at(
            &mut host,
            &format!("chrome-practice-peers-{width}"),
            (width, height),
        );
        for name in ["Ana’s phone", "Laptop", "Mihai’s phone"] {
            assert_clear(
                &host,
                host.find(Role::Button, name).unwrap().bounds,
                "Saved devices are listed here. Choose one device to send to.",
            );
        }
        press(&mut host, Role::Button, "Mihai’s phone");
        until(&mut host, |h| words(h, "HOLD TO SEND"));
        key(&mut host, NamedKey::Escape);
        until(&mut host, |h| {
            h.find(Role::Button, "Laptop")
                .is_some_and(|r| r.bounds.h > 40.)
        });
        assert!(!words(&host, "HOLD TO SEND"));
        press(&mut host, Role::Button, "Laptop");
        until(&mut host, |h| words(h, "HOLD TO SEND"));
        shot_at(
            &mut host,
            &format!("chrome-practice-hold-{width}"),
            (width, height),
        );
        let portal = host
            .scene()
            .described()
            .iter()
            .find(|r| r.target == Some(Action::Send(crate::native::send::Act::Portal)))
            .unwrap()
            .bounds;
        assert_clear(
            &host,
            portal,
            "Hold the circle until it fills. A short press won’t send.",
        );
        circle(&mut host, true);
        until(&mut host, |h| {
            h.app()
                .chrome
                .tour
                .as_ref()
                .is_some_and(|p| p.scene_is("send"))
        });
        after(&mut host, 700);
        assert!(
            host.find(
                Role::Text,
                "The practice send to Laptop is complete. Press Continue."
            )
            .is_some()
        );
        press(&mut host, Role::Button, "Back");
        until(&mut host, |h| words(h, "HOLD TO SEND"));
        assert!(commands.try_recv().is_err());
    }
}

#[test]
fn text_and_chrome_enter_in_one_layer_and_reduced_motion_skips_the_fade() {
    fn opacity(host: &Headless<App>, caption: &str) -> f32 {
        let scene = host.scene();
        let mut depth = 0;
        let mut layer = None;
        for primitive in &scene.primitives {
            match primitive {
                xen::Primitive::LayerStart => depth += 1,
                xen::Primitive::LayerEnd { opacity } => {
                    if layer == Some(depth) {
                        return *opacity;
                    }
                    depth -= 1;
                }
                xen::Primitive::Text { range, .. }
                    if scene.text.get(range.clone()) == Some(caption) =>
                {
                    if depth == 0 {
                        return 1.;
                    }
                    layer = Some(depth);
                }
                _ => {}
            }
        }
        panic!("missing painted text: {caption}")
    }
    for reduced in [false, true] {
        let mut host = surface(1200, 780, |v| v.settings.reduced_motion = reduced);
        after(&mut host, 600);
        press(&mut host, Role::Tab, "PEERS");
        host.app_mut().chrome.notice("Practice message".into());
        let gear = host.find(Role::Button, "Settings").unwrap().bounds;
        assert!(host.secondary_click(gear.x + 8., gear.y + 8.));
        host.frame();
        after(&mut host, 45);
        for text in ["Peers", "Practice message", "Appearance"] {
            let alpha = opacity(&host, text);
            if reduced {
                assert_eq!(alpha, 1.);
            } else {
                assert!(alpha > 0. && alpha < 1., "{text} did not fade");
            }
        }
        if !reduced {
            shot(&mut host, "chrome-transition");
        }
        after(&mut host, 300);
        for text in ["Peers", "Practice message", "Appearance"] {
            assert_eq!(opacity(&host, text), 1.);
        }
    }
}
