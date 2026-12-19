use super::*;
use crate::{
    native::{
        App,
        peers::tests::{capture, local},
        tests::{named, shot_at, window},
    },
    view::{HistoryAction, Phase, tests::snapshot_with},
};
use peersus_core::model::{
    PeerId, ReceivedText, Transfer, TransferItem, TransferState, TransferText,
};
use std::time::Duration;
use xen::{Headless, Primitive, Render};

const DESK: (u32, u32) = (1200, 780);
const PHONE: (u32, u32) = (420, 900);

fn file(name: &str, phase: Phase, incoming: bool) -> Progress {
    let mut item = view::sample_offer(1).offer;
    item.id = format!("transfer-{name}");
    item.name = name.to_owned();
    item.peer = "alias-of-peer".into();
    item.from = Some("Studio laptop".into());
    item.incoming = incoming;
    item.expires_at = None;
    item.percent = if phase == Phase::Done { 100 } else { 40 };
    item.phase = phase;
    item
}

fn history() -> Vec<Progress> {
    let mut received = file("photo.jpg", Phase::Done, true);
    received.saved_as = Some("Album/photo.jpg".into());
    received.placed = true;
    vec![
        file("old.txt", Phase::Cancelled, false),
        file("slides.pdf", Phase::Moving, false),
        file("notes.zip", Phase::Failed("Peer disconnected".into()), true),
        received,
    ]
}

fn open(items: Vec<Progress>, size: (u32, u32)) -> Headless<App> {
    let mut view = View::of(&snapshot_with(vec![], vec![]));
    view.transfers = items;
    view.settings.resume_transfers = true;
    let mut host = Headless::new(App::showing(view), size.0, size.1);
    host.frame();
    assert!(host.click_on(Role::Tab, "TRANSFERS"));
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
    let region = host.find(Role::Button, name);
    assert!(
        host.click_on(Role::Button, name),
        "missing button {name} at {region:?}"
    );
    host.frame();
}

fn find(host: &mut Headless<App>, query: &str) {
    assert!(host.click_on(Role::TextField, "Search transfers"));
    host.type_text(query);
    host.frame();
}

#[test]
fn desktop_history_keeps_the_empty_running_group_between_header_and_rows() {
    let host = open(vec![file("done", Phase::Done, false)], DESK);
    let clear = host.find(Role::Button, "Clear").unwrap().bounds;
    let row = host
        .scene()
        .primitives
        .iter()
        .find_map(|primitive| match primitive {
            Primitive::Quad { rect, .. }
                if rect.h == view::HISTORY_ROW_HEIGHT && rect.w > clear.w && rect.y > clear.y =>
            {
                Some(*rect)
            }
            _ => None,
        })
        .unwrap();
    assert_eq!(row.y - clear.y - clear.h, 20.);
}

