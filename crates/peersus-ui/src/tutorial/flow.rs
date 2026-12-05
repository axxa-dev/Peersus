use std::time::Instant;

use super::sim::{self, Rng, Round, Wrong};
use crate::{Page, i18n, view::CircleAct};

/// Where the person is in the practice. The order of the variants is the order of the tour.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Step {
    Intro,
    Name,
    ChooseFile,
    SamplePicker,
    MakeCode,
    ShowCode,
    ScanCode,
    SentByCode,
    SavedPeer,
    HoldCircle,
    Sending,
    SentDirect,
    Offer,
    Receiving,
    Received,
    AddPeer,
    PairNumber,
    Paired,
    Transfers,
    Cancelled,
    Switcher,
    SwitchChoice,
    Fireworks,
    Switched,
    Done,
}

/// What the person pressed. Only the press a step waits for moves it on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Press {
    Start,
    /// The name was confirmed with one of its two choices.
    Named,
    Circle(CircleAct),
    Sample,
    /// One of the saved devices, by its place in the list.
    Peer(usize),
    Accept,
    Decline,
    AddPeer,
    Number(u8),
    Refuse,
    CancelTransfer,
    Continue,
    Switcher(bool),
    Extension(usize),
}

/// The example extension that draws the fireworks, by its place in the switcher.
pub(super) const FIREWORKS_CHOICE: usize = 2;

/// What the tour remembers of what the person did, apart from where they are. It is the practice's own state: it never reaches
/// the owner.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Data {
    pub(super) qr_sent_at: Option<Instant>,
    /// The saved device the person chose to send to, by its place in the list.
    pub(super) peer: Option<usize>,

    /// The pairing now shown.
    pub(super) round: Option<Round>,
    /// Whether the pairing was done: the new device is among the saved ones.
    pub(super) paired: bool,
    /// Whether Cancel was pressed on the offer (it stays, for Accept to be practised).
    pub(super) declined: bool,
    /// Whether the transfer that goes on in the list was cancelled.
    pub(super) cancelled: bool,
    pub(super) cancelled_percent: u8,
    /// The example extension shown, by its place in the switcher.
    pub(super) extension: usize,
    pub(super) sent_at: Option<Instant>,
    pub(super) received_at: Option<Instant>,
    pub(super) cancelled_at: Option<Instant>,
    pub(super) rng: Rng,
}

impl Data {
    fn new(seed: u64) -> Self {
        Self {
            peer: None,
            qr_sent_at: None,
            round: None,
            paired: false,
            declined: false,
            cancelled: false,
            cancelled_percent: 0,
            extension: 0,
            sent_at: None,
            received_at: None,
            cancelled_at: None,
            rng: Rng::new(seed),
        }
    }

    /// The name of the device the person chose, in their language: what every text after the choice calls it.
    pub(super) fn peer_name(&self, language: i18n::Language) -> String {
        match self.peer.and_then(|place| sim::SAVED.get(place)) {
            Some(name) => i18n::translate(language, name).to_owned(),
            None => i18n::translate(language, "the device").to_owned(),
        }
    }
}

/// The practice's whole state: where the person is is kept beside it (the window's `State<Option<Step>>`), and so is how they got there.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Tour {
    pub(super) data: Data,
    /// The steps the person waited at, with what the practice remembered when they left each: Back returns to the newest.
    pub(super) trail: Vec<(Step, Data)>,
    /// Counted at every move from one step to another, so that a timer of a step that was left tells it is no longer wanted.
    pub(super) generation: u64,
    pub(super) entered: Instant,
    pub(super) entered_unix: u64,
    /// Only changes when a restored page must forget its temporary inputs and scroll.
    pub(super) restore: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Outcome {
    /// Not what the step waits for: nothing changed.
    Ignored,
    /// What the practice remembers changed and the step is the same.
    Stayed,
    Moved(Step),
}

