//! The real command boundary, observed without running an extension for every menu permutation.
use super::*;
use peersus_api::{
    contributions::{
        Action as Destination, ActionInput, MediaClass, Source, default_action_timeout,
    },
    manifest::{Execution, Manifest},
    permission::Permission,
};
use peersus_core::{
    model::{ActionState, ActionStatus, PluginInfo, PluginStatus, Standing},
    plugins::Grants,
};
use std::sync::mpsc;

fn file_action(id: &str, name: &str, class: Option<MediaClass>) -> Destination {
    Destination {
        id: id.into(),
        label: name.into(),
        short_label: None,
        input: ActionInput::SelectedFile,
        accepts: class.map(|c| vec![c]),
        target: Source {
            service: "fixture".into(),
            method: id.into(),
        },
        capability: None,
        needs_device: false,
        destructive: false,
        timeout_ms: default_action_timeout(),
        chord: None,
        help: None,
    }
}

fn extension(id: &str, actions: Vec<Destination>) -> PluginInfo {
    let mut manifest = Manifest::new(Execution::Process);
    manifest.contributions.actions = actions;
    PluginInfo {
        id: PluginId::new(id).unwrap(),
        manifest,
        standing: Standing::Ready,
        status: PluginStatus::Running,
        started_in_ms: None,
        grantable: Default::default(),
        program: None,
        package: None,
        agreed: false,
        from_store: false,
    }
}

/// The session's normal Client transport delivers commands to a bounded in-process endpoint.
fn observe(snapshot: Snapshot, size: (u32, u32)) -> (Window, mpsc::Receiver<Command>) {
    observe_with(snapshot, size, Default::default())
}

fn observe_with(
    mut snapshot: Snapshot,
    size: (u32, u32),
    platform: link::Platform,
) -> (Window, mpsc::Receiver<Command>) {
    snapshot.settings.tutorial_seen = true;
    let (snapshots, receiver) = tokio::sync::watch::channel(Arc::new(snapshot));
    let (client, mut commands) = Client::local(receiver);
    let (sent, received) = mpsc::channel();
    let rt = runtime();
    rt.spawn(async move {
        let _snapshots = snapshots;
        while commands
            .answer_next(|command| match command {
                Command::CancelAction { .. }
                | Command::InvokeSelectedPathAction { .. }
                | Command::InvokeSharedText { .. }
                | Command::InvokeStagedTextFileAction { .. }
                | Command::QueueFiles { .. }
                | Command::QueueText { .. }
                | Command::ClearStagedText { .. } => {
                    let reply = if matches!(
                        command,
                        Command::QueueFiles { .. } | Command::QueueText { .. }
                    ) {
                        Reply::Transfers(vec!["observed".into()])
                    } else {
                        Reply::Applied
                    };
                    sent.send(command).ok()?;
                    Some(Ok(reply))
                }
                _ => None,
            })
            .await
        {}
    });
    let mut session = Session::over(client, rt);
    Arc::get_mut(&mut session).unwrap().platform = platform;
    (connected(session, size), received)
}

fn next(rx: &mpsc::Receiver<Command>) -> Command {
    rx.recv_timeout(Duration::from_secs(5))
        .expect("the press reached the owner")
}

