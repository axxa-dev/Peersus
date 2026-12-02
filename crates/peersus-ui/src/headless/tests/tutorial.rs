use super::{NARROW, PHONE, Window, tutorial_circle, tutorial_shot, tutorial_unseen, until};
use crate::{
    link::{BackControl, CameraControl, FilePicker, Session},
    send_page::TestDeviceCardPadding,
    tutorial::{Anchor, MeasuredSpot, Rng, Round, Seed, Step, Wrong},
    view::{CONFIRM_MS, MIN_TOUCH_MS},
};
use freya::{
    elements::image::Image,
    prelude::{Code, GlobalContexts, Key, Label, Modifiers, NamedKey, SamplingMode},
};
use peersus_app::runtime::Client;
use peersus_core::{Settings, model::Snapshot};
use std::{sync::Arc, time::Duration};

const DESKTOP: (f32, f32) = (1280., 800.);
const PEERS: [&str; 3] = ["Ana’s phone", "Laptop", "Mihai’s phone"];
const SEED: u64 = 0x5EED_0007;
type Bounds = [f32; 4];

struct Practice {
    window: Window,
    own: Client,
    other: Client,
    before: Arc<Snapshot>,
    measured: MeasuredSpot,
    system_back: tokio::sync::watch::Sender<u64>,
    size: (f32, f32),
    reduced: bool,
    capture: bool,
    fixture: tempfile::TempDir,
    /// The steps whose control had to be scrolled to by the test, because the page did not bring it into view by itself.
    hinted: Vec<Step>,
}

fn bounds(window: &Window, anchor: &Anchor) -> Option<Bounds> {
    let label = anchor.test_label();
    window.runner.find(|node, element| {
        (element.accessibility().builder.label() == Some(label.as_str()) && node.is_visible()).then(
            || {
                let a = node.layout().area;
                [a.min_x(), a.min_y(), a.max_x(), a.max_y()]
            },
        )
    })
}

fn contains(b: Bounds, x: f32, y: f32) -> bool {
    x >= b[0] && x <= b[2] && y >= b[1] && y <= b[3]
}

impl Practice {
    fn open(size: (f32, f32), reduced: bool, padding: f32) -> Self {
        Self::opened(size, reduced, padding, None, None)
    }

    /// A window whose owner has seen the practice and opens on Settings, at `tab`, where it is replayed from.
    fn replayed(size: (f32, f32), tab: crate::view::SettingsTab) -> Self {
        Self::opened(size, true, 16., Some(tab), None)
    }

    /// A window whose owner chose text `scale` times larger than the interface (Settings → Appearance), as a phone set to large text.
    fn with_text(size: (f32, f32), scale: f32) -> Self {
        Self::opened(size, true, 16., None, Some(scale))
    }

    fn opened(
        size: (f32, f32),
        reduced: bool,
        padding: f32,
        replay_from: Option<crate::view::SettingsTab>,
        text: Option<f32>,
    ) -> Self {
        let fixture = tempfile::tempdir().unwrap();
        let (mut session, own, other) = Session::paired_for_test(fixture.path());
        if replay_from.is_none() {
            tutorial_unseen(&own, reduced);
        }
        if let Some(scale) = text {
            use peersus_core::{config::SettingsPatch, model::Command};
            tokio::runtime::Builder::new_current_thread()
                .build()
                .unwrap()
                .block_on(own.command(Command::PatchSettings {
                    patch: Box::new(SettingsPatch {
                        text_scale: Some(scale),
                        ..Default::default()
                    }),
                }))
                .unwrap();
        }
        let before = own.snapshot();
        let (system_back, presses) = tokio::sync::watch::channel(0_u64);
        let opened = Arc::get_mut(&mut session).unwrap();
        opened.start = replay_from.map(|tab| (crate::Page::Settings, tab));
        let platform = &mut opened.platform;
        if size != DESKTOP {
            platform.back = Some(BackControl {
                presses,
                leave: Arc::new(|| panic!("a practice Back must not leave the window")),
                hint: Arc::new(|_| panic!("the coach handles Back")),
            });
            // A phone's system bars: 32 px of status at the top and 48 of gesture bar at the bottom are not the window's to draw in.
            if text.is_some() {
                let (width, height) = (size.0 as i32, size.1 as i32);
                platform.safe_area = Some(Arc::new(move || (0, 32, width, height - 48)));
            }
        }
        platform.file_picker = Some(FilePicker {
            open: Arc::new(|_| panic!("practice must not open the native picker")),
            picked: peersus_net::picked::Picked::new(Default::default()),
        });
        platform.camera = Some(CameraControl {
            open: Arc::new(|_| panic!("practice must not open the native camera")),
            close: Arc::new(|| {}),
            refused: Arc::new(|| false),
            turns: Arc::new(|| 0),
        });
        let measured = MeasuredSpot::default();
        let report = measured.clone();
        let window = Window::configured(session, size, 1., move || {
            GlobalContexts::get().insert_context(report);
            GlobalContexts::get().insert_context(Seed(SEED));
            GlobalContexts::get().insert_context(TestDeviceCardPadding(padding));
        });
        Self {
            window,
            own,
            other,
            before,
            measured,
            system_back,
            size,
            reduced,
            capture: false,
            fixture,
            hinted: Vec::new(),
        }
    }

