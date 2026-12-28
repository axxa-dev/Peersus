use super::*;
use crate::{
    native::{
        App,
        tests::{casters, darker, named, rgb, shot, shot_at, window},
    },
    view::{
        Phase,
        tests::{peer, snapshot_with},
    },
};
use peersus_core::{
    model::{FileDestination, PairingPrompt, Snapshot},
    nearby::{Takes, Trouble},
    plugins::{PluginId, StatusId, StatusInfo, StatusKey, StatusLabel},
};
use std::{
    sync::{Arc, mpsc},
    time::Duration,
};
use xen::{Headless, KeyValue, Keystroke, NamedKey, Primitive, Render, Scroll};

const DESK: (u32, u32) = (1200, 780);
const PHONE: (u32, u32) = (420, 900);

pub(in crate::native) fn capture(host: &mut Headless<App>, name: &str, size: (u32, u32)) {
    if size == DESK {
        shot(host, name);
    } else {
        shot_at(host, &format!("{name}-phone"), size);
    }
}

fn open(view: View, size: (u32, u32)) -> Headless<App> {
    let mut host = Headless::new(App::showing(view), size.0, size.1);
    host.frame();
    assert!(host.click_on(Role::Tab, "PEERS"));
    host.frame();
    host.advance(Duration::from_secs(2));
    host.frame();
    host
}

fn words(host: &Headless<App>) -> Vec<&str> {
    let scene = host.scene();
    scene
        .primitives
        .iter()
        .filter_map(|primitive| match primitive {
            Primitive::Text { range, .. } => scene.text.get(range.clone()),
            _ => None,
        })
        .collect()
}

fn shows(host: &Headless<App>, text: &str) -> bool {
    words(host).join(" ").replace('\n', " ").contains(text)
}

fn press(host: &mut Headless<App>, name: &str) {
    assert!(host.click_on(Role::Button, name), "missing button {name}");
    host.frame();
}

#[test]
fn paired_cards_keep_presence_before_each_status_and_gate_send_on_reachability() {
    let mut desktop = peer("Studio laptop", true);
    desktop.statuses = ["In a meeting", "Muted"]
        .into_iter()
        .enumerate()
        .map(|(index, text)| StatusInfo {
            key: StatusKey {
                plugin: PluginId::new("fixture").unwrap(),
                id: StatusId::new(format!("status-{index}")).unwrap(),
            },
            label: StatusLabel::new(text).unwrap(),
        })
        .collect();
    let mut sleeping = peer("Asleep", true);
    sleeping.sleeping = true;
    let mut snapshot = snapshot_with(vec![desktop, sleeping, peer("Offline", false)], vec![]);
    snapshot.settings.nearby_send = true;
    for (size, label) in [(DESK, "peers-list"), (PHONE, "peers-list-phone")] {
        let mut host = open(View::of(&snapshot), size);
        assert!(
            words(&host)
                .windows(4)
                .any(|line| line == ["Studio laptop", "ONLINE", "In a meeting", "Muted"])
        );
        shot_at(&mut host, label, size);
        if size == DESK {
            assert!(shows(&host, "SLEEPING") && shows(&host, "OFFLINE"));
            let send: Vec<_> = host
                .scene()
                .described()
                .iter()
                .filter(|region| host.scene().name(region) == "Send")
                .map(|region| (region.target, region.blocked))
                .collect();
            assert_eq!(
                send,
                [
                    (Some(target(Act::Send(identity("id-Studio laptop")))), false),
                    (Some(target(Act::Send(identity("id-Asleep")))), false),
                    (Some(target(Act::Send(identity("id-Offline")))), true)
                ]
            );
            press(&mut host, "Send");
            assert!(shows(&host, link::READ_ONLY));
            assert!(host.app().view.as_ref().unwrap().approvals.is_empty());
            press(&mut host, "Forget");
            assert!(
                shows(&host, "Offline"),
                "owner refusal must not remove a peer"
            );
        }
    }
}

#[test]
fn connecting_rejects_non_codes_locally_and_does_not_replace_an_invalid_entry() {
    for size in [DESK, PHONE] {
        let mut host = open(View::of(&snapshot_with(vec![], vec![])), size);
        assert!(shows(&host, "No paired peers yet."));
        press(&mut host, "Connect");
        assert!(host.click_on(Role::TextField, "Paste the code"));
        host.type_text("not an invitation");
        host.frame();
        press(&mut host, "Join");
        assert!(shows(&host, "That is not a code from another device."));
        assert_eq!(
            host.app().peers.pair.editor.as_ref().unwrap().text(),
            "not an invitation"
        );
        capture(&mut host, "peers-connect-error", size);
        press(&mut host, "Connect");
        assert!(host.find(Role::TextField, "Paste the code").is_none());
        press(&mut host, "Connect");
        assert!(host.click_on(Role::TextField, "Paste the code"));
        host.type_text(" PEERSUS:1:FADE ");
        host.key(Keystroke::new(KeyValue::Named(NamedKey::Enter)));
        host.frame();
        assert_eq!(host.app().peers.pair.editor.as_ref().unwrap().text(), "");
        assert!(shows(&host, link::READ_ONLY));
        press(&mut host, "Add device");
        assert!(host.find(Role::TextField, "Paste the code").is_none());
        assert!(shows(&host, link::READ_ONLY));
    }
}

