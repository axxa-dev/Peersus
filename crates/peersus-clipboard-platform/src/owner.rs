//! The one thread that owns the system clipboard, and the way the rest of the plugin reaches it.
//!
//! The operating system library blocks while it works and does not like being used from
//! several threads at once. So it lives on ONE thread, started once, and everything else sends
//! it a request and awaits the answer. Awaiting is the point: a caller on the application's
//! connection is never made to block, and nothing here calls `block_on`, which panics when it
//! is used from inside a running runtime.
//!
//! What the thread holds is a [`Store`], so this can be tested with one that is not a desktop.
use crate::{
    Clipboard, Reading,
    picture::{self, MAX_PICTURE},
    watch::Signal,
};
use std::{
    sync::mpsc::{self, Receiver, SyncSender, TryRecvError},
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};
use tokio::sync::oneshot;

/// The system clipboard, as far as the owner thread uses it. Every call may block.
pub trait Store {
    fn get(&mut self) -> Option<String>;
    fn set(&mut self, text: &str) -> bool;
    /// The picture, as PNG. The default has none.
    fn picture(&mut self) -> Option<Vec<u8>> {
        None
    }
    /// Whether there is a picture to read, asked when reading it gave none. `None`: it could not be told, so it may still come.
    fn offers_picture(&mut self) -> Option<bool> {
        Some(false)
    }
    fn set_picture(&mut self, _png: &[u8]) -> bool {
        false
    }
    /// A number the system changes with every copy, where it has one: how a new copy is told from old contents without
    /// reading either, on a system that announces nothing.
    fn revision(&mut self) -> Option<u64> {
        None
    }
    /// Start listening for real selection changes, if this platform can tell a new copy from
    /// old contents. A signal says that something changed and whether it offers text, never
    /// what it is: nothing may read the clipboard until the session asks. Returns whether
    /// signals will arrive; the default is no, and the caller then only ever sees snapshots.
    /// Asked again when the signals ended: the session they came from is over, and there may be another.
    fn listen(&mut self, _signals: SyncSender<Signal>) -> bool {
        false
    }
}

enum Request {
    Get(oneshot::Sender<Option<String>>),
    Set(String, oneshot::Sender<bool>),
    GetPicture(oneshot::Sender<Option<Vec<u8>>>),
    SetPicture(Vec<u8>, oneshot::Sender<bool>),
    /// What the clipboard did since the last question, and whether a picture is an answer to it.
    Observe(bool, oneshot::Sender<Reading>),
    /// Forget everything from before now; the next copy seen is only a baseline.
    Reset(oneshot::Sender<bool>),
}

/// How long after the signals ended, or could not be had again, they are asked for once more: when somebody looks at the
/// clipboard, never on a clock of its own.
const LISTEN_AGAIN_AFTER: Duration = Duration::from_secs(5);

/// Most signals kept for one question; anything older than this was replaced anyway.
const SIGNAL_BACKLOG: usize = 16;

/// A handle to the clipboard thread. Cheap to use from asynchronous code.
pub struct Owner {
    requests: SyncSender<Request>,
    /// The owner thread itself, kept so a caller that lets this handle go can still tell when
    /// the thread really exits: a timeout cannot stop a call inside the system's clipboard,
    /// only the thread leaving that call ends it.
    thread: Option<JoinHandle<()>>,
}

/// A let-go owner: its request channel is closed, so its thread exits the moment the system's
/// call it may be inside returns. Until then [`Retired::alive`] stays true, and that — not the
/// timeout that retired it — is the honest count of threads the clipboard still holds.
pub struct Retired {
    thread: Option<JoinHandle<()>>,
}

impl Retired {
    /// Whether the owner thread is still running, which includes being blocked inside the
    /// operating system's clipboard.
    pub fn alive(&self) -> bool {
        self.thread
            .as_ref()
            .is_some_and(|thread| !thread.is_finished())
    }

    /// Wait for the thread to end, for callers that must not leave it behind.
    pub fn wait(self) {
        if let Some(thread) = self.thread {
            let _ = thread.join();
        }
    }
}

/// What the owner thread knows about the clipboard between questions. It never leaves the thread.
struct Watching {
    signals: Option<Receiver<Signal>>,
    /// When signals were last found gone, or could not be had.
    lost: Option<Instant>,
    /// False until one signal has been taken as the starting point. That first one is whatever
    /// was already there, and must never be sent as if it were just copied.
    primed: bool,
    /// The text this plugin itself last put on the clipboard, so its own write is not a copy.
    written: Option<String>,
    /// Which picture was last seen or written here ([`picture::identity`]): the same one again is not a new copy.
    picture: Option<u64>,
    /// Whether `picture` can be trusted to tell what was there before the first signal.
    based: bool,
    /// The system's count at the last look, where it counts.
    revision: Option<u64>,
    /// A picture that was announced and could not be read yet: how often it was tried, and whether it is the starting point.
    unread: Option<(u8, bool)>,
}

