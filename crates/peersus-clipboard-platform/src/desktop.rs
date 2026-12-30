//! The native extension and the application's clipboard service use exactly the same OS adapter.
use crate::{
    owner::{Owner, Store},
    picture::Pictures,
    watch::Notifier,
};

struct Desktop {
    #[cfg(any(windows, target_os = "macos"))]
    board: arboard::Clipboard,
    /// The system's own way to pictures, and on Linux to text as well.
    pictures: Pictures,
    notifier: Option<Notifier>,
    /// Answered on this owner thread each time it listens, with whether copy announcements will arrive. It is
    /// a call made from here, not a channel another thread waits on, so a clipboard that blocks
    /// while opening or listening cannot leave a second thread parked on the answer forever.
    ready: Option<Notifier>,
    #[cfg(all(unix, not(target_os = "macos")))]
    listened: bool,
}

impl Desktop {
    fn open(notifier: Option<Notifier>, ready: Option<Notifier>) -> Option<Self> {
        let pictures = Pictures::open();
        // Nothing to reach yet: the caller tries again later.
        #[cfg(all(unix, not(target_os = "macos")))]
        if !pictures.reachable() {
            return None;
        }
        Some(Self {
            #[cfg(any(windows, target_os = "macos"))]
            board: arboard::Clipboard::new().ok()?,
            pictures,
            notifier,
            ready,
            #[cfg(all(unix, not(target_os = "macos")))]
            listened: false,
        })
    }
}

impl Store for Desktop {
    #[cfg(any(windows, target_os = "macos"))]
    fn get(&mut self) -> Option<String> {
        if self.pictures.alone() {
            return None;
        }
        self.board.get_text().ok()
    }
    #[cfg(any(windows, target_os = "macos"))]
    fn set(&mut self, text: &str) -> bool {
        self.board.set_text(text).is_ok()
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    fn get(&mut self) -> Option<String> {
        self.pictures.text()
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    fn set(&mut self, text: &str) -> bool {
        self.pictures.set_text(text)
    }
    fn picture(&mut self) -> Option<Vec<u8>> {
        self.pictures.read()
    }
    fn offers_picture(&mut self) -> Option<bool> {
        self.pictures.offered()
    }
    fn set_picture(&mut self, png: &[u8]) -> bool {
        self.pictures.write(png)
    }
    fn revision(&mut self) -> Option<u64> {
        self.pictures.revision()
    }
    fn listen(&mut self, signals: std::sync::mpsc::SyncSender<crate::watch::Signal>) -> bool {
        // Another session than the one this was opened in: it may be of the other kind.
        #[cfg(all(unix, not(target_os = "macos")))]
        if std::mem::replace(&mut self.listened, true) {
            self.pictures = Pictures::open();
        }
        let supported = crate::watch::start_with_notifier(signals, self.notifier.clone());
        if let Some(ready) = &self.ready {
            ready(supported);
        }
        supported
    }
}

pub fn open() -> Owner {
    Owner::start(|| Desktop::open(None, None))
}

/// The clipboard as the application's own service uses it: on the owner's thread, inside the
/// application. `notifier` hears of every announced copy (and of the listener failing), and
/// `ready` whether this system can announce copies at all, each time that is found out.
pub fn open_watched(notifier: Notifier, ready: Notifier) -> Owner {
    Owner::start(move || Desktop::open(Some(notifier), Some(ready)))
}