#[test]
fn a_code_is_readable_without_being_an_accessibility_name_and_expires_without_regeneration() {
    for (size, label) in [
        (DESK, "peers-invitation"),
        (PHONE, "peers-invitation-phone"),
    ] {
        let mut snapshot = snapshot_with(vec![], vec![]);
        snapshot.settings.reduced_motion = true;
        let mut host = open(View::of(&snapshot), size);
        assert!(xen::clipboard::write("previous selection"));
        press(&mut host, "Add device");
        let code = format!("peersus:1:{}", "ab13".repeat(32));
        let made = host.scene().now();
        host.app_mut().peers.pair.invitation = Request::Ready((code.clone(), made));
        host.frame();
        let image = host.find(Role::Image, "Invitation code").expect("QR image");
        assert!(
            host.scene()
                .described()
                .iter()
                .all(|region| !host.scene().name(region).contains(&code))
        );
        assert!(image.bounds.w <= size.0 as f32 && (image.bounds.h - image.bounds.w).abs() < 1.);
        if size == PHONE {
            assert!((image.bounds.w - crate::qr::PORTAL_DISC).abs() < 0.1);
            assert!((image.bounds.x * 2. + image.bounds.w - size.0 as f32).abs() < 0.1);
        }
        let pixels = host.pixels();
        let luma = pixels
            .iter()
            .map(|word| (word >> 8) as u8)
            .collect::<Vec<_>>();
        assert!(
            crate::qr::invitation_in_frame(&luma, size.0 as usize, size.1 as usize).as_deref()
                == Some(&code)
        );
        shot_at(&mut host, label, size);
        press(&mut host, "Add device");
        assert!(matches!(
            host.app().peers.pair.invitation,
            Request::Ready(_)
        ));
        assert!(xen::clipboard::read().as_deref() == Some("previous selection"));
        host.wheel(220., 410., Scroll::End);
        host.frame();
        press(&mut host, "Copy");
        assert!(xen::clipboard::read().as_deref() == Some(code.as_str()));
        assert!(shows(&host, "Text copied."));
        host.wheel(220., 410., Scroll::Home);
        host.frame();
        host.advance(Duration::from_secs(view::CODE_LIFE_SECONDS));
        assert!(host.needs_frame());
        host.frame();
        assert!(host.find(Role::Image, "Invitation code").is_none());
        assert!(matches!(host.app().peers.pair.invitation, Request::Idle));
        press(&mut host, "Add device");
        assert!(matches!(
            host.app().peers.pair.invitation,
            Request::Failed(_)
        ));
    }
}

#[test]
fn nearby_is_opt_in_and_only_devices_inviting_pairing_are_offered() {
    let mut snapshot = snapshot_with(vec![peer("Desk", true)], vec![]);
    snapshot.settings.nearby_send = false;
    if cfg!(any(target_os = "linux", target_os = "android")) {
        let mut host = open(View::of(&snapshot), DESK);
        press(&mut host, "Turn on devices nearby");
        assert!(!host.app().view.as_ref().unwrap().settings.nearby_send);
    }
    snapshot.settings.nearby_send = true;
    snapshot.nearby.strangers = [("Pairing tablet", false), ("Receiver", true)]
        .into_iter()
        .map(|(name, receives)| Stranger {
            name: name.into(),
            id: PeerId(name.into()),
            receives,
            near: true,
        })
        .collect();
    for (size, label) in [(DESK, "peers-nearby"), (PHONE, "peers-nearby-phone")] {
        let mut host = open(View::of(&snapshot), size);
        assert!(shows(&host, "Pairing tablet") && !shows(&host, "Receiver"));
        assert_eq!(host.app().peers.lease, Seek::On(Some(Takes::Pairing)));
        press(&mut host, "Pair");
        assert!(shows(&host, link::READ_ONLY));
        shot_at(&mut host, label, size);
        let state = &mut host.app_mut().peers;
        state.page(Page::Receive);
        assert_eq!(state.lease, Seek::On(Some(Takes::Files)));
        state.page(Page::Send);
        assert_eq!(state.lease, Seek::On(None));
    }
    snapshot.nearby.strangers.clear();
    snapshot.nearby.trouble = Some(Trouble::Off);
    let host = open(View::of(&snapshot), DESK);
    assert!(shows(&host, "Bluetooth is off."));
    assert!(!shows(&host, "No device nearby yet"));
    assert!(host.find(Role::Button, "Pair").is_none());
}

