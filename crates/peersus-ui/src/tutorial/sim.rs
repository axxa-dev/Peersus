//! What the practice pretends: the devices it lists, the numbers it draws, the transfers it moves. Pure and drawn from a seeded
//! stream, so that a test knows which numbers the person is shown. None of it reaches the owner, the history or an extension.

/// The devices the practice lists as saved. Made up: none exists, and nothing is ever sent to any of them.
pub(super) const SAVED: [&str; 3] = ["Ana’s phone", "Laptop", "Mihai’s phone"];
/// The device the practice pairs: not among the saved ones, so that adding it is something to do.
pub(super) const NEWCOMER: &str = "Tablet";

const KIB: u64 = 1024;
pub(super) const MIB: u64 = 1024 * KIB;

/// How large the practice says its files are. The example file is not a real file: only its size is said.
pub(super) const SAMPLE_BYTES: u64 = 6 * MIB;
pub(super) const INCOMING_BYTES: u64 = 18 * MIB;
pub(super) const ONGOING_BYTES: u64 = 1_288 * MIB;
pub(super) const FAILED_BYTES: u64 = 3 * MIB;

/// The file that arrives in the practice, and the two that fill the Transfers page.
pub(super) const INCOMING_NAME: &str = "beach-photos.zip";
pub(super) const ONGOING_NAME: &str = "holiday-videos.zip";
pub(super) const FAILED_NAME: &str = "contract-scan.pdf";
/// A reason the application really gives for a transfer that did not finish (it is written when it stopped under one).
pub(super) const FAILED_REASON: &str = "Application stopped before transfer completion";

/// How long the moving of the example files takes, in the practice.
pub(super) const SEND_MS: u64 = 3_600;
pub(super) const RECEIVE_MS: u64 = 4_000;
/// A transfer listed as going on moves from here toward its cap in about a minute, and never ends while it is looked at.
pub(super) const ONGOING_MS: u64 = 60_000;
pub(super) const ONGOING_FROM: u8 = 31;
pub(super) const ONGOING_TO: u8 = 96;

/// A small stream of numbers from a seed (SplitMix64). Not for secrets: the practice only needs numbers a person cannot guess
/// before they are shown, and numbers a test can know.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Rng(u64);

impl Rng {
    pub(crate) fn new(seed: u64) -> Self {
        Self(seed)
    }

    /// A seed for a stream that comes after this one: what the next draw would be. A replay of the practice is seeded with it, so
    /// that it shows other numbers than the run before even when that run drew none.
    pub(crate) fn seed_after(&self) -> u64 {
        self.clone().draw()
    }

    fn draw(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    fn below(&mut self, bound: u64) -> u64 {
        self.draw() % bound
    }
}

/// How a round of pairing went wrong, said when the next one starts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Wrong {
    /// A number that is not the one the other device chose.
    Number(u8),
    Refused,
}

/// One round of the pairing the practice plays. The other device shows three numbers in its order and chose one of them; this
/// device shows the same three, each in another place, and the person must choose the same NUMBER. The place decides nothing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Round {
    /// The numbers on the other device, in its order.
    pub(crate) theirs: [u8; 3],
    /// Which of them it chose: a place in `theirs`.
    pub(crate) chose: usize,
    /// The same numbers on this device, every one at a place other than its place on the other.
    pub(crate) ours: [u8; 3],
    /// How the round before this one went wrong, if there was one.
    pub(crate) wrong: Option<Wrong>,
    /// Which try this is, from 1.
    pub(crate) attempt: u8,
}

impl Round {
    /// A round of three distinct numbers from 10 to 99 that are none of `avoid`, one of them chosen at random, shown here turned by
    /// one or two places.
    pub(crate) fn draw(rng: &mut Rng, avoid: &[u8], attempt: u8, wrong: Option<Wrong>) -> Self {
        let mut numbers: Vec<u8> = Vec::with_capacity(3);
        while numbers.len() < 3 {
            let number = 10 + rng.below(90) as u8;
            if !numbers.contains(&number) && !avoid.contains(&number) {
                numbers.push(number);
            }
        }
        let theirs = [numbers[0], numbers[1], numbers[2]];
        let chose = rng.below(3) as usize;
        let turn = 1 + rng.below(2) as usize;
        let ours = [
            theirs[turn % 3],
            theirs[(1 + turn) % 3],
            theirs[(2 + turn) % 3],
        ];
        Self {
            theirs,
            chose,
            ours,
            wrong,
            attempt,
        }
    }