#[test]
fn a_record_starts_with_live_cards_then_the_newest_history_first_at_both_widths() {
    for (size, label) in [(DESK, "transfers-page"), (PHONE, "transfers-phone")] {
        let mut host = open(history(), size);
        if size == PHONE {
            let search = host
                .find(Role::TextField, "Search transfers")
                .unwrap()
                .bounds;
            let filters = host.find(Role::Button, "Done").unwrap().bounds;
            let clear = host.find(Role::Button, "Clear").unwrap().bounds;
            assert!(clear.y > filters.y + filters.h);
            assert_eq!(
                filters.y - search.y - search.h,
                view::Form::Compact.page_section_gap()
            );
            let scene = host.scene();
            assert!(scene.primitives.iter().any(|primitive| matches!(primitive,
                Primitive::Text { range, y, size, color, .. }
                    if scene.text.get(range.clone()) == Some("TRANSFERS") && *y < search.y
                    && *size == 12. && *color == ink(host.app().palette().muted))));
        }
        let names: Vec<_> = words(&host)
            .into_iter()
            .filter(|word| {
                word.ends_with(".pdf")
                    || word.ends_with(".jpg")
                    || word.ends_with(".zip")
                    || word.ends_with(".txt")
            })
            .collect();
        assert_eq!(names, ["slides.pdf", "photo.jpg", "notes.zip", "old.txt"]);
        assert!(shows(&host, "OUTGOING · 40%") && shows(&host, "INCOMING · DONE"));
        assert!(shows(&host, "FAILED · Peer disconnected") && shows(&host, "OUTGOING · CANCELLED"));
        assert_eq!(
            host.find(Role::Button, "Cancel").unwrap().target,
            Some(row(rows::slot("transfer-slides.pdf"), RowAct::Cancel))
        );
        assert_eq!(
            host.find(Role::Button, "Pause").unwrap().target,
            Some(row(rows::slot("transfer-slides.pdf"), RowAct::Pause))
        );
        // A file that arrived is its own control: there is no button beside its name.
        assert!(host.find(Role::Button, "Open folder").is_none());
        assert!(host.find(Role::Button, "Open").is_none());
        let opened = host.find(Role::Button, "Open: photo.jpg");
        assert_eq!(opened.is_some(), view::OPENS_FILES != view::Opens::Nothing);
        if let Some(opened) = opened {
            assert_eq!(
                opened.target,
                Some(row(
                    rows::slot("transfer-photo.jpg"),
                    RowAct::File(HistoryAction::OpenFile)
                ))
            );
            assert_eq!(opened.bounds.h, view::HISTORY_ROW_HEIGHT);
        }
        let bar = host
            .find(Role::Group, "slides.pdf")
            .expect("described progress");
        assert_eq!(
            bar.value,
            Value::Number {
                value: 40.,
                min: 0.,
                max: 100.
            }
        );
        let rect = bar.bounds;
        let pixel =
            |x: f32| (rect.y + 2.) as usize * size.0 as usize + (rect.x + rect.w * x) as usize;
        let active = ink(host.app().palette().send);
        let pixels = host.pixels();
        assert_eq!(pixels[pixel(0.35)] & 0x00ff_ffff, active);
        assert_ne!(pixels[pixel(0.45)] & 0x00ff_ffff, active);
        shot_at(&mut host, label, size);
    }
}

#[test]
fn browsing_filters_sideways_leaves_the_phone_header_and_page_in_place() {
    let mut host = open(history(), PHONE);
    let before = host.find(Role::Button, "Done").unwrap().bounds;
    assert!(host.wheel_by(before.x + 5., before.y + 5., (42., 0.), true));
    host.frame();
    host.advance(Duration::from_millis(view::Motion::DURATION_MS));
    host.frame();
    let after = host.find(Role::Button, "Done").unwrap().bounds;
    assert!(after.x < before.x);
    assert_eq!(after.y, before.y);
    let (lane, offset, _) = crate::native::tests::bar(&host, target(Act::Filters));
    assert_eq!(offset, before.x - after.x);
    assert!(lane.y >= after.y + after.h);
    let thumb = crate::native::tests::thumb(&host, lane).unwrap();
    let pointer = xen::Pointer::Mouse;
    let y = thumb.y + thumb.h / 2.;
    host.press(pointer, thumb.x + 5., y);
    host.move_to(pointer, lane.x, y);
    host.release(pointer, lane.x, y);
    host.frame();
    assert_eq!(host.find(Role::Button, "Done").unwrap().bounds, before);
    assert!(host.find(Role::Button, "Settings").is_some());
}

#[test]
fn history_is_bounded_after_search_and_keeps_all_active_matches() {
    let mut items = vec![file("match-active", Phase::Moving, false)];
    for i in 0..=view::HISTORY_ROWS_MADE {
        items.push(file(&format!("match-{i}"), Phase::Done, true));
        items.push(file(&format!("other-{i}"), Phase::Done, true));
    }
    items.push(file("match-waiting", Phase::Waiting, false));
    let mut host = open(items, DESK);
    find(&mut host, "match");
    let app = host.app();
    let rows = app.transfers.found(app.view.as_ref().unwrap());
    assert_eq!(
        rows.going
            .iter()
            .map(|row| row.name.as_str())
            .collect::<Vec<_>>(),
        ["match-active", "match-waiting"]
    );
    assert_eq!(rows.history.len(), view::HISTORY_ROWS_MADE);
    assert_eq!(
        rows.history.first().unwrap().name,
        format!("match-{}", view::HISTORY_ROWS_MADE)
    );
    assert_eq!(rows.history.last().unwrap().name, "match-1");
    press(&mut host, "Active");
    assert!(host.find(Role::Button, "Clear").is_none());
}