/// How often an announced picture that cannot be read is tried, each time somebody looks.
const PICTURE_TRIES: u8 = 3;

impl Watching {
    fn listen<S: Store>(&mut self, store: &mut S) {
        let (sender, signals) = mpsc::sync_channel(SIGNAL_BACKLOG);
        if store.listen(sender) {
            self.signals = Some(signals);
            self.lost = None;
        } else {
            // There may be a session that announces copies later, on a system where there is one at all.
            self.lost = Some(Instant::now());
        }
    }

    /// Signals that ended with their session are asked for again. What the new one holds by then is a starting point, not a
    /// copy, as when this began.
    fn listen_again<S: Store>(&mut self, store: &mut Option<S>, after: Duration) {
        if self.lost.is_none_or(|lost| lost.elapsed() < after) {
            return;
        }
        self.lost = Some(Instant::now());
        if let Some(store) = store {
            self.listen(store);
        }
        if self.signals.is_some() {
            self.primed = false;
            self.based = false;
        }
    }

    /// Whether the system counted a change since the last look. The count itself is the starting point, so nothing has to be
    /// taken as one.
    fn revised<S: Store>(&mut self, store: &mut Option<S>) -> Option<Signal> {
        let now = store.as_mut().and_then(Store::revision)?;
        self.primed = true;
        let before = self.revision.replace(now)?;
        // Which kind it is only a read can say, as with an X11 announcement.
        (before != now).then_some(Signal::Text)
    }

    fn read_picture<S: Store>(store: &mut Option<S>) -> Option<Vec<u8>> {
        store
            .as_mut()
            .and_then(Store::picture)
            .filter(|png| !png.is_empty() && png.len() <= MAX_PICTURE)
    }

    /// A picture was announced: it, unless it was there before or was put there by this device.
    fn observe_picture<S: Store>(&mut self, store: &mut Option<S>, first: bool) -> Reading {
        let tried = self.unread.take().map_or(0, |(tried, _)| tried);
        let Some(png) = Self::read_picture(store) else {
            match store.as_mut().and_then(Store::offers_picture) {
                // Something else is there: the same picture copied after it is a new copy.
                Some(false) => self.picture = None,
                _ if tried + 1 < PICTURE_TRIES => self.unread = Some((tried + 1, first)),
                _ => {}
            }
            return Reading::Unavailable;
        };
        let now = Some(picture::identity(&png));
        let before = std::mem::replace(&mut self.picture, now);
        let known = !std::mem::replace(&mut self.based, true) && first;
        if known || before == now {
            Reading::Unavailable
        } else {
            Reading::Picture(png)
        }
    }

    /// The newest thing announced since the last question, if anything.
    fn drain(&mut self) -> Option<Signal> {
        let signals = self.signals.as_ref()?;
        let mut newest = None;
        loop {
            match signals.try_recv() {
                Ok(signal) => newest = Some(signal),
                Err(TryRecvError::Empty) => return newest,
                Err(TryRecvError::Disconnected) => {
                    // The listener has gone (the compositor restarted, or it said no). Reporting
                    // "nothing new" forever would end automatic sending silently, which is worse
                    // than before there were signals at all: go back to reading snapshots.
                    // The session may be over: [`Self::listen_again`] looks for the next one.
                    self.signals = None;
                    self.lost = Some(Instant::now());
                    // A picture of that session is not looked for in the next one.
                    self.unread = None;
                    return newest;
                }
            }
        }
    }

    fn read<S: Store>(store: &mut Option<S>) -> Option<String> {
        store
            .as_mut()
            .and_then(Store::get)
            .filter(|text| text.len() <= crate::MAX_TEXT)
    }

