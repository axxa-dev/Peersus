use super::*;

const PEER: &str = "fixture-device";
const OLD: u64 = 10;
const NEW: u64 = 20;
const LANE: u64 = 30;
const LOCATION: &str = "/chosen/volume";
const DONE: &str = "The fixture has no more control deliveries";

#[derive(Default)]
struct Broker {
    delivery: VecDeque<Delivery>,
    sent: Vec<Operation>,
    allow_data_writes: bool,
}

impl Data for Broker {
    fn open(&mut self, claim: u64) -> FResult<Handle> {
        i32::try_from(claim).map_err(|_| "Invalid fixture claim")
    }

    fn close(&mut self, _: Handle) {}

    fn read(&mut self, _: Handle, _: &mut [u8]) -> FResult<usize> {
        Err("Unexpected read in the control fixture")
    }

    fn write(&mut self, _: Handle, bytes: &[u8]) -> FResult<usize> {
        self.allow_data_writes
            .then_some(bytes.len())
            .ok_or("Unexpected write in the control fixture")
    }
}

/// Whether the manifest imports this exact call, as the real broker checks before it delivers one.
fn imported(provider: &str, service: &str, version: u32, method: &str) -> bool {
    let manifest: Value = serde_json::from_str(include_str!("../../plugin.json")).unwrap();
    manifest["imports"]
        .as_array()
        .unwrap()
        .iter()
        .any(|import| {
            import["provider"] == provider
                && import["service"] == service
                && import["version"] == version
                && import["methods"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|name| name == method)
        })
}

impl Port for Broker {
    fn say(&mut self, operation: Operation) -> FResult<()> {
        if let Operation::Call {
            provider,
            service,
            version,
            method,
            ..
        } = &operation
        {
            assert!(
                imported(provider, service, *version, method),
                "{service} {method} is called but not imported by plugin.json"
            );
        }
        self.sent.push(operation);
        Ok(())
    }

    fn receive(&mut self) -> FResult<Delivery> {
        self.delivery.pop_front().ok_or(DONE)
    }

    fn poll(&mut self, _: &[Handle], _: i32) -> FResult<Option<Handle>> {
        if self.delivery.is_empty() {
            Err(DONE)
        } else {
            Ok(Some(0))
        }
    }
}

fn fixture(state: fs::MountState) -> (Guest<Broker>, Offered) {
    let mut guest = Guest::new(Broker::default());
    let offered = Offered {
        id: VolumeId::try_from("a".repeat(64)).unwrap(),
        label: "Data".into(),
        access: fs::Access::ReadWrite,
    };
    guest.mount_supported = true;
    guest.devices.push(Device {
        alias: PEER.into(),
        name: "Publisher".into(),
        online: true,
        missing: None,
        failure: None,
    });
    guest.catalogs.insert(PEER.into(), vec![offered.clone()]);
    guest.mounts.insert(
        OLD,
        Mounted {
            peer: PEER.into(),
            offered: offered.clone(),
            saved: None,
            lane: 9,
            host_record_gone: false,
            replaces: None,
            directory: fs::DirectoryStatus {
                access: Some(offered.access),
                next_mount: Some(offered.access),
                draining: 0,
            },
            status: fs::MountStatus {
                state,
                path: fs::ConnectionPath::Unknown,
                location: Some(LOCATION.into()),
            },
        },
    );
    (guest, offered)
}

fn has_button(tree: &Value, id: &str) -> bool {
    match tree {
        Value::Object(parts) => {
            (tree["k"] == "button" && tree["id"] == id)
                || parts.values().any(|child| has_button(child, id))
        }
        Value::Array(children) => children.iter().any(|child| has_button(child, id)),
        _ => false,
    }
}

fn stage_retry(guest: &mut Guest<Broker>, offered: &Offered) {
    guest.sessions.insert(
        LANE,
        Session {
            peer: PEER.into(),
            link: Pipe::new(1, Wire::Peer, None),
            local: None,
            phase: Phase::Consent {
                offered: offered.clone(),
                remote: 7,
                directory: fs::DirectoryStatus {
                    access: Some(offered.access),
                    next_mount: Some(offered.access),
                    draining: 0,
                },
            },
            want: Some(Want {
                volume: offered.id.clone(),
                mount: MountChoice::Choose,
            }),
            pending: VecDeque::new(),
        },
    );
}

fn accept_retry(guest: &mut Guest<Broker>, replaces: Option<u64>) {
    guest
        .result(
            Task::Mount { lane: LANE },
            Outcome::ok(json!({
                "mount":NEW, "epoch":NEW, "access":fs::Access::ReadWrite,
                "claim":2, "saved":null, "replaces":replaces,
            })),
        )
        .unwrap();
}

fn report_status(
    guest: &mut Guest<Broker>,
    mount: u64,
    state: fs::MountState,
    location: Option<&str>,
) {
    guest
        .result(
            Task::Inspect { mount },
            Outcome::ok(json!(fs::MountStatus {
                state,
                path: fs::ConnectionPath::Unknown,
                location: location.map(str::to_owned),
            })),
        )
        .unwrap();
}