#[test]
fn search_and_chips_only_filter_and_the_offscreen_chip_is_reachable() {
    for size in [DESK, PHONE] {
        let mut host = open(history(), size);
        find(&mut host, "  PHOto ");
        assert!(shows(&host, "photo.jpg") && !shows(&host, "slides.pdf"));
        press(&mut host, "Active");
        assert!(shows(&host, "No transfer matches."));
        assert!(host.find(Role::Button, "Clear").is_none());
        assert_eq!(host.app().view.as_ref().unwrap().transfers, history());
        press(&mut host, "Done");
        assert!(shows(&host, "photo.jpg"));
        assert!(!shows(&host, "old.txt"));
        capture(&mut host, "transfers-search", size);
        let mut host = open(history(), size);
        let all = host.find(Role::Button, "All").unwrap().bounds;
        host.wheel(all.x + 5., all.y + 5., Scroll::End);
        host.frame();
        press(&mut host, "Outgoing");
        assert!(
            shows(&host, "old.txt") && shows(&host, "slides.pdf") && !shows(&host, "notes.zip")
        );
        press(&mut host, "Incoming");
        assert!(!shows(&host, "old.txt") && shows(&host, "photo.jpg") && shows(&host, "notes.zip"));
        capture(&mut host, "transfers-filter", size);
    }
    let mut host = open(history(), DESK);
    press(&mut host, "Stopped");
    assert!(shows(&host, "old.txt") && shows(&host, "notes.zip") && !shows(&host, "slides.pdf"));
    find(&mut host, "ALIAS-of");
    assert!(shows(&host, "old.txt"));
    let mut host = open(history(), DESK);
    find(&mut host, "stuDIO");
    assert!(shows(&host, "slides.pdf"));
}

#[test]
fn the_empty_record_differs_from_an_empty_search_and_a_clear_always_asks_twice() {
    let mut empty = window(&[]);
    assert!(empty.click_on(Role::Tab, "TRANSFERS"));
    empty.frame();
    assert!(shows(&empty, "Nothing has been sent or received yet."));
    assert!(empty.find(Role::Button, "Clear").is_none());
    for size in [DESK, PHONE] {
        let mut host = open(history(), size);
        press(&mut host, "Clear");
        assert!(host.find(Role::Button, "Clear them?").is_some());
        capture(&mut host, "transfers-clear", size);
        press(&mut host, "Keep");
        assert!(host.find(Role::Button, "Clear them?").is_none());
        press(&mut host, "Clear");
        press(&mut host, "Clear them?");
        assert!(host.find(Role::Button, "Clear").is_some());
        assert_eq!(host.app().view.as_ref().unwrap().transfers, history());
        press(&mut host, "Clear");
        host.app_mut()
            .view
            .as_mut()
            .unwrap()
            .transfers
            .retain(|item| !item.phase.is_over());
        host.frame();
        assert_eq!(host.app().transfers.clear, Confirm::Idle);
        assert!(host.find(Role::Button, "Clear").is_none());
        assert!(shows(&host, "slides.pdf"));
    }
}

#[test]
fn the_percent_moves_with_each_snapshot_but_its_elapsed_line_only_once_a_second() {
    let mut transfer = moving();
    let mut host = open(vec![view::progress(&transfer)], DESK);
    let before = words(&host)
        .into_iter()
        .find(|line| line.ends_with("elapsed"))
        .unwrap()
        .to_owned();
    assert!(before.contains("2.0 KB of 8.0 KB"));
    transfer.completed_bytes = 6 * 1024;
    host.app_mut().view.as_mut().unwrap().transfers[0] = view::progress(&transfer);
    let next = host.frame().unwrap();
    assert!(shows(&host, "75%") && shows(&host, &before));
    assert!(next <= Duration::from_secs(1));
    host.advance(Duration::from_secs(1));
    assert!(host.needs_frame());
    host.frame();
    assert!(shows(&host, "6.0 KB of 8.0 KB") && !shows(&host, &before));
    host.app_mut().view.as_mut().unwrap().transfers[0].phase = Phase::Done;
    host.frame();
    assert!(!shows(&host, "elapsed"));
    assert!(host.find(Role::Button, "Cancel").is_none());
}