#[test]
fn a_file_is_classified_by_content_and_the_aligned_menu_closes_on_press_back_or_outside() {
    let dir = tempfile::tempdir().unwrap();
    let path = file(dir.path(), "holiday-photo.png", b"%PDF-1.7\n");
    let mut short = file_action("second", "A long full name", None);
    short.short_label = Some("Short caption".into());
    let long = "Upload the selected file to the destination the person chose in settings page";
    let mut snapshot = snapshot_with(vec![], vec![]);
    snapshot.plugins.push(extension(
        "upload",
        vec![
            file_action("first", "Documents only", Some(MediaClass::Document)),
            short,
            file_action("third", long, None),
            file_action("image", "Images only", Some(MediaClass::Image)),
        ],
    ));
    for size in SIZES {
        let (mut host, commands) = observe(snapshot.clone(), size);
        assert!(offer(&mut host, std::slice::from_ref(&path)));
        until(&mut host, "media inspection", |h| {
            h.app().send.class == Some(MediaClass::Document)
        });
        let anchor = target(&host, Act::Destinations);
        let (px, py) = point(&host, Act::Portal);
        assert!(!shows(&host, "Documents only"));
        press(&mut host, "upload");
        assert!(!shows(&host, "A long full name") && !shows(&host, "Images only"));
        if size == PHONE {
            let panel = host.find(Role::List, "upload").unwrap().bounds;
            assert_eq!(panel.y, anchor.y + anchor.h + 4.);
            let first = host.find(Role::Button, "Documents only").unwrap().bounds;
            assert_eq!(first.x, panel.x + 6.);
        }
        let mut bottom = anchor.y + anchor.h;
        let mut left = None;
        for name in ["Documents only", "Short caption", long] {
            let row = host.find(Role::Button, name).unwrap().bounds;
            assert!(
                row.y >= bottom
                    && row.x >= 0.
                    && row.x + row.w <= size.0 as f32
                    && row.y + row.h <= size.1 as f32
            );
            assert!(left.is_none_or(|x: f32| (row.x - x).abs() < 0.5));
            left = Some(row.x);
            bottom = row.y + row.h;
        }
        assert!(host.find(Role::Button, "TAP FOR").is_none());
        capture(&mut host, "send-destination", size);
        press(&mut host, "Short caption");
        assert!(
            matches!(next(&commands),Command::InvokeSelectedPathAction{action,path:selected,..} if action=="second" && selected==path)
        );
        assert!(!shows(&host, "Documents only") && shows(&host, "holiday-photo.png"));
        press(&mut host, "upload");
        host.click(px, py);
        host.frame();
        assert!(!shows(&host, "Documents only"));
        press(&mut host, "upload");
        host.key(Keystroke::new(KeyValue::Named(NamedKey::BrowserBack)));
        host.frame();
        assert!(host.find(Role::Button, "TAP FOR").is_some());
        assert!(commands.try_recv().is_err());
    }
}

#[test]
fn staged_text_is_a_file_or_an_explicitly_granted_peer_action_but_not_a_batch_of_files() {
    let mut snapshot = snapshot_with(
        vec![
            peer("Atlas", true),
            peer("No grant", true),
            peer("Offline", false),
        ],
        vec![],
    );
    let mut share = file_action("share", "Copy draft", None);
    share.needs_device = true;
    share.input = ActionInput::SharedText;
    let plugin = extension("send-text", vec![share]);
    for i in [0, 2] {
        snapshot.peers[i].grants.insert(
            plugin.id.clone(),
            Grants::new([Permission::new(
                peersus_api::HOST,
                peersus_app::runtime::PEERS_SEND_CAPABILITY,
            )
            .unwrap()])
            .unwrap(),
        );
    }
    let mut any = file_action("all", "Any file", None);
    any.accepts = Some(vec![]);
    snapshot.plugins.extend([
        plugin,
        extension(
            "files",
            vec![
                file_action("text", "Text file", Some(MediaClass::Text)),
                any,
                file_action("images", "Images only", Some(MediaClass::Image)),
            ],
        ),
    ]);
    snapshot.staged_text = Some(draft("Only on a press"));
    let dir = tempfile::tempdir().unwrap();
    let both = [
        file(dir.path(), "alpha.txt", b"one"),
        file(dir.path(), "beta.txt", b"two"),
    ];
    for size in SIZES {
        let (mut host, commands) = observe(snapshot.clone(), size);
        press(&mut host, "Destinations");
        assert!(
            shows(&host, "Copy draft · Atlas")
                && shows(&host, "Text file")
                && shows(&host, "Any file")
        );
        assert!(
            !shows(&host, "Copy draft · No grant")
                && !shows(&host, "Copy draft · Offline")
                && !shows(&host, "Images only")
        );
        press(&mut host, "Text file");
        assert!(
            matches!(next(&commands),Command::InvokeStagedTextFileAction{action,serial:7,..} if action=="text")
        );
        assert!(offer(&mut host, &both));
        until(&mut host, "shared text only", |h| {
            h.find(Role::Button, "send-text").is_some()
        });
        press(&mut host, "send-text");
        assert!(!shows(&host, "Text file") && !shows(&host, "Any file"));
        press(&mut host, "Copy draft · Atlas");
        assert!(
            matches!(next(&commands),Command::InvokeSharedText{action,selection:7,peer,..} if action=="share" && peer.0=="id-Atlas")
        );
        assert_eq!(host.app().send.files.paths.files(), both);
    }
}