fn state_requests(guest: &Guest<Broker>, mount: u64) -> usize {
    guest
        .io
        .sent
        .iter()
        .filter(|operation| {
            matches!(operation,
                Operation::Call { service, method, args, .. }
                if service == fs::MOUNTS && method == "state" && args["mount"] == mount
            )
        })
        .count()
}

fn old_record_gone_on_host(guest: &mut Guest<Broker>) {
    guest.inspect(OLD);
    let id = guest
        .io
        .sent
        .iter()
        .rev()
        .find_map(|operation| match operation {
            Operation::Call {
                id,
                service,
                method,
                args,
                ..
            } if service == fs::MOUNTS && method == "state" && args["mount"] == OLD => Some(*id),
            _ => None,
        })
        .expect("guest must inspect the old record before the host's refusal");
    guest
        .control(Delivery::Result {
            id,
            result: Outcome::error(
                "refused",
                "The requested resource or lease is not available",
            ),
        })
        .unwrap();
}

#[test]
fn ended_mount_keeps_unmount_and_shows_the_offer_again() {
    let (mut guest, offer) = fixture(fs::MountState::Disconnected);
    let button = format!("mount-0-{}", offer.id.as_str());
    guest.io.delivery.push_back(Delivery::Call {
        ticket: 1,
        caller: HOST.into(),
        service: CONTROLS.into(),
        version: 1,
        method: "page".into(),
        args: json!({"page":"status", "event":{"t":"open"}}),
    });
    assert_eq!(guest.run(), Err(DONE));
    let page = guest
        .io
        .sent
        .iter()
        .find_map(|op| match op {
            Operation::Reply {
                ticket: 1,
                result: Outcome::Ok { value },
            } => Some(value),
            _ => None,
        })
        .unwrap();
    assert!(
        has_button(page, &button),
        "disconnected mount hid the retry offer"
    );
    assert!(has_button(page, "unmount-10"));
    for state in [
        fs::MountState::Starting,
        fs::MountState::MountedReadOnly,
        fs::MountState::MountedReadWrite,
    ] {
        guest.mounts.get_mut(&OLD).unwrap().status.state = state;
        assert!(
            !has_button(&guest.view(), &button),
            "duplicate offer while {state:?}"
        );
    }
}

#[test]
fn attachment_atomically_replaces_the_unmount_action_in_either_status_reply_order() {
    for status_first in [true, false] {
        let (mut guest, offer) = fixture(fs::MountState::Disconnected);
        stage_retry(&mut guest, &offer);
        accept_retry(&mut guest, Some(OLD));
        if status_first {
            report_status(
                &mut guest,
                NEW,
                fs::MountState::MountedReadWrite,
                Some(LOCATION),
            );
        }
        let pending = guest.view();
        assert!(
            has_button(&pending, "unmount-10"),
            "a pending attachment hid the old location"
        );
        assert!(
            !has_button(&pending, "unmount-20"),
            "reporting a published slot bypassed guest readiness"
        );

        guest.with_session(LANE, |guest, session| guest.ready(session, false));
        // Verify the visible handover before any old-id refusal or a new location reply:
        // those replies may lag behind a real attach and must not expose both actions.
        let attached = guest.view();
        assert!(
            !has_button(&attached, "unmount-10"),
            "old Unmount remained after readiness"
        );
        assert!(has_button(&attached, "unmount-20"));
        let inspected = state_requests(&guest, OLD);
        guest.refresh_mounts();
        assert_eq!(state_requests(&guest, OLD), inspected);

        // An early snapshot of the attachment may also arrive late.
        if !status_first {
            report_status(&mut guest, NEW, fs::MountState::Starting, None);
            assert!(has_button(&guest.view(), "unmount-20"));
        }
    }
}

#[test]
fn cancelled_or_failed_replacement_preserves_old_unmount_without_unknown_state_polling() {
    let (mut guest, offer) = fixture(fs::MountState::Disconnected);
    stage_retry(&mut guest, &offer);
    guest
        .result(Task::Mount { lane: LANE }, Outcome::NotAccepted {})
        .unwrap();
    assert!(has_button(&guest.view(), "unmount-10"));

    stage_retry(&mut guest, &offer);
    accept_retry(&mut guest, Some(OLD));
    old_record_gone_on_host(&mut guest);
    report_status(&mut guest, NEW, fs::MountState::Unavailable, None);
    assert!(has_button(&guest.view(), "unmount-10"));
    assert!(!has_button(&guest.view(), "unmount-20"));
    let inspected = state_requests(&guest, OLD);
    for _ in 0..3 {
        guest.refresh_mounts();
    }
    assert_eq!(
        state_requests(&guest, OLD),
        inspected,
        "repeatedly polled a terminal host refusal"
    );
}