#[test]
fn the_approval_stack_scrollbar_leaves_the_peers_page_in_place() {
    let mut snapshot = snapshot_with(Vec::new(), Vec::new());
    snapshot.pairing = (0..12)
        .map(|i| PairingPrompt {
            id: format!("request-{i}"),
            name: format!("Tablet {i}"),
            options: [81, 23, 54],
            selected: false,
            remaining_seconds: 42,
        })
        .collect();
    for size in [DESK, PHONE] {
        let mut host = open(View::of(&snapshot), size);
        let content = target(Act::Approvals);
        let (lane, _, _) = crate::native::tests::bar(&host, content);
        let page = host.app().scroll.offset();
        host.wheel(lane.x + 10., lane.y + 20., Scroll::End);
        host.frame();
        let (_, value, limit) = crate::native::tests::bar(&host, content);
        assert_eq!(value, limit);
        assert!(crate::native::tests::thumb(&host, lane).is_some());
        assert_eq!(host.app().scroll.offset(), page);
    }
}

#[test]
fn approval_preserves_the_owners_rotation_and_sends_the_number_not_its_place() {
    let devices = (1..=5).map(|i| peer(&format!("Desk {i}"), true)).collect();
    let mut snapshot = snapshot_with(devices, vec![]);
    snapshot.settings.theme = peersus_core::config::Theme::Light;
    snapshot.pairing.push(PairingPrompt {
        id: "challenge".into(),
        name: "Hall tablet".into(),
        options: [81, 23, 54],
        selected: false,
        remaining_seconds: 42,
    });
    for (size, label) in [(DESK, "peers-approve"), (PHONE, "peers-approve-phone")] {
        let mut host = open(View::of(&snapshot), size);
        let buttons = named(&host, Role::Button);
        assert!(
            buttons
                .windows(4)
                .any(|row| row == ["81", "23", "54", "Refuse"])
        );
        assert!(shows(&host, "PICK THE SAME NUMBER ON BOTH DEVICES"));
        let action = host.find(Role::Button, "23").unwrap().target;
        let question = pairing::key(&host.app().view.as_ref().unwrap().approvals[0]);
        assert_eq!(action, Some(target(Act::Answer(question, Some(23)))));
        press(&mut host, "23");
        let view = host.app().view.as_ref().unwrap();
        assert!(
            matches!(pairing::answer(view, question, Some(23)),Some(Command::ChoosePairing{request,number:23}) if request == "challenge")
        );
        assert!(
            matches!(pairing::answer(view, question, None),Some(Command::RejectPairing{request}) if request == "challenge")
        );
        assert!(pairing::answer(view, question, Some(1)).is_none());
        let mut next = view.clone();
        next.approvals[0].request = "different-challenge".into();
        assert!(pairing::answer(&next, question, Some(23)).is_none());
        shot_at(&mut host, label, size);
        let approval = host
            .find(Role::Group, "Hall tablet wants to pair")
            .unwrap()
            .bounds;
        assert_eq!(casters(&host, 16.), [approval], "only the approval floats");
        let x = approval.x + approval.w / 2.;
        let y = approval.y + approval.h;
        darker(
            rgb(&mut host, size, x, y + 2.),
            rgb(&mut host, size, x, y + 21.),
        );
        let add = host.find(Role::Button, "Add device").unwrap().bounds;
        assert!(approval.y + approval.h <= add.y || add.x + add.w <= approval.x);
        if size == PHONE {
            // The page starts below the prompt but moves under it. The prompt
            // stays fixed and intercepts the controls passing behind it.
            let by = add.y - approval.y - 20.;
            assert!(host.app().scroll.limit() >= by);
            host.wheel(180., 550., Scroll::Pixels(by));
            host.frame();
            let covered = host.find(Role::Button, "Add device").unwrap();
            assert!((covered.bounds.y - approval.y - 20.).abs() < 0.1);
            assert_ne!(
                host.scene()
                    .target(covered.bounds.x + 10., covered.bounds.y + 10.),
                covered.target
            );
            assert_eq!(
                host.find(Role::Group, "Hall tablet wants to pair")
                    .unwrap()
                    .bounds,
                approval
            );
            host.wheel(180., 550., Scroll::Home);
            host.frame();
        }
        host.app_mut().view.as_mut().unwrap().approvals[0].answered = true;
        host.frame();
        assert!(shows(&host, "ANSWERED, WAITING FOR THE OTHER DEVICE"));
        capture(&mut host, "peers-answered", size);
        assert!(
            host.find(Role::Button, "23").is_none() && host.find(Role::Button, "Refuse").is_none()
        );
        assert!(pairing::answer(host.app().view.as_ref().unwrap(), question, Some(23)).is_none());
        assert!(host.click_on(Role::Tab, "TRANSFERS"));
        host.frame();
        assert!(shows(&host, "Hall tablet wants to pair"));
    }
}