#[test]
fn waiting_offers_and_resumable_rows_have_different_actions_and_recheck_their_phase() {
    for size in [DESK, PHONE] {
        let mut host = open(
            vec![
                file("wait", Phase::Waiting, true),
                file("sleep", Phase::Paused, false),
                file("broken", Phase::Interrupted, false),
            ],
            size,
        );
        assert!(
            shows(&host, "WAITING FOR APPROVAL")
                && shows(&host, "WAITING TO CONTINUE")
                && shows(&host, "PAUSED")
        );
        let accept = host
            .scene()
            .described()
            .iter()
            .find(|r| r.target == Some(row(rows::slot("transfer-wait"), RowAct::Accept)))
            .unwrap()
            .bounds;
        host.click(accept.x + accept.w * 0.5, accept.y + accept.h * 0.5);
        host.frame();
        assert!(shows(&host, "Could not accept transfer"));
        // The separate record header and filters leave the last action
        // below the fold on desktop as well as in a short phone window.
        if size == DESK {
            host.wheel(300., 425., Scroll::End);
            host.frame();
        }
        assert_eq!(
            named(&host, Role::Button)
                .iter()
                .filter(|label| *label == "Continue")
                .count(),
            2
        );
        assert!(host.find(Role::Button, "Pause").is_none());
        host.wheel(300., 425., Scroll::End);
        host.frame();
        capture(&mut host, "transfers-actions", size);
        press(&mut host, "Continue");
        assert_eq!(
            host.app().view.as_ref().unwrap().transfers[2].phase,
            Phase::Interrupted
        );
        assert!(!host.app_mut().event(
            row(rows::slot("transfer-wait"), RowAct::Continue),
            Event::Press
        ));
        assert!(!host.app_mut().event(
            row(rows::slot("transfer-broken"), RowAct::Accept),
            Event::Press
        ));
        assert!(
            !host
                .app_mut()
                .event(row(rows::slot("gone"), RowAct::Cancel), Event::Press)
        );
    }
    let mut host = open(vec![file("short", Phase::Moving, false)], DESK);
    host.app_mut().view.as_mut().unwrap().transfers[0].bytes = 1;
    host.frame();
    assert!(host.find(Role::Button, "Pause").is_none());
    assert!(!host.app_mut().event(
        row(rows::slot("transfer-short"), RowAct::Pause),
        Event::Press
    ));
    press(&mut host, "Cancel");
    assert!(shows(&host, "short"));
}

#[test]
fn history_text_is_previewed_and_searched_but_actions_only_run_on_a_press() {
    let mut item = file("", Phase::Done, true);
    item.item = TransferItem::Text {
        received: Some(ReceivedText {
            text: TransferText::try_from("  https://example.invalid/path  ".to_owned()).unwrap(),
            dismissed: true,
        }),
    };
    for size in [DESK, PHONE] {
        let mut host = open(vec![item.clone()], size);
        assert!(shows(&host, "Text from Studio laptop"));
        assert!(shows(&host, "https://example.invalid/path"));
        assert!(!shows(&host, crate::link::READ_ONLY));
        assert!(
            host.find(Role::Button, "Open").is_some() && host.find(Role::Button, "Copy").is_some()
        );
        find(&mut host, "PATH");
        assert!(shows(&host, "Text from Studio laptop"));
        press(&mut host, "Copy");
        assert!(shows(&host, crate::link::READ_ONLY));
        press(&mut host, "Open");
        assert!(shows(&host, crate::link::READ_ONLY));
        capture(&mut host, "transfers-text", size);
        let item = &mut host.app_mut().view.as_mut().unwrap().transfers[0];
        item.item = TransferItem::Text {
            received: Some(ReceivedText {
                text: TransferText::try_from("The path is a note, not a URL".to_owned()).unwrap(),
                dismissed: true,
            }),
        };
        host.frame();
        assert!(host.find(Role::Button, "Open").is_none());
        assert!(host.find(Role::Button, "Copy").is_some());
    }
}

