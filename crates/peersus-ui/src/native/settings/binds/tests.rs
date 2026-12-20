use super::{super::about::testing::*, *};
use crate::{
    Page,
    native::tests::{named, window},
    view::{SettingsTab, tests::peer},
};
use peersus_api::{
    contributions::{ActionInput, Source},
    manifest::{Execution, Manifest},
};
use peersus_core::{
    bindings::{AppAction, BindTarget},
    model::{PluginInfo, PluginStatus, Standing},
    plugins::PluginId,
};
use xen::{Modifiers, Rect, Scroll, Value};

fn plus(host: &Host, row: usize) -> Option<Rect> {
    at(
        host,
        action(Act::Record(Slot {
            row,
            replaces: None,
        })),
    )
}

fn add(host: &mut Host, row: usize) {
    let button = plus(host, row).expect("add button in this row");
    click(host, button);
    assert!(host.app().settings.recording());
}

fn stroke(host: &mut Host, key: KeyValue<'_>, modifiers: Modifiers) {
    host.key(Keystroke::new(key).modifiers(modifiers));
    host.frame();
}

#[test]
fn recording_takes_bare_keys_previews_modifiers_and_releases_without_running_a_binding() {
    for size in SIZES {
        let mut fixture = snapshot();
        fixture.settings.bindings.insert(
            "ctrl+alt+g".parse().unwrap(),
            BindTarget::App {
                action: AppAction::ShowReceive,
            },
        );
        let mut host = open(&fixture, SettingsTab::Binds, size);
        assert!(shows(&host, "KEY BINDINGS"));
        for action in [AppAction::AcceptOffer, AppAction::DeclineOffer] {
            assert!(shows(&host, action.label()));
            assert!(shows(&host, action.help()));
        }
        shot_pair(&mut host, size, "binds");
        add(&mut host, 0);
        assert!(host.find(Role::Button, "press the keys…").is_some());
        stroke(&mut host, KeyValue::Character("g"), Modifiers::default());
        assert!(host.app().settings.recording());
        assert!(host.find(Role::TextField, "Search settings").is_none());
        stroke(
            &mut host,
            KeyValue::Named(NamedKey::Alt),
            Modifiers::default(),
        );
        assert!(host.find(Role::Button, "alt+…").is_some());
        stroke(
            &mut host,
            KeyValue::Named(NamedKey::Control),
            Modifiers::ALT,
        );
        shot_pair(&mut host, size, "recording");
        assert!(host.find(Role::Button, "ctrl+alt+…").is_some());
        let released = Keystroke::new(KeyValue::Named(NamedKey::Alt))
            .modifiers(Modifiers::CONTROL | Modifiers::ALT);
        host.key_up(released);
        host.frame();
        assert!(host.find(Role::Button, "ctrl+…").is_some());
        stroke(
            &mut host,
            KeyValue::Character("G"),
            Modifiers::CONTROL | Modifiers::ALT,
        );
        assert!(!host.app().settings.recording());
        assert_eq!(host.app().page, Page::Settings);
        assert!(shows(&host, "ctrl+alt+g already runs Show Receive."));
        shot_pair(&mut host, size, "conflict");
        add(&mut host, 0);
        assert!(!shows(&host, "already runs"));
        press(&mut host, Role::Button, "press the keys…");
        assert!(!host.app().settings.recording());
        add(&mut host, 0);
        stroke(
            &mut host,
            KeyValue::Named(NamedKey::Escape),
            Modifiers::default(),
        );
        assert_eq!(host.app().page, Page::Settings);
        assert!(!host.app().settings.recording());
        add(&mut host, 0);
        host.app_mut().page = Page::Peers;
        host.frame();
        assert!(!host.app().settings.recording());
        if size == WIDE {
            stroke(
                &mut host,
                KeyValue::Character("g"),
                Modifiers::CONTROL | Modifiers::ALT,
            );
            assert_eq!(host.app().page, Page::Receive);
        }
    }
}