#[test]
fn address_edits_survive_collapsing_and_an_owner_refusal_never_fakes_a_save() {
    let peer = peer("Phone", true);
    let id = peer.id.clone();
    let mut snapshot = snapshot_with(vec![peer], vec![]);
    snapshot.settings.nearby_send = true;
    snapshot
        .typed_addresses
        .insert(id.clone(), "old.invalid".into());
    snapshot.link_tests.insert(id.clone(), LinkTest::Trying);
    for (size, label) in [(DESK, "peers-address"), (PHONE, "peers-address-phone")] {
        let mut host = open(View::of(&snapshot), size);
        let words = view::address_words_in(i18n::Language::ENGLISH);
        assert!(!host.click_on(Role::Button, "Test connection"));
        press(&mut host, &words.title);
        assert!(host.click_on(Role::TextField, &words.placeholder));
        host.type_text("-new");
        host.frame();
        assert_eq!(
            host.app().peers.panels[&id.0].editor.borrow().text(),
            "old.invalid-new"
        );
        press(&mut host, &words.title);
        assert!(host.app_mut().peers.editor().is_none());
        press(&mut host, &words.title);
        host.app_mut()
            .event(Action::PageScroll, Event::Scroll(Scroll::End));
        host.frame();
        assert!(shows(&host, "old.invalid-new"));
        press(&mut host, &words.save);
        assert!(shows(&host, link::READ_ONLY));
        assert_eq!(
            host.app().view.as_ref().unwrap().devices[0]
                .typed_address
                .as_deref(),
            Some("old.invalid")
        );
        shot_at(&mut host, label, size);
        press(&mut host, &words.clear);
        assert_eq!(host.app().peers.panels[&id.0].editor.borrow().text(), "");
        host.app_mut().view.as_mut().unwrap().devices[0].link_test = Some(LinkTest::Unreachable);
        host.frame();
        host.app_mut()
            .event(Action::PageScroll, Event::Scroll(Scroll::End));
        host.frame();
        assert!(host.find(Role::Button, "Close").is_some());
    }
}

#[test]
fn peer_history_is_bounded_and_an_unpaired_sender_gets_no_trusted_actions() {
    let mut view = View::of(&snapshot_with(vec![peer("Desk", true)], vec![]));
    view.settings.nearby_send = true;
    for index in 0..8 {
        let mut item = view::sample_offer(1).offer;
        item.id = index.to_string();
        item.name = format!("photo-{index}.png");
        item.phase = Phase::Done;
        item.from = None;
        if index != 7 {
            item.peer.clone_from(&view.devices[0].id);
        }
        view.transfers.push(item);
    }
    for size in [DESK, PHONE] {
        let mut host = open(view.clone(), size);
        host.app_mut()
            .event(Action::PageScroll, Event::Scroll(Scroll::End));
        host.frame();
        assert!(
            shows(&host, "photo-6.png") && !shows(&host, "photo-0.png") && shows(&host, "+ 2 more")
        );
        assert!(
            shows(&host, "MET BY CODE")
                && shows(&host, "Another device")
                && shows(&host, "NOT PAIRED")
        );
        assert!(shows(&host, "photo-7.png"));
        assert_eq!(
            named(&host, Role::Button)
                .iter()
                .filter(|name| *name == "Forget")
                .count(),
            1
        );
        capture(&mut host, "peers-history", size);
    }
}
#[test]
fn peer_history_follows_language_pairing_and_clearing() {
    let mut view = View::of(&snapshot_with(vec![], vec![]));
    view.settings.nearby_send = true;
    let mut item = view::sample_offer(1).offer;
    item.peer = "id-Desk".into();
    item.name = "photo.png".into();
    item.phase = Phase::Done;
    view.transfers.push(item);
    let mut host = open(view, DESK);
    assert!(shows(&host, "MET BY CODE") && shows(&host, "Received · photo.png"));
    host.app_mut().view.as_mut().unwrap().languages = crate::native::tests::translated();
    host.frame();
    assert!(shows(&host, "Primit · photo.png"));
    let paired = View::of(&snapshot_with(vec![peer("Desk", true)], vec![]));
    host.app_mut().view.as_mut().unwrap().devices = paired.devices;
    host.app_mut().follow_pictures();
    host.frame();
    assert!(!shows(&host, "MET BY CODE") && shows(&host, "Primit · photo.png"));
    host.app_mut().view.as_mut().unwrap().transfers.clear();
    host.app_mut().follow_pictures();
    host.frame();
    assert!(!shows(&host, "photo.png") && !shows(&host, "HISTORY"));
}