#[test]
fn successful_mount_elsewhere_does_not_remove_previous_unmount_action() {
    let (mut guest, offer) = fixture(fs::MountState::Disconnected);
    stage_retry(&mut guest, &offer);
    accept_retry(&mut guest, None);
    guest.with_session(LANE, |guest, session| guest.ready(session, false));
    report_status(
        &mut guest,
        NEW,
        fs::MountState::MountedReadWrite,
        Some("/other/location"),
    );
    let page = guest.view();
    assert!(has_button(&page, "unmount-10"));
    assert!(has_button(&page, "unmount-20"));
}

fn pending_remembered_unmount() -> (Guest<Broker>, ScopeId, u64) {
    let (mut guest, offer) = fixture(fs::MountState::MountedReadWrite);
    let mount = guest.mounts.get_mut(&OLD).unwrap();
    let saved = ScopeId::try_from("b".repeat(64)).unwrap();
    mount.saved = Some(saved.clone());
    let lane = mount.lane;
    guest.saved.insert(
        saved.clone(),
        fs::SavedMount {
            id: saved.clone(),
            volume: offer.id,
            device: Some(PEER.into()),
            label: offer.label,
            location: Some("/home/person/Mounts/arcane".into()),
            requested_access: offer.access,
        },
    );
    guest.sessions.insert(
        lane,
        Session {
            peer: PEER.into(),
            link: Pipe::new(1, Wire::Peer, None),
            local: Some(Pipe::new(2, Wire::Mount, None)),
            phase: Phase::Provider {
                remote: 7,
                mount: OLD,
                requests: fs::Sequence::new(OLD),
            },
            want: None,
            pending: VecDeque::new(),
        },
    );
    guest.press("unmount-10").unwrap();
    let call = guest.next_call;
    // The local provider disappears during unmount, before its host reply.
    guest.data(lane, false);
    assert_eq!(
        guest.mounts[&OLD].status.state,
        fs::MountState::Disconnected
    );
    (guest, saved, call)
}

fn resume_queued(guest: &Guest<Broker>, id: &ScopeId) -> bool {
    guest.calls.values().any(|task| {
        matches!(task, Task::Connect { want: Some(Want { mount: MountChoice::Resume { saved }, .. }), .. } if saved == id)
    })
}

fn online_publisher() -> Value {
    json!([{"device":PEER,"name":"Publisher","online":true}])
}

#[test]
fn remembered_unmount_does_not_resume_between_lane_loss_and_result() {
    for (outcome, success) in [
        (ok(), true),
        (Outcome::NotAccepted {}, false),
        (Outcome::error("refused", "Busy"), false),
        (Outcome::error("timeout", "The request timed out"), false),
        (
            Outcome::error("cancelled", "The request was cancelled"),
            false,
        ),
        (Outcome::error("stopped", "The provider stopped"), false),
    ] {
        let (mut guest, saved, id) = pending_remembered_unmount();
        guest.devices_result(online_publisher());
        assert!(
            !resume_queued(&guest, &saved),
            "peer update reopened an explicitly unmounting volume"
        );
        guest
            .control(Delivery::Result {
                id,
                result: outcome,
            })
            .unwrap();
        guest.devices_result(online_publisher());
        assert_eq!(
            resume_queued(&guest, &saved),
            !success,
            "only a successful unmount pauses restore for this run"
        );
        assert_eq!(has_button(&guest.view(), "unmount-10"), !success);
    }
}

#[test]
fn remembered_unmount_does_not_block_another_saved_volume() {
    let (mut guest, saved, _) = pending_remembered_unmount();
    let mut other = guest.saved[&saved].clone();
    other.id = ScopeId::try_from("c".repeat(64)).unwrap();
    other.volume = VolumeId::try_from("d".repeat(64)).unwrap();
    guest.saved.insert(other.id.clone(), other.clone());
    guest.devices_result(online_publisher());
    assert!(!resume_queued(&guest, &saved));
    assert!(resume_queued(&guest, &other.id));
}

#[test]
fn a_failed_probe_stops_the_page_saying_it_is_still_checking() {
    let mut guest = Guest::new(Broker::default());
    let refused = || Outcome::error("unsupported", "This filesystem facility is unavailable");
    guest
        .result(Task::Probe(Capability::Directory), refused())
        .unwrap();
    guest
        .result(Task::Probe(Capability::Mount), refused())
        .unwrap();
    assert_eq!(
        guest.notice,
        "Publishing and mounting are unavailable on this device."
    );
    // One capability that answered is kept when the other probe fails.
    guest
        .result(
            Task::Probe(Capability::Mount),
            Outcome::ok(json!({"supported":true})),
        )
        .unwrap();
    guest
        .result(Task::Probe(Capability::Directory), refused())
        .unwrap();
    assert!(guest.mount_supported && !guest.directory_supported);
    assert_ne!(guest.notice, "Checking filesystem support…");
}