    fn shot(&mut self, step: &str) {
        if self.capture {
            tutorial_shot(
                &mut self.window,
                &format!("{}x{}-{step}", self.size.0, self.size.1),
            );
        }
    }

    fn click(&mut self, words: &str) {
        assert!(
            self.window.click_text(words),
            "{words}: {:?}: {:?}",
            self.size,
            self.window.texts()
        );
    }

    fn wait(&mut self, words: &str) {
        until(&mut self.window, words, |window| window.shows(words));
    }

    fn scroll(&mut self, pixels: f64) {
        self.window.scroll(
            (f64::from(self.size.0 / 2.), f64::from(self.size.1 / 2.)),
            (0., pixels),
        );
    }

    fn reveal(&mut self, words: &str) {
        if !self.window.shows(words) {
            let y = self
                .window
                .runner
                .find(|node, element| {
                    let label = Label::try_downcast(element)?;
                    (label.text.as_ref() == words).then(|| node.layout().area.center().y)
                })
                .unwrap_or(self.size.1 * 1.5);
            self.scroll(f64::from(self.size.1 / 2. - y));
        }
        self.wait(words);
    }

    fn at(&mut self, step: Step) -> Bounds {
        let measured = self.measured.clone();
        let aligned = |window: &Window| {
            measured.target.get().is_some_and(|(active, b)| {
                active == step
                    && b[2] > b[0]
                    && b[3] > b[1]
                    && measured
                        .anchor
                        .borrow()
                        .as_ref()
                        .is_some_and(|a| bounds(window, a) == Some(b))
            }) && measured.coach.get().is_some()
        };
        let hint = |window: &Window| {
            let (active, [_, first, _, last]) = measured.target.get()?;
            if active != step {
                return None;
            }
            if window.shows("Scroll down to find it.") {
                Some(first)
            } else if window.shows("Scroll up to find it.") {
                Some(last)
            } else {
                None
            }
        };
        until(
            &mut self.window,
            &format!("spotlight or scroll instruction at {step:?}"),
            |window| aligned(window) || hint(window).is_some(),
        );
        if let Some(edge) = hint(&self.window) {
            self.hinted.push(step);
            self.scroll(f64::from(self.size.1 / 2. - edge));
            until(
                &mut self.window,
                &format!("spotlight after scrolling at {step:?}"),
                aligned,
            );
        }
        self.window.settle();
        let (_, target) = measured.target.get().unwrap();
        let anchor = measured.anchor.borrow().clone().unwrap();
        assert_eq!(bounds(&self.window, &anchor), Some(target), "{step:?}");
        // A place of the bar never goes under anything: it is lit whole, never as a sliver at the edge of the bar.
        if matches!(anchor, Anchor::Navigation(_)) {
            assert_eq!(
                measured.lit.get(),
                Some(target),
                "{step:?} at {:?}: the place is lit whole",
                self.size
            );
        }
        // The practice's own bar never stands over the control to press (it moves out from over it).
        if !matches!(anchor, Anchor::Coach | Anchor::Continue)
            && let Some(bar) = measured.bar.get()
        {
            assert!(
                bar[2] <= target[0] + 0.5
                    || bar[0] + 0.5 >= target[2]
                    || bar[3] <= target[1] + 0.5
                    || bar[1] + 0.5 >= target[3],
                "{step:?} at {:?}: the bar {bar:?} covers the target {target:?}",
                self.size
            );
        }
        // Where the step names one button inside the lit control, it has a ring of its own, inside the control.
        if crate::tutorial::press(step).is_some() {
            let press = measured.press.get();
            assert!(
                press.is_some_and(|p| p[0] >= target[0] - 0.5
                    && p[1] >= target[1] - 0.5
                    && p[2] <= target[2] + 0.5
                    && p[3] <= target[3] + 0.5),
                "{step:?} at {:?}: the button {press:?} is not ringed inside {target:?}",
                self.size
            );
        }
        let coach = measured.coach.get().unwrap();
        let size = self.size;
        assert!(
            coach[0] >= 0.
                && coach[1] >= 0.
                && coach[2] <= size.0 + 0.5
                && coach[3] <= size.1 + 0.5,
            "{step:?}: note {coach:?} outside {size:?}"
        );
        assert!(
            coach[2] <= target[0] + 0.5
                || coach[0] + 0.5 >= target[2]
                || coach[3] <= target[1] + 0.5
                || coach[1] + 0.5 >= target[3],
            "{step:?} at {size:?}: note {coach:?} covers target {target:?}"
        );
        let (left, top, right, bottom) = self.window.text_area("Skip tutorial").unwrap();
        assert!(
            left >= 0. && top >= 0. && right <= size.0 && bottom <= size.1,
            "{step:?}: Skip tutorial is clipped at {size:?}"
        );
        if step == Step::PairNumber && self.window.shows("Not the same number") {
            self.shot("PairNumber-retry");
        } else {
            self.shot(&format!("{step:?}"));
        }
        target
    }

