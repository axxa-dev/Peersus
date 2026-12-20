//! Transfers between temporary test identities, with an actual owner behind the native page.
use super::*;
use crate::{demo_owner, qr};
use peersus_core::{config::SettingsPatch, model::TransferItem, nearby::Found};
use peersus_net::{held::Held, picked::Picked};
use std::sync::{
    Mutex,
    atomic::{AtomicUsize, Ordering},
};
use xen::Modifiers;

fn owner(dir: &Path, held: Held) -> (Arc<Session>, Client, Client) {
    let rt = runtime();
    let (own, other) = rt.block_on(async {
        let (own, _) = demo_owner::start(dir, "First", held).await.unwrap();
        let (other, _) = demo_owner::start(dir, "Second", Default::default())
            .await
            .unwrap();
        demo_owner::pair(&own, &other).await.unwrap();
        (own, other)
    });
    (Session::over(own.clone(), rt), own, other)
}

fn command(host: &Window, client: &Client, command: Command) -> Reply {
    host.app()
        .link()
        .unwrap()
        .executor()
        .block_on(client.command(command))
        .unwrap()
}

fn paste(host: &mut Window, mods: Modifiers) {
    host.key(Keystroke::new(KeyValue::Character("v")).modifiers(mods));
    host.frame();
}

fn select(host: &mut Window, paths: &[PathBuf]) {
    assert!(offer(host, paths));
    until(host, "selected paths", |host| {
        host.app().send.files.paths.files() == paths
    });
}

pub(in crate::native) fn read_qr(host: &mut Window, size: (u32, u32)) -> String {
    let luma = host
        .pixels()
        .iter()
        .map(|pixel| {
            ((77 * (pixel >> 16 & 255) + 150 * (pixel >> 8 & 255) + 29 * (pixel & 255)) >> 8) as u8
        })
        .collect::<Vec<_>>();
    qr::invitation_in_frame(&luma, size.0 as usize, size.1 as usize)
        .expect("the painted code can be scanned")
}

#[test]
fn a_shared_draft_reopens_send_and_the_code_scanned_from_the_pixels_offers_exactly_that_text() {
    let dir = tempfile::tempdir().unwrap();
    let (mut session, own, other) = owner(dir.path(), Default::default());
    let shared = Arc::new(Mutex::new(None));
    let (arrivals, updates) = tokio::sync::watch::channel(());
    Arc::get_mut(&mut session).unwrap().platform.shared_text = Some(link::SharedText {
        arrivals: updates,
        take: Arc::new({
            let shared = shared.clone();
            move || shared.lock().unwrap().take()
        }),
    });
    let mut host = connected(session, DESK);
    let reads = Arc::new(AtomicUsize::new(0));
    let seen = reads.clone();
    host.app_mut().send.bridge.clipboard = Some(Box::new(move || {
        seen.fetch_add(1, Ordering::Relaxed);
        (Vec::new(), None)
    }));
    let share = |text| {
        shared.lock().unwrap().replace(text);
        arrivals.send_replace(());
    };
    host.app_mut()
        .event(Action::Open(Page::Peers), Event::Press);
    host.frame();
    share(Err("Could not read the clipboard"));
    until(&mut host, "share failure", |h| {
        h.app().page == Page::Send && shows(h, "Could not read the clipboard")
    });
    assert!(own.snapshot().staged_text.is_none());
    let value = "Salut, lumi!\nA second line.";
    share(Ok(draft(value).text));
    until(&mut host, "shared draft", |h| {
        shows(h, "Salut, lumi! A second line.") && !shows(h, "Could not read the clipboard")
    });
    assert!(own.snapshot().transfers.is_empty() && own.snapshot().files_code.is_none());
    assert_eq!(reads.load(Ordering::Relaxed), 0);
    invoke(&mut host);
    until(&mut host, "live QR", |h| {
        h.find(Role::Image, "A QR CODE").is_some() && own.snapshot().staged_text.is_none()
    });
    assert!(host.find(Role::Button, "Clear the list").is_none());
    host.advance(Duration::from_secs(1));
    let mut invitation = None;
    for size in SIZES {
        host.resize(size.0, size.1);
        host.frame();
        capture(&mut host, "send-code", size);
        let code = read_qr(&mut host, size);
        assert!(
            !host
                .scene()
                .described()
                .iter()
                .any(|r| host.scene().name(r).contains(&code))
        );
        if let Some(first) = &invitation {
            assert!(first == &code, "resize changed the invitation");
        }
        invitation = Some(code);
    }
    command(
        &host,
        &other,
        Command::JoinInvitation {
            invitation: invitation.unwrap(),
        },
    );
    until(&mut host, "one text awaiting consent", |h| {
        other
            .snapshot()
            .transfers
            .iter()
            .any(|item| item.awaits_answer())
            && h.find(Role::Image, "A QR CODE").is_none()
    });
    until(&mut host, "sender approval state", |h| {
        shows(h, "WAITING FOR APPROVAL")
    });
    for size in SIZES {
        host.resize(size.0, size.1);
        host.frame();
        assert!(shows(&host, "Waiting for the other device to accept."));
        assert!(host.find(Role::Image, "A QR CODE").is_none());
        capture(&mut host, "send-waiting", size);
    }
    let transfer = other.snapshot().transfers[0].id.clone();
    command(&host, &other, Command::AcceptTextTransfer { transfer });
    until(&mut host, "verified text receipt", |_| {
        other.snapshot().transfers.iter().any(|item| matches!(&item.item,TransferItem::Text{received:Some(receipt)} if receipt.text.as_str()==value))
    });
    until(&mut host, "terminal state", |h| {
        shows(h, "The transfer is complete.")
    });
    for size in SIZES {
        host.resize(size.0, size.1);
        host.frame();
        assert!(shows(&host, "1 SENT"));
        capture(&mut host, "send-done", size);
    }
    assert_eq!(own.snapshot().transfers.len(), 1);
    host.app_mut()
        .event(Action::Open(Page::Peers), Event::Press);
    host.frame();
    share(Ok(draft("Another share").text));
    until(&mut host, "a second share", |h| {
        h.app().page == Page::Send && shows(h, "Another share")
    });
    assert_eq!(reads.load(Ordering::Relaxed), 0);
    press(&mut host, "Remove");
    until(&mut host, "draft removed", |h| {
        own.snapshot().staged_text.is_none() && shows(h, "CHOOSE FILES")
    });
}