#[test]
fn a_mount_the_person_asked_for_says_why_no_dialog_follows_and_discovery_stays_quiet() {
    let (mut guest, offered) = fixture(fs::MountState::Disconnected);
    let offline = || Outcome::error("refused", "This device is offline.");
    guest.notice = "Choose an empty local folder in the app dialog.".into();
    guest
        .result(
            Task::Connect {
                peer: PEER.into(),
                want: None,
            },
            offline(),
        )
        .unwrap();
    assert_eq!(
        guest.notice,
        "Choose an empty local folder in the app dialog."
    );
    guest
        .result(
            Task::Connect {
                peer: PEER.into(),
                want: Some(Want {
                    volume: offered.id,
                    mount: MountChoice::Choose,
                }),
            },
            offline(),
        )
        .unwrap();
    assert_eq!(guest.notice, "This device is offline.");
}

#[test]
fn a_mount_press_that_no_longer_matches_an_offer_says_so() {
    let (mut guest, offered) = fixture(fs::MountState::Disconnected);
    let button = format!("mount-0-{}", offered.id.as_str());
    // The list changed under the button: the device at that place is offline, or offers something else.
    guest.devices[0].online = false;
    assert_eq!(guest.press(&button), Err(NOT_OFFERED));
    guest.devices[0].online = true;
    guest.catalogs.clear();
    assert_eq!(guest.press(&button), Err(NOT_OFFERED));
    assert_eq!(guest.press("mount-7-nothing"), Err(NOT_OFFERED));
    assert!(guest.io.sent.is_empty(), "a stale press reached the host");
    guest.catalogs.insert(PEER.into(), vec![offered]);
    guest.press(&button).unwrap();
    assert_eq!(guest.io.sent.len(), 1);
}

#[test]
fn a_remembered_mount_that_keeps_failing_slowly_does_not_starve_another_of_the_same_device() {
    let (mut guest, saved, _) = pending_remembered_unmount();
    guest.calls.clear();
    guest.mounts.clear();
    let mut other = guest.saved[&saved].clone();
    other.id = ScopeId::try_from("c".repeat(64)).unwrap();
    other.volume = VolumeId::try_from("d".repeat(64)).unwrap();
    guest.saved.insert(other.id.clone(), other.clone());
    let mut order = Vec::new();
    for _ in 0..4 {
        guest.devices_result(online_publisher());
        let tried = [&saved, &other.id]
            .into_iter()
            .find(|id| resume_queued(&guest, id))
            .expect("no remembered mount was tried")
            .clone();
        order.push(tried);
        // The attempt fails only after the cooldown has passed, so the same mount is eligible again.
        guest.calls.clear();
        guest.ticks += 3;
    }
    assert_ne!(order[0], order[1]);
    assert_eq!((&order[0], &order[1]), (&order[2], &order[3]));
}

fn calls(guest: &Guest<Broker>, service: &str, method: &str) -> Vec<Value> {
    guest
        .io
        .sent
        .iter()
        .filter_map(|operation| match operation {
            Operation::Call {
                service: s,
                method: m,
                args,
                ..
            } if s == service && m == method => Some(args.clone()),
            _ => None,
        })
        .collect()
}

fn page_tick(guest: &mut Guest<Broker>) {
    guest.page_event(&json!({"t":"tick","id":"mount-state"}));
}

#[test]
fn a_probe_that_timed_out_is_asked_again_and_its_success_restores_mounting_and_remembered_mounts() {
    let mut guest = Guest::new(Broker::default());
    guest.probe(Capability::Mount).unwrap();
    let first = guest.calls.keys().copied().max().unwrap();
    // The answer never came in time: the hub reports the call as a failure.
    let late = guest.calls.remove(&first).unwrap();
    guest
        .result(late, Outcome::error("timeout", "No answer in time"))
        .unwrap();
    assert!(!guest.mount_supported);
    let asked = |guest: &Guest<Broker>| calls(guest, fs::MOUNTS, "available").len();
    assert_eq!(asked(&guest), 1);
    // The visible page asks again every REPROBE_TICKS ticks, never twice while a probe is waiting.
    for _ in 0..REPROBE_TICKS * 2 {
        page_tick(&mut guest);
    }
    assert_eq!(
        asked(&guest),
        2,
        "one new probe while the first retry still waits"
    );
    let retry = guest
        .calls
        .iter()
        .find_map(|(&id, task)| matches!(task, Task::Probe(Capability::Mount)).then_some(id))
        .unwrap();
    let task = guest.calls.remove(&retry).unwrap();
    guest
        .result(task, Outcome::ok(json!({"supported":true})))
        .unwrap();
    assert!(guest.mount_supported);
    assert_eq!(
        calls(&guest, fs::MOUNTS, "saved").len(),
        1,
        "remembered mounts are listed once mounting works"
    );
}

#[test]
fn without_the_page_a_failed_probe_is_retried_for_a_bounded_time() {
    let mut guest = Guest::new(Broker::default());
    guest.directory_supported = true;
    for _ in 0..MAX_BACKGROUND_PROBES + 10 {
        guest.background();
        // Each retry fails at once, as on a device without FUSE.
        let pending: Vec<_> = guest
            .calls
            .iter()
            .filter(|(_, task)| matches!(task, Task::Probe(_)))
            .map(|(&id, _)| id)
            .collect();
        for id in pending {
            let task = guest.calls.remove(&id).unwrap();
            guest
                .result(task, Outcome::ok(json!({"supported":false})))
                .unwrap();
        }
    }
    assert_eq!(
        calls(&guest, fs::MOUNTS, "available").len(),
        MAX_BACKGROUND_PROBES as usize
    );
    assert!(!guest.mount_supported);
}