    fn press_middle(&mut self, b: Bounds) {
        self.window
            .click(f64::from((b[0] + b[2]) / 2.), f64::from((b[1] + b[3]) / 2.));
    }

    fn back(&mut self) {
        self.system_back.send_modify(|count| *count += 1);
        self.window.settle();
    }

    fn start(&mut self, name: Option<&str>) {
        self.wait("Make files fly.");
        self.shot("Intro");
        self.click("Start");
        self.at(Step::Name);
        if let Some(name) = name {
            let old = self.before.settings.device_name.clone();
            self.click(&old);
            self.window
                .chord(Key::Character("a".into()), Code::KeyA, Modifiers::CONTROL);
            self.window.write(name);
        }
        self.click("Show the tutorial");
        self.at(Step::ChooseFile);
    }

    fn open_saved_peers(&mut self) {
        let circle = self.at(Step::ChooseFile);
        tutorial_circle(&mut self.window, circle, MIN_TOUCH_MS + 10);
        self.at(Step::SamplePicker);
        self.click("vacation.svg");
        let mut circle = self.at(Step::MakeCode);
        if !self.window.shows("OUTGOING · PREPARED") {
            self.reveal("OUTGOING · PREPARED");
            self.scroll(520.);
            circle = self.at(Step::MakeCode);
        }
        tutorial_circle(&mut self.window, circle, MIN_TOUCH_MS + 10);
        until(
            &mut self.window,
            "QR rendered by the Send circle",
            |window| {
                !window.shows("RECEIVE › SCAN")
                    && window
                        .runner
                        .find(|node, el| {
                            let image = Image::try_downcast(el)?;
                            let area = node.layout().area;
                            let centre = area.center();
                            (node.is_visible()
                                && image.image_data.sampling_mode == SamplingMode::Nearest
                                && contains(circle, centre.x, centre.y)
                                && area.width() > 50.)
                                .then_some(())
                        })
                        .is_some()
            },
        );
        self.shot("ShowCode");
        self.wait(if self.reduced {
            "Code read"
        } else {
            "RECEIVE › SCAN"
        });
        self.shot("ScanCode");
        if self.reduced && self.capture {
            let still = self.window.png();
            self.window.runner.poll_n(Duration::from_millis(6), 4);
            assert_eq!(
                self.window.png(),
                still,
                "the other-phone scene does not animate in reduced motion"
            );
        }
        self.at(Step::SentByCode);
        self.reveal("OUTGOING · DONE");
        self.click("Continue");
        self.at(Step::SavedPeer);
    }

