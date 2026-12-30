//! Boundary cases with no access to the machine's dialogs or clipboard.
use super::*;
use crate::link::Platform;
use std::sync::atomic::{AtomicUsize, Ordering};

fn rejecting(mut snapshot: Snapshot, blocked: bool) -> (Arc<Session>, Arc<AtomicUsize>) {
    snapshot.settings.tutorial_seen = true;
    let (snapshots, receiver) = tokio::sync::watch::channel(Arc::new(snapshot));
    let (client, mut commands) = Client::local(receiver);
    let count = Arc::new(AtomicUsize::new(0));
    let asked = count.clone();
    let rt = runtime();
    rt.spawn(async move {
        let _snapshots = snapshots;
        while commands
            .answer_next(|command| match command {
                Command::BeginFilesInvitation { .. } => {
                    asked.fetch_add(1, Ordering::Relaxed);
                    Some(Err("The selection is too large"))
                }
                Command::QueueFiles { .. }
                | Command::QueueText { .. }
                | Command::ClearStagedText { .. } => {
                    asked.fetch_add(1, Ordering::Relaxed);
                    Some(Err("Not ready."))
                }
                _ => None,
            })
            .await
        {}
    });
    let mut session = Session::over(client.clone(), rt);
    if blocked {
        let link = session
            .link
            .as_ref()
            .unwrap()
            .over_local(client, link::READ_ONLY);
        Arc::get_mut(&mut session).unwrap().link = Ok(link);
    }
    (session, count)
}

#[test]
fn a_window_that_refuses_input_never_opens_the_picker_reads_the_clipboard_or_admits_a_drop() {
    let (mut session, count) = rejecting(snapshot_with(vec![], vec![]), true);
    let attempts = Arc::new(AtomicUsize::new(0));
    let asked = attempts.clone();
    Arc::get_mut(&mut session).unwrap().platform = Platform {
        file_picker: Some(link::FilePicker {
            picked: peersus_net::picked::Picked::new(Default::default()),
            open: Arc::new(move |_| {
                asked.fetch_add(1, Ordering::Relaxed);
            }),
        }),
        ..Default::default()
    };
    let mut host = connected(session, DESK);
    invoke(&mut host);
    assert!(shows(&host, link::READ_ONLY));
    let asked = attempts.clone();
    host.app_mut().send.bridge.clipboard = Some(Box::new(move || {
        asked.fetch_add(1, Ordering::Relaxed);
        (vec![], Some("not to be read".into()))
    }));
    host.key(Keystroke::new(KeyValue::Character("V")).modifiers(xen::Modifiers::CONTROL));
    host.frame();
    let dir = tempfile::tempdir().unwrap();
    let path = file(dir.path(), "never-offered", b"data");
    assert!(offer(&mut host, &[path]));
    assert!(host.app().send.files.names.is_empty());
    assert!(host.app().send.bridge.clipboard.is_some());
    assert_eq!(attempts.load(Ordering::Relaxed), 0);
    assert_eq!(count.load(Ordering::Relaxed), 0);
}

#[test]
fn a_refused_code_is_not_drawn_and_rejected_sends_count_files_and_text_separately() {
    let dir = tempfile::tempdir().unwrap();
    let path = file(dir.path(), "selection.txt", b"file");
    let mut snapshot = snapshot_with(vec![peer("Atlas", true)], vec![]);
    snapshot.settings.send_instantly = true;
    let (session, asked) = rejecting(snapshot.clone(), false);
    let mut host = connected(session, DESK);
    assert!(offer(&mut host, std::slice::from_ref(&path)));
    until(&mut host, "first listing", |h| shows(h, "selection.txt"));
    invoke(&mut host);
    until(&mut host, "refused code", |h| {
        shows(h, "The selection is too large")
    });
    assert!(host.find(Role::Image, "A QR CODE").is_none());
    assert!(!shows(&host, "selection.txt"));
    press(&mut host, "Atlas");
    assert!(offer(&mut host, &[path]));
    until(&mut host, "second listing", |h| shows(h, "TAP TO SEND"));
    invoke(&mut host);
    until(&mut host, "files refused", |h| {
        shows(h, "1 selected files could not be offered.")
    });
    assert_eq!(asked.load(Ordering::Relaxed), 2);
    snapshot.staged_text = Some(draft("Unchanged on refusal"));
    let (session, asked) = rejecting(snapshot, false);
    let mut host = connected(session, DESK);
    page_end(&mut host);
    press(&mut host, "Atlas");
    invoke(&mut host);
    until(&mut host, "item refused", |h| {
        shows(h, "1 selected items could not be offered.")
    });
    assert!(shows(&host, "Unchanged on refusal"));
    assert_eq!(
        asked.load(Ordering::Relaxed),
        1,
        "a stale text serial must not become a QueueText"
    );
}