#[test]
fn a_pressed_destination_cannot_invoke_a_replacement_peer_or_draft() {
    let mut snapshot = snapshot_with(vec![peer("First", true), peer("Other", true)], vec![]);
    let mut share = file_action("share", "Copy", None);
    share.needs_device = true;
    share.input = ActionInput::SharedText;
    let plugin = extension("examples", vec![share]);
    let permission = Permission::new(
        peersus_api::HOST,
        peersus_app::runtime::PEERS_SEND_CAPABILITY,
    )
    .unwrap();
    for peer in &mut snapshot.peers {
        peer.grants.insert(
            plugin.id.clone(),
            Grants::new([permission.clone()]).unwrap(),
        );
    }
    snapshot.plugins.push(plugin);
    snapshot.staged_text = Some(draft("First draft"));
    let (mut host, commands) = observe(snapshot.clone(), DESK);
    press(&mut host, "examples");
    let first = host.find(Role::Button, "Copy · First").unwrap().bounds;
    let (x, y) = (first.x + 10., first.y + 10.);
    let finger = Pointer::Touch(1);
    host.press(finger, x, y);
    snapshot.peers[0].online = false;
    update(&mut host, &snapshot);
    let other = host.find(Role::Button, "Copy · Other").unwrap();
    let before = other.target.unwrap();
    assert_eq!(other.bounds.y, first.y);
    host.release(finger, x, y);
    host.frame();
    assert!(host.find(Role::Button, "Copy · Other").is_some());
    snapshot.staged_text = Some(StagedText {
        serial: 8,
        ..draft("Next draft")
    });
    update(&mut host, &snapshot);
    press(&mut host, "examples");
    assert!(!host.app_mut().event(before, Event::Press));
    press(&mut host, "Copy · Other");
    assert!(
        matches!(next(&commands), Command::InvokeSharedText { selection: 8, peer, .. } if peer.0 == "id-Other")
    );
}

fn status(id: &str, state: ActionState, progress: Option<(u64, u64)>) -> ActionStatus {
    ActionStatus {
        plugin: PluginId::new("examples").unwrap(),
        action: id.into(),
        peer: None,
        state,
        progress,
    }
}

#[test]
fn a_cancel_press_tracks_progress_but_never_turns_into_an_invocation() {
    let mut snapshot = snapshot_with(vec![], vec![]);
    snapshot.staged_text = Some(draft("Text"));
    snapshot.plugins.push(extension(
        "examples",
        vec![file_action("one", "First", None)],
    ));
    let (mut host, commands) = observe(snapshot.clone(), DESK);
    press(&mut host, "examples");
    let finger = Pointer::Touch(2);
    for finished in [true, false] {
        snapshot.actions = vec![status("one", ActionState::Running, Some((10, 100)))];
        update(&mut host, &snapshot);
        let row = host
            .find(Role::Button, "First · 10% · Cancel")
            .unwrap()
            .bounds;
        let (x, y) = (row.x + 10., row.y + 10.);
        host.press(finger, x, y);
        snapshot.actions[0] = if finished {
            status("one", ActionState::Done, None)
        } else {
            status("one", ActionState::Running, Some((20, 100)))
        };
        update(&mut host, &snapshot);
        host.release(finger, x, y);
        host.frame();
        if finished {
            assert!(host.find(Role::Button, "First · Completed").is_some());
        }
    }
    assert!(matches!(next(&commands), Command::CancelAction { action, .. } if action == "one"));
}