#[test]
fn owner_keeps_three_keys_per_target_and_only_changes_the_pressed_binding() {
    let root = tempfile::tempdir().unwrap();
    let (mut host, client) = owner(
        root.path(),
        SettingsTab::Binds,
        WIDE,
        std::convert::identity,
    );
    let expected = BindTarget::App {
        action: AppAction::AcceptOffer,
    };
    for (key, modifiers, label) in [
        (
            KeyValue::Character("K"),
            Modifiers::CONTROL | Modifiers::SHIFT,
            "ctrl+shift+k",
        ),
        (KeyValue::Named(NamedKey::F5), Modifiers::ALT, "alt+f5"),
        (KeyValue::Character("2"), Modifiers::META, "super+2"),
    ] {
        add(&mut host, 0);
        stroke(&mut host, key, modifiers);
        until(&mut host, label, |host| {
            host.find(Role::Button, label).is_some()
        });
        assert_eq!(
            client
                .snapshot()
                .settings
                .bindings
                .get(&label.parse().unwrap()),
            Some(&expected)
        );
    }
    assert!(plus(&host, 0).is_none());
    assert!(plus(&host, 1).is_some());
    for (key, modifiers) in [
        (KeyValue::Named(NamedKey::Escape), Modifiers::default()),
        (KeyValue::Named(NamedKey::F5), Modifiers::ALT),
    ] {
        press(&mut host, Role::Button, "alt+f5");
        assert!(shows(&host, "Backspace removes"));
        stroke(&mut host, key, modifiers);
        assert!(host.find(Role::Button, "alt+f5").is_some());
        assert_eq!(client.snapshot().settings.bindings.len(), 3);
    }
    press(&mut host, Role::Button, "alt+f5");
    stroke(&mut host, KeyValue::Named(NamedKey::Enter), Modifiers::ALT);
    until(&mut host, "replacement", |host| {
        host.find(Role::Button, "alt+enter").is_some()
    });
    assert!(host.find(Role::Button, "alt+f5").is_none());
    assert_eq!(client.snapshot().settings.bindings.len(), 3);
    for (label, key) in [
        ("alt+enter", NamedKey::Backspace),
        ("super+2", NamedKey::Delete),
    ] {
        press(&mut host, Role::Button, label);
        stroke(&mut host, KeyValue::Named(key), Modifiers::default());
        until(&mut host, "chord removed", |host| {
            host.find(Role::Button, label).is_none()
        });
        assert!(plus(&host, 0).is_some());
    }
    assert_eq!(
        client.snapshot().settings.bindings,
        [("ctrl+shift+k".parse().unwrap(), expected)].into()
    );
    // A conflicting replacement must not drop the key the person was editing.
    add(&mut host, 1);
    stroke(
        &mut host,
        KeyValue::Named(NamedKey::Delete),
        Modifiers::CONTROL,
    );
    until(&mut host, "second action bound", |host| {
        host.find(Role::Button, "ctrl+delete").is_some()
    });
    let before = client.snapshot().settings.bindings.clone();
    press(&mut host, Role::Button, "ctrl+delete");
    stroke(
        &mut host,
        KeyValue::Character("K"),
        Modifiers::CONTROL | Modifiers::SHIFT,
    );
    assert!(shows(
        &host,
        "ctrl+shift+k already runs Accept incoming files."
    ));
    assert!(host.find(Role::Button, "ctrl+delete").is_some());
    assert_eq!(client.snapshot().settings.bindings, before);
}

#[cfg(target_os = "linux")]
#[test]
fn outside_switch_round_trips_without_requesting_any_desktop_bindings() {
    let root = tempfile::tempdir().unwrap();
    let (mut host, client) = owner(
        root.path(),
        SettingsTab::Binds,
        WIDE,
        std::convert::identity,
    );
    assert!(client.snapshot().settings.bindings.is_empty());
    for on in [true, false] {
        press(&mut host, Role::Switch, OUTSIDE);
        until(&mut host, "outside preference", |host| {
            host.find(Role::Switch, OUTSIDE).unwrap().value == Value::On(on)
        });
        assert_eq!(client.snapshot().settings.bindings_outside, on);
    }
}