impl Step {
    pub(crate) fn page(self) -> Option<Page> {
        Some(match self {
            Self::Intro | Self::Name | Self::Done => return None,
            Self::ChooseFile
            | Self::SamplePicker
            | Self::MakeCode
            | Self::ShowCode
            | Self::ScanCode
            | Self::SentByCode
            | Self::SavedPeer
            | Self::HoldCircle
            | Self::Sending
            | Self::SentDirect => Page::Send,
            Self::Offer | Self::Receiving | Self::Received => Page::Receive,
            Self::AddPeer | Self::PairNumber | Self::Paired => Page::Peers,
            Self::Transfers | Self::Cancelled => Page::Transfers,
            Self::Switcher | Self::SwitchChoice | Self::Fireworks | Self::Switched => {
                Page::Extensions
            }
        })
    }

    pub(super) fn number(self) -> u8 {
        match self {
            Self::Intro => 1,
            Self::Name => 2,
            Self::SavedPeer | Self::HoldCircle | Self::Sending | Self::SentDirect => 4,
            _ => match self.page() {
                Some(Page::Send) => 3,
                Some(Page::Receive) => 5,
                Some(Page::Peers) => 6,
                Some(Page::Transfers) => 7,
                Some(Page::Extensions) => 8,
                _ => 9,
            },
        }
    }

    /// A step that plays by itself and waits for no press.
    pub(super) fn is_scene(self) -> bool {
        matches!(
            self,
            Self::ShowCode | Self::ScanCode | Self::Sending | Self::Receiving | Self::Fireworks
        )
    }

    /// A step that is only the open list of the one before it: Back never stops there.
    fn is_transient(self) -> bool {
        self == Self::SwitchChoice
    }

    /// Where the tab of a place of the bar is pressed to go on, if this step waits for one.
    pub(crate) fn next_place(self) -> Option<Page> {
        match self {
            Self::Received => Some(Page::Peers),
            Self::Paired => Some(Page::Transfers),
            Self::Cancelled => Some(Page::Extensions),
            _ => None,
        }
    }

    pub(crate) fn navigated(self, page: Page) -> Option<Self> {
        match (self, page) {
            (Self::Received, Page::Peers) => Some(Self::AddPeer),
            (Self::Paired, Page::Transfers) => Some(Self::Transfers),
            (Self::Cancelled, Page::Extensions) => Some(Self::Switcher),
            _ => None,
        }
    }

    /// How long a scene plays, in milliseconds, and the step it ends in.
    pub(super) fn timed(self, reduced: bool) -> Option<(u64, Self)> {
        Some(match self {
            Self::ShowCode => (1_100, Self::ScanCode),
            Self::ScanCode => (if reduced { 2_500 } else { 4_300 }, Self::SentByCode),
            Self::Sending => (
                if reduced { 650 } else { sim::SEND_MS + 350 },
                Self::SentDirect,
            ),
            Self::Receiving => (
                if reduced { 650 } else { sim::RECEIVE_MS + 350 },
                Self::Received,
            ),
            Self::Fireworks => (if reduced { 650 } else { 1_800 }, Self::Switched),
            _ => return None,
        })
    }

    /// Whether the step is a card laid over the whole window, hiding the page under it: the welcome, the name, the example file and
    /// the end. The coach lays its card for these, and the window tells the page it is hidden for as long.
    pub(crate) fn covers_page(self) -> bool {
        matches!(
            self,
            Self::Intro | Self::Name | Self::SamplePicker | Self::Done
        )
    }
}