    /// The number the other device chose.
    pub(crate) fn chosen(&self) -> u8 {
        self.theirs[self.chose]
    }
}

/// A transfer the practice moves: `bytes` long, from `from` percent to `to` percent in `millis`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Run {
    pub(super) bytes: u64,
    pub(super) from: u8,
    pub(super) to: u8,
    pub(super) millis: u64,
}

/// How a [`Run`] stands at one moment.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Moment {
    pub(super) done: u64,
    pub(super) percent: u8,
}

impl Run {
    pub(super) fn whole(bytes: u64, millis: u64) -> Self {
        Self {
            bytes,
            from: 0,
            to: 100,
            millis,
        }
    }

    /// How it stands `fraction` of the way through its time (0 at the start, 1 at the end).
    pub(super) fn at(self, fraction: f32) -> Moment {
        let f = f64::from(fraction.clamp(0., 1.));
        let (from, to) = (f64::from(self.from), f64::from(self.to));
        let percent = from + (to - from) * f;
        let done = (self.bytes as f64 * percent / 100.) as u64;
        Moment {
            done,
            percent: percent.floor() as u8,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_seed_is_one_stream() {
        let mut a = Rng::new(7);
        let mut b = Rng::new(7);
        let first: Vec<u64> = (0..8).map(|_| a.draw()).collect();
        assert_eq!(first, (0..8).map(|_| b.draw()).collect::<Vec<_>>());
        assert_ne!(
            first,
            (0..8).map(|_| Rng::new(8).draw()).collect::<Vec<_>>()
        );
        // The seed that comes after a stream is its next draw, and is not its own seed.
        let mut c = a.clone();
        assert_eq!(a.seed_after(), c.draw());
        assert_ne!(Rng::new(7).seed_after(), 7);
    }

    #[test]
    fn a_round_has_three_distinct_numbers_each_in_another_place_and_one_chosen() {
        let mut rng = Rng::new(1);
        for _ in 0..500 {
            let round = Round::draw(&mut rng, &[], 1, None);
            let mut sorted = round.theirs;
            sorted.sort_unstable();
            assert!(sorted.windows(2).all(|pair| pair[0] < pair[1]), "{round:?}");
            assert!(round.theirs.iter().all(|n| (10..=99).contains(n)));
            let mut again = round.ours;
            again.sort_unstable();
            assert_eq!(again, sorted, "the same three numbers: {round:?}");
            for place in 0..3 {
                assert_ne!(
                    round.theirs[place], round.ours[place],
                    "a number kept its place, so that comparing places would pass: {round:?}"
                );
            }
            assert!(round.theirs.contains(&round.chosen()));
            assert!(round.ours.contains(&round.chosen()));
        }
    }

    #[test]
    fn every_place_of_the_choice_comes_up_and_a_new_round_shares_no_number_with_the_old() {
        let mut rng = Rng::new(99);
        let mut places = [false; 3];
        for _ in 0..200 {
            let old = Round::draw(&mut rng, &[], 1, None);
            places[old.chose] = true;
            let new = Round::draw(&mut rng, &old.theirs, 2, Some(Wrong::Refused));
            assert!(
                new.theirs.iter().all(|n| !old.theirs.contains(n)),
                "{old:?} {new:?}"
            );
            assert_eq!((new.attempt, new.wrong), (2, Some(Wrong::Refused)));
        }
        assert_eq!(places, [true; 3]);
    }

    #[test]
    fn a_run_advances_towards_its_target_byte_count() {
        let run = Run::whole(6 * MIB, 3_600);
        let mut last = run.at(0.);
        assert_eq!((last.done, last.percent), (0, 0));
        for step in 1..=100 {
            let moment = run.at(step as f32 / 100.);
            assert!(moment.done >= last.done, "bytes only grow");
            last = moment;
        }
        assert_eq!((last.done, last.percent), (6 * MIB, 100));
        // A transfer listed as going on never ends where it is looked at.
        let ongoing = Run {
            bytes: ONGOING_BYTES,
            from: ONGOING_FROM,
            to: ONGOING_TO,
            millis: ONGOING_MS,
        };
        assert_eq!(ongoing.at(0.).percent, ONGOING_FROM);
        let end = ongoing.at(1.);
        assert_eq!(end.percent, ONGOING_TO);
        assert!(end.done < ONGOING_BYTES);
        assert_eq!(ongoing.at(7.), end, "past the end it stays at the end");
    }
}
