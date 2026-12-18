//! Files enter through the platform picker or a desktop drop. Only the owner writes the inbox.
use super::{DESK, Device, devices, pairing, rest};
use crate::{
    link::FilePicker,
    native::send::{
        Act,
        tests::{file, labels, live::read_qr, point},
    },
    view,
};
use peersus_net::{held::Held, picked::Picked};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::Duration,
};
use xen::{Pointer, Role, Scroll, Value};

pub(super) type Selection = Arc<Mutex<Vec<PathBuf>>>;

// Like the platform picker, give the owner open descriptors, not paths it has to
// reopen. This route accepts zero-byte files; desktop path intake filters them out.
pub(super) fn picker(held: Held, selection: Selection) -> FilePicker {
    let picked = Picked::new(held);
    FilePicker {
        picked: picked.clone(),
        open: Arc::new(move |many| {
            let files = std::mem::take(&mut *selection.lock().unwrap());
            assert!(many || files.len() == 1);
            for path in files {
                let name = path.file_name().unwrap().to_str().unwrap().to_owned();
                picked.file(fs::File::open(path).unwrap(), name);
            }
            picked.finished();
        }),
    }
}

impl Device {
    fn drop_file(&mut self, path: &Path) {
        self.tab("SEND");
        let (x, y) = self.centre((Role::Button, "CHOOSE FILES"));
        assert!(self.window.drop_files(&[path.to_owned()], x, y));
        let name = path.file_name().unwrap().to_str().unwrap();
        self.wait("dropped file in Send", |d| d.shows(name));
    }

    fn send_to(&mut self, name: &str) {
        if !self.has(Role::Button, name) {
            self.wheel((Role::Button, "TAP FOR"), Scroll::End);
        }
        self.wait("available recipient", |d| d.has(Role::Button, name));
        if self.window.find(Role::Button, name).unwrap().value != Value::Selected(true) {
            self.press(Role::Button, name);
        }
        self.wheel((Role::Button, name), Scroll::Home);
        self.wait("hold confirmation", |d| d.shows("HOLD TO SEND"));
        self.portal(view::CONFIRM_MS);
    }

    // The portal rejects zero-duration clicks as accidental contact. Advance only
    // the host's gesture clock, not the time available for a network operation.
    fn portal(&mut self, held_ms: u64) {
        let (x, y) = point(&self.window, Act::Portal);
        self.window.press(Pointer::Mouse, x, y);
        self.window.frame();
        self.window.advance(Duration::from_millis(held_ms));
        self.window.frame();
        self.window.release(Pointer::Mouse, x, y);
        self.window.frame();
    }

    fn offer(&mut self, name: &str) {
        self.wait("named incoming offer", |d| {
            d.has(Role::Button, "Accept") && d.has(Role::Button, "Cancel") && d.shows(name)
        });
    }

    fn accept(&mut self) {
        let current = self.snapshot();
        assert!(current.settings.auto_save && self.inbox().is_dir());
        assert_eq!(current.settings.save_folder.as_ref(), Some(&self.inbox()));
        self.press(Role::Button, "Accept");
    }

    fn row(&self, name: &str, state: &str) -> bool {
        labels(&self.window)
            .windows(2)
            .any(|pair| pair[0] == name && pair[1].starts_with(state))
    }
}

fn paired() -> [Device; 2] {
    let [mut a, mut b] = devices(["Atlas", "Birch"]);
    pairing::pair(&mut a, &mut b);
    b.tab("SEND");
    [a, b]
}

fn completed(a: &mut Device, b: &mut Device, paths: &[PathBuf]) {
    a.tab("TRANSFERS");
    b.wait("offer accepted", |d| !d.has(Role::Button, "Accept"));
    b.tab("TRANSFERS");
    for path in paths {
        let name = path.file_name().unwrap().to_str().unwrap();
        a.wait(&format!("sent {name}"), |d| d.row(name, "OUTGOING · DONE"));
        b.wait(&format!("received {name}"), |d| {
            d.row(name, "INCOMING · DONE")
        });
        assert!(
            fs::read(path).unwrap() == fs::read(b.inbox().join(name)).unwrap(),
            "{name}: destination bytes differ from the selected source"
        );
    }
}