#[test]
fn each_device_has_its_own_extension_row_and_long_help_scrolls_inside_it() {
    let mut host = window(&[]);
    let mut fixture = snapshot();
    fixture.peers = vec![peer("Atlas", true), peer("Desk", false)];
    // Five explicit lines also overflow the full-width desktop description.
    let help = "Work with all windows while reviewing other devices.\n".repeat(5);
    assert!(help.chars().count() <= peersus_api::contributions::MAX_HELP);
    let mut manifest = Manifest::new(Execution::Process);
    let make = |destructive| peersus_api::contributions::Action {
        id: if destructive { "wipe" } else { "go" }.into(),
        label: if destructive { "Erase" } else { "Run" }.into(),
        short_label: None,
        input: ActionInput::None,
        accepts: None,
        target: Source {
            service: "fixture".into(),
            method: "go".into(),
        },
        capability: None,
        needs_device: true,
        destructive,
        timeout_ms: peersus_api::contributions::default_action_timeout(),
        chord: None,
        help: Some(help.clone()),
    };
    manifest.contributions.actions = vec![make(false), make(true)];
    fixture.plugins.push(PluginInfo {
        id: PluginId::new("fixture").unwrap(),
        manifest,
        status: PluginStatus::Running,
        started_in_ms: None,
        standing: Standing::Ready,
        grantable: Default::default(),
        program: None,
        package: None,
        agreed: true,
        from_store: false,
    });
    let target = action(Act::Help(4));
    let mut phone = open(&fixture, SettingsTab::Binds, NARROW);
    for _ in 0..24 {
        if at(&phone, target).is_some_and(|rect| rect.h == 54. && rect.y < 720.) {
            break;
        }
        phone.wheel(24., 590., Scroll::Pixels(120.));
        phone.frame();
    }
    let pinned = |host: &mut Host, size, name| {
        host.advance(std::time::Duration::from_secs(2));
        host.frame();
        let (lane, offset, _) = crate::native::tests::bar(host, target);
        assert_eq!(offset, 0.);
        assert_eq!(lane.h, 54.);
        let thumb = crate::native::tests::thumb(host, lane).unwrap();
        assert!(thumb.h < lane.h - 6.);
        crate::native::tests::shot_at(host, name, size);
    };
    pinned(&mut phone, NARROW, "scroll-binds-phone");
    host.app_mut().view = Some(View::of(&fixture));
    host.app_mut().page = Page::Settings;
    host.app_mut().settings.open(SettingsTab::Binds);
    host.frame();
    wheel(&mut host, WIDE, Scroll::End);
    assert!(shows(&host, "fixture: Run (Atlas)"));
    assert!(shows(&host, "fixture: Run (Desk)"));
    assert!(!shows(&host, "Erase"));
    let help_area = at(&host, action(Act::Help(4))).unwrap();
    assert!((help_area.h - 54.).abs() < 1.);
    assert!(named(&host, Role::List).contains(&help));
    pinned(&mut host, WIDE, "scroll-binds");
    let before = plus(&host, 4).unwrap();
    let wrapped = host
        .app()
        .faces
        .regular
        .wrap(&help, 13., help_area.w - 8.)
        .into_owned();
    let original_top = text(&host, &wrapped).y;
    host.wheel(help_area.x + 10., help_area.y + 8., Scroll::End);
    host.frame();
    assert!(text(&host, &wrapped).y < original_top);
    let (_, current, limit) = crate::native::tests::bar(&host, target);
    assert_eq!(current, limit);
    assert_eq!(plus(&host, 4), Some(before));
    add(&mut host, 4);
    fixture.peers.remove(0);
    host.app_mut().view = Some(View::of(&fixture));
    host.app_mut().follow_pictures();
    host.frame();
    assert!(
        !host.app().settings.recording(),
        "a new device must not inherit the recording"
    );
    assert!(!shows(&host, "fixture: Run (Atlas)"));
}