#[test]
fn the_history_limit_applies_after_search_and_the_last_made_row_can_be_scrolled_to() {
    let files = (0..view::HISTORY_ROWS_MADE + 1)
        .map(|i| file(&format!("archive-{i:03}.dat"), Phase::Done, false))
        .collect();
    let mut host = open(files, DESK);
    assert!(shows(&host, "archive-100.dat") && !shows(&host, "archive-001.dat"));
    assert!(
        host.app_mut()
            .event(target(Act::Scroll), Event::Scroll(Scroll::End))
    );
    host.frame();
    assert!(shows(&host, "archive-001.dat") && !shows(&host, "archive-000.dat"));
    assert!(
        host.app_mut()
            .event(target(Act::Scroll), Event::Scroll(Scroll::Home))
    );
    host.frame();
    find(&mut host, "archive-000");
    assert!(shows(&host, "archive-000.dat"));
}

#[test]
fn receive_groups_by_device_and_minimizing_does_not_change_the_transfers_page() {
    let mut first = file("draft.zip", Phase::Moving, false);
    first.from = Some("Home tablet".into());
    let mut second = file("sound.wav", Phase::Paused, false);
    second.peer = "another".into();
    second.from = Some("Desk monitor".into());
    let batch = vec![first, second];
    for size in [DESK, PHONE] {
        let mut host = open(batch.clone(), size);
        assert!(host.click_on(Role::Tab, "RECEIVE"));
        host.frame();
        host.advance(Duration::from_secs(2));
        host.frame();
        host.wheel(230., 340., Scroll::End);
        host.frame();
        capture(&mut host, "transfers-batch", size);
        assert!(shows(&host, "Home tablet") && shows(&host, "Desk monitor"));
        assert!(shows(&host, "draft.zip") && shows(&host, "sound.wav"));
        press(&mut host, "Minimize");
        assert!(host.find(Role::Button, "Cancel").is_none());
        assert!(shows(&host, &view::folded_line(&batch).unwrap()));
        capture(&mut host, "transfers-folded", size);
        press(&mut host, "Expand");
        host.wheel(230., 340., Scroll::End);
        host.frame();
        assert!(host.find(Role::Button, "Continue").is_some());
        assert!(host.click_on(Role::Tab, "TRANSFERS"));
        host.frame();
        assert!(shows(&host, "draft.zip") && shows(&host, "sound.wav"));
        assert_eq!(host.app().view.as_ref().unwrap().transfers, batch);
    }
}

#[test]
fn hiding_a_finished_batch_on_receive_keeps_the_complete_searchable_record() {
    for size in [DESK, PHONE] {
        let mut host = open(vec![file("received.bin", Phase::Done, true)], size);
        assert!(host.click_on(Role::Tab, "RECEIVE"));
        host.frame();
        host.advance(Duration::from_secs(2));
        host.wheel(220., 320., Scroll::End);
        host.frame();
        assert!(shows(&host, "received.bin"));
        let close = host
            .find(Role::Button, "✕")
            .expect("hide finished transfers");
        assert!(!words(&host).contains(&"✕"));
        assert!(host.scene().primitives.iter().any(|primitive| matches!(primitive, Primitive::Shape { rect, .. } if rect.x >= close.bounds.x && rect.y >= close.bounds.y && rect.x + rect.w <= close.bounds.x + close.bounds.w && rect.y + rect.h <= close.bounds.y + close.bounds.h)));
        capture(&mut host, "transfers-done", size);
        press(&mut host, "✕");
        assert!(!shows(&host, "received.bin"));
        assert!(host.click_on(Role::Tab, "TRANSFERS"));
        host.frame();
        assert!(shows(&host, "received.bin"));
    }
}

fn moving() -> Transfer {
    Transfer {
        id: "live".into(),
        peer: PeerId("local".into()),
        peer_name: None,
        name: "report.zip".into(),
        folders: Vec::new(),
        bytes: 8 * 1024,
        completed_bytes: 2 * 1024,
        incoming: false,
        state: TransferState::Running,
        started_at: 20,
        code: None,
        expires_at: None,
        item: TransferItem::File,
        saved_as: None,
        placed_at: None,
    }
}