#[test]
fn accepted_selection_arrives_byte_for_byte_including_empty_and_multi_chunk_files() {
    let [mut a, mut b] = paired();
    // A non-divisor of the chunk size makes neighbouring chunks different.
    let data: Vec<u8> = (0..=250).cycle().take(3 * 64 * 1024 + 17).collect();
    let paths = [
        file(a.root.path(), "empty.bin", b""),
        file(a.root.path(), "tiny.bin", &[0xff]),
        file(a.root.path(), "blocks.bin", &data),
    ];
    a.tab("SEND");
    a.selection.lock().unwrap().extend_from_slice(&paths);
    a.portal(view::MIN_TOUCH_MS);
    a.wait("selected files", |d| {
        d.shows("empty.bin") && d.shows("blocks.bin")
    });
    a.send_to(b.name);
    b.wait("batch offer", |d| d.has(Role::Button, "View files"));
    b.press(Role::Button, "View files");
    for name in ["empty.bin", "tiny.bin", "blocks.bin"] {
        b.wait(name, |d| {
            d.window
                .find(Role::Switch, name)
                .is_some_and(|r| r.value == Value::On(true))
        });
    }
    assert_eq!(b.inbox().read_dir().unwrap().count(), 0);
    b.accept();
    completed(&mut a, &mut b, &paths);
    assert_eq!(b.inbox().read_dir().unwrap().count(), paths.len());
}

#[test]
fn desktop_drop_delivers_a_byte_and_multiple_chunks_after_acceptance() {
    let [mut a, mut b] = paired();
    let data: Vec<u8> = (0..=250).cycle().take(2 * 64 * 1024 + 19).collect();
    let paths = [
        file(a.root.path(), "one.bin", &[0xa5]),
        file(a.root.path(), "chunks.bin", &data),
    ];
    a.tab("SEND");
    let (x, y) = a.centre((Role::Button, "CHOOSE FILES"));
    assert!(a.window.drop_files(&paths, x, y));
    a.wait("both dropped files", |d| {
        d.shows("one.bin") && d.shows("chunks.bin")
    });
    a.send_to(b.name);
    b.wait("dropped batch offer", |d| d.has(Role::Button, "View files"));
    b.press(Role::Button, "View files");
    for name in ["one.bin", "chunks.bin"] {
        assert_eq!(
            b.window.find(Role::Switch, name).unwrap().value,
            Value::On(true)
        );
    }
    assert_eq!(b.inbox().read_dir().unwrap().count(), 0);
    b.accept();
    completed(&mut a, &mut b, &paths);
    assert_eq!(b.inbox().read_dir().unwrap().count(), paths.len());
}

#[test]
fn desktop_drop_refuses_an_empty_file_without_offering_it_to_the_selected_peer() {
    let [mut a, mut b] = paired();
    a.tab("SEND");
    a.press(Role::Button, b.name);
    let empty = file(a.root.path(), "zero.bin", b"");
    let (x, y) = a.centre((Role::Button, "CHOOSE FILES"));
    assert!(a.window.drop_files(&[empty], x, y));
    a.wait("empty drop refusal", |d| d.shows("Left out: 1 is empty."));
    assert!(a.has(Role::Button, "CHOOSE FILES"));
    assert!(!a.shows("zero.bin") && !a.has(Role::Button, "Remove"));
    b.tab("TRANSFERS");
    assert!(b.shows("Nothing has been sent or received yet."));
    assert!(!b.has(Role::Button, "Accept") && !b.shows("zero.bin"));
    assert!(a.snapshot().transfers.is_empty() && b.snapshot().transfers.is_empty());
    assert_eq!(b.inbox().read_dir().unwrap().count(), 0);
}