    fn choose_peer(&mut self, peer: &str) -> Bounds {
        self.reveal(peer);
        self.click(peer);
        self.at(Step::HoldCircle)
    }

    fn send(&mut self, hold: Bounds, peer: &str) {
        tutorial_circle(&mut self.window, hold, MIN_TOUCH_MS + 10);
        assert!(
            self.window.shows("HOLD TO SEND"),
            "a short press must not queue the file"
        );
        tutorial_circle(&mut self.window, hold, CONFIRM_MS + 100);
        self.wait("SENDING");
        self.reveal_transfer_clock();
        let reduced = self.reduced;
        until(
            &mut self.window,
            "real outgoing progress and clock",
            |window| moving(window, "OUTGOING", reduced),
        );
        self.shot("Sending");
        self.at(Step::SentDirect);
        self.reveal("OUTGOING · DONE");
        self.wait(&format!(
            "The practice send to {peer} is complete. Press Continue."
        ));
    }

    fn receive(&mut self, peer: &str) {
        self.click("Continue");
        let offer = self.at(Step::Offer);
        self.wait(&format!("{peer} wants to send you a file"));
        self.wait(&format!(
            "{peer} is offering you a file. Press Accept to take it."
        ));
        self.click("PEERS");
        assert!(
            self.window.shows("Accept"),
            "a different page does not advance this step"
        );
        self.click_in(offer, "Cancel");
        until(
            &mut self.window,
            "the practice still offers the file",
            |window| {
                window
                    .texts()
                    .iter()
                    .any(|text| text.contains("so that you can try Accept"))
            },
        );
        self.click_in(offer, "Accept");
        self.reveal_transfer_clock();
        let reduced = self.reduced;
        until(
            &mut self.window,
            "real incoming progress and clock",
            |window| moving(window, "INCOMING", reduced),
        );
        self.shot("Receiving");
        self.at(Step::Received);
        self.reveal("INCOMING · DONE");
        self.wait(&format!(
            "The practice file from {peer} arrived. Press Peers to find your saved devices."
        ));
        self.click("PEERS");
        self.at(Step::AddPeer);
    }

    fn reveal_transfer_clock(&mut self) {
        if !self
            .window
            .texts()
            .iter()
            .any(|text| transfer_clock(text).is_some())
        {
            self.scroll(-f64::from(self.size.1 * 0.6));
        }
    }

    fn numbers(&self, round: &Round, card: Bounds, local: bool) -> Vec<u8> {
        self.window.runner.find_many(|node, element| {
            let number = Label::try_downcast(element)?.text.parse::<u8>().ok()?;
            let centre = node.layout().area.center();
            (node.is_visible()
                && round.theirs.contains(&number)
                && contains(card, centre.x, centre.y) == local)
                .then_some(number)
        })
    }

    fn click_in(&mut self, control: Bounds, words: &str) {
        let centre = self
            .window
            .runner
            .find(|node, element| {
                let centre = node.layout().area.center();
                (Label::try_downcast(element)?.text == words
                    && node.is_visible()
                    && contains(control, centre.x, centre.y))
                .then_some(centre)
            })
            .unwrap_or_else(|| panic!("{words:?} is not in the real control at {control:?}"));
        self.window.click(centre.x.into(), centre.y.into());
    }

    fn select_number(&mut self, card: Bounds, number: u8) {
        self.click_in(card, &number.to_string());
    }