#[test]
fn the_clipboard_is_requested_only_by_a_paste_and_a_path_in_plain_text_is_not_a_file() {
    let dir = tempfile::tempdir().unwrap();
    let (session, own, _other) = owner(dir.path(), Default::default());
    let mut host = connected(session, DESK);
    let first = file(dir.path(), "chosen.txt", b"From the file list");
    let second = file(
        dir.path(),
        "not-chosen.txt",
        b"This must never be opened by a text paste",
    );
    let reads = Arc::new(AtomicUsize::new(0));
    let source = |h: &mut Window, files: Vec<PathBuf>, text: Option<String>| {
        let reads = reads.clone();
        h.app_mut().send.bridge.clipboard = Some(Box::new(move || {
            reads.fetch_add(1, Ordering::Relaxed);
            (files, text)
        }));
    };
    source(&mut host, vec![first.clone()], Some("never staged".into()));
    paste(&mut host, Modifiers::default());
    paste(&mut host, Modifiers::ALT | Modifiers::CONTROL);
    host.app_mut()
        .event(Action::Open(Page::Peers), Event::Press);
    host.frame();
    paste(&mut host, Modifiers::CONTROL);
    assert_eq!(reads.load(Ordering::Relaxed), 0);
    host.app_mut().event(Action::Open(Page::Send), Event::Press);
    host.frame();
    paste(&mut host, Modifiers::META);
    until(&mut host, "file paste", |h| shows(h, "chosen.txt"));
    assert!(own.snapshot().staged_text.is_none());
    let text = second.to_string_lossy().into_owned();
    assert!(xen::clipboard::write(&text));
    paste(&mut host, Modifiers::CONTROL | Modifiers::SHIFT);
    until(&mut host, "literal text paste", |h| {
        h.app().view.as_ref().is_some_and(|view| {
            view.staged_text
                .as_ref()
                .is_some_and(|draft| draft.text.as_str() == text)
        })
    });
    assert_eq!(
        host.app().send.files.paths.files(),
        std::slice::from_ref(&first)
    );
    assert!(own.snapshot().transfers.is_empty());
    assert_eq!(reads.load(Ordering::Relaxed), 1);
    source(&mut host, vec![], None);
    paste(&mut host, Modifiers::CONTROL);
    until(&mut host, "empty clipboard", |h| {
        shows(h, "There is no text on the clipboard.")
    });
    assert_eq!(
        own.snapshot().staged_text.as_ref().unwrap().text.as_str(),
        text
    );
    press(&mut host, "Clear the list");
    until(&mut host, "mixed selection cleared", |h| {
        own.snapshot().staged_text.is_none() && h.app().send.files.names.is_empty()
    });
}