/// The short note beside the control to press, naming the devices met so far.
pub(crate) fn note(step: Step, data: &Data, language: i18n::Language) -> Option<String> {
    let with = |words: &str, name: String| i18n::format(language, words, &[("name", &name)]);
    let said = |words: &str| i18n::translate(language, words).to_owned();
    Some(match step {
        Step::Name => said("Choose the name others will see, then press Show the tutorial."),
        Step::ChooseFile => said("Press the circle to choose what to send."),
        Step::SamplePicker => said("Choose the bundled postcard. It stays on this device."),
        Step::MakeCode => said(
            "Sending to a device you haven’t paired? Press the circle again to show a QR code.",
        ),
        Step::SentByCode => said("The practice send is complete. Press Continue."),
        Step::SavedPeer => said("Saved devices are listed here. Choose one device to send to."),
        Step::HoldCircle => said("Hold the circle until it fills. A short press won’t send."),
        Step::SentDirect => with(
            "The practice send to {name} is complete. Press Continue.",
            data.peer_name(language),
        ),
        Step::Offer => with(
            "{name} is offering you a file. Press Accept to take it.",
            data.peer_name(language),
        ),
        Step::Received => with(
            "The practice file from {name} arrived. Press Peers to find your saved devices.",
            data.peer_name(language),
        ),
        Step::AddPeer => {
            said("These are your saved devices. Press Add device to practise pairing.")
        }
        Step::PairNumber => with(
            "Choose the number {name} chose.",
            i18n::translate(language, sim::NEWCOMER).to_owned(),
        ),
        Step::Paired => with(
            "{name} is paired. Press Transfers to see what was sent and received.",
            i18n::translate(language, sim::NEWCOMER).to_owned(),
        ),
        Step::Transfers => said(
            "Each transfer shows its state: moving, failed or done. Press Cancel on the one moving to stop it.",
        ),
        Step::Cancelled => said(
            "Cancelled stays in the list, like failed (with its reason) and done. Press Extensions to continue.",
        ),
        Step::Switcher => {
            said("Open the extension switcher beside the logo to see the example pages.")
        }
        Step::SwitchChoice => said("Choose Tutorial from the extension switcher."),
        Step::Switched => format!(
            "{}\n{}",
            said(crate::settings_page::EXTENSION_PAGES_TOGETHER_NOTE),
            said("Press Continue to finish."),
        ),
        _ => return None,
    })
}

impl Tour {
    pub(crate) fn new(seed: u64) -> Self {
        Self {
            data: Data::new(seed),
            trail: Vec::new(),
            generation: 0,
            entered: Instant::now(),
            entered_unix: crate::unix_now(),
            restore: 0,
        }
    }

    /// The practice from its start again, on what is left of the stream of numbers: a replay shows other numbers than the run before.
    pub(crate) fn restarted(&self) -> Self {
        Self::new(self.data.rng.seed_after())
    }

    /// Whether there is a step to go back to.
    pub(crate) fn can_go_back(&self) -> bool {
        !self.trail.is_empty()
    }

    /// Leaving `from` for `to`. Going on leaves the step to come back to, with what the practice remembered while it was shown
    /// (`before`); going back to a step that lies behind drops what lay after it. A scene is never come back to: it would only play
    /// on again; and neither is the list that only opens from a step.
    fn record(&mut self, from: Step, to: Step, before: Data) {
        self.generation += 1;
        self.entered = Instant::now();
        self.entered_unix = crate::unix_now();
        if to > from {
            if !from.is_scene() && !from.is_transient() {
                self.trail.retain(|(step, _)| *step < from);
                self.trail.push((from, before));
            }
        } else {
            self.trail.retain(|(step, _)| *step < to);
        }
    }