#[test]
fn a_late_invitation_cannot_replace_a_new_request_or_reopen_a_closed_page() {
    let mut host = open(View::of(&snapshot_with(vec![], vec![])), DESK);
    let mut page = Page::Peers;
    let mut window = None;
    let mut cx = Cx {
        view: None,
        link: None,
        page: &mut page,
        window: &mut window,
        redraw: None,
    };
    let state = &mut host.app_mut().peers;
    state.platform(&link::Platform::default());
    let late = state.pair.invitation.callback(&cx);
    state.pair.mode = view::PairMode::Showing;
    press(&mut host, "Add device");
    assert!(matches!(
        host.app().peers.pair.invitation,
        Request::Waiting(_)
    ));
    press(&mut host, "Connect");
    let current = host.app_mut().peers.pair.invitation.callback(&cx);
    late(Err("stale".into()));
    assert!(!host.app_mut().peers.settled(&mut cx));
    current(Err("current".into()));
    assert!(host.app_mut().peers.settled(&mut cx));
    host.frame();
    assert!(shows(&host, "current") && !shows(&host, "stale"));
    let late = host.app_mut().peers.pair.invitation.callback(&cx);
    host.app_mut().peers.page(Page::Send);
    late(Err("too late".into()));
    assert!(!host.app_mut().peers.settled(&mut cx));
    assert!(matches!(host.app().peers.pair.invitation, Request::Idle));
}

/// An in-process endpoint with no transport, real owner, native picker or system clipboard.
/// The test checks the commands emitted by the window, not a reconstruction of its handlers.
pub(in crate::native) struct Inbox {
    calls: mpsc::Receiver<Command>,
    snapshots: tokio::sync::watch::Sender<Arc<Snapshot>>,
}

impl Inbox {
    #[track_caller]
    pub(in crate::native) fn next(&self) -> Command {
        self.calls
            .recv_timeout(Duration::from_secs(3))
            .expect("the window sent a command")
    }

    /// The owner publishes a new reading, as it does when anything changes.
    pub(in crate::native) fn change(&self, change: impl FnOnce(&mut Snapshot)) {
        self.snapshots
            .send_modify(|current| change(Arc::make_mut(current)));
    }
}

pub(in crate::native) fn local(
    mut snapshot: Snapshot,
    page: Page,
    platform: link::Platform,
) -> (Headless<App>, Inbox) {
    use peersus_app::runtime::{Client, Reply};
    snapshot.settings.tutorial_seen = true;
    snapshot.settings.device_name = "Window".into();
    snapshot.settings.reduced_motion = true;
    let (snapshots, rx) = tokio::sync::watch::channel(Arc::new(snapshot));
    let (client, mut commands) = Client::local(rx);
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap();
    let (tx, calls) = mpsc::channel();
    runtime.spawn(async move {
        while commands
            .answer_next(|command| {
                let reply = match &command {
                    Command::CreateInvitation {} => {
                        Ok(Reply::Invitation("peersus:1:feed".to_owned()))
                    }
                    Command::QueueHeld { .. } => Err("File refused"),
                    Command::SetAddress {
                        address: Some(address),
                        ..
                    } if address == "bad.invalid" => Err("Invalid address"),
                    Command::SeekNearby { .. }
                    | Command::PageEvent {
                        event: peersus_api::elements::Event::Back { .. },
                        ..
                    }
                    | Command::ChoosePairing { .. }
                    | Command::RejectPairing { .. }
                    | Command::PairNearby { .. }
                    | Command::JoinInvitation { .. }
                    | Command::SetAddress { .. }
                    | Command::TestLink { .. }
                    | Command::ForgetPeer { .. }
                    | Command::ClearHistory {}
                    | Command::PauseTransfer { .. }
                    | Command::ResumeTransfer { .. }
                    | Command::CancelTransfer { .. }
                    | Command::ShowTransferFolder { .. }
                    | Command::OpenReceivedFile { .. }
                    | Command::AcceptTextTransfer { .. } => Ok(Reply::Applied),
                    _ => return None,
                };
                let _ = tx.send(command);
                Some(reply)
            })
            .await
        {}
    });
    let mut session = link::Session::over(client, runtime);
    let owner = Arc::get_mut(&mut session).unwrap();
    owner.platform = platform;
    owner.start = Some((page, view::SettingsTab::default()));
    let mut host = Headless::new(App::new(session).unwrap(), DESK.0, DESK.1);
    host.frame();
    (host, Inbox { calls, snapshots })
}