    fn observe<S: Store>(&mut self, store: &mut Option<S>, pictures: bool) -> Reading {
        // Nothing new is not "unreadable". The clipboard still holds what it held, and saying
        // so (as a snapshot) is what keeps the session's own comparison point current; saying
        // "unavailable" every tick would make it forget that point every tick.
        let snapshot = |text: Option<String>| text.map_or(Reading::Unavailable, Reading::Snapshot);
        let announced = if self.signals.is_some() {
            self.drain()
        } else {
            self.revised(store)
        };
        let Some(signal) = announced else {
            if pictures && let Some((_, first)) = self.unread {
                return self.observe_picture(store, first);
            }
            let text = Self::read(store);
            // The picture that is there when somebody starts to ask is looked at once, so that the first one copied after
            // it is known to be new. A picture is never read again and again only to find it is still the same.
            if pictures && !self.based {
                if text.is_none() {
                    self.picture = Self::read_picture(store).map(|png| picture::identity(&png));
                }
                // One that is there and could not be read is not known: it is looked at again.
                self.based = text.is_some()
                    || self.picture.is_some()
                    || store.as_mut().and_then(Store::offers_picture) != Some(true);
            }
            return snapshot(text);
        };
        let first = !std::mem::replace(&mut self.primed, true);
        self.unread = None;
        match signal {
            Signal::Other => {
                self.picture = None;
                Reading::Unavailable
            }
            Signal::Picture if pictures => self.observe_picture(store, first),
            Signal::Picture => Reading::Unavailable,
            Signal::Text => match Self::read(store) {
                None if pictures => self.observe_picture(store, first),
                None => Reading::Unavailable,
                Some(text) if first || self.written.as_deref() == Some(text.as_str()) => {
                    Reading::Snapshot(text)
                }
                Some(text) => {
                    self.picture = None;
                    Reading::Changed(text)
                }
            },
        }
    }
}

impl Owner {
    /// Start the thread. `open` runs ON the thread, because the library ties its connection to
    /// the thread that made it; `None` means there is no clipboard here now (no display, no seat,
    /// a display that refuses). The thread then ends: every call says there is nothing, and
    /// [`Self::ended`] tells the caller that another may be started when the clipboard is asked for again.
    pub fn start<S, F>(open: F) -> Self
    where
        S: Store,
        F: FnOnce() -> Option<S> + Send + 'static,
    {
        // Cancelled callers must not leave an unbounded backlog behind a blocked OS call.
        let (requests, incoming) = mpsc::sync_channel::<Request>(8);
        let thread = thread::spawn(move || {
            let mut store = open();
            if store.is_none() {
                return;
            }
            let mut watching = Watching {
                signals: None,
                lost: None,
                primed: false,
                written: None,
                picture: None,
                based: false,
                revision: None,
                unread: None,
            };
            if let Some(store) = store.as_mut() {
                watching.listen(store);
            }
            while let Ok(request) = incoming.recv() {
                match request {
                    Request::Get(reply) => {
                        if !reply.is_closed() {
                            let text = store
                                .as_mut()
                                .and_then(Store::get)
                                .filter(|text| text.len() <= crate::MAX_TEXT);
                            let _ = reply.send(text);
                        }
                    }
                    Request::Set(text, reply) => {
                        // A queued operation whose caller has gone must not change the clipboard.
                        if !reply.is_closed() {
                            let done = store.as_mut().is_some_and(|s| s.set(&text));
                            if done {
                                watching.written = Some(text);
                                watching.unread = None;
                                watching.picture = None;
                                watching.revision = store.as_mut().and_then(Store::revision);
                            }
                            let _ = reply.send(done);
                        }
                    }
                    Request::GetPicture(reply) => {
                        if !reply.is_closed() {
                            let _ = reply.send(Watching::read_picture(&mut store));
                        }
                    }
                    Request::SetPicture(png, reply) => {
                        if !reply.is_closed() {
                            let done = store.as_mut().is_some_and(|s| s.set_picture(&png));
                            if done {
                                watching.written = None;
                                watching.unread = None;
                                watching.picture = Some(picture::identity(&png));
                                watching.based = true;
                                // A system that converts what it is given may hand back other bytes, but it has counted
                                // this change by now.
                                watching.revision = store.as_mut().and_then(Store::revision);
                            }
                            let _ = reply.send(done);
                        }
                    }
                    Request::Observe(pictures, reply) => {
                        if !reply.is_closed() {
                            watching.listen_again(&mut store, LISTEN_AGAIN_AFTER);
                            let _ = reply.send(watching.observe(&mut store, pictures));
                        }
                    }
                    Request::Reset(reply) => {
                        // Consent changed. This must never read the clipboard: while sending is
                        // off, nothing may look at what is on it. Only forget what was announced
                        // before now; the first announcement after this is a baseline, because
                        // whether it is old or new cannot be told without reading.
                        watching.drain();
                        watching.primed = false;
                        watching.written = None;
                        watching.unread = None;
                        watching.picture = None;
                        watching.based = false;
                        watching.revision = store.as_mut().and_then(Store::revision);
                        let _ = reply.send(true);
                    }
                }
            }
        });
        Self {
            requests,
            thread: Some(thread),
        }
    }

    /// Whether the thread is gone while nobody let it go: there was no clipboard to open.
    pub fn ended(&self) -> bool {
        self.thread.as_ref().is_none_or(JoinHandle::is_finished)
    }

    /// Stop asking this thread and hand its lifetime to the caller. The request channel is
    /// closed, so the thread exits as soon as whatever system's call it may be inside returns;
    /// the returned [`Retired`] reports that exit truthfully until then.
    pub fn retire(self) -> Retired {
        Retired {
            thread: self.thread,
        }
    }