#[test]
fn parallel_external_actions_remain_cancellable_without_a_selection() {
    let mut snapshot = snapshot_with(vec![], vec![]);
    snapshot.plugins.push(extension(
        "examples",
        vec![
            file_action("one", "First", None),
            file_action("two", "Second", None),
            file_action("three", "Third", None),
        ],
    ));
    snapshot.actions = vec![
        status("one", ActionState::Running, Some((28, 100))),
        status("two", ActionState::Running, Some((74, 100))),
    ];
    for size in SIZES {
        let (mut host, commands) = observe(snapshot.clone(), size);
        assert!(shows(&host, "First · 28% · Cancel") && shows(&host, "Second · 74% · Cancel"));
        assert!(shows(&host, "CHOOSE FILES") && !shows(&host, "Third"));
        capture(&mut host, "send-parallel", size);
        press(&mut host, "examples");
        let r = host
            .scene()
            .described()
            .iter()
            .find(|r| host.scene().name(r) == "Third")
            .unwrap();
        assert!(r.blocked);
        host.click(r.bounds.x + 10., r.bounds.y + 10.);
        host.frame();
        assert!(shows(&host, "Third") && commands.try_recv().is_err());
        press(&mut host, "First · 28% · Cancel");
        assert!(
            matches!(next(&commands),Command::CancelAction{action,peer:None,..} if action=="one")
        );
        assert!(shows(&host, "Second · 74% · Cancel") && !shows(&host, "Third"));
    }
}

#[test]
fn action_updates_replace_only_their_own_status_and_use_the_owner_byte_count() {
    let mut snapshot = snapshot_with(vec![], vec![]);
    snapshot.staged_text = Some(draft("Text"));
    snapshot.plugins.push(extension(
        "examples",
        vec![
            file_action("one", "First", None),
            file_action("two", "Second", None),
        ],
    ));
    for size in SIZES {
        let other = status("two", ActionState::Done, None);
        snapshot.actions = vec![status("one", ActionState::Cancelled, None), other.clone()];
        let mut host = open(&snapshot, size);
        press(&mut host, "examples");
        let cancelled = "First · Cancelled. Check any external result before retrying.";
        assert!(host.find(Role::Button, cancelled).is_some());
        for (next, label) in [
            (
                Some(status("one", ActionState::Running, None)),
                "First · Working… · Cancel",
            ),
            (
                Some(status("one", ActionState::Running, Some((67, 134)))),
                "First · 50% · Cancel",
            ),
            (
                Some(status("one", ActionState::Running, Some((134, 134)))),
                "First · Finishing… · Cancel",
            ),
            (
                Some(status("one", ActionState::Done, None)),
                "First · Completed",
            ),
            (None, "First"),
        ] {
            snapshot.actions = next.into_iter().chain([other.clone()]).collect();
            update(&mut host, &snapshot);
            assert!(host.find(Role::Button, label).is_some());
            assert!(host.find(Role::Button, cancelled).is_none());
            assert!(host.find(Role::Button, "Second · Completed").is_some());
        }
    }
}