#[test]
fn each_mount_has_its_own_remember_switch_and_its_answer_sets_only_that_mount() {
    let (mut guest, saved, _) = pending_remembered_unmount();
    guest.page_event(&json!({"t":"toggle","id":format!("remember-mount-{OLD}"),"on":false}));
    assert_eq!(
        calls(&guest, fs::MOUNTS, fs::REMEMBER),
        vec![json!({"mount":OLD,"remember":false})]
    );
    guest
        .result(
            Task::RememberMount { mount: OLD },
            Outcome::ok(json!({"saved":null})),
        )
        .unwrap();
    assert!(guest.mounts[&OLD].saved.is_none());
    guest
        .result(
            Task::RememberMount { mount: OLD },
            Outcome::ok(json!({"saved":saved})),
        )
        .unwrap();
    assert_eq!(guest.mounts[&OLD].saved.as_ref(), Some(&saved));
    // A refused question changes nothing, and a stale id asks nothing.
    guest
        .result(
            Task::RememberMount { mount: OLD },
            Outcome::error("share-access-unchanged", "Folder access was not changed"),
        )
        .unwrap();
    assert_eq!(guest.mounts[&OLD].saved.as_ref(), Some(&saved));
    guest.page_event(&json!({"t":"toggle","id":"remember-mount-999","on":true}));
    assert_eq!(calls(&guest, fs::MOUNTS, fs::REMEMBER).len(), 1);
    // There is no global choice any more: nothing is read from the extension settings for it.
    assert!(!guest.view().to_string().contains("extension settings"));
}

/// A refused Remember toggle keeps the old choice and tells the person why it did not change.
#[test]
fn refused_remember_mount_shows_the_host_notice_without_changing_the_switch() {
    let (mut guest, _) = fixture(fs::MountState::MountedReadOnly);
    guest.page_event(&json!({"t":"toggle","id":format!("remember-mount-{OLD}"),"on":true}));
    let id = *guest
        .calls
        .iter()
        .find(|(_, task)| matches!(task, Task::RememberMount { mount: OLD }))
        .unwrap()
        .0;
    let reason = "The mount was not remembered.";
    guest
        .control(Delivery::Result {
            id,
            result: Outcome::error("share-access-unchanged", reason),
        })
        .unwrap();
    assert!(guest.mounts[&OLD].saved.is_none());
    assert!(guest.view().to_string().contains(reason));
}

#[test]
fn open_shows_the_folder_of_a_live_mount_or_a_remembered_one_by_its_id_only() {
    let (mut guest, saved, _) = pending_remembered_unmount();
    // Rows name the folder on this device, so two shares called alike are told apart.
    let live_view = guest.view();
    assert!(has_button(&live_view, &format!("open-mount-{OLD}")));
    assert!(live_view.to_string().contains(LOCATION));
    // A remembered mount without a row of its own opens by its saved id.
    let live = guest.mounts.remove(&OLD).unwrap();
    let view = guest.view();
    guest.mounts.insert(OLD, live);
    assert!(has_button(&view, &format!("open-saved-{}", saved.as_str())));
    assert!(view.to_string().contains("/home/person/Mounts/arcane"));
    guest.press(&format!("open-mount-{OLD}")).unwrap();
    guest
        .press(&format!("open-saved-{}", saved.as_str()))
        .unwrap();
    let opened = calls(&guest, fs::MOUNTS, fs::REVEAL);
    assert_eq!(opened, vec![json!({"mount":OLD}), json!({"saved":saved})]);
    // A stale id asks nothing.
    guest.press("open-mount-999").unwrap();
    assert_eq!(calls(&guest, fs::MOUNTS, fs::REVEAL).len(), 2);
}

#[test]
fn a_remembered_mount_with_its_own_row_is_shown_once() {
    let (mut guest, offer) = fixture(fs::MountState::MountedReadWrite);
    let saved = ScopeId::try_from("b".repeat(64)).unwrap();
    guest.mounts.get_mut(&OLD).unwrap().saved = Some(saved.clone());
    guest.saved.insert(
        saved.clone(),
        fs::SavedMount {
            id: saved.clone(),
            volume: offer.id,
            device: Some(PEER.into()),
            label: offer.label,
            location: Some(LOCATION.into()),
            requested_access: offer.access,
        },
    );
    let forget = format!("forget-mount-{}", saved.as_str());
    let view = guest.view();
    assert!(!view.to_string().contains("Remembered mounts") && !has_button(&view, &forget));
    // Ended, it is still one row, saying what its restore waits for.
    guest.mounts.get_mut(&OLD).unwrap().status.state = fs::MountState::Disconnected;
    let view = guest.view().to_string();
    assert!(!view.contains("Remembered mounts"));
    assert!(view.contains("waiting for the publisher and its volume"));
    // Without a row of its own it is listed under Remembered mounts, with Forget.
    guest.mounts.remove(&OLD);
    let view = guest.view();
    assert!(view.to_string().contains("Remembered mounts") && has_button(&view, &forget));
}