#[test]
fn transfer_controls_address_the_original_ids_and_clear_is_asked_only_after_confirmation() {
    let mut large = moving();
    large.bytes = 48 * 1024 * 1024;
    let mut paused = large.clone();
    paused.state = TransferState::Paused;
    paused.id = "hold".into();
    paused.name = "paused.bin".into();
    let mut history = large.clone();
    history.state = TransferState::Complete;
    history.id = "receipt".into();
    history.name = "saved.bin".into();
    history.incoming = true;
    history.saved_as = Some("folder/saved.bin".into());
    let mut snapshot = snapshot_with(vec![], vec![history, large, paused]);
    snapshot.settings.nearby_send = false;
    snapshot.settings.resume_transfers = true;
    let (mut host, owner) = local(snapshot, Page::Transfers, Default::default());
    press(&mut host, "Clear");
    press(&mut host, "Keep");
    press(&mut host, "Pause");
    assert!(matches!(owner.next(),Command::PauseTransfer {transfer} if transfer == "live"));
    press(&mut host, "Continue");
    assert!(matches!(owner.next(),Command::ResumeTransfer {transfer} if transfer == "hold"));
    press(&mut host, "Cancel");
    assert!(matches!(owner.next(),Command::CancelTransfer {transfer} if transfer == "hold"));
    if view::OPENS_FILES == view::Opens::Saved {
        // One press anywhere on the row of a file that arrived opens the file itself.
        let line = host.find(Role::Button, "Open: saved.bin").unwrap().bounds;
        for x in [line.x + 20., line.x + line.w - 20.] {
            host.click(x, line.y + line.h / 2.);
            host.frame();
            assert!(
                matches!(owner.next(),Command::OpenReceivedFile {transfer} if transfer == "receipt")
            );
        }
        // Its folder is the secondary press of the same row.
        assert!(host.secondary_click(line.x + 20., line.y + line.h / 2.));
        host.frame();
        assert!(
            matches!(owner.next(),Command::ShowTransferFolder {transfer} if transfer == "receipt")
        );
    }
    press(&mut host, "Clear");
    press(&mut host, "Clear them?");
    assert!(matches!(owner.next(), Command::ClearHistory {}));
    assert!(
        shows(&host, "saved.bin"),
        "only the next snapshot can remove the record"
    );
}

#[test]
fn an_acceptable_text_does_not_open_a_picker_and_a_receipt_never_opens_itself() {
    let mut incoming = moving();
    incoming.incoming = true;
    incoming.state = TransferState::Offered;
    incoming.item = TransferItem::Text { received: None };
    let mut received = incoming.clone();
    received.id = "received".into();
    received.state = TransferState::Complete;
    received.item = TransferItem::Text {
        received: Some(ReceivedText {
            text: TransferText::try_from("  https://example.invalid/path  ".to_owned()).unwrap(),
            dismissed: true,
        }),
    };
    let mut snapshot = snapshot_with(vec![], vec![incoming, received]);
    snapshot.settings.nearby_send = false;
    let (tx, rx) = std::sync::mpsc::channel();
    let opener = crate::link::UrlOpener(std::sync::Arc::new(move |url| {
        tx.send(url.to_owned()).is_ok()
    }));
    let (mut host, owner) = local(
        snapshot,
        Page::Transfers,
        Platform {
            open_url: Some(opener),
            ..Default::default()
        },
    );
    let button = host
        .scene()
        .described()
        .iter()
        .find(|r| r.target == Some(row(rows::slot("live"), RowAct::Accept)))
        .unwrap()
        .bounds;
    host.click(button.x + button.w * 0.5, button.y + button.h * 0.5);
    host.frame();
    assert!(matches!(owner.next(),Command::AcceptTextTransfer{transfer} if transfer=="live"));
    assert!(rx.try_recv().is_err());
    press(&mut host, "Open");
    assert_eq!(
        rx.recv_timeout(Duration::from_secs(3)).unwrap(),
        "https://example.invalid/path"
    );
}

#[test]
fn a_saved_press_follows_the_transfer_not_its_former_index() {
    let mut other = moving();
    other.id = "another".into();
    let mut snapshot = snapshot_with(vec![], vec![moving(), other]);
    snapshot.settings.nearby_send = false;
    let (mut host, owner) = local(snapshot, Page::Transfers, Default::default());
    let cancel = host.find(Role::Button, "Cancel").unwrap().target.unwrap();
    host.app_mut().view.as_mut().unwrap().transfers.swap(0, 1);
    assert!(host.app_mut().event(cancel, Event::Press));
    assert!(matches!(owner.next(), Command::CancelTransfer {transfer} if transfer == "another"));
    host.app_mut().view.as_mut().unwrap().transfers.remove(0);
    assert!(!host.app_mut().event(cancel, Event::Press));
}