#[test]
fn a_declined_offer_is_cancelled_at_both_ends_and_writes_nothing() {
    let [mut a, mut b] = paired();
    let name = "declined.bin";
    a.drop_file(&file(a.root.path(), name, b"not accepted"));
    a.send_to(b.name);
    b.offer(name);
    b.press(Role::Button, "Cancel");
    a.tab("TRANSFERS");
    b.tab("TRANSFERS");
    a.wait("decline at sender", |d| d.row(name, "OUTGOING · CANCELLED"));
    b.wait("decline at receiver", |d| {
        d.row(name, "INCOMING · CANCELLED")
    });
    assert_eq!(b.inbox().read_dir().unwrap().count(), 0);
}

#[test]
fn a_stranger_requires_a_code_and_consent_and_is_not_saved_by_a_transfer() {
    let [mut a, mut b] = devices(["Atlas", "Birch"]);
    let name = "by-code.bin";
    let path = file(a.root.path(), name, b"one explicit delivery");
    a.drop_file(&path);
    assert!(!a.has(Role::Button, b.name));
    assert!(a.shows("NO DEVICE PICKED"));
    a.portal(view::MIN_TOUCH_MS);
    a.wait("file QR", |d| d.has(Role::Image, "A QR CODE"));
    rest(&mut a.window);
    let code = read_qr(&mut a.window, DESK);
    a.check_invitation(&code);
    assert!(a.snapshot().transfers.is_empty() && b.snapshot().transfers.is_empty());
    b.tab("RECEIVE");
    b.press(Role::TextField, "Paste the code");
    b.type_text(&code);
    b.press(Role::Button, "Join");
    b.offer(name);
    assert_eq!(b.inbox().read_dir().unwrap().count(), 0);
    b.accept();
    completed(&mut a, &mut b, &[path]);
    for device in [&mut a, &mut b] {
        device.tab("PEERS");
        device.wait("history but no paired device", |d| {
            d.shows("No paired peers yet.") && d.shows("MET BY CODE")
        });
        assert!(!device.has(Role::Button, "Forget"));
        assert_eq!(device.saved().entries().count(), 0);
        let owner = device.snapshot();
        assert!(owner.peers.is_empty() && owner.pairing.is_empty());
    }
    a.tab("SEND");
    assert!(!a.has(Role::Button, b.name));
}

#[test]
fn losing_the_receiver_mid_transfer_fails_then_the_same_peer_can_receive_again() {
    let [mut a, mut b] = paired();
    let id = b.id();
    let inbox = b.inbox();
    let name = "interrupted.bin";
    let path = a.root.path().join(name);
    // Sparse: leave room for the first progress publication, not a guessed delay.
    fs::File::create(&path)
        .unwrap()
        .set_len(512 * 1024 * 1024)
        .unwrap();
    a.drop_file(&path);
    a.send_to(b.name);
    b.offer(name);
    a.tab("TRANSFERS");
    b.accept();
    a.wait("bytes moving, before completion", |d| {
        d.window.find(Role::Group, name).is_some_and(
            |r| matches!(r.value, Value::Number { value, max, .. } if value > 0. && value < max),
        )
    });
    let reconnect = b.disconnect();
    a.wait_for(Duration::from_secs(45), "interrupted file failure", |d| {
        d.row(name, "OUTGOING · FAILED")
    });
    assert!(!inbox.join(name).exists());
    a.tab("PEERS");
    a.wait("peer offline", |d| d.shows("Birch") && d.shows("OFFLINE"));
    let mut b = reconnect();
    assert!(id == b.id());
    assert_eq!(b.snapshot().settings.save_folder.as_ref(), Some(&inbox));
    a.wait("same paired device online again", |d| {
        d.shows("Birch") && d.shows("ONLINE") && d.has(Role::Button, "Forget")
    });
    assert!(a.saved().get(&id).is_some() && b.saved().get(&a.id()).is_some());
    let next = file(a.root.path(), "again.bin", b"after the interruption");
    a.drop_file(&next);
    a.send_to(b.name);
    b.offer("again.bin");
    b.accept();
    completed(&mut a, &mut b, &[next]);
    assert!(a.row(name, "OUTGOING · FAILED"));
}