    fn verify_isolated(&self, expected_name: &str, finished: bool) {
        let after = self.own.snapshot();
        let before = &self.before;
        assert_eq!(
            after.settings,
            Settings {
                device_name: expected_name.to_owned(),
                tutorial_seen: finished,
                ..before.settings.clone()
            }
        );
        assert_eq!(after.transfers, before.transfers);
        assert_eq!(after.files_code, before.files_code);
        assert_eq!(after.pairing, before.pairing);
        assert_eq!(after.staged_text, before.staged_text);
        assert_eq!(
            after.peers.iter().map(|p| &p.id).collect::<Vec<_>>(),
            before.peers.iter().map(|p| &p.id).collect::<Vec<_>>()
        );
        assert_eq!(after.staged, before.staged);
        assert_eq!(after.plugins, before.plugins);
        assert_eq!(after.notifications, before.notifications);
        assert_eq!(after.grants, before.grants);
        assert!(
            self.other.snapshot().transfers.is_empty() && self.other.snapshot().pairing.is_empty()
        );
        let persisted = peersus_net::settings::SettingsStore::open(
            self.fixture.path().join("this-device/preferences.json"),
        )
        .unwrap();
        assert_eq!(persisted.current(), &after.settings);
    }
}

fn transfer_percent(text: &str, direction: &str) -> Option<u8> {
    text.strip_prefix(direction)?
        .strip_prefix(" · ")?
        .strip_suffix('%')?
        .parse()
        .ok()
}

fn transfer_clock(text: &str) -> Option<&str> {
    let (amount, clock) = text.rsplit_once(" · ")?;
    (amount.contains(" of ") && clock.ends_with(" elapsed")).then_some(clock)
}

fn moving(window: &Window, direction: &str, reduced: bool) -> bool {
    let texts = window.texts();
    texts.iter().any(|text| {
        transfer_percent(text, direction).is_some_and(|percent| {
            if reduced {
                percent == 100
            } else {
                (1..100).contains(&percent)
            }
        })
    }) && texts
        .iter()
        .any(|text| transfer_clock(text).is_some_and(|clock| reduced || clock != "0:00 elapsed"))
}

#[test]
fn tutorial_uses_the_real_send_layout_at_both_sizes() {
    for (size, desktop) in [(DESKTOP, true), (NARROW, false)] {
        let mut tour = Practice::open(size, true, 16.);
        tour.start(None);
        let circle = tour.at(Step::ChooseFile);
        let hero = tour.window.text_area("One action. One destination. Move files between your devices without a labyrinth of menus.").unwrap_or_else(|| {
            panic!("the real Send intro is missing: {:?}", tour.window.texts())
        });
        if desktop {
            assert!(hero.2 <= circle[0] && hero.3 > circle[1]);
        } else {
            assert!(hero.3 <= circle[1]);
        }
    }
}

/// A replay is started from a button in Settings, and Settings goes away as the practice opens: the practice must still answer the
/// window's commands, so the code of step 3 is made and the tour goes on, instead of "Application stopped" and the circle asking for a
/// file again.
#[test]
fn tutorial_replayed_from_settings_makes_the_code_of_step_three_and_goes_on() {
    use crate::view::SettingsTab;
    for (size, tab) in [
        (DESKTOP, SettingsTab::About),
        (PHONE, SettingsTab::Overview),
    ] {
        let mut tour = Practice::replayed(size, tab);
        tour.reveal("Show the tutorial again");
        tour.click("Show the tutorial again");
        tour.start(None);
        tour.open_saved_peers();
        assert!(
            !tour.window.shows("Application stopped"),
            "{size:?}: {:?}",
            tour.window.texts()
        );
    }
}

#[test]
fn tutorial_follows_a_real_device_card_size_change_without_changing_the_coach() {
    for size in [DESKTOP, NARROW] {
        let mut changes = Vec::new();
        for padding in [16., 28.] {
            let live = Window::configured(
                Session::serving(crate::demo::snapshot_sized(3, 0)),
                size,
                1.,
                move || {
                    GlobalContexts::get().insert_context(TestDeviceCardPadding(padding));
                },
            );
            let normal = bounds(&live, &Anchor::SendDevices).unwrap();
            let mut practice = Practice::open(size, true, padding);
            practice.start(None);
            practice.open_saved_peers();
            let spotlight = practice.at(Step::SavedPeer);
            changes.push((normal[3] - normal[1], spotlight[3] - spotlight[1]));
        }
        let (normal, guide) = (changes[1].0 - changes[0].0, changes[1].1 - changes[0].1);
        assert!(
            normal > 12. && (normal - guide).abs() < 1.,
            "real layout Δ {normal}, spotlight Δ {guide}"
        );
    }
}