/// A hand that rests says nothing. Of a mouse and a pen that is a hold that goes on; of a finger it may be one whose lifting was lost.
#[test]
fn a_mouse_or_a_pen_that_rests_goes_on_holding_to_send() {
    for (pointer, sent) in [
        (Pointer::Mouse, 1),
        (Pointer::Pen, 1),
        (Pointer::Touch(1), 0),
    ] {
        let mut snapshot = snapshot_with(vec![peer("Atlas", true)], vec![]);
        snapshot.staged_text = Some(draft("A short note"));
        snapshot.settings.send_instantly = false;
        let (session, asked) = rejecting(snapshot, false);
        let mut host = connected(session, DESK);
        press(&mut host, "Atlas");
        assert_eq!(host.app().send.does(), Some(view::CircleDoes::HoldToSend));
        let (x, y) = point(&host, Act::Portal);
        // Turned by the frame that hands it over, before anybody answers.
        let lap = host.app().send.lap;
        host.press(pointer, x, y);
        for _ in 0..view::CONFIRM_MS / 100 + 3 {
            host.frame();
            host.advance(Duration::from_millis(100));
        }
        host.release(pointer, x, y);
        assert_eq!(host.app().send.lap != lap, sent > 0, "{pointer:?}");
        if sent > 0 {
            until(&mut host, "the send that was refused", |_| {
                asked.load(Ordering::Relaxed) > 0
            });
        }
        host.frame();
        assert_eq!(asked.load(Ordering::Relaxed), sent, "{pointer:?}");
    }
}

#[test]
fn a_new_selection_replaces_a_result_immediately_and_a_running_batch_folds_with_prepared_rows() {
    let dir = tempfile::tempdir().unwrap();
    let path = file(dir.path(), "new.txt", b"new file");
    let mut snapshot = snapshot_with(vec![], vec![row("old", TransferState::Running)]);
    let mut host = open(&snapshot, DESK);
    host.app_mut().send.ids = vec!["old".to_owned()];
    update(&mut host, &snapshot);
    assert!(offer(&mut host, std::slice::from_ref(&path)));
    page_end(&mut host);
    assert!(shows(&host, "new.txt") && shows(&host, "old.bin"));
    press(&mut host, "Minimize");
    assert!(!shows(&host, "new.txt") && !shows(&host, "Clear the list"));
    press(&mut host, "Expand");
    page_end(&mut host);
    press(&mut host, "Clear the list");
    snapshot.transfers[0].state = TransferState::Complete;
    update(&mut host, &snapshot);
    assert!(shows(&host, "1 SENT"));
    assert!(offer(&mut host, &[path]));
    assert!(shows(&host, "TAP FOR") && !shows(&host, "1 SENT") && !shows(&host, "old.bin"));
}

#[test]
fn reduced_motion_keeps_a_clipped_device_status_readable_without_a_running_glide() {
    let mut atlas = peer("Atlas", true);
    let message = "This status belongs below the online caption when the card is narrow";
    atlas.statuses.push(StatusInfo {
        key: StatusKey {
            plugin: PluginId::new("fixture").unwrap(),
            id: StatusId::new("status").unwrap(),
        },
        label: StatusLabel::new(message).unwrap(),
    });
    let mut snapshot = snapshot_with(vec![atlas], vec![]);
    snapshot.settings.reduced_motion = true;
    for size in SIZES {
        let mut host = open(&snapshot, size);
        let atlas = Act::Device(identity("id-Atlas"));
        let before = target(&host, atlas);
        assert!(!shows(&host, message));
        let (x, y) = point(&host, atlas);
        host.press(Pointer::Touch(1), x, y);
        host.frame();
        assert!(shows(&host, message));
        assert!(target(&host, atlas).h > before.h);
        host.leave(Pointer::Touch(1), x, y);
        host.frame();
        assert_eq!(target(&host, atlas).h, before.h);
        assert!(host.app().send.chosen.is_empty());
    }
}

#[test]
fn the_active_qr_sparks_have_a_static_reduced_frame_and_a_bounded_cycle() {
    let start = spark_frame(Duration::ZERO, false);
    assert_eq!(start, view::FUSE_PARTICLE_FRAMES);
    assert_eq!(spark_frame(Duration::from_millis(450), false), start + 30);
    assert_eq!(spark_frame(Duration::from_millis(900), false), start);
    assert_eq!(spark_frame(Duration::from_millis(450), true), start);
}

#[test]
fn a_saved_device_stays_selected_when_the_page_reopens_but_the_old_files_do_not() {
    let mut snapshot = snapshot_with(vec![peer("Studio", true)], vec![]);
    snapshot.settings.theme = peersus_core::config::Theme::Light;
    snapshot.settings.reduced_motion = true;
    let dir = tempfile::tempdir().unwrap();
    let path = file(dir.path(), "flyer.pdf", b"%PDF-1.6\n");
    for size in SIZES {
        let mut host = open(&snapshot, size);
        press(&mut host, "Studio");
        capture(&mut host, "send-light", size);
        assert!(offer(&mut host, std::slice::from_ref(&path)));
        assert!(shows(&host, "HOLD TO SEND"));
        host.app_mut()
            .event(Action::Open(Page::Peers), Event::Press);
        host.frame();
        host.app_mut().event(Action::Open(Page::Send), Event::Press);
        host.frame();
        assert!(shows(&host, "CHOOSE FILES") && !shows(&host, "flyer.pdf"));
        let device = host.find(Role::Button, "Studio").unwrap();
        assert_eq!(device.value, Value::Selected(true));
    }
}

