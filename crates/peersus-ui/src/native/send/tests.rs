//! Exercise the composed window, including hit routing, not a second version of its logic.
mod extensions;
mod guards;
mod guest;
pub(in crate::native) mod live;

use super::*;
use crate::link::Session;
use crate::{
    native::{
        App,
        tests::{named, shot, shot_at, window},
    },
    view::tests::{peer, snapshot_with},
};
use peersus_app::runtime::{Client, Reply};
use peersus_core::{
    model::{Snapshot, Transfer, TransferState, TransferText},
    plugins::{PluginId, StatusId, StatusInfo, StatusKey, StatusLabel},
};
use std::{path::Path, sync::Arc};
use tokio::runtime::{Builder, Runtime};
use xen::{Headless, Pointer, Primitive, Rect, Render, Role, Scroll, Value};

pub(in crate::native) const DESK: (u32, u32) = (1200, 780);
const PHONE: (u32, u32) = (420, 900);
const SIZES: [(u32, u32); 2] = [DESK, PHONE];

pub(in crate::native) type Window = Headless<App>;

pub(in crate::native) fn runtime() -> Runtime {
    Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap()
}

pub(in crate::native) fn connected(session: Arc<Session>, size: (u32, u32)) -> Window {
    let mut host = Headless::new(App::new(session).unwrap(), size.0, size.1);
    host.frame();
    host
}

#[track_caller]
fn until(host: &mut Window, description: &str, check: impl Fn(&Window) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(20);
    while !check(host) {
        assert!(
            Instant::now() < deadline,
            "timed out waiting for {description}"
        );
        if host.needs_frame() {
            host.frame();
        } else {
            std::thread::park_timeout(Duration::from_millis(2));
        }
    }
}

fn invoke(host: &mut Window) {
    let stops = host.scene().controls().count();
    for _ in 0..=stops {
        if host.scene().feedback.focused == Some(Action::Send(Act::Portal)) {
            break;
        }
        host.key(Keystroke::new(KeyValue::Named(NamedKey::Tab)));
        host.frame();
    }
    assert_eq!(
        host.scene().feedback.focused,
        Some(Action::Send(Act::Portal))
    );
    host.key(Keystroke::new(KeyValue::Named(NamedKey::Enter)));
    host.frame();
}

fn open(snapshot: &Snapshot, size: (u32, u32)) -> Window {
    let mut host = Headless::new(App::showing(View::of(snapshot)), size.0, size.1);
    host.frame();
    host.advance(Duration::from_secs(7));
    host.frame();
    host
}

fn update(host: &mut Window, snapshot: &Snapshot) {
    host.app_mut().view = Some(View::of(snapshot));
    host.app_mut().follow_pictures();
    host.frame();
}

fn capture(host: &mut Window, name: &str, size: (u32, u32)) {
    if size == DESK {
        shot(host, name);
    } else {
        shot_at(host, &format!("{name}-phone"), size);
    }
}

