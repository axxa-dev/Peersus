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
}

impl Data for Broker {
    fn open(&mut self, claim: u64) -> FResult<Handle> {
        i32::try_from(claim).map_err(|_| "Invalid fixture claim")
    }

    fn close(&mut self, _: Handle) {}

    fn read(&mut self, _: Handle, _: &mut [u8]) -> FResult<usize> {
        Err("Unexpected read in the control fixture")
    }

    fn write(&mut self, _: Handle, _: &[u8]) -> FResult<usize> {
        Err("Unexpected write in the control fixture")
    }
}

impl Port for Broker {
    fn say(&mut self, operation: Operation) -> FResult<()> {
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
    guest.devices.push((PEER.into(), "Publisher".into(), true));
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
                mount: MountChoice::Choose { remember: false },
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
                    mount: MountChoice::Choose { remember: false },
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
    guest.devices[0].2 = false;
    assert_eq!(guest.press(&button), Err(NOT_OFFERED));
    guest.devices[0].2 = true;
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