#[test]
fn a_choice_and_refusal_reach_the_right_owner_request_even_outside_peers() {
    let mut snapshot = snapshot_with(vec![], vec![]);
    snapshot.settings.nearby_send = false;
    snapshot.pairing.push(PairingPrompt {
        id: "dialog".into(),
        name: "Other device".into(),
        options: [45, 67, 12],
        selected: false,
        remaining_seconds: 83,
    });
    let (mut host, owner) = local(snapshot, Page::Transfers, Default::default());
    press(&mut host, "12");
    assert!(matches!(owner.next(),Command::ChoosePairing {request,number:12} if request=="dialog"));
    press(&mut host, "Refuse");
    assert!(matches!(owner.next(),Command::RejectPairing {request} if request=="dialog"));
}

#[test]
fn selecting_a_stranger_then_changing_page_renews_a_single_nearby_lease() {
    let mut snapshot = snapshot_with(vec![], vec![]);
    snapshot.settings.nearby_send = true;
    snapshot.nearby.strangers.push(Stranger {
        id: PeerId("there".into()),
        name: "Visiting".into(),
        near: false,
        receives: false,
    });
    let (mut host, owner) = local(snapshot, Page::Peers, Default::default());
    assert!(matches!(
        owner.next(),
        Command::SeekNearby {
            takes: Some(Takes::Pairing)
        }
    ));
    press(&mut host, "Pair");
    assert!(matches!(owner.next(),Command::PairNearby {peer} if peer.0=="there"));
    assert!(host.click_on(Role::Tab, "RECEIVE"));
    host.frame();
    assert!(matches!(
        owner.next(),
        Command::SeekNearby {
            takes: Some(Takes::Files)
        }
    ));
    assert!(host.click_on(Role::Tab, "TRANSFERS"));
    host.frame();
    assert!(matches!(owner.next(), Command::SeekNearby { takes: None }));
}

#[test]
fn a_picker_selection_is_handed_only_to_the_chosen_peer_and_never_implicitly_pairs() {
    use peersus_net::{held::Held, picked::Picked};
    let mut snapshot = snapshot_with(vec![peer("one", true), peer("two", true)], vec![]);
    snapshot.settings.nearby_send = false;
    let picked = Picked::new(Held::default());
    let (opened, openings) = mpsc::channel();
    let picker = link::FilePicker {
        picked: picked.clone(),
        open: Arc::new(move |several| opened.send(several).unwrap()),
    };
    let (mut host, owner) = local(
        snapshot,
        Page::Peers,
        link::Platform {
            file_picker: Some(picker),
            ..Default::default()
        },
    );
    let send = host.find(Role::Button, "Send").unwrap().target.unwrap();
    host.app_mut().view.as_mut().unwrap().devices.swap(0, 1);
    assert!(host.app_mut().event(send, Event::Press));
    assert!(openings.try_recv().unwrap());
    assert!(!host.app_mut().event(send, Event::Press));
    assert!(openings.try_recv().is_err());
    host.app_mut().view.as_mut().unwrap().devices.swap(0, 1);
    assert!(host.click_on(Role::Tab, "TRANSFERS"));
    host.frame();
    let file = std::fs::File::open(concat!(env!("CARGO_MANIFEST_DIR"), "/Cargo.toml")).unwrap();
    picked.file(file, "document.txt".into());
    picked.finished();
    assert!(
        matches!(owner.next(), Command::QueueHeld {destination:FileDestination::Peer {peer}, files} if peer.0=="id-two" && matches!(&files[..], [(_,name)] if name=="document.txt"))
    );
    assert!(host.click_on(Role::Tab, "PEERS"));
    host.frame();
    let deadline = Instant::now() + Duration::from_secs(3);
    while !shows(&host, "1 selected files could not be offered.") && Instant::now() < deadline {
        if host.needs_frame() {
            host.frame();
        }
        std::thread::yield_now();
    }
    assert!(shows(&host, "1 selected files could not be offered."));
    assert!(host.find(Role::Button, "Send").is_some());
    press(&mut host, "Forget");
    assert!(matches!(owner.next(),Command::ForgetPeer {peer} if peer.0=="id-two"));
}