#[test]
fn typing_filters_long_menus_and_destructive_actions_require_the_same_choice_twice() {
    let mut choices = (0..24)
        .map(|i| file_action(&format!("item{i}"), &format!("Item {i}"), None))
        .collect::<Vec<_>>();
    choices[6].destructive = true;
    let mut snapshot = snapshot_with(vec![], vec![]);
    snapshot.staged_text = Some(draft("A draft"));
    snapshot.plugins.push(extension("examples", choices));
    for size in SIZES {
        let (mut host, commands) = observe(snapshot.clone(), size);
        let nav = host.find(Role::Tab, "SEND").unwrap().bounds;
        press(&mut host, "examples");
        if size == PHONE {
            let panel = host.find(Role::List, "examples").unwrap().bounds;
            assert!(panel.y >= view::HEADER_TAB && panel.y + panel.h <= nav.y);
            let x = panel.x + panel.w / 2.;
            let y = if panel.y < view::HEADER_TAB + 1. {
                panel.y - 2.
            } else {
                nav.y + 2.
            };
            assert_eq!(host.scene().target(x, y), Some(Action::Send(Act::Dismiss)));
            host.press(Pointer::Touch(1), x, y);
            host.release(Pointer::Touch(1), x, y);
            host.frame();
            assert!(host.find(Role::List, "examples").is_none());
            assert!(commands.try_recv().is_err());
            press(&mut host, "examples");
        }
        let menu = Action::Send(Act::MenuScroll);
        let (lane, _, _) = crate::native::tests::bar(&host, menu);
        host.wheel(lane.x + 10., lane.y + 10., Scroll::End);
        host.frame();
        let (_, value, limit) = crate::native::tests::bar(&host, menu);
        assert_eq!(value, limit);
        assert!(crate::native::tests::thumb(&host, lane).is_some());
        assert!(host.find(Role::Button, "Item 23").is_some());
        capture(&mut host, "scroll-destinations", size);
        assert!(host.click_on(Role::TextField, "Search"));
        host.frame();
        // A popup can shrink to just its search field. Keep it editable.
        host.type_text("x");
        host.frame();
        assert!(host.find(Role::TextField, "Search").is_some());
        assert!(host.find(Role::Button, "Item 0").is_none());
        host.key(Keystroke::new(KeyValue::Named(NamedKey::Backspace)));
        host.frame();
        host.type_text("iTEM 6");
        host.frame();
        assert!(host.find(Role::Button, "Item 5").is_none());
        press(&mut host, "Item 6");
        assert!(commands.try_recv().is_err());
        capture(&mut host, "send-confirm", size);
        press(&mut host, "Confirm Item 6");
        assert!(
            matches!(next(&commands),Command::InvokeStagedTextFileAction{serial:7,action,..} if action=="item6")
        );
        press(&mut host, "examples");
        assert!(host.find(Role::Button, "Item 0").is_some());
        host.key(Keystroke::new(KeyValue::Named(NamedKey::Escape)));
        host.frame();
        assert!(host.find(Role::TextField, "Search").is_none());
    }
}

#[test]
fn explicitly_selected_recipients_get_each_item_once_in_selection_order() {
    let mut snapshot = snapshot_with(vec![peer("Atlas", true), peer("Mica", true)], vec![]);
    snapshot.settings.send_instantly = true;
    snapshot.staged_text = Some(draft("message"));
    let (mut host, commands) = observe(snapshot, DESK);
    let dir = tempfile::tempdir().unwrap();
    let path = file(dir.path(), "paper.txt", b"paper");
    assert!(offer(&mut host, std::slice::from_ref(&path)));
    until(&mut host, "prepared file", |h| shows(h, "paper.txt"));
    page_end(&mut host);
    press(&mut host, "Mica");
    press(&mut host, "Atlas");
    host.app_mut()
        .event(Action::Send(Act::Scroll), Event::Scroll(Scroll::Home));
    host.frame();
    invoke(&mut host);
    assert!(matches!(
        next(&commands),
        Command::ClearStagedText { serial: 7 }
    ));
    for name in ["id-Mica", "id-Atlas"] {
        assert!(
            matches!(next(&commands),Command::QueueText{destination:FileDestination::Peer{peer},text} if peer.0==name && text.as_str()=="message")
        );
        assert!(
            matches!(next(&commands),Command::QueueFiles{destination:FileDestination::Peer{peer},paths} if peer.0==name && paths==[path.clone()])
        );
    }
    assert!(commands.try_recv().is_err());
}