/// Forget on an ended mount uses its saved ID; the host's reply leaves Unmount available.
#[test]
fn ended_remembered_mount_can_be_forgotten_without_removing_its_row() {
    let (mut guest, saved, _) = pending_remembered_unmount();
    let forget = format!("forget-mount-{}", saved.as_str());
    let view = guest.view();
    assert!(has_button(&view, &forget));
    assert!(!view.to_string().contains("Remembered mounts"));
    guest.press(&forget).unwrap();
    assert_eq!(
        calls(&guest, fs::MOUNTS, "forget"),
        [json!({"saved":saved})]
    );
    guest
        .control(Delivery::Result {
            id: guest.next_call,
            result: ok(),
        })
        .unwrap();
    let view = guest.view();
    assert!(!has_button(&view, &forget));
    assert!(has_button(&view, &format!("unmount-{OLD}")));
    assert!(!guest.saved.contains_key(&saved));
}

/// Complete the outstanding lane request, as the host does under its original call ID.
fn answer_connect(guest: &mut Guest<Broker>, result: Outcome) {
    let id = guest
        .calls
        .iter()
        .find_map(|(&id, task)| {
            matches!(task, Task::Connect { peer, .. } if peer == PEER).then_some(id)
        })
        .unwrap();
    guest.control(Delivery::Result { id, result }).unwrap();
}

fn remembered_restore_fixture() -> (Guest<Broker>, Offered, ScopeId) {
    let (mut guest, offered) = fixture(fs::MountState::Disconnected);
    let saved = ScopeId::try_from("b".repeat(64)).unwrap();
    guest
        .result(
            Task::Saved,
            Outcome::ok(json!([{
                "id":saved, "volume":offered.id, "device":PEER, "label":offered.label,
                "location":LOCATION, "requested_access":offered.access
            }])),
        )
        .unwrap();
    guest.io.allow_data_writes = true;
    (guest, offered, saved)
}

fn mount_config(missing_permissions: &[Permission]) -> Outcome {
    Outcome::ok(json!({
        "plugin":"volume", "settings":{}, "missing_permissions":missing_permissions,
        "peers":[{"device":PEER,"online":true,"settings":{},"permissions":[
            {"owner":HOST,"name":"peers.watch"}
        ]}]
    }))
}

fn offer_remembered_volume(guest: &mut Guest<Broker>, offered: &Offered) {
    answer_connect(guest, Outcome::ok(json!({"lane":LANE,"claim":1})));
    guest.with_session(LANE, |guest, session| {
        guest.ready(session, true)?;
        guest.peer_packet(
            LANE,
            session,
            Packet::CatalogReply {
                volumes: vec![offered.clone()],
            },
            vec![],
        )
    });
}

fn publisher_opened_volume(guest: &mut Guest<Broker>, offered: &Offered) {
    guest.with_session(LANE, |guest, session| {
        guest.peer_packet(
            LANE,
            session,
            Packet::Opened {
                epoch: 7,
                access: offered.access,
            },
            vec![],
        )
    });
}

fn answer_resume(guest: &mut Guest<Broker>, result: Outcome) {
    let id = guest
        .calls
        .iter()
        .find_map(|(&id, task)| matches!(task, Task::Mount { lane: LANE }).then_some(id))
        .expect("no mount request reached the host");
    guest.control(Delivery::Result { id, result }).unwrap();
}

#[test]
fn known_mount_grant_revocation_stops_restoration_before_opening_a_lane() {
    let (mut guest, offered, saved) = remembered_restore_fixture();
    let permission = Permission::new(HOST, fs::MOUNT_PROVIDE).unwrap();
    guest.result(Task::Config, mount_config(&[])).unwrap();
    guest
        .result(Task::Config, mount_config(&[permission]))
        .unwrap();
    for _ in 0..4 {
        guest.ticks += 6;
        guest.devices_result(online_publisher());
    }
    assert!(calls(&guest, PEERS, fs::OPEN_DUPLEX).is_empty());
    assert!(calls(&guest, fs::MOUNTS, "resume").is_empty());

    guest.result(Task::Config, mount_config(&[])).unwrap();
    guest.devices_result(online_publisher());
    assert!(resume_queued(&guest, &saved));
    offer_remembered_volume(&mut guest, &offered);
    publisher_opened_volume(&mut guest, &offered);
    assert_eq!(calls(&guest, PEERS, fs::OPEN_DUPLEX).len(), 1);
    assert_eq!(calls(&guest, fs::MOUNTS, "resume").len(), 1);
}

