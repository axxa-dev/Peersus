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
            said(
                "On, each page an extension adds has its own place in the navigation. Off, they share one place, Extensions, which switches between them; a single page keeps its own place."
            ),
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
            entered_unix: super::unix_now(),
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
        self.entered_unix = super::unix_now();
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
        self.entered_unix = super::unix_now();
        self.restore += 1;
        Some(step)
    }
}