    /// The picture on the clipboard now, as PNG.
    pub async fn picture(&mut self) -> Option<Vec<u8>> {
        let (reply, answer) = oneshot::channel();
        self.requests.try_send(Request::GetPicture(reply)).ok()?;
        answer.await.ok().flatten()
    }

    /// Put one PNG on the clipboard; anything that is not one within the limits is refused before the system hears of it.
    pub async fn set_picture(&mut self, png: Vec<u8>) -> bool {
        let (reply, answer) = oneshot::channel();
        picture::is_png(&png)
            && self
                .requests
                .try_send(Request::SetPicture(png, reply))
                .is_ok()
            && answer.await.unwrap_or(false)
    }

    /// [`Clipboard::observe`], for a caller that can also take a picture.
    pub async fn observe_all(&mut self, pictures: bool) -> Reading {
        let (reply, answer) = oneshot::channel();
        if self
            .requests
            .try_send(Request::Observe(pictures, reply))
            .is_err()
        {
            return Reading::Unavailable;
        }
        answer.await.unwrap_or(Reading::Unavailable)
    }
}

impl Clipboard for Owner {
    async fn text(&mut self) -> Option<String> {
        let (reply, answer) = oneshot::channel();
        self.requests.try_send(Request::Get(reply)).ok()?;
        answer.await.ok().flatten()
    }

    async fn set_text(&mut self, text: &str) -> bool {
        if text.len() > crate::MAX_TEXT {
            return false;
        }
        let (reply, answer) = oneshot::channel();
        if self
            .requests
            .try_send(Request::Set(text.to_owned(), reply))
            .is_err()
        {
            return false;
        }
        answer.await.unwrap_or(false)
    }

    async fn observe(&mut self) -> Reading {
        self.observe_all(false).await
    }