#[test]
fn mount_grant_revoked_during_a_lane_handshake_stops_resume() {
    let (mut guest, offered, _) = remembered_restore_fixture();
    let permission = Permission::new(HOST, fs::MOUNT_PROVIDE).unwrap();
    guest.result(Task::Config, mount_config(&[])).unwrap();
    guest.devices_result(online_publisher());
    offer_remembered_volume(&mut guest, &offered);
    guest
        .result(Task::Config, mount_config(&[permission]))
        .unwrap();
    publisher_opened_volume(&mut guest, &offered);
    assert!(calls(&guest, fs::MOUNTS, "resume").is_empty());
    assert_eq!(calls(&guest, PEERS, fs::CLOSE_DUPLEX).len(), 1);
}

#[test]
fn a_raced_mount_grant_denial_stays_parked_until_the_grant_returns() {
    let (mut guest, offered, saved) = remembered_restore_fixture();
    let permission = Permission::new(HOST, fs::MOUNT_PROVIDE).unwrap();
    guest.result(Task::Config, mount_config(&[])).unwrap();
    guest.devices_result(online_publisher());
    offer_remembered_volume(&mut guest, &offered);
    publisher_opened_volume(&mut guest, &offered);
    let denial = Outcome::MissingPermission { permission };
    answer_resume(&mut guest, denial.clone());
    assert_eq!(calls(&guest, PEERS, fs::CLOSE_DUPLEX).len(), 1);
    // A malformed snapshot does not constitute a fresh readiness answer.
    guest
        .result(Task::Config, Outcome::ok(json!({"settings":{}})))
        .unwrap();

    guest
        .control(Delivery::Event {
            provider: HOST.into(),
            service: CONFIG.into(),
            version: 1,
            event: "changed".into(),
            data: json!({}),
        })
        .unwrap();
    let config_call = guest.next_call;
    for _ in 0..4 {
        guest.ticks += 6;
        guest.devices_result(online_publisher());
        if resume_queued(&guest, &saved) {
            offer_remembered_volume(&mut guest, &offered);
            publisher_opened_volume(&mut guest, &offered);
            answer_resume(&mut guest, denial.clone());
        }
    }
    assert_eq!(
        (
            calls(&guest, PEERS, fs::OPEN_DUPLEX).len(),
            calls(&guest, fs::MOUNTS, "resume").len(),
        ),
        (1, 1),
        "retry ticks opened another lane or called resume after the denial"
    );

    guest
        .control(Delivery::Result {
            id: config_call,
            result: mount_config(&[]),
        })
        .unwrap();
    guest.devices_result(online_publisher());
    offer_remembered_volume(&mut guest, &offered);
    publisher_opened_volume(&mut guest, &offered);
    assert_eq!(calls(&guest, PEERS, fs::OPEN_DUPLEX).len(), 2);
    assert_eq!(calls(&guest, fs::MOUNTS, "resume").len(), 2);
}

#[test]
fn changing_the_mount_grant_does_not_unpark_a_changed_location() {
    let (mut guest, offered, _) = remembered_restore_fixture();
    guest.result(Task::Config, mount_config(&[])).unwrap();
    guest.devices_result(online_publisher());
    offer_remembered_volume(&mut guest, &offered);
    publisher_opened_volume(&mut guest, &offered);
    answer_resume(
        &mut guest,
        Outcome::error(fs::MOUNT_LOCATION_CHANGED, "The mount location changed"),
    );
    let permission = Permission::new(HOST, fs::MOUNT_PROVIDE).unwrap();
    guest
        .result(Task::Config, mount_config(&[permission]))
        .unwrap();
    guest.ticks += 6;
    guest.result(Task::Config, mount_config(&[])).unwrap();
    guest.devices_result(online_publisher());
    assert_eq!(calls(&guest, PEERS, fs::OPEN_DUPLEX).len(), 1);
    assert_eq!(calls(&guest, fs::MOUNTS, "resume").len(), 1);
}

/// A checked grant denial stops both discovery and saved restoration, not just the notice.
#[test]
fn automatic_connections_wait_for_the_exact_denied_device_grant() {
    use peersus_api::permission::Permission;
    for (owner, name, restore) in [(HOST, "peers.send", false), ("volume", "serve", true)] {
        let (mut guest, saved, _) = pending_remembered_unmount();
        guest.calls.clear();
        guest.catalogs.clear();
        if !restore {
            guest.saved.clear();
        }
        let permission = Permission::new(owner, name).unwrap();
        let mut devices = online_publisher();
        devices[0]["missing_permissions"] = json!([]);
        guest.devices_result(devices.clone());
        assert_eq!(resume_queued(&guest, &saved), restore);
        answer_connect(
            &mut guest,
            Outcome::MissingPermission {
                permission: permission.clone(),
            },
        );
        // An unrelated settings change, a stale grant snapshot and periodic page rescans are not new consent.
        guest
            .result(
                Task::Config,
                Outcome::ok(json!({"settings":{"show-volume":true}})),
            )
            .unwrap();
        for missing in [
            json!([]),
            json!([permission]),
            json!([permission,{"owner":HOST,"name":"directories.write"}]),
        ] {
            devices[0]["missing_permissions"] = missing;
            guest.ticks += 6;
            guest.rescan = true;
            guest.devices_result(devices.clone());
            assert_eq!(calls(&guest, PEERS, fs::OPEN_DUPLEX).len(), 1);
        }
        // The same name under another owner is not the denied grant.
        devices[0]["missing_permissions"] = json!([{"owner":"unrelated","name":name}]);
        guest.devices_result(devices);
        assert_eq!(calls(&guest, PEERS, fs::OPEN_DUPLEX).len(), 2);
        assert_eq!(resume_queued(&guest, &saved), restore);
    }
}