#[test]
fn an_early_lift_a_moved_press_and_focus_loss_always_clear_the_hold_fill() {
    let mut snapshot = snapshot_with(vec![peer("Atlas", true)], vec![]);
    snapshot.settings.send_instantly = false;
    snapshot.staged_text = Some(draft("only on a complete hold"));
    for size in SIZES {
        let mut host = open(&snapshot, size);
        page_end(&mut host);
        press(&mut host, "Atlas");
        host.app_mut()
            .event(Action::Send(Act::Scroll), Event::Scroll(Scroll::Home));
        host.frame();
        let portal = target(&host, Act::Portal);
        let (x, y) = point(&host, Act::Portal);
        let fill = |host: &Window| {
            host.scene().primitives.iter().any(|primitive| {
            matches!(primitive,Primitive::Quad{rect,..} if (rect.w-portal.w/2.).abs()<1. && (rect.x+rect.w/2.-x).abs()<1. && (rect.y+rect.h/2.-y).abs()<1.)
        })
        };
        for path in 0..3 {
            host.press(Pointer::Mouse, x, y);
            host.frame();
            host.advance(Duration::from_millis(view::CONFIRM_MS / 2));
            host.frame();
            assert!(fill(&host));
            match path {
                0 => {
                    capture(&mut host, "send-holding", size);
                    host.release(Pointer::Mouse, x, y);
                }
                1 => {
                    host.move_to(Pointer::Mouse, x + view::TAP_SLOP + 1., y);
                    host.release(Pointer::Mouse, x, y);
                }
                _ => {
                    host.focus(false);
                    host.focus(true);
                }
            }
            host.frame();
            assert!(!fill(&host));
            assert!(shows(&host, "HOLD TO SEND") && shows(&host, "only on a complete hold"));
        }
    }
}

#[test]
fn portal_uses_the_host_contact_clock_and_round_hit_area_at_every_zoom() {
    for scale in [0.75, 1., 1.5, 2.] {
        let mut snapshot = snapshot_with(vec![], vec![]);
        snapshot.settings.scale = scale;
        let mut host = open(&snapshot, ((1200. * scale) as u32, (780. * scale) as u32));
        host.app_mut().send.practice(Vec::new(), None, vec![]);
        host.frame();
        let rect = target(&host, Act::Portal);
        let (x, y) = point(&host, Act::Portal);
        for (ms, inside, chooses) in [
            (29, true, false),
            (30, true, true),
            (499, true, true),
            (500, true, false),
            (90, false, false),
        ] {
            let (x, y) = if inside {
                (x, y)
            } else {
                (rect.x + 1., rect.y + 1.)
            };
            host.press(Pointer::Mouse, x, y);
            host.frame();
            host.advance(Duration::from_millis(ms));
            host.release(Pointer::Mouse, x, y);
            host.frame();
            assert_eq!(
                matches!(host.app_mut().send.wishes().next(), Some(Wish::Pick)),
                chooses,
                "{ms} ms at {scale}x"
            );
        }
    }
}

#[test]
fn the_bird_of_a_picked_card_moves_inside_it_and_rests_behind_another_window() {
    let mut snapshot = snapshot_with(vec![peer("Atlas", true), peer("Basil", true)], vec![]);
    snapshot.settings.reduced_motion = false;
    let mut host = open(&snapshot, DESK);
    page_end(&mut host);
    let card = host.find(Role::Button, "Atlas").unwrap().bounds;
    let shapes = |host: &Window| -> Vec<Rect> {
        let primitives = host.scene().primitives.iter();
        primitives
            .filter_map(|primitive| match primitive {
                Primitive::Shape { rect, .. }
                    if rect.x > card.x + card.w / 2.
                        && rect.x < card.x + card.w
                        && rect.y > card.y - 40. =>
                {
                    Some(*rect)
                }
                _ => None,
            })
            .collect()
    };
    assert!(shapes(&host).is_empty());
    press(&mut host, "Atlas");
    for at in 0..24 {
        host.advance(Duration::from_millis(100));
        host.frame();
        capture(&mut host, &format!("send-bird-{at:02}"), DESK);
        let bird = shapes(&host);
        assert!(at < 3 || !bird.is_empty(), "the bird has come and stays");
        for rect in bird {
            assert!(rect.x + rect.w <= card.x + card.w + birds::PERCH && rect.y >= card.y - 12.);
        }
    }
    host.focus(false);
    host.frame();
    let rests = shapes(&host);
    host.advance(Duration::from_millis(700));
    host.frame();
    assert_eq!(shapes(&host), rests);
}