    /// What `press` does at `step`: the one thing each step waits for, and nothing else.
    pub(super) fn press(&mut self, step: Step, press: Press) -> Outcome {
        let before = self.data.clone();
        let data = &mut self.data;
        let to = match (step, press) {
            (Step::Intro, Press::Start) => Step::Name,
            (Step::Name, Press::Named) => Step::ChooseFile,
            (Step::ChooseFile, Press::Circle(CircleAct::Choose)) => Step::SamplePicker,
            // A sample prepared by a file chooser becomes the normal Send draft on the next mount.
            (Step::SamplePicker, Press::Sample) => {
                self.restore += 1;
                Step::MakeCode
            }
            (
                Step::MakeCode | Step::SavedPeer | Step::HoldCircle,
                Press::Circle(CircleAct::Choose),
            ) => {
                data.peer = None;
                Step::SamplePicker
            }
            (Step::MakeCode, Press::Circle(CircleAct::MakeCode)) => Step::ShowCode,
            (Step::SentByCode, Press::Continue) => {
                self.restore += 1;
                Step::SavedPeer
            }
            (Step::SavedPeer, Press::Peer(place)) if place < sim::SAVED.len() => {
                data.peer = Some(place);
                // Bring the real circle back into view after scrolling the list on a phone.
                self.restore += 1;
                Step::HoldCircle
            }
            (Step::HoldCircle, Press::Circle(CircleAct::Send)) => Step::Sending,
            (Step::SentDirect, Press::Continue) => Step::Offer,
            (Step::Switched, Press::Continue) => Step::Done,
            (Step::Offer, Press::Accept) => Step::Receiving,
            (Step::Offer, Press::Decline) => {
                data.declined = true;
                return Outcome::Stayed;
            }
            (Step::AddPeer, Press::AddPeer) => {
                data.round = Some(Round::draw(&mut data.rng, &[], 1, None));
                Step::PairNumber
            }
            (Step::PairNumber, Press::Number(_) | Press::Refuse) => {
                let Some(round) = data.round.clone() else {
                    return Outcome::Ignored;
                };
                let wrong = match press {
                    Press::Number(number) if !round.ours.contains(&number) => {
                        return Outcome::Ignored;
                    }
                    Press::Number(number) if number == round.chosen() => {
                        data.paired = true;
                        // Show the saved devices instead of the invitation that was just used.
                        self.restore += 1;
                        self.record(step, Step::Paired, before);
                        return Outcome::Moved(Step::Paired);
                    }
                    Press::Number(number) => Wrong::Number(number),
                    _ => Wrong::Refused,
                };
                // Not the number the other device chose, or none: the pairing starts again with other numbers.
                data.round = Some(Round::draw(
                    &mut data.rng,
                    &round.theirs,
                    round.attempt.saturating_add(1),
                    Some(wrong),
                ));
                return Outcome::Stayed;
            }
            (Step::Transfers, Press::CancelTransfer) => {
                data.cancelled = true;
                data.cancelled_at = Some(Instant::now());
                Step::Cancelled
            }
            (Step::Switcher, Press::Switcher(true)) => Step::SwitchChoice,
            (Step::SwitchChoice, Press::Switcher(false)) => Step::Switcher,
            (Step::SwitchChoice, Press::Extension(place)) => {
                data.extension = place;
                if place == FIREWORKS_CHOICE {
                    Step::Fireworks
                } else {
                    // Another example page is shown, and the list closes after the choice.
                    return Outcome::Stayed;
                }
            }
            _ => return Outcome::Ignored,
        };
        self.record(step, to, before);
        Outcome::Moved(to)
    }

    /// A scene ended: the step it leads to, if `step` is a scene.
    pub(super) fn elapse(&mut self, step: Step) -> Option<Step> {
        let (_, next) = step.timed(false)?;
        match step {
            Step::ScanCode => self.data.qr_sent_at = Some(Instant::now()),
            Step::Sending => self.data.sent_at = Some(Instant::now()),
            Step::Receiving => self.data.received_at = Some(Instant::now()),
            _ => {}
        }
        let data = self.data.clone();
        self.record(step, next, data);
        Some(next)
    }

    /// The tab of `page` was pressed at `step`: where the tour goes on, if it waits for exactly that.
    pub(crate) fn navigate(&mut self, step: Step, page: Page) -> Option<Step> {
        let to = step.navigated(page)?;
        let data = self.data.clone();
        self.record(step, to, data);
        Some(to)
    }