/// A neutral refusal stays quiet until reconnection or a deliberate refresh; transport loss still backs off.
#[test]
fn discovery_distinguishes_refusal_from_temporary_unavailability() {
    for refresh in [false, true] {
        let mut guest = Guest::new(Broker::default());
        guest.mount_supported = true;
        guest.devices_result(online_publisher());
        answer_connect(&mut guest, Outcome::NotAccepted {});
        guest.ticks += 6;
        guest.rescan = true;
        guest.devices_result(online_publisher());
        assert_eq!(calls(&guest, PEERS, fs::OPEN_DUPLEX).len(), 1);
        if refresh {
            guest.press("rescan").unwrap();
        } else {
            let mut offline = online_publisher();
            offline[0]["online"] = json!(false);
            guest.devices_result(offline);
        }
        guest.devices_result(online_publisher());
        assert_eq!(calls(&guest, PEERS, fs::OPEN_DUPLEX).len(), 2);
        answer_connect(&mut guest, Outcome::error("refused", "Device unavailable"));
        guest.ticks += 6;
        guest.devices_result(online_publisher());
        assert_eq!(calls(&guest, PEERS, fs::OPEN_DUPLEX).len(), 3);
    }
}

/// Every catalogue button stays reachable, on a host-valid page, using its original device index.
#[test]
fn dense_catalogues_page_every_offer_within_the_host_tree_and_reply_limits() {
    let (mut guest, offer) = fixture(fs::MountState::Disconnected);
    guest.directory_supported = true;
    guest.devices.clear();
    guest.catalogs.clear();
    let label = "𐐀".repeat(100);
    for i in 0..2 * wire::MAX_PUBLISHED {
        let volume = ScopeId::try_from(format!("{i:064x}")).unwrap();
        let live = i < wire::MAX_PUBLISHED;
        guest.pubs.insert(
            volume.clone(),
            fs::LocalShare {
                volume,
                directory: live.then_some(i as u64 + 1),
                label: label.clone(),
                location: Some(format!("/shared/{i}/{}", "x".repeat(200))),
                level: fs::ShareLevel::ReadWrite,
                remembered: true,
                state: fs::ShareState::Ready,
                draining: fs::ShareDrain {
                    read_only: u16::from(live),
                    stops: u16::from(live),
                },
            },
        );
    }
    let mut expected = BTreeSet::new();
    for index in 0..21 {
        let alias = format!("device-{index}");
        let volumes = (0..wire::MAX_PUBLISHED)
            .map(|i| {
                let id = VolumeId::try_from(format!("{i:064x}")).unwrap();
                expected.insert(format!("mount-{index}-{}", id.as_str()));
                Offered {
                    id,
                    label: label.clone(),
                    access: offer.access,
                }
            })
            .collect::<Vec<_>>();
        assert!(wire::valid_catalog(&volumes));
        guest.catalogs.insert(alias.clone(), volumes);
        guest.devices.push(Device {
            alias,
            name: label.clone(),
            online: true,
            missing: None,
            failure: None,
        });
    }
    let mut seen = BTreeSet::new();
    for _ in 0..guest.devices.len() {
        let view = guest.view();
        let tree = Node::parse(&view).expect("host refused the catalogue page");
        assert!(peersus_api::message::bounded(&Operation::Reply {
            ticket: u64::MAX,
            result: Outcome::ok(view.clone())
        }));
        tree.visit(&mut |node| {
            if let Node::Button { id, .. } = node
                && id.starts_with("mount-")
            {
                assert!(
                    seen.insert(id.clone()),
                    "an offer was shown again on the next page"
                );
            }
        });
        if !has_button(&view, "next-devices") {
            break;
        }
        guest.press("next-devices").unwrap();
    }
    assert_eq!(seen, expected);
    let last = format!("mount-20-{:064x}", 0);
    assert!(has_button(&guest.view(), &last));
    guest.press(&last).unwrap();
    assert_eq!(
        calls(&guest, PEERS, fs::OPEN_DUPLEX)[0]["device"],
        "device-20"
    );
    guest.press("previous-devices").unwrap();
    assert!(!has_button(&guest.view(), &last));
    guest.devices_result(json!([{"device":"device-0","name":"First","online":true}]));
    let view = guest.view();
    assert!(has_button(&view, &format!("mount-0-{:064x}", 0)));
    assert!(!has_button(&view, "next-devices") && !has_button(&view, "previous-devices"));
}