#[test]
fn automatic_handoff_needs_receive_and_never_uses_consent_for_files_to_send_text() {
    let dir = tempfile::tempdir().unwrap();
    let (session, own, other) = owner(dir.path(), Default::default());
    let mut host = connected(session, (1100, 1500));
    command(
        &host,
        &own,
        Command::PatchSettings {
            patch: Box::new(SettingsPatch {
                nearby_send: Some(true),
                ..Default::default()
            }),
        },
    );
    let peer = own.snapshot().peers[0].id.clone();
    let heard = |ready| Command::SetNearby {
        found: Found {
            near: vec![peer.clone()],
            receiving: if ready { vec![peer.clone()] } else { vec![] },
            ..Default::default()
        },
        offers: vec![],
    };
    command(&host, &own, heard(false));
    let first = file(dir.path(), "first.bin", b"one");
    let second = file(dir.path(), "second.bin", b"two");
    select(&mut host, std::slice::from_ref(&first));
    until(&mut host, "Receive hint", |h| {
        shows(
            h,
            "Second is near. Open Receive on it and these files go to it.",
        )
    });
    assert!(own.snapshot().transfers.is_empty());
    command(&host, &own, heard(true));
    until(&mut host, "file sent once", |h| {
        shows(h, "Sent to the device held near with Receive open.")
            && other.snapshot().transfers.len() == 1
    });
    for _ in 0..6 {
        host.frame();
    }
    assert_eq!(own.snapshot().transfers.len(), 1);
    assert!(other.snapshot().transfers[0].incoming);
    assert!(host.app().send.files.names.is_empty());
    host.app_mut()
        .event(Action::Open(Page::Receive), Event::Press);
    host.frame();
    assert_eq!(host.app().page, Page::Receive);
    assert!(offer(&mut host, std::slice::from_ref(&second)));
    until(&mut host, "next send while still near", |h| {
        h.app().page == Page::Send && other.snapshot().transfers.len() == 2
    });
    assert_eq!(
        own.snapshot()
            .transfers
            .iter()
            .map(|t| t.name.as_str())
            .collect::<Vec<_>>(),
        ["first.bin", "second.bin"]
    );
    command(&host, &own, heard(false));
    command(
        &host,
        &own,
        Command::StageText {
            text: draft("Never by proximity").text,
            expected: None,
        },
    );
    until(&mut host, "text received", |h| {
        shows(h, "Never by proximity")
    });
    select(&mut host, std::slice::from_ref(&first));
    command(&host, &own, heard(true));
    until(&mut host, "fresh radio report", |h| {
        h.app()
            .view
            .as_ref()
            .is_some_and(|v| !v.receiving.is_empty())
    });
    assert_eq!(host.app().send.files.paths.files(), [first]);
    assert_eq!(own.snapshot().transfers.len(), 2);
    assert!(own.snapshot().staged_text.is_some());
}

#[test]
fn a_code_can_be_taken_back_once_then_a_hold_sends_and_cancel_reaches_the_owner() {
    let dir = tempfile::tempdir().unwrap();
    let (session, own, other) = owner(dir.path(), Default::default());
    let mut host = connected(session, DESK);
    let path = file(dir.path(), "plan.txt", b"flight plan");
    select(&mut host, std::slice::from_ref(&path));
    invoke(&mut host);
    until(&mut host, "code ready", |h| {
        h.find(Role::Image, "A QR CODE").is_some()
    });
    page_end(&mut host);
    press(&mut host, "Second");
    until(&mut host, "withdrawal", |h| {
        shows(h, "HOLD TO SEND") && h.app().send.files.paths.files() == std::slice::from_ref(&path)
    });
    assert!(!own.snapshot().files_code.is_some_and(|code| code.live));
    assert!(own.snapshot().transfers.is_empty());
    let (x, y) = point(&host, Act::Portal);
    host.press(Pointer::Mouse, x, y);
    host.frame();
    host.advance(Duration::from_millis(view::CONFIRM_MS / 2));
    host.frame();
    assert!(own.snapshot().transfers.is_empty());
    host.advance(Duration::from_millis(view::CONFIRM_MS));
    host.frame();
    assert!(
        host.app().send.files.names.is_empty(),
        "the full hold was not handed over"
    );
    host.release(Pointer::Mouse, x, y);
    until(&mut host, "direct offer", |h| {
        other.snapshot().transfers.len() == 1 && h.find(Role::Button, "Cancel").is_some()
    });
    assert!(own.snapshot().transfers[0].code.is_none());
    press(&mut host, "Cancel");
    until(&mut host, "cancellation", |h| {
        shows(h, "CANCELLED") && shows(h, "STOPPED")
    });
    assert_eq!(own.snapshot().transfers.len(), 1);
    assert_eq!(own.snapshot().transfers[0].state, TransferState::Cancelled);
}