    async fn reset_observation(&mut self) -> bool {
        let (reply, answer) = oneshot::channel();
        if self.requests.try_send(Request::Reset(reply)).is_err() {
            return false;
        }
        answer.await.unwrap_or(false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};

    /// A clipboard that is a string, which also records the thread each call ran on.
    struct Fake {
        held: Arc<Mutex<Option<String>>>,
        threads: Arc<Mutex<Vec<thread::ThreadId>>>,
    }

    impl Store for Fake {
        fn get(&mut self) -> Option<String> {
            self.threads.lock().unwrap().push(thread::current().id());
            self.held.lock().unwrap().clone()
        }
        fn set(&mut self, text: &str) -> bool {
            self.threads.lock().unwrap().push(thread::current().id());
            *self.held.lock().unwrap() = Some(text.to_owned());
            true
        }
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn it_is_used_from_inside_a_running_runtime_without_panicking() {
        // The way the plugin uses it: from asynchronous code on a runtime's worker. A caller
        // that blocked on a runtime handle here would panic with "Cannot start a runtime from
        // within a runtime".
        let held = Arc::new(Mutex::new(None));
        let threads = Arc::new(Mutex::new(Vec::new()));
        let mut owner = Owner::start({
            let (held, threads) = (held.clone(), threads.clone());
            move || Some(Fake { held, threads })
        });
        assert!(owner.set_text("hello").await);
        assert_eq!(owner.text().await.as_deref(), Some("hello"));
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn every_use_runs_on_the_one_thread_and_never_on_the_callers() {
        let held = Arc::new(Mutex::new(None));
        let threads = Arc::new(Mutex::new(Vec::new()));
        let mut owner = Owner::start({
            let (held, threads) = (held.clone(), threads.clone());
            move || Some(Fake { held, threads })
        });
        for n in 0..5 {
            assert!(owner.set_text(&format!("text {n}")).await);
            owner.text().await;
        }
        let threads = threads.lock().unwrap();
        assert_eq!(threads.len(), 10);
        assert!(
            threads.iter().all(|id| *id == threads[0]),
            "calls ran on more than one thread"
        );
        assert_ne!(threads[0], thread::current().id());
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn with_no_clipboard_there_is_nothing_to_read_and_nothing_can_be_set() {
        let mut owner = Owner::start(|| None::<Fake>);
        assert_eq!(owner.text().await, None);
        assert!(!owner.set_text("lost").await);
    }

    #[tokio::test]
    async fn oversized_writes_never_reach_the_store() {
        let held = Arc::new(Mutex::new(Some("before".to_owned())));
        let threads = Arc::new(Mutex::new(Vec::new()));
        let mut owner = Owner::start({
            let (held, threads) = (held.clone(), threads.clone());
            move || Some(Fake { held, threads })
        });
        assert!(!owner.set_text(&"x".repeat(crate::MAX_TEXT + 1)).await);
        assert_eq!(held.lock().unwrap().as_deref(), Some("before"));
        assert!(threads.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn cancelled_queued_writes_do_not_replace_the_clipboard() {
        let held = Arc::new(Mutex::new(Some("before".to_owned())));
        let threads = Arc::new(Mutex::new(Vec::new()));
        let (release, opened) = mpsc::sync_channel(1);
        let mut owner = Owner::start({
            let (held, threads) = (held.clone(), threads.clone());
            move || {
                opened.recv().unwrap();
                Some(Fake { held, threads })
            }
        });
        let (reply, answer) = oneshot::channel();
        assert!(
            owner
                .requests
                .try_send(Request::Set("stale".to_owned(), reply))
                .is_ok()
        );
        drop(answer);
        release.send(()).unwrap();
        // A subsequent read is an ordering barrier on the same owner thread.
        assert_eq!(owner.text().await.as_deref(), Some("before"));
        assert_eq!(held.lock().unwrap().as_deref(), Some("before"));
        assert_eq!(threads.lock().unwrap().len(), 1);
    }

    /// A clipboard that announces copies the way a compositor does: a copy both changes what is
    /// held and says that something changed, without saying what.
    struct Evented {
        held: Arc<Mutex<Option<String>>>,
        feed: Arc<Mutex<Option<SyncSender<Signal>>>>,
    }
    impl Store for Evented {
        fn get(&mut self) -> Option<String> {
            self.held.lock().unwrap().clone()
        }
        fn set(&mut self, text: &str) -> bool {
            *self.held.lock().unwrap() = Some(text.to_owned());
            true
        }
        fn listen(&mut self, signals: SyncSender<Signal>) -> bool {
            *self.feed.lock().unwrap() = Some(signals);
            true
        }
    }

    /// The test's hand on that clipboard: what another application does.
    struct Copier {
        held: Arc<Mutex<Option<String>>>,
        signals: SyncSender<Signal>,
    }
    impl Copier {
        fn copy(&self, text: &str) {
            *self.held.lock().unwrap() = Some(text.to_owned());
            self.signals.send(Signal::Text).unwrap();
        }
        /// A picture, a file list or a cleared selection: announced, but not text.
        fn copy_something_else(&self) {
            *self.held.lock().unwrap() = None;
            self.signals.send(Signal::Other).unwrap();
        }
    }

    async fn evented() -> (Owner, Copier) {
        let held = Arc::new(Mutex::new(None));
        let feed = Arc::new(Mutex::new(None));
        let owner = Owner::start({
            let (held, feed) = (held.clone(), feed.clone());
            move || Some(Evented { held, feed })
        });
        // Wait until the owner thread has started listening.
        for _ in 0..200 {
            if let Some(signals) = feed.lock().unwrap().clone() {
                return (owner, Copier { held, signals });
            }
            tokio::time::sleep(std::time::Duration::from_millis(5)).await;
        }
        panic!("the owner thread never started listening");
    }

    fn is_changed(reading: &Reading, expected: &str) -> bool {
        matches!(reading, Reading::Changed(text) if text == expected)
    }
    fn is_snapshot(reading: &Reading, expected: &str) -> bool {
        matches!(reading, Reading::Snapshot(text) if text == expected)
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn what_was_already_on_the_clipboard_is_a_baseline_and_never_sent_as_a_new_copy() {
        let (mut owner, copy) = evented().await;
        copy.copy("was already here");
        assert!(is_snapshot(&owner.observe().await, "was already here"));
        copy.copy("copied now");
        assert!(is_changed(&owner.observe().await, "copied now"));
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn text_copied_after_a_picture_is_a_new_copy_even_when_it_is_the_same_text_as_before() {
        // The report this exists for: copy text, copy a screenshot, copy the same text again.
        let (mut owner, copy) = evented().await;
        copy.copy("baseline");
        owner.observe().await;
        copy.copy("hello");
        assert!(is_changed(&owner.observe().await, "hello"));
        copy.copy_something_else();
        assert!(matches!(owner.observe().await, Reading::Unavailable));
        copy.copy("hello");
        assert!(is_changed(&owner.observe().await, "hello"));
    }

    #[test]
    fn signals_that_ended_with_their_session_are_asked_for_again_and_what_is_there_is_no_copy() {
        let held = Arc::new(Mutex::new(Some("before".to_owned())));
        let feed = Arc::new(Mutex::new(None));
        let mut store = Some(Evented {
            held: held.clone(),
            feed: feed.clone(),
        });
        let mut watching = Watching {
            signals: None,
            lost: None,
            primed: true,
            written: None,
            picture: None,
            based: true,
            revision: None,
            unread: None,
        };
        watching.listen(store.as_mut().unwrap());
        // The session ends: its listener goes, and with it the only sender.
        *feed.lock().unwrap() = None;
        assert!(is_snapshot(&watching.observe(&mut store, false), "before"));
        watching.listen_again(&mut store, Duration::from_secs(60));
        assert!(feed.lock().unwrap().is_none(), "not at every question");
        watching.listen_again(&mut store, Duration::ZERO);
        let signals = feed.lock().unwrap().clone().unwrap();
        signals.send(Signal::Text).unwrap();
        assert!(is_snapshot(&watching.observe(&mut store, false), "before"));
        *held.lock().unwrap() = Some("copied in the new session".to_owned());
        signals.send(Signal::Text).unwrap();
        assert!(is_changed(
            &watching.observe(&mut store, false),
            "copied in the new session"
        ));
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn with_nothing_new_it_reads_the_clipboard_as_a_snapshot_and_never_waits() {
        // Not "unavailable": the session compares snapshots to keep its starting point current,
        // and a tick that said "unavailable" would make it forget that point every time.
        let (mut owner, copy) = evented().await;
        copy.copy("baseline");
        owner.observe().await;
        let asked =
            tokio::time::timeout(std::time::Duration::from_millis(500), owner.observe()).await;
        assert!(matches!(asked, Ok(Reading::Snapshot(text)) if text == "baseline"));
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn only_the_newest_of_several_copies_between_two_questions_is_reported() {
        let (mut owner, copy) = evented().await;
        copy.copy("baseline");
        owner.observe().await;
        copy.copy("first");
        copy.copy("second");
        assert!(is_changed(&owner.observe().await, "second"));
        assert!(is_snapshot(&owner.observe().await, "second"));
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn text_this_plugin_wrote_is_not_reported_back_as_a_copy() {
        let (mut owner, copy) = evented().await;
        copy.copy("baseline");
        owner.observe().await;
        assert!(owner.set_text("from another device").await);
        copy.signals.send(Signal::Text).unwrap();
        assert!(is_snapshot(&owner.observe().await, "from another device"));
        copy.copy("typed by the person");
        assert!(is_changed(&owner.observe().await, "typed by the person"));
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_reset_forgets_what_was_announced_before_it_and_starts_over_from_a_baseline() {
        // Copies made while sending was off must not be sent the moment it is switched on.
        let (mut owner, copy) = evented().await;
        copy.copy("baseline");
        owner.observe().await;
        copy.copy("copied while sending was off");
        assert!(owner.reset_observation().await);
        // The announcement is forgotten; what is still on the clipboard is an ordinary snapshot.
        assert!(is_snapshot(
            &owner.observe().await,
            "copied while sending was off"
        ));
        // The first announcement after a reset is only a baseline, never a copy to send.
        copy.copy("the first copy after");
        assert!(is_snapshot(&owner.observe().await, "the first copy after"));
        copy.copy("and the one after that");
        assert!(is_changed(&owner.observe().await, "and the one after that"));
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn without_signals_the_clipboard_is_still_read_as_a_snapshot() {
        let held = Arc::new(Mutex::new(Some("plain".to_owned())));
        let threads = Arc::new(Mutex::new(Vec::new()));
        let mut owner = Owner::start({
            let (held, threads) = (held.clone(), threads.clone());
            move || Some(Fake { held, threads })
        });
        assert!(is_snapshot(&owner.observe().await, "plain"));
        *held.lock().unwrap() = None;
        assert!(matches!(owner.observe().await, Reading::Unavailable));
        assert!(owner.reset_observation().await);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn oversized_text_is_not_text_for_the_plugin() {
        let (mut owner, copy) = evented().await;
        copy.copy("baseline");
        owner.observe().await;
        copy.copy(&"x".repeat(crate::MAX_TEXT + 1));
        assert!(matches!(owner.observe().await, Reading::Unavailable));
    }

    /// Counts every read of the clipboard, to prove what never looks at it.
    struct Counting {
        reads: Arc<std::sync::atomic::AtomicUsize>,
        feed: Arc<Mutex<Option<SyncSender<Signal>>>>,
    }
    impl Store for Counting {
        fn get(&mut self) -> Option<String> {
            self.reads.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            Some("private".to_owned())
        }
        fn set(&mut self, _: &str) -> bool {
            true
        }
        fn listen(&mut self, signals: SyncSender<Signal>) -> bool {
            *self.feed.lock().unwrap() = Some(signals);
            true
        }
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn copies_and_resets_never_read_the_clipboard_until_the_session_asks() {
        // With automatic sending off the session never asks. Whatever is copied meanwhile, and
        // however consent changes, nothing may look at what is on the clipboard.
        let reads = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let feed = Arc::new(Mutex::new(None));
        let mut owner = Owner::start({
            let (reads, feed) = (reads.clone(), feed.clone());
            move || Some(Counting { reads, feed })
        });
        let signals = loop {
            if let Some(signals) = feed.lock().unwrap().clone() {
                break signals;
            }
            tokio::time::sleep(std::time::Duration::from_millis(5)).await;
        };
        for _ in 0..5 {
            signals.send(Signal::Text).unwrap();
            assert!(owner.reset_observation().await);
        }
        assert_eq!(
            reads.load(std::sync::atomic::Ordering::SeqCst),
            0,
            "the clipboard was read without being asked"
        );
        owner.observe().await;
        assert_eq!(reads.load(std::sync::atomic::Ordering::SeqCst), 1);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn old_text_re_announced_after_a_reset_is_never_sent() {
        // A compositor may re-announce what was already there (a focus or seat change). That is
        // old content, and consent given a moment ago does not cover it.
        let (mut owner, copy) = evented().await;
        copy.copy("private, from before consent");
        owner.observe().await;
        assert!(owner.reset_observation().await);
        copy.signals.send(Signal::Text).unwrap();
        assert!(is_snapshot(
            &owner.observe().await,
            "private, from before consent"
        ));
        copy.copy("copied after consent");
        assert!(is_changed(&owner.observe().await, "copied after consent"));
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn when_the_listener_dies_the_plugin_goes_back_to_reading_snapshots() {
        let (mut owner, copy) = evented().await;
        copy.copy("baseline");
        owner.observe().await;
        let Copier { held, signals } = copy;
        // The listener is gone for good: the compositor restarted, or the connection broke.
        drop(signals);
        *held.lock().unwrap() = Some("still readable".to_owned());
        assert!(is_snapshot(&owner.observe().await, "still readable"));
        *held.lock().unwrap() = Some("and later copies too".to_owned());
        assert!(is_snapshot(&owner.observe().await, "and later copies too"));
    }

    #[tokio::test]
    async fn a_full_request_queue_refuses_instead_of_blocking_the_executor() {
        let (requests, _incoming) = mpsc::sync_channel(1);
        let mut owner = Owner {
            requests,
            thread: None,
        };
        let (reply, _answer) = oneshot::channel();
        assert!(owner.requests.try_send(Request::Get(reply)).is_ok());
        assert_eq!(owner.text().await, None);
        assert!(!owner.set_text("not queued").await);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_clipboard_that_cannot_be_opened_is_opened_on_the_owner_thread() {
        // The library ties its connection to the thread that made it, so `open` must run on
        // the owner's thread, not on whichever thread called `start`.
        let opened_on = Arc::new(Mutex::new(None));
        let _owner = Owner::start({
            let opened_on = opened_on.clone();
            move || {
                *opened_on.lock().unwrap() = Some(thread::current().id());
                None::<Fake>
            }
        });
        // Wait until the thread has run `open`.
        for _ in 0..200 {
            if opened_on.lock().unwrap().is_some() {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
        let opened = opened_on.lock().unwrap().expect("open never ran");
        assert_ne!(opened, thread::current().id());
    }

    /// A clipboard that holds a text or a picture, and either announces copies or only counts them.
    #[derive(Clone, Default)]
    struct Pictured(Arc<Mutex<Held>>);
    #[derive(Default)]
    struct Held {
        text: Option<String>,
        picture: Option<Vec<u8>>,
        revision: Option<u64>,
        feed: Option<SyncSender<Signal>>,
        pictures_read: usize,
        /// How many reads more another program keeps from succeeding.
        locked: usize,
    }
    impl Pictured {
        fn copy(&self, text: Option<&str>, picture: Option<Vec<u8>>, signal: Signal) {
            let mut held = self.0.lock().unwrap();
            held.text = text.map(str::to_owned);
            held.picture = picture;
            held.revision = held.revision.map(|count| count + 1);
            if let Some(feed) = &held.feed {
                feed.send(signal).unwrap();
            }
        }
        fn start(counts: bool) -> (Owner, Self) {
            let board = Self::default();
            board.0.lock().unwrap().revision = counts.then_some(7);
            let store = board.clone();
            (Owner::start(move || Some(store)), board)
        }
    }
    impl Store for Pictured {
        fn get(&mut self) -> Option<String> {
            self.0.lock().unwrap().text.clone()
        }
        fn set(&mut self, text: &str) -> bool {
            self.copy(Some(text), None, Signal::Text);
            true
        }
        fn picture(&mut self) -> Option<Vec<u8>> {
            let mut held = self.0.lock().unwrap();
            held.pictures_read += 1;
            if held.locked > 0 {
                held.locked -= 1;
                return None;
            }
            held.picture.clone()
        }
        fn offers_picture(&mut self) -> Option<bool> {
            Some(self.0.lock().unwrap().picture.is_some())
        }
        fn set_picture(&mut self, png: &[u8]) -> bool {
            // A system that counts may keep it in another form.
            let mut kept = png.to_vec();
            if self.0.lock().unwrap().revision.is_some() {
                kept.push(0);
            }
            self.copy(None, Some(kept), Signal::Picture);
            true
        }
        fn revision(&mut self) -> Option<u64> {
            self.0.lock().unwrap().revision
        }
        fn listen(&mut self, signals: SyncSender<Signal>) -> bool {
            let mut held = self.0.lock().unwrap();
            if held.revision.is_some() {
                return false;
            }
            held.feed = Some(signals);
            true
        }
    }
    fn picture(filler: &[u8]) -> Vec<u8> {
        crate::picture::tests::png(2, 2, filler)
    }
    fn is_picture(reading: &Reading, expected: &[u8]) -> bool {
        matches!(reading, Reading::Picture(png) if png == expected)
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_picture_is_told_once_when_it_is_copied_and_never_when_it_was_there_or_is_our_own() {
        for counts in [false, true] {
            let (mut owner, board) = Pictured::start(counts);
            board.0.lock().unwrap().picture = Some(picture(b"there before"));
            assert!(owner.reset_observation().await);
            assert!(matches!(
                owner.observe_all(true).await,
                Reading::Unavailable
            ));
            board.copy(None, Some(picture(b"first")), Signal::Picture);
            assert!(
                is_picture(&owner.observe_all(true).await, &picture(b"first")),
                "the first copy after the start is new, counts: {counts}"
            );
            let read = board.0.lock().unwrap().pictures_read;
            for _ in 0..5 {
                assert!(matches!(
                    owner.observe_all(true).await,
                    Reading::Unavailable
                ));
            }
            assert_eq!(board.0.lock().unwrap().pictures_read, read);
            // X11 says nothing about the kind, and says it more than once.
            board.copy(None, Some(picture(b"first")), Signal::Text);
            assert!(matches!(
                owner.observe_all(true).await,
                Reading::Unavailable
            ));
            assert!(owner.set_picture(picture(b"from another device")).await);
            assert!(
                matches!(owner.observe_all(true).await, Reading::Unavailable),
                "what this device put there is not sent back, counts: {counts}"
            );
            board.copy(Some("a text"), None, Signal::Text);
            assert!(is_changed(&owner.observe_all(true).await, "a text"));
            board.copy(None, Some(picture(b"from another device")), Signal::Text);
            assert!(is_picture(
                &owner.observe_all(true).await,
                &picture(b"from another device")
            ));
        }
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_picture_that_could_not_be_read_is_tried_again_a_few_times_and_the_same_one_after_nothing_is_new()
     {
        for counts in [false, true] {
            let (mut owner, board) = Pictured::start(counts);
            assert!(owner.reset_observation().await);
            owner.observe_all(true).await;
            board.copy(Some("start"), None, Signal::Text);
            owner.observe_all(true).await;

            board.0.lock().unwrap().locked = 1;
            board.copy(None, Some(picture(b"a")), Signal::Picture);
            assert!(matches!(
                owner.observe_all(true).await,
                Reading::Unavailable
            ));
            assert!(is_picture(&owner.observe_all(true).await, &picture(b"a")));

            // Emptied, and the same picture copied again.
            board.copy(None, None, Signal::Text);
            owner.observe_all(true).await;
            board.copy(None, Some(picture(b"a")), Signal::Text);
            assert!(is_picture(&owner.observe_all(true).await, &picture(b"a")));

            board.copy(Some("between"), None, Signal::Text);
            owner.observe_all(true).await;
            let read = {
                let mut held = board.0.lock().unwrap();
                held.locked = 1000;
                held.pictures_read
            };
            board.copy(None, Some(picture(b"never")), Signal::Picture);
            for _ in 0..10 {
                owner.observe_all(true).await;
            }
            let read = board.0.lock().unwrap().pictures_read - read;
            assert_eq!(read, usize::from(PICTURE_TRIES), "counts: {counts}");
        }
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_picture_is_not_read_for_who_did_not_ask_and_text_comes_before_it() {
        let (mut owner, board) = Pictured::start(false);
        assert!(owner.reset_observation().await);
        owner.observe().await;
        board.copy(None, Some(picture(b"private")), Signal::Text);
        assert!(matches!(owner.observe().await, Reading::Unavailable));
        assert_eq!(board.0.lock().unwrap().pictures_read, 0);
        board.copy(Some("words"), Some(picture(b"of the words")), Signal::Text);
        assert!(is_changed(&owner.observe_all(true).await, "words"));
        assert_eq!(board.0.lock().unwrap().pictures_read, 0);
        assert!(!owner.set_picture(b"not a picture".to_vec()).await);
        assert_eq!(owner.picture().await, Some(picture(b"of the words")));
    }
}