    /// One step back, as it was left: what the practice remembered then comes back with it. `None` at the first.
    pub(super) fn back(&mut self) -> Option<Step> {
        let (step, data) = self.trail.pop()?;
        self.data = data;
        self.generation += 1;
        self.entered = Instant::now();
        self.entered_unix = crate::unix_now();
        self.restore += 1;
        Some(step)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use i18n::Language;

    const ENGLISH: Language = Language::ENGLISH;

    /// Every step, in the order of the tour.
    const EVERY_STEP: [Step; 25] = [
        Step::Intro,
        Step::Name,
        Step::ChooseFile,
        Step::SamplePicker,
        Step::MakeCode,
        Step::ShowCode,
        Step::ScanCode,
        Step::SentByCode,
        Step::SavedPeer,
        Step::HoldCircle,
        Step::Sending,
        Step::SentDirect,
        Step::Offer,
        Step::Receiving,
        Step::Received,
        Step::AddPeer,
        Step::PairNumber,
        Step::Paired,
        Step::Transfers,
        Step::Cancelled,
        Step::Switcher,
        Step::SwitchChoice,
        Step::Fireworks,
        Step::Switched,
        Step::Done,
    ];

    fn every_press() -> Vec<Press> {
        let mut all = vec![
            Press::Start,
            Press::Named,
            Press::Sample,
            Press::Accept,
            Press::Decline,
            Press::AddPeer,
            Press::Refuse,
            Press::CancelTransfer,
            Press::Continue,
            Press::Switcher(true),
            Press::Switcher(false),
        ];
        all.extend([CircleAct::Choose, CircleAct::MakeCode, CircleAct::Send].map(Press::Circle));
        all.extend((0..=sim::SAVED.len()).map(Press::Peer));
        all.extend([0, 27, 48, 63, 99].map(Press::Number));
        all.extend((0..=3).map(Press::Extension));
        all
    }

    fn tour_at(step: Step) -> Tour {
        let mut tour = Tour::new(5);
        tour.data.round = Some(Round::draw(&mut Rng::new(5), &[], 1, None));
        if step > Step::SavedPeer {
            tour.data.peer = Some(1);
        }
        tour
    }

    #[test]
    fn a_step_moves_on_only_for_the_press_it_waits_for() {
        // Each step, with the presses it takes and where they lead; every other press leaves the step and what is remembered as it was.
        let accepted: [(Step, Press, Step); 21] = [
            (Step::Intro, Press::Start, Step::Name),
            (Step::Name, Press::Named, Step::ChooseFile),
            (
                Step::ChooseFile,
                Press::Circle(CircleAct::Choose),
                Step::SamplePicker,
            ),
            (Step::SamplePicker, Press::Sample, Step::MakeCode),
            (
                Step::MakeCode,
                Press::Circle(CircleAct::Choose),
                Step::SamplePicker,
            ),
            (
                Step::SavedPeer,
                Press::Circle(CircleAct::Choose),
                Step::SamplePicker,
            ),
            (
                Step::HoldCircle,
                Press::Circle(CircleAct::Choose),
                Step::SamplePicker,
            ),
            (
                Step::MakeCode,
                Press::Circle(CircleAct::MakeCode),
                Step::ShowCode,
            ),
            (Step::SentByCode, Press::Continue, Step::SavedPeer),
            (Step::SavedPeer, Press::Peer(0), Step::HoldCircle),
            (Step::SavedPeer, Press::Peer(1), Step::HoldCircle),
            (
                Step::HoldCircle,
                Press::Circle(CircleAct::Send),
                Step::Sending,
            ),
            (Step::SentDirect, Press::Continue, Step::Offer),
            (Step::Offer, Press::Accept, Step::Receiving),
            (Step::AddPeer, Press::AddPeer, Step::PairNumber),
            (Step::Transfers, Press::CancelTransfer, Step::Cancelled),
            (Step::Switcher, Press::Switcher(true), Step::SwitchChoice),
            (Step::SwitchChoice, Press::Switcher(false), Step::Switcher),
            (
                Step::SwitchChoice,
                Press::Extension(FIREWORKS_CHOICE),
                Step::Fireworks,
            ),
            (Step::Switched, Press::Continue, Step::Done),
            (Step::SavedPeer, Press::Peer(2), Step::HoldCircle),
        ];
        for step in EVERY_STEP {
            for press in every_press() {
                let mut tour = tour_at(step);
                let before = tour.clone();
                let outcome = tour.press(step, press);
                let expected = accepted
                    .iter()
                    .find(|(from, with, _)| *from == step && *with == press);
                match expected {
                    Some((_, _, to)) => {
                        assert_eq!(outcome, Outcome::Moved(*to), "{step:?} {press:?}")
                    }
                    None => {
                        // The ones that only change what is remembered: the offer's Cancel, a wrong or refused number, a number of
                        // the pairing, an example page chosen, and a Peer that is not in the list.
                        let remembers = matches!(
                            (step, press),
                            (Step::Offer, Press::Decline)
                                | (Step::PairNumber, Press::Refuse)
                                | (Step::SwitchChoice, Press::Extension(_))
                        ) || (step == Step::PairNumber
                            && matches!(press, Press::Number(number) if before.data.round.as_ref().is_some_and(|round| round.ours.contains(&number))));
                        if remembers {
                            assert_ne!(outcome, Outcome::Ignored, "{step:?} {press:?}");
                        } else {
                            assert_eq!(outcome, Outcome::Ignored, "{step:?} {press:?}");
                            assert_eq!(tour, before, "{step:?} {press:?} changed something");
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn the_places_of_the_bar_are_pressed_only_where_the_tour_sends_the_person() {
        let pages = [
            Page::Send,
            Page::Receive,
            Page::Peers,
            Page::Transfers,
            Page::Extensions,
        ];
        let sends = [
            (Step::Received, Page::Peers, Step::AddPeer),
            (Step::Paired, Page::Transfers, Step::Transfers),
            (Step::Cancelled, Page::Extensions, Step::Switcher),
        ];
        for step in EVERY_STEP {
            for page in pages {
                let mut tour = tour_at(step);
                let moved = tour.navigate(step, page);
                let expected = sends
                    .iter()
                    .find(|(from, to, _)| *from == step && *to == page);
                assert_eq!(
                    moved,
                    expected.map(|(_, _, next)| *next),
                    "{step:?} {page:?}"
                );
            }
            assert_eq!(
                step.next_place(),
                sends
                    .iter()
                    .find(|(from, ..)| *from == step)
                    .map(|(_, page, _)| *page)
            );
        }
    }

    /// A person walking the tour: where they are, and every step they passed.
    struct Walker<'a> {
        tour: &'a mut Tour,
        at: Step,
        seen: Vec<Step>,
    }

    impl Walker<'_> {
        fn press(&mut self, press: Press) {
            let Outcome::Moved(next) = self.tour.press(self.at, press) else {
                panic!("{press:?} did not move {:?}", self.at);
            };
            self.at = next;
            self.seen.push(next);
        }

        fn scene(&mut self) {
            self.at = self.tour.elapse(self.at).expect("a scene ends");
            self.seen.push(self.at);
        }

        fn place(&mut self, page: Page) {
            self.at = self
                .tour
                .navigate(self.at, page)
                .expect("the place is pressed");
            self.seen.push(self.at);
        }
    }

    /// Walk the whole tour the way a person does, choosing the saved device at `peer`; every step passed.
    fn walk(tour: &mut Tour, peer: usize) -> Vec<Step> {
        let mut walker = Walker {
            tour,
            at: Step::Intro,
            seen: vec![Step::Intro],
        };
        walker.press(Press::Start);
        walker.press(Press::Named);
        walker.press(Press::Circle(CircleAct::Choose));
        walker.press(Press::Sample);
        walker.press(Press::Circle(CircleAct::MakeCode));
        walker.scene();
        walker.scene();
        walker.press(Press::Continue);
        walker.press(Press::Peer(peer));
        walker.press(Press::Circle(CircleAct::Send));
        walker.scene();
        walker.press(Press::Continue);
        walker.press(Press::Accept);
        walker.scene();
        walker.place(Page::Peers);
        walker.press(Press::AddPeer);
        let chosen = walker.tour.data.round.as_ref().expect("a round").chosen();
        walker.press(Press::Number(chosen));
        walker.place(Page::Transfers);
        walker.press(Press::CancelTransfer);
        walker.place(Page::Extensions);
        walker.press(Press::Switcher(true));
        walker.press(Press::Extension(FIREWORKS_CHOICE));
        walker.scene();
        walker.press(Press::Continue);
        walker.seen
    }

    #[test]
    fn the_whole_tour_is_walked_once_from_the_intro_to_the_end() {
        let mut tour = Tour::new(11);
        let seen = walk(&mut tour, 2);
        assert_eq!(seen.last(), Some(&Step::Done));
        // Every step of the tour was passed, in order, except the list that only opens (and which is passed through).
        let mut order: Vec<Step> = seen.clone();
        order.dedup();
        assert!(
            order
                .windows(2)
                .all(|pair| pair[0] < pair[1] || pair[1] == Step::Switcher),
            "{order:?}"
        );
        for step in EVERY_STEP {
            assert!(seen.contains(&step), "{step:?} was never reached");
        }
        assert_eq!(tour.data.peer, Some(2));
        assert!(tour.data.paired && tour.data.cancelled);
        assert!(tour.data.sent_at.is_some() && tour.data.received_at.is_some());
    }

    #[test]
    fn the_device_the_person_chose_is_named_in_every_text_that_comes_after() {
        for (place, name) in sim::SAVED.iter().enumerate() {
            let mut tour = Tour::new(3);
            walk(&mut tour, place);
            assert_eq!(tour.data.peer_name(ENGLISH), *name);
            for step in [Step::SentDirect, Step::Offer, Step::Received] {
                let words = note(step, &tour.data, ENGLISH).expect("a note");
                assert!(words.contains(name), "{step:?}: {words}");
            }
            // The choice itself names none: it is the person's to make.
            let before = note(Step::SavedPeer, &tour.data, ENGLISH).expect("a note");
            assert!(
                sim::SAVED.iter().all(|saved| !before.contains(saved)),
                "{before}"
            );
            assert!(before.contains("Choose one device"));
        }
        // The pairing names the device that is paired, and nothing else is in its place.
        let tour = Tour::new(3);
        let pair = note(Step::PairNumber, &tour.data, ENGLISH).expect("a note");
        assert_eq!(pair, format!("Choose the number {} chose.", sim::NEWCOMER));
        assert!(!sim::SAVED.contains(&sim::NEWCOMER));
    }

    #[test]
    fn a_wrong_number_starts_the_pairing_again_with_new_numbers_and_the_right_one_pairs() {
        let mut tour = Tour::new(21);
        tour.press(Step::AddPeer, Press::AddPeer);
        let first = tour.data.round.clone().expect("a round");
        let wrong = first
            .ours
            .into_iter()
            .find(|number| *number != first.chosen())
            .expect("two wrong numbers");
        // A number that is in the same place as the chosen one on the other device is wrong too: only the number counts.
        let place_of_chosen_there = first.chose;
        let same_place = first.ours[place_of_chosen_there];
        assert_ne!(same_place, first.chosen());
        assert_eq!(
            tour.press(Step::PairNumber, Press::Number(same_place)),
            Outcome::Stayed
        );
        let second = tour.data.round.clone().expect("a round");
        assert_eq!(second.wrong, Some(Wrong::Number(same_place)));
        assert_eq!(second.attempt, 2);
        assert!(
            second.theirs.iter().all(|n| !first.theirs.contains(n)),
            "{first:?} {second:?}"
        );
        assert!(!tour.data.paired);
        // Refusing starts it again too.
        assert_eq!(tour.press(Step::PairNumber, Press::Refuse), Outcome::Stayed);
        let third = tour.data.round.clone().expect("a round");
        assert_eq!((third.attempt, third.wrong), (3, Some(Wrong::Refused)));
        // A number that is not on the screen at all does nothing.
        assert_eq!(
            tour.press(
                Step::PairNumber,
                Press::Number(wrong.wrapping_add(1).min(9))
            ),
            Outcome::Ignored
        );
        // The right one pairs, wherever it stands.
        let right = third.chosen();
        assert_eq!(
            tour.press(Step::PairNumber, Press::Number(right)),
            Outcome::Moved(Step::Paired)
        );
        assert!(tour.data.paired);
    }

    #[test]
    fn the_same_seed_shows_the_same_numbers_and_another_seed_other_ones() {
        let numbers = |seed| {
            let mut tour = Tour::new(seed);
            tour.press(Step::AddPeer, Press::AddPeer);
            tour.data.round.clone().expect("a round")
        };
        assert_eq!(numbers(8), numbers(8));
        assert_ne!(numbers(8), numbers(9));
    }

    #[test]
    fn back_returns_one_step_with_what_was_remembered_then() {
        let mut tour = Tour::new(4);
        assert_eq!(tour.back(), None, "nothing is behind the first step");
        assert!(!tour.can_go_back());
        let seen = walk(&mut tour, 1);
        assert_eq!(seen.last(), Some(&Step::Done));
        // Back from the end: the step before it, with the example page that was open.
        assert_eq!(tour.back(), Some(Step::Switched));
        // The scene before it is not a place to return to: the list it came of is closed, and Back is at the switcher.
        assert_eq!(tour.back(), Some(Step::Switcher));
        assert_eq!(tour.data.extension, 0);
        assert_eq!(tour.back(), Some(Step::Cancelled));
        // Back from Cancelled: the transfer goes on again, and the person can cancel it again.
        assert_eq!(tour.back(), Some(Step::Transfers));
        assert!(!tour.data.cancelled && tour.data.cancelled_at.is_none());
        // Back into the pairing: the numbers are the ones that were shown, and the pairing is undone.
        assert_eq!(tour.back(), Some(Step::Paired));
        assert!(tour.data.paired);
        assert_eq!(tour.back(), Some(Step::PairNumber));
        let round = tour.data.round.clone().expect("the round that was shown");
        assert!(!tour.data.paired);
        assert_eq!(
            tour.press(Step::PairNumber, Press::Number(round.chosen())),
            Outcome::Moved(Step::Paired)
        );
        assert_eq!(tour.back(), Some(Step::PairNumber));
        assert_eq!(tour.data.round.as_ref(), Some(&round));
        assert_eq!(tour.back(), Some(Step::AddPeer));
        assert!(tour.data.round.is_none(), "the pairing was not begun yet");
        // Back before the choice of the device: none is chosen, and another can be.
        for step in [
            Step::Received,
            Step::Offer,
            Step::SentDirect,
            Step::HoldCircle,
            Step::SavedPeer,
        ] {
            let back = tour.back();
            // The scenes are skipped: Received is reached by a scene and so is not a place to return to.
            if back != Some(step) {
                assert_eq!(back, Some(Step::Offer), "{step:?}");
            }
        }
        // Down to the first step, and no further.
        while tour.back().is_some() {}
        assert!(tour.trail.is_empty());
        assert_eq!(tour.data.peer, None);
    }

    #[test]
    fn a_scene_is_never_a_step_to_return_to_and_each_move_counts() {
        let mut tour = Tour::new(2);
        let seen = walk(&mut tour, 0);
        let mut seen_back = Vec::new();
        while let Some(step) = tour.back() {
            seen_back.push(step);
        }
        assert!(
            seen_back.iter().all(|step| !step.is_scene()),
            "{seen_back:?}"
        );
        assert!(seen_back.iter().all(|step| *step != Step::SwitchChoice));
        assert!(seen.len() > seen_back.len());
        // Every move is counted, so that the timer of a step that was left can tell.
        let mut tour = Tour::new(2);
        let start = tour.generation;
        tour.press(Step::Intro, Press::Start);
        assert!(tour.generation > start);
        let moved = tour.generation;
        tour.press(Step::Intro, Press::Accept);
        assert_eq!(
            tour.generation, moved,
            "a press that is ignored moves nothing"
        );
    }

    #[test]
    fn closing_the_list_of_the_switcher_leaves_nothing_to_go_back_through() {
        let mut tour = Tour::new(1);
        tour.trail.push((Step::Transfers, tour.data.clone()));
        assert_eq!(
            tour.press(Step::Switcher, Press::Switcher(true)),
            Outcome::Moved(Step::SwitchChoice)
        );
        assert_eq!(
            tour.press(Step::SwitchChoice, Press::Switcher(false)),
            Outcome::Moved(Step::Switcher)
        );
        // Back from the closed switcher is the step before it, not the switcher again.
        assert_eq!(tour.back(), Some(Step::Transfers));
        // Another example page chosen leaves the list to close, and the person at the switcher with that page shown.
        let mut tour = Tour::new(1);
        tour.press(Step::Switcher, Press::Switcher(true));
        assert_eq!(
            tour.press(Step::SwitchChoice, Press::Extension(1)),
            Outcome::Stayed
        );
        assert_eq!(tour.data.extension, 1);
        assert_eq!(
            tour.press(Step::SwitchChoice, Press::Switcher(false)),
            Outcome::Moved(Step::Switcher)
        );
    }

    #[test]
    fn the_note_speaks_while_something_waits_to_be_pressed_and_not_during_a_scene() {
        let data = Tour::new(1).data;
        for step in EVERY_STEP {
            let words = note(step, &data, ENGLISH);
            let target = crate::tutorial::target(step, Some("pair".to_owned()));
            assert_eq!(words.is_some(), target.is_some(), "{step:?}");
            if step.is_scene() {
                assert!(target.is_none(), "{step:?}");
                assert!(step.timed(false).is_some(), "{step:?} plays and ends");
            } else {
                assert!(step.timed(false).is_none(), "{step:?} waits for a press");
            }
        }
        // A replay shows other numbers than the run before, and starts at the first step with nothing behind it.
        let tour = Tour::new(6);
        let mut played = tour.clone();
        played.press(Step::Intro, Press::Start);
        let again = played.restarted();
        assert!(again.trail.is_empty() && again.data.peer.is_none());
        assert_ne!(again.data.rng, tour.data.rng);
    }
}
