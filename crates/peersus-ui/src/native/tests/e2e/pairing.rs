//! The only source of a code or a choice is the mounted window, never an owner command.
use super::{Device, devices};
use crate::native::{Action, peers::Act};
use peersus_core::model::PeerId;
use peersus_net::peers::Peers;
use xen::{KeyValue, Keystroke, NamedKey, Role, Scroll};

impl Device {
    pub(super) fn saved(&self) -> Peers {
        Peers::open(self.root.path().join(self.name).join("peers.json")).unwrap()
    }

    fn invitation(&mut self) -> String {
        self.press(Role::Tab, "PEERS");
        self.wait("empty paired list", |d| d.shows("No paired peers yet."));
        self.press(Role::Button, "Add device");
        self.wait("invitation", |d| d.has(Role::Image, "Invitation code"));
        self.wheel((Role::Image, "Invitation code"), Scroll::End);
        self.press(Role::Button, "Copy");
        // Headless switches this thread to an in-memory clipboard. Never log the code.
        let code = xen::clipboard::read().expect("Copy should provide an invitation");
        self.wheel((Role::Button, "Copy"), Scroll::Home);
        self.check_invitation(&code);
        code
    }

    fn choices(&mut self, other: &str) -> [u8; 3] {
        let question = format!("{other} wants to pair");
        self.wait(&question, |d| {
            d.has(Role::Group, &question) && d.has(Role::Button, "Refuse")
        });
        let scene = self.window.scene();
        // The action identifies a choice, but the number comes from its visible label.
        let mut buttons: Vec<_> = scene
            .described()
            .iter()
            .filter(|r| {
                !r.blocked
                    && r.role == Role::Button
                    && matches!(r.target, Some(Action::Peers(Act::Answer(_, Some(_)))))
            })
            .collect();
        buttons.sort_by(|a, b| a.bounds.x.total_cmp(&b.bounds.x));
        let [left, middle, right] = buttons.as_slice() else {
            panic!("{}: expected three number buttons", self.name);
        };
        let numbers = [left, middle, right].map(|r| scene.name(r).parse::<u8>().unwrap());
        let [a, b, c] = numbers;
        assert!(a != b && b != c && c != a, "choices must be distinct");
        numbers
    }

    fn paired_with(&mut self, other: &str, id: &PeerId) {
        self.wait("online paired device", |d| {
            d.shows("PAIRED PEERS")
                && d.shows(other)
                && d.shows("ONLINE")
                && d.has(Role::Button, "Forget")
        });
        let saved = self.saved();
        assert_eq!(saved.entries().count(), 1);
        assert_eq!(saved.get(id).expect("wrong device saved").peer.name, other);
    }

    fn refused(&mut self) {
        self.wait("pairing refusal on the empty Peers page", |d| {
            d.shows("Pairing was refused") && d.shows("No paired peers yet.")
        });
        assert!(!self.has(Role::Button, "Forget"));
        assert_eq!(self.saved().entries().count(), 0);
    }
}

enum Answers {
    Same,
    Different,
}

fn answer(a: &mut Device, b: &mut Device, answers: Answers) {
    let code = a.invitation();
    b.tab("PEERS");
    b.wait("empty paired list", |d| d.shows("No paired peers yet."));
    assert!(a.id() != b.id(), "devices must have independent identities");
    assert_eq!(a.saved().entries().count(), 0);
    assert_eq!(b.saved().entries().count(), 0);

    b.press(Role::Button, "Connect");
    b.press(Role::TextField, "Paste the code");
    b.type_text(&code);
    b.key(Keystroke::new(KeyValue::Named(NamedKey::Enter)));

    let first = a.choices(b.name);
    let second = b.choices(a.name);
    for (slot, number) in first.iter().enumerate() {
        assert!(second.contains(number), "the two lists must agree");
        assert_ne!(*number, second[slot], "the lists must be rotated");
    }
    let chosen = first.into_iter().min().unwrap();
    let reply = match answers {
        Answers::Same => second.into_iter().find(|&n| n == chosen).unwrap(),
        // Even the mismatch must not use the same physical position.
        Answers::Different => second
            .into_iter()
            .zip(first)
            .find_map(|(label, opposite)| (label != chosen && opposite != chosen).then_some(label))
            .unwrap(),
    };
    // Dragging off a different number must not decide the question.
    let cancelled = first.into_iter().max().unwrap().to_string();
    a.drag((Role::Button, &cancelled), (Role::Button, "Refuse"));
    a.press(Role::Button, &chosen.to_string());
    a.wait("the other device's answer", |d| {
        d.shows("ANSWERED, WAITING FOR THE OTHER DEVICE") && !d.has(Role::Button, "Refuse")
    });
    b.press(Role::Button, &reply.to_string());
    let a_name = a.name;
    for (device, peer) in [(a, b.name), (b, a_name)] {
        let question = format!("{peer} wants to pair");
        device.wait("pairing decision", |d| !d.has(Role::Group, &question));
        device.wheel((Role::Button, "Add device"), Scroll::End);
    }
}

pub(super) fn pair(a: &mut Device, b: &mut Device) {
    answer(a, b, Answers::Same);
    a.paired_with(b.name, &b.id());
    b.paired_with(a.name, &a.id());
}

#[test]
fn matching_numbers_pair_both_devices_and_save_the_other_identity() {
    let [mut a, mut b] = devices(["Atlas", "Birch"]);
    pair(&mut a, &mut b);
}

#[test]
fn different_numbers_refuse_pairing_on_both_devices_and_save_neither() {
    let [mut a, mut b] = devices(["Atlas", "Birch"]);
    answer(&mut a, &mut b, Answers::Different);
    a.refused();
    b.refused();
}