/// A phone set to large text (its buttons taller, the page longer): the practice's bar never stands over the control to press, and
/// what each step points at is in view. The second is a phone whose screen is 346 by 768 at text 1.3, as the owner's at Add device.
#[test]
fn tutorial_with_large_text_keeps_its_bar_off_the_control_to_press() {
    for (size, scale) in [
        (PHONE, 1.5),
        ((346., 768.), 1.3),
        ((346., 768.), 1.5),
        ((346., 768.), 1.75),
    ] {
        let peer = PEERS[0];
        let mut tour = Practice::with_text(size, scale);
        tour.capture = std::env::var_os("PEERSUS_TUTORIAL_SHOTS").is_some();
        tour.start(None);
        tour.open_saved_peers();
        let hold = tour.choose_peer(peer);
        tour.send(hold, peer);
        tour.receive(peer);
        tour.click("Add device");
        tour.at(Step::PairNumber);
    }
}

/// On a phone the control of a step may stand below the fold: the page scrolls to it by itself, with no swipe, so every saved device
/// and the offer are in view as their step begins.
#[test]
fn tutorial_scrolls_a_control_below_the_fold_into_view_by_itself() {
    for size in [PHONE, NARROW] {
        let peer = PEERS[2];
        let mut tour = Practice::open(size, true, 16.);
        tour.start(None);
        tour.open_saved_peers();
        for name in PEERS {
            let (_, top, _, bottom) = tour
                .window
                .text_area(name)
                .unwrap_or_else(|| panic!("{size:?}: {name} is not laid out"));
            assert!(
                top >= 0. && bottom <= size.1,
                "{size:?}: {name} at {top}..{bottom} is out of the window"
            );
        }
        let hold = tour.choose_peer(peer);
        tour.send(hold, peer);
        tour.click("Continue");
        tour.at(Step::Offer);
        assert!(
            !tour
                .hinted
                .iter()
                .any(|step| matches!(step, Step::SavedPeer | Step::Offer)),
            "{size:?}: the test had to scroll to {:?}",
            tour.hinted
        );
    }
}

