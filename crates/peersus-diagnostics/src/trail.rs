//! A bounded, private record of what the application itself did in this run: a closed vocabulary of words, and how many
//! milliseconds after the application started each thing happened.
//!
//! Nothing else ever enters it: no extension, device, page or file name, no path, no setting value, no message from
//! anything. Each word is also the window's message (see `peersus-ui`'s diagnostics page), translated where it is shown, so the
//! good words for a timeline are added here and to the language template together.
use std::{collections::VecDeque, time::Instant};

/// How many entries are kept. The oldest go first, so the record can never grow with the session.
pub const CAPACITY: usize = 64;

/// The application started. Always the first entry.
pub const SESSION_STARTED: &str = "Session started";
/// A window attached to the owner.
pub const WINDOW_OPENED: &str = "A window opened";
/// Preferences were saved.
pub const SETTINGS_SAVED: &str = "Preferences saved";
/// Preferences could not be saved.
pub const SETTINGS_SAVE_FAILED: &str = "Preferences could not be saved";
/// The language the window is shown in changed.
pub const LANGUAGE_CHANGED: &str = "The language was changed";
/// An invitation to pair this device was made.
pub const INVITATION_CREATED: &str = "An invitation was created";
/// An extension's process was launched.
pub const EXTENSION_STARTED: &str = "An extension started";
/// An extension connected and can be reached.
pub const EXTENSION_CONNECTED: &str = "An extension connected";
/// An extension's process stopped.
pub const EXTENSION_STOPPED: &str = "An extension stopped";
/// An extension failed, and is restarted or was given up on.
pub const EXTENSION_FAILED: &str = "An extension failed";
/// Crash capture was switched on.
pub const CAPTURE_ON: &str = "Crash capture was switched on";
/// Crash capture was switched off.
pub const CAPTURE_OFF: &str = "Crash capture was switched off";
/// The crash reports were deleted.
pub const REPORTS_DELETED: &str = "Crash reports were deleted";

/// Every word the timeline can hold, so that a test can say each one is a message of the language template.
pub const ALL: [&str; 13] = [
    SESSION_STARTED,
    WINDOW_OPENED,
    SETTINGS_SAVED,
    SETTINGS_SAVE_FAILED,
    LANGUAGE_CHANGED,
    INVITATION_CREATED,
    EXTENSION_STARTED,
    EXTENSION_CONNECTED,
    EXTENSION_STOPPED,
    EXTENSION_FAILED,
    CAPTURE_ON,
    CAPTURE_OFF,
    REPORTS_DELETED,
];

/// One entry: the word for what happened, and the milliseconds since the session started.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Entry {
    pub ms: u64,
    pub kind: &'static str,
}

/// The session's own record, started with the application.
pub struct Trail {
    started: Instant,
    entries: VecDeque<Entry>,
}

impl Default for Trail {
    fn default() -> Self {
        let mut trail = Self {
            started: Instant::now(),
            entries: VecDeque::with_capacity(CAPACITY),
        };
        trail.record(SESSION_STARTED);
        trail
    }
}

impl Trail {
    /// Records `kind` at the moment it is called. A word repeated straight after itself is the same happening (an extension that
    /// fails and is retried, a setting saved twice in a row) and is kept once.
    pub fn record(&mut self, kind: &'static str) {
        if self.entries.back().is_some_and(|last| last.kind == kind) {
            return;
        }
        if self.entries.len() == CAPACITY {
            self.entries.pop_front();
        }
        let ms = u64::try_from(self.started.elapsed().as_millis()).unwrap_or(u64::MAX);
        self.entries.push_back(Entry { ms, kind });
    }

    /// The entries, oldest first, as they are kept now.
    pub fn entries(&self) -> impl DoubleEndedIterator<Item = Entry> + '_ {
        self.entries.iter().copied()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_word_repeated_straight_after_itself_is_kept_once_and_the_record_is_bounded() {
        let mut trail = Trail::default();
        trail.record(SETTINGS_SAVED);
        trail.record(SETTINGS_SAVED);
        assert_eq!(trail.entries().count(), 2);
        for _ in 0..CAPACITY {
            trail.record(EXTENSION_CONNECTED);
            trail.record(EXTENSION_STOPPED);
        }
        assert_eq!(trail.entries().count(), CAPACITY);
        assert_eq!(trail.entries().last().unwrap().kind, EXTENSION_STOPPED);
        assert!(trail.entries().all(|entry| ALL.contains(&entry.kind)));
    }

    #[test]
    fn times_never_go_backwards_and_the_first_entry_is_the_session_start() {
        let mut trail = Trail::default();
        for kind in [WINDOW_OPENED, EXTENSION_STARTED, EXTENSION_CONNECTED] {
            trail.record(kind);
        }
        let times: Vec<u64> = trail.entries().map(|entry| entry.ms).collect();
        assert_eq!(trail.entries().next().unwrap().kind, SESSION_STARTED);
        assert!(times.windows(2).all(|pair| pair[0] <= pair[1]), "{times:?}");
    }
}