#[test]
fn expiry_removes_the_picture_and_prepared_names_without_an_owner_tick() {
    let dir = tempfile::tempdir().unwrap();
    let (session, own, _other) = owner(dir.path(), Default::default());
    let mut host = connected(session, DESK);
    let path = file(dir.path(), "sunset.txt", b"expire");
    select(&mut host, &[path]);
    invoke(&mut host);
    until(&mut host, "QR", |h| {
        h.find(Role::Image, "A QR CODE").is_some()
    });
    let rim = |host: &mut Window| {
        let image = host.find(Role::Image, "A QR CODE").unwrap().bounds;
        let y = image.y as usize;
        let x = (image.x + image.w / 2.) as usize;
        let pixels = host.pixels();
        (y.saturating_sub(25)..y)
            .flat_map(|line| {
                let start = line * DESK.0 as usize + x - 24;
                pixels[start..start + 64].iter().copied()
            })
            .collect::<Vec<_>>()
    };
    let initial = rim(&mut host);
    host.advance(Duration::from_secs(2));
    host.frame();
    assert!(
        initial != rim(&mut host),
        "the fuse tip advances while the code lives"
    );
    command(
        &host,
        &own,
        Command::PatchSettings {
            patch: Box::new(SettingsPatch {
                reduced_motion: Some(true),
                ..Default::default()
            }),
        },
    );
    until(&mut host, "reduced motion", |h| {
        h.app()
            .view
            .as_ref()
            .is_some_and(|view| view.settings.reduced_motion)
    });
    let still = rim(&mut host);
    host.advance(Duration::from_secs(2));
    host.frame();
    assert!(
        still == rim(&mut host),
        "the reduced-motion fuse must stand still"
    );
    host.advance(Duration::from_secs(view::CODE_LIFE_SECONDS + 1));
    host.frame();
    assert!(host.find(Role::Image, "A QR CODE").is_none());
    assert!(shows(&host, "CHOOSE FILES") && !shows(&host, "sunset.txt"));
    assert!(own.snapshot().transfers.is_empty());
}

#[test]
fn streaming_picks_merge_and_remove_clear_and_leaving_the_page_release_their_guards() {
    let dir = tempfile::tempdir().unwrap();
    let held = Held::default();
    let picked = Picked::new(held.clone());
    let (mut session, own, _other) = owner(dir.path(), held.clone());
    let count = Arc::new(AtomicUsize::new(0));
    let a = file(dir.path(), "a.txt", b"one");
    let b = file(dir.path(), "b.txt", b"two");
    Arc::get_mut(&mut session).unwrap().platform.file_picker = Some(link::FilePicker {
        picked: picked.clone(),
        open: Arc::new({
            let picked = picked.clone();
            let count = count.clone();
            let a = a.clone();
            move |multiple| {
                assert!(multiple);
                let index = count.fetch_add(1, Ordering::Relaxed);
                let path = if index == 0 { &a } else { &b };
                picked.file(
                    std::fs::File::open(path).unwrap(),
                    format!("picked-{index}.txt"),
                );
                picked.finished();
            }
        }),
    });
    let arrivals = Arc::new(crate::native::WindowArrivals::default());
    let mut app = App::new(session).unwrap();
    app.arrivals = Some(arrivals.clone());
    let mut host = Headless::new(app, DESK.0, DESK.1);
    host.frame();
    invoke(&mut host);
    until(&mut host, "first held file", |h| shows(h, "picked-0.txt"));
    press(&mut host, "+ Add more files");
    until(&mut host, "second held file", |h| {
        h.app().send.files.names == ["picked-0.txt", "picked-1.txt"]
    });
    assert_eq!(held.len(), 2);
    press(&mut host, "Remove");
    assert_eq!(host.app().send.files.names, ["picked-0.txt"]);
    assert_eq!(held.len(), 1);
    press(&mut host, "Clear the list");
    assert_eq!(held.len(), 0);
    host.app_mut()
        .event(Action::Open(Page::Peers), Event::Press);
    host.frame();
    let generation = picked.opened_externally().unwrap();
    arrivals.notify();
    assert!(host.needs_frame());
    host.frame();
    assert_eq!(host.app().page, Page::Send);
    assert!(!picked.has_external());
    // The opening wake has been consumed. The final batch must wake the
    // window again through Replies, not through an unconditional frame.
    picked.file_for(
        generation,
        std::fs::File::open(a).unwrap(),
        "external.txt".into(),
    );
    picked.finished_for(generation);
    until(&mut host, "shared file", |h| {
        h.app().page == Page::Send && shows(h, "external.txt")
    });
    assert_eq!(count.load(Ordering::Relaxed), 2);
    assert!(own.snapshot().transfers.is_empty());
    host.app_mut()
        .event(Action::Open(Page::Peers), Event::Press);
    host.frame();
    assert_eq!(held.len(), 0);
}