#[test]
fn valid_codes_are_normalized_and_only_a_successful_address_save_starts_a_test() {
    let mut snapshot = snapshot_with(vec![peer("portable", true)], vec![]);
    snapshot.settings.nearby_send = false;
    let (mut host, owner) = local(snapshot, Page::Peers, Default::default());
    press(&mut host, "Add device");
    press(&mut host, "Add device");
    assert!(matches!(owner.next(), Command::CreateInvitation {}));
    press(&mut host, "Connect");
    assert!(host.click_on(Role::TextField, "Paste the code"));
    host.type_text("  PEERSUS:1:FEED  ");
    host.frame();
    press(&mut host, "Join");
    assert!(
        matches!(owner.next(),Command::JoinInvitation {invitation} if invitation=="peersus:1:feed")
    );
    press(&mut host, "Connect");
    let words = view::address_words_in(i18n::Language::ENGLISH);
    press(&mut host, &words.title);
    assert!(host.click_on(Role::TextField, &words.placeholder));
    host.type_text("  bad.invalid  ");
    host.frame();
    press(&mut host, &words.save);
    assert!(
        matches!(owner.next(),Command::SetAddress {peer,address:Some(value)} if peer.0=="id-portable" && value=="bad.invalid")
    );
    let deadline = Instant::now() + Duration::from_secs(3);
    while !shows(&host, "Invalid address") && Instant::now() < deadline {
        if host.needs_frame() {
            host.frame();
        }
        std::thread::yield_now();
    }
    assert!(shows(&host, "Invalid address"));
    assert!(host.click_on(Role::TextField, &words.placeholder));
    host.key(Keystroke::new(KeyValue::Character("a")).modifiers(xen::Modifiers::CONTROL));
    host.type_text("  good.invalid  ");
    host.frame();
    host.wheel(250., 430., Scroll::End);
    host.frame();
    press(&mut host, &words.save);
    assert!(
        matches!(owner.next(),Command::SetAddress {peer,address:Some(value)} if peer.0=="id-portable" && value=="good.invalid")
    );
    assert!(matches!(owner.next(),Command::TestLink {peer} if peer.0=="id-portable"));
}

#[test]
fn a_long_status_can_be_read_by_holding_it_without_replacing_the_presence() {
    let mut portable = peer("Nearby tablet", true);
    let line = "WWW MMMMM WWW MMMMM WWW MMMMM WWW MMMMM WWW MMMMM WWW MMMMM WWW";
    portable.statuses.push(StatusInfo {
        key: StatusKey {
            plugin: PluginId::new("fixture").unwrap(),
            id: StatusId::new("activity").unwrap(),
        },
        label: StatusLabel::new(line).unwrap(),
    });
    let mut snapshot = snapshot_with(vec![portable], vec![]);
    snapshot.settings.reduced_motion = true;
    snapshot.settings.nearby_send = true;
    for size in [DESK, PHONE] {
        let mut host = open(View::of(&snapshot), size);
        let region = host.find(Role::Text, line).expect("overflowing status");
        assert!(!shows(&host, line));
        let presence = |host: &Headless<App>| {
            let scene = host.scene();
            scene
                .primitives
                .iter()
                .find_map(|primitive| match primitive {
                    Primitive::Text { range, y, .. }
                        if scene.text.get(range.clone()) == Some("ONLINE") =>
                    {
                        Some(*y)
                    }
                    _ => None,
                })
                .expect("presence stays on one line")
        };
        let before = presence(&host);
        let (x, y) = (region.bounds.x + 10., region.bounds.y + 4.);
        host.press(xen::Pointer::Touch(1), x, y);
        host.frame();
        assert!(shows(&host, line));
        let expanded = host.find(Role::Text, line).unwrap().bounds;
        assert!(expanded.h > region.bounds.h && expanded.y > before);
        assert_eq!(presence(&host), before);
        capture(&mut host, "peers-status", size);
        host.leave(xen::Pointer::Touch(1), x, y);
        host.frame();
        assert!(!shows(&host, line));
    }
}

#[test]
fn a_long_page_scrolls_to_the_last_peer_in_both_layouts() {
    let names = (0..24).map(|i| format!("Desk {i:02}")).collect::<Vec<_>>();
    let peers = names
        .iter()
        .map(|name| (name.as_str(), true))
        .collect::<Vec<_>>();
    let mut host = window(&peers);
    assert!(host.click_on(Role::Tab, "PEERS"));
    for size in [DESK, PHONE] {
        host.resize(size.0, size.1);
        host.frame();
        host.advance(Duration::from_secs(2));
        host.wheel(190., 410., Scroll::Home);
        host.frame();
        assert!(shows(&host, "Desk 00") && !shows(&host, "Desk 23"));
        host.wheel(190., 410., Scroll::End);
        host.frame();
        assert!(!shows(&host, "Desk 00") && shows(&host, "Desk 23"));
        capture(&mut host, "peers-scroll", size);
    }
}