pub(in crate::native) fn labels(host: &Window) -> Vec<&str> {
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

pub(in crate::native) fn shows(host: &Window, text: &str) -> bool {
    labels(host).join(" ").replace('\n', " ").contains(text)
}

fn press(host: &mut Window, name: &str) {
    assert!(
        host.click_on(Role::Button, name),
        "button not available: {name}"
    );
    host.frame();
}

fn target(host: &Window, act: Act) -> Rect {
    host.scene()
        .described()
        .iter()
        .find(|r| r.target == Some(Action::Send(act)) && !r.blocked)
        .unwrap_or_else(|| panic!("missing {act:?}"))
        .bounds
}

pub(in crate::native) fn point(host: &Window, act: Act) -> (f32, f32) {
    let r = target(host, act);
    (r.x + r.w / 2., r.y + r.h / 2.)
}

fn page_end(host: &mut Window) {
    host.app_mut()
        .event(Action::Send(Act::Scroll), Event::Scroll(Scroll::End));
    host.frame();
}

pub(in crate::native) fn file(dir: &Path, name: &str, bytes: &[u8]) -> PathBuf {
    let path = dir.join(name);
    std::fs::write(&path, bytes).unwrap();
    path
}

/// A file manager enters the window and drops its paths over the active page.
fn offer(host: &mut Window, paths: &[PathBuf]) -> bool {
    let taken = host.drop_files(paths, 180., 240.);
    host.frame();
    taken
}

#[test]
fn a_hover_is_not_a_drop_and_drop_on_another_page_opens_send() {
    let dir = tempfile::tempdir().unwrap();
    let file = file(dir.path(), "incoming.txt", b"picked");
    for size in SIZES {
        let mut host = open(&snapshot_with(vec![], vec![]), size);
        host.app_mut()
            .event(Action::Open(Page::Peers), Event::Press);
        host.frame();
        assert!(!host.files_hover(Some((-1., 240.))));
        assert!(host.app().file_target((180., 240.)).is_some());
        assert!(host.files_hover(Some((180., 240.))));
        assert!(!host.files_hover(None));
        host.frame();
        assert_eq!(host.app().page, Page::Peers);
        assert!(host.app().send.files.names.is_empty());
        assert!(offer(&mut host, std::slice::from_ref(&file)));
        assert_eq!(host.app().page, Page::Send);
        assert!(shows(&host, "incoming.txt") && shows(&host, "TAP FOR"));
    }
}

fn draft(value: &str) -> StagedText {
    StagedText {
        serial: 7,
        text: TransferText::try_from(value.to_owned()).unwrap(),
    }
}

fn row(id: &str, state: TransferState) -> Transfer {
    Transfer {
        id: id.into(),
        peer: PeerId("id-Atlas".into()),
        peer_name: Some("Atlas".into()),
        name: format!("{id}.bin"),
        folders: Vec::new(),
        bytes: 100,
        completed_bytes: 43,
        incoming: false,
        state,
        started_at: SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .unwrap()
            .as_secs()
            .saturating_sub(5),
        code: None,
        expires_at: None,
        item: Default::default(),
        saved_as: None,
        placed_at: None,
    }
}

#[test]
fn empty_portal_stays_idle_after_the_halo_and_can_be_reached_again() {
    for size in SIZES {
        let mut host = open(&snapshot_with(vec![], vec![]), size);
        assert!(shows(&host, "Make files fly."));
        assert!(shows(
            &host,
            "No saved devices yet. Send by code, and keep the device when asked."
        ));
        assert!(shows(
            &host,
            if size == DESK {
                "click to browse your computer"
            } else {
                "tap to choose files"
            }
        ));
        assert!(
            named(&host, Role::Button)
                .iter()
                .any(|name| name == "CHOOSE FILES")
        );
        let rect = target(&host, Act::Portal);
        assert!((rect.w - rect.h).abs() < 0.1 && rect.w > 300.);
        if size == PHONE {
            let scene = host.scene();
            assert!((rect.w - crate::qr::PORTAL_DISC).abs() < 0.1);
            let line = |text| {
                scene
                    .primitives
                    .iter()
                    .find_map(|primitive| match primitive {
                        Primitive::Text {
                            range, x, y, size, ..
                        } if scene.text.get(range.clone()) == Some(text) => Some((*x, *y, *size)),
                        _ => None,
                    })
                    .unwrap()
            };
            let (_, top, title) = line("Make files");
            assert!((line("fly.").1 - top - title * 1.12).abs() < 0.1);
            assert_eq!(line("CHOOSE FILES").2, 34.);
            assert!(scene.primitives.iter().any(|primitive| matches!(primitive,
                Primitive::Text { range, weight: 400, .. }
                    if scene.text[range.clone()].starts_with("One action."))));
            let (left, y, _) = line("OR PICK A SAVED DEVICE");
            assert!(left > 40. && y > rect.y + rect.h + 32.);
        }
        assert!(!host.needs_frame(), "the decorative halo must end");
        capture(&mut host, "send-empty", size);
        for (page, word) in [(Page::Peers, "PAIRED PEERS"), (Page::Send, "CHOOSE FILES")] {
            assert!(host.app_mut().event(Action::Open(page), Event::Press));
            host.frame();
            assert!(shows(&host, word));
        }
    }
}

#[test]
fn the_send_clock_ticks_past_ten_minutes_and_stops_at_translated_zero() {
    let mut waiting = row("clock", TransferState::Offered);
    waiting.code = Some(3);
    waiting.expires_at = Some(1600);
    let mut snapshot = snapshot_with(vec![], vec![waiting]);
    snapshot.settings.reduced_motion = true;
    let mut host = open(&snapshot, DESK);
    let now = host.scene().now();
    let send = &mut host.app_mut().send;
    send.origin = Some((now, Duration::from_secs(1000)));
    send.code.get_or_insert_default().ready = Some(link::ReadyCode {
        code: "fixture".into(),
        generation: 3,
        expires_at: 1200,
        total: 1,
        names: vec!["clock.bin".into()],
    });
    send.dirty = true;
    let next = host.frame();
    assert!(shows(&host, "ENDS IN 10:00"));
    assert_eq!(next, Some(Duration::from_secs(1)));
    host.advance(Duration::from_secs(1));
    host.frame();
    assert!(shows(&host, "ENDS IN 9:59"));
    host.app_mut().view.as_mut().unwrap().languages = crate::native::tests::translated();
    host.advance(Duration::from_secs(599));
    let next = host.frame();
    assert!(shows(&host, "0:00 rămase"));
    assert_eq!(next, None);
}

#[test]
fn saved_devices_wrap_and_status_stays_below_presence_at_both_widths() {
    let mut atlas = peer("Atlas", true);
    atlas.statuses = ["In a meeting", "Muted"]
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
    let mut asleep = peer("Tablet", true);
    asleep.sleeping = true;
    let snapshot = snapshot_with(vec![atlas, asleep, peer("Studio", false)], vec![]);
    for size in SIZES {
        let mut host = open(&snapshot, size);
        assert!(
            labels(&host)
                .windows(3)
                .any(|line| line == ["Atlas", "ONLINE", "In a meeting +1"])
        );
        capture(&mut host, "send-saved", size);
        page_end(&mut host);
        assert!(shows(&host, "SLEEPING") && shows(&host, "OFFLINE"));
        assert!(!host.click_on(Role::Button, "Studio"));
        for name in ["Tablet", "Atlas"] {
            press(&mut host, name);
        }
        assert_eq!(host.app().send.chosen, ["id-Tablet", "id-Atlas"]);
        assert!(host.scene().described().iter().any(|r| r.target
            == Some(Action::Send(Act::Device(identity("id-Atlas"))))
            && r.value == Value::Selected(true)));
        press(&mut host, "Tablet");
        assert_eq!(host.app().send.chosen, ["id-Atlas"]);
        let mut gone = snapshot.clone();
        gone.peers[0].online = false;
        update(&mut host, &gone);
        host.app_mut()
            .event(Action::Send(Act::Scroll), Event::Scroll(Scroll::Home));
        host.frame();
        assert!(shows(&host, "A device you picked is not available"));
        assert!(!host.click_on(Role::Button, "CHOOSE FILES"));
        update(&mut host, &snapshot);
        assert!(host.find(Role::Button, "CHOOSE FILES").is_some());
    }
    let peers = (0..8).map(|i| peer(&format!("Device {i}"), true)).collect();
    let many = snapshot_with(peers, vec![]);
    for size in [(1100, 720), (900, 720), (700, 720), PHONE] {
        let mut host = open(&many, size);
        page_end(&mut host);
        let last = target(&host, Act::Device(identity("id-Device 7")));
        assert!(last.x + last.w <= size.0 as f32 && last.w >= 275.);
        let prior = target(&host, Act::Device(identity("id-Device 4")));
        assert!(prior.y < last.y, "the last device must wrap to another row");
    }
}

#[test]
fn a_device_replacing_a_pressed_card_is_not_selected() {
    let mut snapshot = snapshot_with(vec![peer("First", true), peer("Other", true)], vec![]);
    let mut host = open(&snapshot, DESK);
    let first = Act::Device(identity("id-First"));
    let (x, y) = point(&host, first);
    let finger = Pointer::Touch(1);
    host.press(finger, x, y);
    snapshot.peers.remove(0);
    update(&mut host, &snapshot);
    assert_eq!(point(&host, Act::Device(identity("id-Other"))), (x, y));
    host.release(finger, x, y);
    host.frame();
    assert!(host.app().send.chosen.is_empty());
    assert!(!host.app_mut().event(Action::Send(first), Event::Press));
    press(&mut host, "Other");
    assert_eq!(host.app().send.chosen, ["id-Other"]);
}

#[test]
fn files_join_once_refusals_are_counted_and_clear_removes_every_row() {
    let dir = tempfile::tempdir().unwrap();
    let first = file(dir.path(), "Brief.pdf", b"%PDF-1.6");
    let second = file(dir.path(), "Cover.jpg", b"image");
    let empty = file(dir.path(), "empty.bin", b"");
    for size in SIZES {
        let mut host = open(&snapshot_with(vec![peer("Atlas", true)], vec![]), size);
        assert!(offer(
            &mut host,
            &[
                first.clone(),
                dir.path().to_owned(),
                empty.clone(),
                first.clone(),
                dir.path().join("missing")
            ]
        ));
        assert!(shows(
            &host,
            "Left out: 1 is not a file, 1 could not be read, 1 is empty."
        ));
        assert!(shows(&host, "Brief.pdf") && !shows(&host, "empty.bin"));
        assert!(shows(&host, "NO DEVICE PICKED") && shows(&host, "A QR CODE"));
        capture(&mut host, "send-refused", size);
        assert!(offer(&mut host, &[second.clone(), first.clone()]));
        assert_eq!(
            host.app().send.files.paths.files(),
            &[first.clone(), second.clone()]
        );
        assert!(offer(&mut host, std::slice::from_ref(&empty)));
        assert_eq!(
            host.app().send.files.paths.files(),
            &[first.clone(), second.clone()]
        );
        press(&mut host, "Remove");
        assert_eq!(
            host.app().send.files.paths.files(),
            std::slice::from_ref(&first)
        );
        press(&mut host, "Clear the list");
        assert!(host.find(Role::Button, "CHOOSE FILES").is_some());
        assert!(!shows(&host, "Brief.pdf") && !shows(&host, "+ Add more files"));
    }
}

#[test]
fn the_intake_limit_bounds_the_nested_list_and_its_last_row_remains_reachable() {
    let dir = tempfile::tempdir().unwrap();
    let paths = (0..=intake::MOST_AT_ONCE)
        .map(|n| file(dir.path(), &format!("item-{n:03}.txt"), b"content"))
        .collect::<Vec<_>>();
    let mut host = window(&[]);
    assert!(offer(&mut host, &paths));
    assert_eq!(
        host.app().send.files.paths.files(),
        &paths[..intake::MOST_AT_ONCE]
    );
    assert!(shows(&host, "1 more than 500"));
    page_end(&mut host);
    let (x, y) = point(&host, Act::FilesScroll);
    host.wheel(x, y, Scroll::End);
    host.frame();
    assert!(shows(&host, "item-499.txt") && !shows(&host, "item-000.txt"));
    host.advance(std::time::Duration::from_secs(2));
    host.frame();
    let (lane, value, limit) = crate::native::tests::bar(&host, Action::Send(Act::FilesScroll));
    assert_eq!(value, limit);
    assert!(crate::native::tests::thumb(&host, lane).is_some());
    press(&mut host, "Remove");
    assert_eq!(host.app().send.files.paths.files().last(), paths.get(498));
}

#[test]
fn stale_recipients_cannot_send_and_reconnection_restores_the_configured_gesture() {
    for size in SIZES {
        let mut snapshot = snapshot_with(vec![peer("Atlas", true), peer("Mica", true)], vec![]);
        snapshot.staged_text = Some(draft("A short note\nwith two lines"));
        snapshot.settings.send_instantly = false;
        let mut host = open(&snapshot, size);
        assert!(shows(&host, "A short note with two lines"));
        page_end(&mut host);
        press(&mut host, "Atlas");
        press(&mut host, "Mica");
        host.app_mut()
            .event(Action::Send(Act::Scroll), Event::Scroll(Scroll::Home));
        host.frame();
        assert!(shows(&host, "HOLD TO SEND") && shows(&host, "2 DEVICES"));
        capture(&mut host, "send-ready", size);
        snapshot.peers[0].online = false;
        update(&mut host, &snapshot);
        assert!(shows(&host, "PICK AGAIN") && host.app().send.does().is_none());
        assert!(
            !host
                .app_mut()
                .event(Action::Send(Act::Portal), Event::Press)
        );
        snapshot.peers[0].online = true;
        snapshot.settings.send_instantly = true;
        update(&mut host, &snapshot);
        assert!(shows(&host, "TAP TO SEND"));
        assert_eq!(host.app().send.does(), Some(view::CircleDoes::TapToSend));
    }
}

#[test]
fn only_the_current_batch_is_shown_and_the_result_fades_without_erasing_history() {
    for size in SIZES {
        let mut snapshot = snapshot_with(
            vec![],
            vec![
                row("old", TransferState::Complete),
                row("current", TransferState::Running),
            ],
        );
        let mut host = open(&snapshot, size);
        assert!(!shows(&host, "old.bin") && !shows(&host, "current.bin"));
        host.app_mut()
            .send
            .practice(Vec::new(), None, vec!["current".into()]);
        host.frame();
        assert!(shows(&host, "SENDING") && shows(&host, "43%") && !shows(&host, "old.bin"));
        assert!(host.scene().described().iter().any(|region| matches!(
            region.value,
            Value::Number {
                value: 43.,
                min: 0.,
                max: 100.
            }
        )));
        assert!(host.app().send.does().is_none());
        capture(&mut host, "send-moving", size);
        press(&mut host, "Minimize");
        assert!(shows(&host, "1 file · 43% of") && !shows(&host, "Cancel"));
        press(&mut host, "Expand");
        snapshot.transfers[1].state = TransferState::Failed {
            reason: "Interrupted".into(),
        };
        update(&mut host, &snapshot);
        assert!(
            shows(&host, "STOPPED") && shows(&host, "0/1") && shows(&host, "FAILED · Interrupted")
        );
        capture(&mut host, "send-stopped", size);
        host.advance(Duration::from_millis(view::RESULT_SHOWN_MS + view::FADE_MS));
        host.frame();
        assert!(shows(&host, "CHOOSE FILES") && !shows(&host, "STOPPED"));
        press(&mut host, "✕");
        assert!(!shows(&host, "current.bin"));
        assert_eq!(host.app().view.as_ref().unwrap().transfers.len(), 2);
    }
}

#[test]
fn tutorial_uses_its_picker_and_recipient_and_a_stray_or_lost_press_never_selects() {
    let mut host = window(&[("Atlas", true)]);
    host.app_mut().send.practice(Vec::new(), None, vec![]);
    host.frame();
    let (x, y) = point(&host, Act::Portal);
    host.press(Pointer::Mouse, x, y);
    host.move_to(Pointer::Mouse, x + view::TAP_SLOP + 2., y);
    host.release(Pointer::Mouse, x, y);
    host.press(Pointer::Mouse, x, y);
    host.focus(false);
    host.focus(true);
    host.release(Pointer::Mouse, x, y);
    assert_eq!(host.app_mut().send.wishes().count(), 0);
    invoke(&mut host);
    assert!(matches!(
        host.app_mut().send.wishes().next(),
        Some(Wish::Pick)
    ));
    press(&mut host, "Atlas");
    assert!(matches!(host.app_mut().send.wishes().next(),Some(Wish::Peer(id)) if id == "id-Atlas"));
    assert!(host.app().send.files.names.is_empty());
}