#[test]
fn a_held_file_and_text_are_relisted_after_withdrawal_and_arrive_once_at_the_picked_device() {
    let dir = tempfile::tempdir().unwrap();
    let held = Held::default();
    let picked = Picked::new(held.clone());
    let (mut session, own, other) = owner(dir.path(), held.clone());
    let source = file(dir.path(), "sample.pdf", b"%PDF-1.6\n");
    Arc::get_mut(&mut session).unwrap().platform.file_picker = Some(link::FilePicker {
        picked: picked.clone(),
        open: Arc::new(move |_| {
            picked.file(std::fs::File::open(&source).unwrap(), "sample.pdf".into());
            picked.finished();
        }),
    });
    let mut host = connected(session, DESK);
    invoke(&mut host);
    until(&mut host, "picked file", |h| shows(h, "sample.pdf"));
    command(
        &host,
        &own,
        Command::StageText {
            text: draft("A short note").text,
            expected: None,
        },
    );
    until(&mut host, "mixed selection", |h| shows(h, "A short note"));
    let before = own.snapshot().staged_text.as_ref().unwrap().serial;
    invoke(&mut host);
    until(&mut host, "held file invitation", |h| {
        h.find(Role::Image, "A QR CODE").is_some()
            && own.snapshot().staged_text.is_none()
            // Until a scan admits a connection, both sources stay queued even after Finish.
            && own.snapshot().files_code.is_some_and(|code| code.live && code.pending)
            && held.len() == 1
    });
    assert!(other.snapshot().transfers.is_empty());
    page_end(&mut host);
    press(&mut host, "Second");
    until(&mut host, "both items restored", |h| {
        h.app().send.files.names == ["sample.pdf"]
            && h.app()
                .view
                .as_ref()
                .and_then(|v| v.staged_text.as_ref())
                .is_some_and(|draft| {
                    draft.serial != before && draft.text.as_str() == "A short note"
                })
    });
    assert_eq!(held.len(), 1);
    command(
        &host,
        &own,
        Command::PatchSettings {
            patch: Box::new(SettingsPatch {
                send_instantly: Some(true),
                ..Default::default()
            }),
        },
    );
    until(&mut host, "tap sends", |h| {
        h.app().send.does() == Some(view::CircleDoes::TapToSend)
    });
    for size in SIZES {
        host.resize(size.0, size.1);
        host.frame();
        page_end(&mut host);
        capture(&mut host, "send-restored", size);
        assert!(shows(&host, "sample.pdf") && shows(&host, "A short note"));
    }
    host.app_mut()
        .event(Action::Send(Act::Scroll), Event::Scroll(Scroll::Home));
    host.frame();
    invoke(&mut host);
    until(&mut host, "direct mixed offer", |_| {
        other.snapshot().transfers.len() == 2
    });
    let transfers = other.snapshot();
    assert_eq!(
        transfers
            .transfers
            .iter()
            .filter(|row| row.name == "sample.pdf")
            .count(),
        1
    );
    assert_eq!(
        transfers
            .transfers
            .iter()
            .filter(|row| matches!(row.item, TransferItem::Text { .. }))
            .count(),
        1
    );
    assert!(own.snapshot().staged_text.is_none());
    assert!(
        own.snapshot()
            .transfers
            .iter()
            .all(|transfer| transfer.code.is_none())
    );
}