pub(in crate::native) fn await_screen(
    host: &mut Headless<App>,
    ready: impl Fn(&Headless<App>) -> bool,
) {
    let deadline = Instant::now() + Duration::from_secs(5);
    while !ready(host) && Instant::now() < deadline {
        if host.needs_frame() {
            host.frame();
        }
        std::thread::yield_now();
    }
    assert!(ready(host), "the asynchronous control did not redraw");
}

#[test]
fn scanner_ignores_the_square_corners_retries_permission_and_joins_a_decoded_frame() {
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    for size in [DESK, PHONE] {
        let (opened, scans) = mpsc::channel();
        let refused = AtomicBool::new(true);
        let closes = Arc::new(AtomicUsize::new(0));
        let count = closes.clone();
        let camera = link::CameraControl {
            open: Arc::new(move |scan| opened.send(scan).unwrap()),
            close: Arc::new(move || {
                count.fetch_add(1, Ordering::AcqRel);
            }),
            refused: Arc::new(move || refused.swap(false, Ordering::AcqRel)),
            turns: Arc::new(|| 0),
        };
        let mut snapshot = snapshot_with(vec![], vec![]);
        snapshot.settings.nearby_send = false;
        let (mut host, owner) = local(
            snapshot,
            Page::Peers,
            link::Platform {
                camera: Some(camera),
                ..Default::default()
            },
        );
        host.resize(size.0, size.1);
        host.frame();
        press(&mut host, "Connect");
        let disc = host.find(Role::Button, "SCAN").unwrap().bounds;
        let touch = xen::Pointer::Touch(7);
        host.press(touch, disc.x + 1., disc.y + 1.);
        host.advance(Duration::from_millis(80));
        host.release(touch, disc.x + 1., disc.y + 1.);
        host.frame();
        assert!(scans.try_recv().is_err());
        let (x, y) = (disc.x + disc.w / 2., disc.y + disc.h / 2.);
        host.press(touch, x, y);
        host.advance(Duration::from_millis(view::MIN_TOUCH_MS - 1));
        host.release(touch, x, y);
        host.frame();
        assert!(scans.try_recv().is_err());
        host.press(touch, x, y);
        host.move_to(touch, x, y - 70.);
        host.release(touch, x, y - 70.);
        host.frame();
        assert!(scans.try_recv().is_err());
        assert!(host.find(Role::Button, "SCAN").unwrap().bounds.y < disc.y);
        host.wheel(x, y, Scroll::Home);
        host.frame();
        let start = |host: &mut Headless<App>| {
            let id = host
                .find(Role::Button, "SCAN")
                .or_else(|| host.find(Role::Button, "NO CAMERA"))
                .unwrap()
                .target;
            for _ in 0..=host.scene().controls().count() {
                if host.scene().feedback.focused == id {
                    break;
                }
                host.key(Keystroke::new(KeyValue::Named(NamedKey::Tab)));
                host.frame();
            }
            assert_eq!(host.scene().feedback.focused, id);
            host.key(Keystroke::new(KeyValue::Named(NamedKey::Enter)));
            host.frame();
            scans.recv_timeout(Duration::from_secs(2)).unwrap()
        };
        host.press(touch, x, y);
        host.advance(Duration::from_millis(view::MIN_TOUCH_MS + 5));
        host.release(touch, x, y);
        host.frame();
        let first = scans.recv_timeout(Duration::from_secs(2)).unwrap();
        await_screen(&mut host, |h| h.find(Role::Button, "NO CAMERA").is_some());
        assert!(first.is_over());
        capture(&mut host, "peers-camera-refused", size);
        let preview = start(&mut host);
        preview.frame(&vec![128; 128 * 128], 128, 128, Instant::now());
        await_screen(&mut host, |h| h.find(Role::Button, "Stop").is_some());
        capture(&mut host, "peers-camera-preview", size);
        press(&mut host, "Stop");
        assert!(preview.is_over());
        let scan = start(&mut host);
        let code = format!("peersus:1:{}", "ab13".repeat(32));
        let qr = crate::qr::raster(&crate::qr::for_code(&code)).unwrap();
        let luma = qr
            .rgba
            .as_chunks::<4>()
            .0
            .iter()
            .map(|pixel| pixel[1])
            .collect::<Vec<_>>();
        scan.frame(&luma, qr.side as usize, qr.side as usize, Instant::now());
        await_screen(&mut host, |h| {
            scan.is_over() && h.find(Role::Button, "SCAN").is_some()
        });
        assert!(matches!(owner.next(), Command::JoinInvitation{invitation} if invitation==code));
        assert_eq!(closes.load(Ordering::Acquire), 3);
        let leaving = start(&mut host);
        assert!(host.click_on(Role::Tab, "TRANSFERS"));
        host.frame();
        assert!(leaving.is_over());
        assert_eq!(closes.load(Ordering::Acquire), 4);
    }
}