#[test]
fn tutorial_real_pages_anchors_and_sandbox_end_to_end() {
    // The last is a phone held sideways: the places stand down the side and the page is short.
    for (index, size) in [DESKTOP, NARROW, PHONE, (915., 412.)]
        .into_iter()
        .enumerate()
    {
        let peer = PEERS[index % PEERS.len()];
        let mut tour = Practice::open(size, size != DESKTOP, 16.);
        tour.capture = size == DESKTOP || size == NARROW;
        tour.start(Some("Practice desk"));
        tour.click("TRANSFERS");
        tour.at(Step::ChooseFile);
        tour.open_saved_peers();
        let hold = tour.choose_peer(peer);
        tour.send(hold, peer);
        tour.receive(peer);
        tour.click("Add device");
        let card = tour.at(Step::PairNumber);
        tour.wait("Tablet wants to pair");
        tour.wait("Choose the number Tablet chose.");
        let mut rng = Rng::new(SEED);
        let first = Round::draw(&mut rng, &[], 1, None);
        assert_eq!(tour.numbers(&first, card, true), first.ours);
        assert_eq!(tour.numbers(&first, card, false), first.theirs);
        let wrong = first.ours[first.chose];
        assert_ne!(
            wrong,
            first.chosen(),
            "the same position must be the wrong answer"
        );
        tour.select_number(card, wrong);
        tour.wait("Not the same number");
        let card = tour.at(Step::PairNumber);
        let retry = Round::draw(&mut rng, &first.theirs, 2, Some(Wrong::Number(wrong)));
        assert!(retry.theirs.iter().all(|n| !first.theirs.contains(n)));
        assert_eq!(tour.numbers(&retry, card, true), retry.ours);
        assert_eq!(tour.numbers(&retry, card, false), retry.theirs);
        tour.select_number(card, retry.chosen());
        tour.at(Step::Paired);
        tour.reveal("Tablet");
        tour.click("TRANSFERS");
        tour.at(Step::Transfers);
        for words in [
            "Search transfers",
            "holiday-videos.zip",
            "OUTGOING · FAILED · Application stopped before transfer completion",
            "OUTGOING · DONE",
            "INCOMING · DONE",
            "Cancel",
        ] {
            tour.reveal(words);
        }
        tour.click("EXTENSIONS");
        tour.at(Step::Transfers);
        tour.click("Cancel");
        tour.at(Step::Cancelled);
        tour.wait("OUTGOING · CANCELLED");
        assert!(!tour.window.shows("Cancel"));
        tour.click("EXTENSIONS");
        let switcher = tour.at(Step::Switcher);
        tour.wait(&format!("{peer}: I sent you the photos."));
        tour.press_middle(switcher);
        tour.at(Step::SwitchChoice);
        tour.click("Back");
        let switcher = tour.at(Step::Switcher);
        assert!(!tour.window.shows("Location"), "Back closes the real menu");
        tour.press_middle(switcher);
        let menu = tour.at(Step::SwitchChoice);
        tour.click_in(menu, "Location");
        tour.wait("A map of devices that allowed location sharing.");
        let switcher = tour.at(Step::Switcher);
        tour.shot("Location");
        tour.press_middle(switcher);
        let menu = tour.at(Step::SwitchChoice);
        tour.click_in(menu, "Tutorial");
        tour.wait("Practice fireworks. No extension was installed.");
        tour.shot("Fireworks");
        tour.at(Step::Switched);
        tour.wait(&format!(
            "{}\nPress Continue to finish.",
            crate::settings_page::EXTENSION_PAGES_TOGETHER_NOTE
        ));
        tour.click("Continue");
        tour.wait("You’re all set.");
        tour.shot("Done");
        tour.click("Done");
        until(&mut tour.window, "normal Send", |window| {
            window.shows("CHOOSE FILES") && !window.shows("Skip tutorial")
        });
        assert!(!tour.window.shows(peer));
        assert!(
            tour.hinted.is_empty(),
            "{size:?}: the test had to scroll to {:?}",
            tour.hinted
        );
        tour.verify_isolated("Practice desk", true);
    }
}

#[test]
fn tutorial_visible_back_and_escape_restore_the_same_draft_and_recipient() {
    let mut tour = Practice::open(DESKTOP, true, 16.);
    tour.window.key(NamedKey::Escape);
    tour.wait("Make files fly.");
    tour.start(None);
    tour.click("Back");
    tour.at(Step::Name);
    tour.click("Show the tutorial");
    tour.open_saved_peers();
    tour.choose_peer(PEERS[0]);
    tour.window.key(NamedKey::Escape);
    tour.at(Step::SavedPeer);
    assert!(!tour.window.shows("HOLD TO SEND"));
    let circle = tour.choose_peer(PEERS[1]);
    tour.send(circle, PEERS[1]);
    tour.window.key(NamedKey::Escape);
    let restored = tour.at(Step::HoldCircle);
    tour.send(restored, PEERS[1]);
    tour.verify_isolated(&tour.before.settings.device_name, false);
}

#[test]
fn tutorial_phone_back_callback_and_key_are_one_step_per_press() {
    let mut tour = Practice::open(PHONE, true, 16.);
    tour.start(None);
    tour.back();
    tour.window.key(NamedKey::BrowserBack);
    tour.at(Step::Name);
    assert!(!tour.window.shows("Make files fly."));
    tour.window.key(NamedKey::BrowserBack);
    tour.wait("Make files fly.");
    tour.back();
    tour.wait("Make files fly.");
    assert!(!tour.own.snapshot().settings.tutorial_seen);
}