#[test]
fn strangers_near_before_the_selection_are_not_a_destination() {
    use peersus_core::nearby::Stranger;
    let mut snapshot = snapshot_with(vec![], vec![]);
    let stranger = Stranger {
        id: PeerId("guest".into()),
        name: "Guest".into(),
        near: true,
        receives: true,
    };
    snapshot.nearby.strangers.push(stranger.clone());
    snapshot.settings.nearby_send = true;
    let (mut host, commands) = observe(snapshot.clone(), DESK);
    let dir = tempfile::tempdir().unwrap();
    let path = file(dir.path(), "paper.txt", b"paper");
    assert!(offer(&mut host, &[path]));
    until(&mut host, "prepared file", |h| shows(h, "paper.txt"));
    assert!(commands.try_recv().is_err());
    snapshot.nearby.strangers.clear();
    update(&mut host, &snapshot);
    snapshot.nearby.strangers.push(stranger);
    update(&mut host, &snapshot);
    assert!(
        matches!(next(&commands),Command::QueueFiles{destination:FileDestination::Nearby{peer},..} if peer.0=="guest")
    );
    assert!(shows(&host, "Offered to the device that was brought near."));
    host.frame();
    assert!(commands.try_recv().is_err());
}

#[test]
fn a_held_file_is_inspected_by_number_and_sent_through_the_platform_not_as_a_path() {
    let mut snapshot = snapshot_with(vec![], vec![]);
    snapshot.plugins.push(extension(
        "files",
        vec![
            file_action("doc", "Process document", Some(MediaClass::Document)),
            file_action("png", "Process image", Some(MediaClass::Image)),
        ],
    ));
    let dir = tempfile::tempdir().unwrap();
    let path = file(dir.path(), "actual", b"%PDF-1.6\n");
    let held = peersus_net::held::Held::default();
    let picked = peersus_net::picked::Picked::new(held.clone());
    let (report, seen) = mpsc::channel();
    let platform = link::Platform {
        file_picker: Some(link::FilePicker {
            picked: picked.clone(),
            open: Arc::new(move |_| {
                picked.file(
                    std::fs::File::open(&path).unwrap(),
                    "apparent.png".to_owned(),
                );
                picked.finished();
            }),
        }),
        selected_action: Some(link::SelectedAction(Arc::new(
            move |plugin, action, path, held| {
                report.send((plugin, action, path, held)).unwrap();
            },
        ))),
        ..Default::default()
    };
    let (mut host, commands) = observe_with(snapshot, PHONE, platform);
    invoke(&mut host);
    until(&mut host, "held file inspected", |h| {
        h.find(Role::Button, "files").is_some()
    });
    let selected = host.app().send.files.single_held().unwrap().clone();
    press(&mut host, "files");
    assert!(!shows(&host, "Process image"));
    press(&mut host, "Process document");
    let (plugin, action, path, number) = seen.recv_timeout(Duration::from_secs(2)).unwrap();
    assert_eq!(plugin.as_str(), "files");
    assert_eq!(action, "doc");
    assert_eq!(number, Some(selected));
    assert!(path.is_none() && commands.try_recv().is_err());
    assert_eq!(
        held.len(),
        1,
        "an extension action must not consume the transfer selection"
    );
    press(&mut host, "Remove");
    assert_eq!(held.len(), 0);
}

#[test]
fn a_single_running_action_shows_live_progress_and_the_whole_button_cancels() {
    let mut snapshot = snapshot_with(vec![], vec![]);
    snapshot.plugins.push(extension(
        "examples",
        vec![file_action("one", "First", None)],
    ));
    snapshot.actions = vec![status("one", ActionState::Running, Some((4200, 10000)))];
    for size in SIZES {
        let (mut host, commands) = observe(snapshot.clone(), size);
        host.advance(Duration::from_secs(1));
        host.frame();
        assert!(host.find(Role::Button, "examples").is_none());
        let cancel = host.find(Role::Button, "42% · Cancel").unwrap();
        capture(&mut host, "send-action", size);
        host.click(cancel.bounds.x + 8., cancel.bounds.y + cancel.bounds.h / 2.);
        host.frame();
        assert!(
            matches!(next(&commands),Command::CancelAction{action,peer:None,..} if action=="one")
        );
    }
}
