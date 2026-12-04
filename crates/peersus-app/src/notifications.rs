//! The notifications on show: one list for the application's own and for extensions', the same on every platform.
//!
//! A sender posts what the contract describes (`peersus_api::notification`); the list gives it a number, publishes it in the
//! snapshot, and tells the sender what the person answered. One that does not wait leaves by itself. Everything of an extension
//! is bounded and leaves with it. Where and how a notification is drawn is the window's; nothing here knows.
//!
//! What went by itself is also kept, as its words only, in a bounded list that the person reads later and empties. It is not what
//! is on show, and nothing on show depends on it.
use peersus_api::{
    Error,
    message::Outcome,
    notification::{Answer, Notification},
};
use peersus_core::{
    model::{KeptNotification, MissingGrant, NotificationSource, PeerId, PostedNotification},
    plugins::PluginId,
};
use std::{
    collections::{BTreeMap, HashMap, VecDeque},
    sync::{Arc, Mutex, MutexGuard},
    time::Duration,
};
use tokio::{
    sync::{oneshot, watch},
    time::Instant,
};

/// How long one that does not wait is on show.
pub const PASSES_AFTER: Duration = Duration::from_secs(7);
/// The most one extension has on show at once: more would be a queue the person never asked for.
pub const MOST_OF_AN_EXTENSION: usize = 2;
/// The most the application itself has on show at once.
pub const MOST_OF_THE_APPLICATION: usize = 8;
/// The most words of one sender kept for the person to read later: past it, that sender's oldest gives way.
pub const MOST_KEPT_OF_A_SENDER: usize = 8;
/// The most words kept in all. Past it the oldest of an extension gives way; an extension never pushes out the application's.
pub const MOST_KEPT: usize = 32;
/// Pending permission causes are bounded independently of incoming consent questions.
const MOST_MISSING_GRANTS: usize = 64;
const MOST_ABSENT_RECIPIENTS: usize = 16;
/// The most one extension may post within [`RATE_WINDOW`], shown or not.
pub const MOST_IN_WINDOW: usize = 6;
pub const RATE_WINDOW: Duration = Duration::from_secs(60);
/// The most words of tapped notifications kept for one extension until it takes them: more taps than it takes are old news.
const MOST_OPENED: usize = 8;

struct Shown {
    posted: PostedNotification,
    /// Present until the sender is told; a sender that stopped listening is simply not told.
    answer: Option<oneshot::Sender<Answer>>,
}

#[derive(Default)]
struct State {
    next: u64,
    shown: BTreeMap<u64, Shown>,
    /// What was said and went by itself, as words only, oldest first: the list the person reads later. It is not what is on
    /// show; the person's answer, a clear or a limit takes an entry out, and nothing else does.
    kept: VecDeque<KeptNotification>,
    /// Retained after dismissal, so the same unresolved cause cannot fill the window again.
    missing: BTreeMap<MissingGrant, u64>,
    absent: BTreeMap<(PeerId, String, u32), u64>,
    /// When each extension last posted, newest last, for the rate. Forgotten with the extension.
    posted_at: HashMap<PluginId, VecDeque<Instant>>,
    /// The words of an extension's tapped notifications that do not wait, oldest first, until it takes them.
    opened: HashMap<PluginId, VecDeque<String>>,
}

impl State {
    /// Keep these words, said under `id`, for the person to read later. The same words from the same sender are not listed twice:
    /// the entry counts the repeat, moves to the end and takes the new number. Past [`MOST_KEPT_OF_A_SENDER`] the sender's
    /// oldest gives way, and past [`MOST_KEPT`] the oldest of an extension does: the application's own are never pushed out by
    /// an extension's, and when only they fill the list an extension's words are not kept. Nothing else is refused for a limit.
    fn keep(&mut self, id: u64, source: NotificationSource, text: String) {
        let again = self
            .kept
            .iter()
            .position(|entry| entry.source == source && entry.text == text);
        if let Some(mut entry) = again.and_then(|at| self.kept.remove(at)) {
            entry.id = id;
            entry.count = entry.count.saturating_add(1);
            self.kept.push_back(entry);
            return;
        }
        let of_sender = self
            .kept
            .iter()
            .filter(|entry| entry.source == source)
            .count();
        if of_sender >= MOST_KEPT_OF_A_SENDER
            && let Some(oldest) = self.kept.iter().position(|entry| entry.source == source)
        {
            self.kept.remove(oldest);
        }
        if self.kept.len() >= MOST_KEPT {
            let oldest_of_an_extension = self
                .kept
                .iter()
                .position(|entry| matches!(entry.source, NotificationSource::Plugin(_)));
            let Some(oldest) = oldest_of_an_extension else {
                return;
            };
            self.kept.remove(oldest);
        }
        self.kept.push_back(KeptNotification {
            id,
            source,
            text,
            count: 1,
        });
    }
}

/// What a tap on a notification itself does: the extension whose page the window goes to (none for the application's own),
/// and whether that extension is to be told to take its word (one that waited was answered with it instead).
#[derive(Debug, PartialEq, Eq)]
pub struct Opening {
    pub page_of: Option<PluginId>,
    pub tell: bool,
}

pub struct Notifications {
    state: Mutex<State>,
    changed: watch::Sender<u64>,
}

impl Default for Notifications {
    fn default() -> Self {
        Self {
            state: Mutex::default(),
            changed: watch::channel(0).0,
        }
    }
}

/// A posted notification, as its sender holds it: its number, and the answer when there is one. The answer never comes for one
/// that left by itself, was taken back, or whose extension went: the receiver then ends with an error.
pub struct Posted {
    pub id: u64,
    pub answer: oneshot::Receiver<Answer>,
}

impl Notifications {
    fn state(&self) -> MutexGuard<'_, State> {
        // The list holds no invariant a panic elsewhere could break half-way: every change is one insert or one remove.
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn told(&self) {
        self.changed.send_modify(|n| *n = n.wrapping_add(1));
    }

    /// Changes whenever what is on show or what is kept does. Carries no contents.
    pub fn subscribe(&self) -> watch::Receiver<u64> {
        self.changed.subscribe()
    }

    /// What is on show, oldest first.
    pub fn snapshot(&self) -> Vec<PostedNotification> {
        self.state()
            .shown
            .values()
            .map(|shown| shown.posted.clone())
            .collect()
    }

    /// What was said and is kept for the person to read later, oldest first. Not what is on show ([`Self::snapshot`]).
    pub fn kept(&self) -> Vec<KeptNotification> {
        self.state().kept.iter().cloned().collect()
    }

    /// A sentence the application says for the person to read (see `say_error`): kept as words under a number of its own, and
    /// counted when it is said again. It is not on show here: the window draws it from the snapshot's errors.
    pub(crate) fn said(&self, text: &str) {
        let mut state = self.state();
        let Some(id) = state.next.checked_add(1) else {
            return;
        };
        state.next = id;
        state.keep(id, NotificationSource::App, text.to_owned());
        drop(state);
        self.told();
    }

    /// Only the owner calls this, after checking a real, declared grant on this device.
    pub(crate) fn missing_permission(&self, cause: MissingGrant) {
        let mut state = self.state();
        if state.missing.len() >= MOST_MISSING_GRANTS || state.missing.contains_key(&cause) {
            return;
        }
        let Some(id) = state.next.checked_add(1) else {
            return;
        };
        state.next = id;
        state.missing.insert(cause.clone(), id);
        state.shown.insert(
            id,
            Shown {
                posted: PostedNotification {
                    id,
                    source: NotificationSource::MissingPermission(cause),
                    notification: Notification::saying(
                        "This extension is missing permission {permission}.",
                    ),
                },
                answer: None,
            },
        );
        drop(state);
        self.told();
    }

    pub(crate) fn unavailable_recipient(&self, peer: &PeerId, service: &str, version: u32) {
        let mut state = self.state();
        if state.absent.len() >= MOST_ABSENT_RECIPIENTS {
            return;
        }
        let cause = (peer.clone(), service.to_owned(), version);
        if state.absent.contains_key(&cause) {
            return;
        }
        let Some(id) = state.next.checked_add(1) else {
            return;
        };
        state.next = id;
        state.absent.insert(cause, id);
        state.shown.insert(
            id,
            Shown {
                posted: PostedNotification {
                    id,
                    source: NotificationSource::UnavailableRecipient,
                    notification: Notification::saying("No extension can receive this request."),
                },
                answer: None,
            },
        );
        drop(state);
        self.told();
    }

    pub(crate) fn retain_unavailable_recipients(
        &self,
        is_absent: impl Fn(&PeerId, &str, u32) -> bool,
    ) {
        let mut state = self.state();
        let State { absent, shown, .. } = &mut *state;
        let mut changed = false;
        absent.retain(|(peer, service, version), id| {
            if is_absent(peer, service, *version) {
                true
            } else {
                changed |= shown.remove(id).is_some();
                false
            }
        });
        drop(state);
        if changed {
            self.told();
        }
    }
    /// When the grant (or its scope) changes, remove both a visible warning and the record
    /// of its cause. A later, genuinely new refusal can then be shown once again.
    pub(crate) fn retain_missing_permissions(&self, is_missing: impl Fn(&MissingGrant) -> bool) {
        let mut state = self.state();
        let State { missing, shown, .. } = &mut *state;
        let mut changed = false;
        missing.retain(|cause, id| {
            if is_missing(cause) {
                true
            } else {
                changed |= shown.remove(id).is_some();
                false
            }
        });
        drop(state);
        if changed {
            self.told();
        }
    }

    /// Whether an extension may ask for one more now: at most [`MOST_IN_WINDOW`] requests within [`RATE_WINDOW`], shown or not.
    /// Taken by the service an extension posts through, before [`Self::post`]. What the application itself shows about an
    /// extension (a consent it must ask) is not the extension's request and does not pass here.
    pub fn admit(&self, plugin: &PluginId) -> Result<(), Error> {
        let now = Instant::now();
        let mut state = self.state();
        let recent = state.posted_at.entry(plugin.clone()).or_default();
        while recent
            .front()
            .is_some_and(|at| now.duration_since(*at) >= RATE_WINDOW)
        {
            recent.pop_front();
        }
        if recent.len() >= MOST_IN_WINDOW {
            return Err(Error::RateLimited);
        }
        recent.push_back(now);
        Ok(())
    }

    /// Put a notification on show. Refused, with nothing shown: one the contract does not allow (`InvalidPayload`) and one over
    /// what its sender may have on show (`QueueFull`).
    pub fn post(
        self: &Arc<Self>,
        source: NotificationSource,
        notification: Notification,
    ) -> Result<Posted, Error> {
        notification.validate()?;
        let (send, answer) = oneshot::channel();
        let remains = notification.remains();
        // One that opens and does not wait stands for a place on its sender's page: a newer one for the same place takes its
        // place, and when its sender has as many on show as it may, the oldest of those makes room. A question is never pushed out.
        let makes_room = notification.opens.is_some() && !notification.waits();
        let id = {
            let mut state = self.state();
            let most = match &source {
                NotificationSource::App => MOST_OF_THE_APPLICATION,
                NotificationSource::Plugin(_) => MOST_OF_AN_EXTENSION,
                NotificationSource::MissingPermission(_)
                | NotificationSource::UnavailableRecipient => {
                    return Err(Error::Denied);
                }
            };
            let replaced = makes_room.then(|| {
                state
                    .shown
                    .iter()
                    .filter(|(_, shown)| {
                        shown.posted.source == source
                            && shown.posted.notification.opens.is_some()
                            && !shown.posted.notification.waits()
                    })
                    .min_by_key(|(_, shown)| {
                        (
                            shown.posted.notification.opens != notification.opens,
                            shown.posted.id,
                        )
                    })
                    .map(|(id, shown)| (*id, shown.posted.notification.opens == notification.opens))
            });
            let on_show = state
                .shown
                .values()
                .filter(|shown| shown.posted.source == source)
                .count();
            match replaced.flatten() {
                Some((id, same)) if same || on_show >= most => {
                    state.shown.remove(&id);
                }
                _ if on_show >= most => return Err(Error::QueueFull),
                _ => {}
            }
            state.next = state.next.checked_add(1).ok_or(Error::Backend)?;
            let id = state.next;
            // It is kept from the moment it is said, and its card going by itself takes nothing of that away.
            let words = notification
                .kept()
                .then(|| (source.clone(), notification.text.clone()));
            state.shown.insert(
                id,
                Shown {
                    posted: PostedNotification {
                        id,
                        source,
                        notification,
                    },
                    answer: Some(send),
                },
            );
            if let Some((source, text)) = words {
                state.keep(id, source, text);
            }
            id
        };
        self.told();
        if !remains {
            let list = Arc::downgrade(self);
            tokio::spawn(async move {
                tokio::time::sleep(PASSES_AFTER).await;
                if let Some(list) = list.upgrade() {
                    list.remove(id);
                }
            });
        }
        Ok(Posted { id, answer })
    }

    /// Post one that waits and wait with it. `Cancelled` when it went without an answer: taken back, or its extension stopped.
    /// If the caller stops waiting (its own deadline passed), the notification leaves the screen with it.
    pub async fn ask(
        self: &Arc<Self>,
        source: NotificationSource,
        notification: Notification,
    ) -> Result<Answer, Error> {
        if !notification.waits() {
            return Err(Error::InvalidPayload);
        }
        let posted = self.post(source, notification)?;
        let _leaves_with_the_caller = Leaves {
            list: self.clone(),
            id: posted.id,
        };
        posted.answer.await.map_err(|_| Error::Cancelled)
    }

    /// The application's notification service, by method: `show` one, or take the words of the caller's tapped ones that did
    /// not wait (`opened`, `{}` → `{"opened": [word, …]}`, oldest first), which the caller is told to take by the event of
    /// the same name.
    pub async fn serve(
        self: Arc<Self>,
        caller: PluginId,
        method: &str,
        args: serde_json::Value,
    ) -> Outcome {
        match method {
            peersus_api::notification::OPENED => {
                if serde_json::from_value::<peersus_api::extension_data::Empty>(args).is_err() {
                    return Outcome::error("refused", "This method takes no arguments");
                }
                Outcome::ok(serde_json::json!({ "opened": self.take_opened(&caller) }))
            }
            _ => self.show(caller, args).await,
        }
    }

    /// What an extension asks through the application's service: `args` is the contract's notification, as it is. It counts
    /// against the extension's rate whether shown or not, is shown under the extension's name, and is answered at once (`{}`)
    /// when it passes by itself, or with what the person answered when it waits. Nothing is repaired on the way: what the
    /// contract refuses is refused whole. A caller that stops waiting takes its notification off the screen.
    pub async fn show(self: Arc<Self>, caller: PluginId, args: serde_json::Value) -> Outcome {
        let refused = |error| match error {
            Error::RateLimited => Outcome::error(
                "rate-limited",
                "This extension asked for too many notifications; it can ask again within a minute",
            ),
            Error::QueueFull => Outcome::error(
                "busy",
                "This extension already has as many notifications on show as it may",
            ),
            Error::Cancelled => {
                Outcome::error("cancelled", "The notification left without an answer")
            }
            _ => Outcome::error(
                "refused",
                "That is not a notification the application can show",
            ),
        };
        if let Err(error) = self.admit(&caller) {
            return refused(error);
        }
        let Ok(notification) = serde_json::from_value::<Notification>(args) else {
            return refused(Error::InvalidPayload);
        };
        let source = NotificationSource::Plugin(caller);
        if !notification.waits() {
            return match self.post(source, notification) {
                Ok(_) => Outcome::ok(serde_json::json!({})),
                Err(error) => refused(error),
            };
        }
        match self.ask(source, notification).await {
            Ok(answer) => {
                serde_json::to_value(answer).map_or_else(|_| refused(Error::Backend), Outcome::ok)
            }
            Err(error) => refused(error),
        }
    }

    /// The person's answer: the id of one of its buttons, or none, which closes it. What has gone from the screen but is still
    /// kept is answered by its number as well: it has no button, and closing it takes its words out of the list. The window's
    /// words for a refusal are fixed.
    pub fn answer(&self, id: u64, button: Option<String>) -> Result<(), &'static str> {
        let shown = {
            let mut state = self.state();
            let kept = state.kept.iter().position(|entry| entry.id == id);
            let known = state.shown.get(&id);
            if known.is_none() && kept.is_none() {
                return Err("That notification is no longer shown");
            }
            if let Some(button) = &button
                && !known.is_some_and(|known| {
                    known
                        .posted
                        .notification
                        .buttons
                        .iter()
                        .any(|offered| &offered.id == button)
                })
            {
                return Err("That notification has no such button");
            }
            // Closing a card on show takes its words out of the list with it.
            if let Some(at) = kept {
                state.kept.remove(at);
            }
            state.shown.remove(&id)
        };
        self.told();
        if let Some(send) = shown.and_then(|shown| shown.answer) {
            // A sender that no longer listens is not an error of the person's.
            let _ = send.send(button.map_or(Answer::Dismissed, Answer::Pressed));
        }
        Ok(())
    }

    /// The person emptied the list: everything kept goes, and so does each card still on show that was one of it. None of those
    /// waits, so nobody is told. A card that waits and the application's own warnings are no part of the list, and stay.
    pub fn clear(&self) {
        let mut state = self.state();
        let kept = std::mem::take(&mut state.kept);
        for entry in &kept {
            state.shown.remove(&entry.id);
        }
        drop(state);
        if !kept.is_empty() {
            self.told();
        }
    }

    /// The person tapped the notification itself. Refused for one that is not on show and for one that opens nothing. It
    /// leaves; a sender that waits is answered with its word at once, and one that does not keeps the word until it takes it
    /// ([`Self::take_opened`]), told so by the caller.
    pub fn open(&self, id: u64) -> Result<Opening, &'static str> {
        let (shown, page_of, tell) = {
            let mut state = self.state();
            let known = state
                .shown
                .get(&id)
                .ok_or("That notification is no longer shown")?;
            let word = known
                .posted
                .notification
                .opens
                .clone()
                .ok_or("That notification opens nothing")?;
            let page_of = match &known.posted.source {
                NotificationSource::Plugin(plugin) => Some(plugin.clone()),
                _ => None,
            };
            let waits = known.posted.notification.waits();
            let mut shown = state.shown.remove(&id);
            let tell = match &page_of {
                Some(plugin) if !waits => {
                    let words = state.opened.entry(plugin.clone()).or_default();
                    if words.len() >= MOST_OPENED {
                        words.pop_front();
                    }
                    words.push_back(word);
                    true
                }
                _ => {
                    if let Some(send) = shown.as_mut().and_then(|shown| shown.answer.take()) {
                        let _ = send.send(Answer::Opened(word));
                    }
                    false
                }
            };
            (shown, page_of, tell)
        };
        drop(shown);
        self.told();
        Ok(Opening { page_of, tell })
    }

    /// The words of this extension's tapped notifications, oldest first, taken once.
    pub fn take_opened(&self, plugin: &PluginId) -> Vec<String> {
        self.state()
            .opened
            .remove(plugin)
            .map(Vec::from)
            .unwrap_or_default()
    }

    /// Take back one of the sender's own. Whether it was there: a number of another sender's is not.
    pub fn withdraw(&self, source: &NotificationSource, id: u64) -> bool {
        let mut state = self.state();
        let own = state
            .shown
            .get(&id)
            .is_some_and(|shown| &shown.posted.source == source);
        if own {
            state.shown.remove(&id);
            drop(state);
            self.told();
        }
        own
    }

    /// Everything of an extension leaves with it, and what it posted before is forgotten. What it said stays in the list kept:
    /// that is only words.
    pub fn revoke(&self, plugin: &PluginId) {
        let mut state = self.state();
        state.posted_at.remove(plugin);
        state.opened.remove(plugin);
        let before = state.shown.len();
        state.shown.retain(|_, shown| {
            !matches!(&shown.posted.source, NotificationSource::Plugin(of) if of == plugin)
        });
        let changed = before != state.shown.len();
        drop(state);
        if changed {
            self.told();
        }
    }

    fn remove(&self, id: u64) {
        if self.state().shown.remove(&id).is_some() {
            self.told();
        }
    }
}

struct Leaves {
    list: Arc<Notifications>,
    id: u64,
}

impl Drop for Leaves {
    fn drop(&mut self) {
        self.list.remove(self.id);
    }
}

/// What a person who agrees to everything was shown, oldest first.
#[cfg(test)]
pub(crate) type Seen = Arc<Mutex<Vec<PostedNotification>>>;

#[cfg(test)]
impl Notifications {
    /// A list on which a person agrees to everything: whatever waits with buttons is answered with its first one as soon as it
    /// is on show, and kept in what is returned beside the list. For tests of what asks through the list; needs a runtime.
    pub(crate) fn agreeing() -> (Arc<Self>, Seen) {
        let list = Arc::new(Self::default());
        let seen = Seen::default();
        let (watched, kept) = (Arc::downgrade(&list), seen.clone());
        let mut changes = list.subscribe();
        tokio::spawn(async move {
            loop {
                let Some(list) = watched.upgrade() else {
                    return;
                };
                for posted in list.snapshot() {
                    if let Some(first) = posted.notification.buttons.first()
                        && list.answer(posted.id, Some(first.id.clone())).is_ok()
                    {
                        kept.lock().unwrap().push(posted);
                    }
                }
                drop(list);
                if changes.changed().await.is_err() {
                    return;
                }
            }
        });
        (list, seen)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use peersus_api::notification::{Button, Lifetime, Reach};

    fn plugin(id: &str) -> NotificationSource {
        NotificationSource::Plugin(PluginId::new(id).unwrap())
    }

    fn question() -> Notification {
        Notification {
            text: "Send the file?".into(),
            reach: Reach::Inside,
            stays: false,
            lifetime: Lifetime::Permanent,
            buttons: vec![
                Button {
                    id: "send".into(),
                    label: "Send it".into(),
                },
                Button {
                    id: "keep".into(),
                    label: "Keep it here".into(),
                },
            ],
            opens: None,
        }
    }

    /// Waits until this many are on show, by the list's own signal.
    async fn on_show(list: &Arc<Notifications>, count: usize) {
        let mut changes = list.subscribe();
        while list.snapshot().len() != count {
            tokio::time::timeout(Duration::from_secs(5), changes.changed())
                .await
                .expect("the list never came to that count")
                .unwrap();
        }
    }

    fn kept(id: u64, source: NotificationSource, text: &str, count: u32) -> KeptNotification {
        KeptNotification {
            id,
            source,
            text: text.into(),
            count,
        }
    }

    /// The words kept of one sender, oldest first.
    fn kept_of(list: &Notifications, source: &NotificationSource) -> Vec<String> {
        list.kept()
            .into_iter()
            .filter(|entry| &entry.source == source)
            .map(|entry| entry.text)
            .collect()
    }

    /// One more said by `source`, and its time on show let to pass: what is bounded is then the list kept, not what is on show.
    async fn said_and_gone(list: &Arc<Notifications>, source: NotificationSource, text: &str) {
        list.post(source, Notification::saying(text)).unwrap();
        tokio::time::sleep(PASSES_AFTER + Duration::from_millis(1)).await;
        tokio::task::yield_now().await;
    }

    #[tokio::test]
    async fn the_sender_is_told_the_button_the_person_pressed_or_that_it_was_closed() {
        let list = Arc::new(Notifications::default());
        let asked = tokio::spawn({
            let list = list.clone();
            async move { list.ask(plugin("one"), question()).await }
        });
        on_show(&list, 1).await;
        let shown = list.snapshot();
        assert_eq!(shown.len(), 1);
        assert_eq!(shown[0].source, plugin("one"));
        assert_eq!(shown[0].notification, question());
        // A button it does not have is refused and it stays; so is a number that is not there.
        assert!(list.answer(shown[0].id, Some("delete".into())).is_err());
        assert!(list.answer(shown[0].id + 1, None).is_err());
        assert_eq!(list.snapshot().len(), 1);
        list.answer(shown[0].id, Some("keep".into())).unwrap();
        assert_eq!(asked.await.unwrap(), Ok(Answer::Pressed("keep".into())));
        assert!(list.snapshot().is_empty());
        // Answered once: the same number again is refused.
        assert!(list.answer(shown[0].id, None).is_err());

        let asked = tokio::spawn({
            let list = list.clone();
            async move { list.ask(NotificationSource::App, question()).await }
        });
        on_show(&list, 1).await;
        let id = list.snapshot()[0].id;
        assert!(id > shown[0].id, "a number is never used twice");
        list.answer(id, None).unwrap();
        assert_eq!(asked.await.unwrap(), Ok(Answer::Dismissed));
    }

    #[tokio::test(start_paused = true)]
    async fn a_tap_on_one_that_opens_tells_only_its_sender_its_word_and_one_per_word_is_on_show() {
        let list = Arc::new(Notifications::default());
        let one = PluginId::new("one").unwrap();
        let opens = |word: &str| serde_json::json!({"text": "New message", "reach": "outside", "stays": true, "opens": word});
        // Answered at once though it stays, and it does not go by itself.
        let answered = list
            .clone()
            .serve(one.clone(), "show", opens("room.a"))
            .await;
        assert_eq!(answered, Outcome::ok(serde_json::json!({})));
        tokio::time::sleep(PASSES_AFTER * 2).await;
        assert_eq!(list.snapshot().len(), 1);
        // A newer one for the same word takes its place; two words fill what the extension may have; a third word makes room.
        for word in ["room.a", "room.b", "room.c"] {
            let shown = list.clone().serve(one.clone(), "show", opens(word)).await;
            assert_eq!(shown, Outcome::ok(serde_json::json!({})), "{word}");
        }
        let words: Vec<_> = list
            .snapshot()
            .into_iter()
            .map(|posted| posted.notification.opens.unwrap())
            .collect();
        assert_eq!(words, ["room.b", "room.c"]);
        // One that opens nothing cannot be opened; another extension's words are its own.
        let plain = list
            .post(NotificationSource::App, Notification::saying("Saved"))
            .unwrap();
        assert!(list.open(plain.id).is_err());
        let tapped = list.snapshot()[0].id;
        assert_eq!(
            list.open(tapped),
            Ok(Opening {
                page_of: Some(one.clone()),
                tell: true
            })
        );
        assert!(list.open(tapped).is_err(), "it left with the tap");
        assert!(list.take_opened(&PluginId::new("two").unwrap()).is_empty());
        let taken = list
            .clone()
            .serve(
                one.clone(),
                peersus_api::notification::OPENED,
                serde_json::json!({}),
            )
            .await;
        assert_eq!(
            taken,
            Outcome::ok(serde_json::json!({"opened": ["room.b"]}))
        );
        assert!(list.take_opened(&one).is_empty(), "taken once");
    }

    #[tokio::test]
    async fn a_question_that_opens_is_answered_with_its_word_when_tapped() {
        let list = Arc::new(Notifications::default());
        let asked = tokio::spawn({
            let list = list.clone();
            async move {
                list.ask(
                    plugin("one"),
                    Notification {
                        opens: Some("details".into()),
                        ..question()
                    },
                )
                .await
            }
        });
        on_show(&list, 1).await;
        let opening = list.open(list.snapshot()[0].id).unwrap();
        assert!(!opening.tell, "its sender waits and is answered instead");
        assert_eq!(asked.await.unwrap(), Ok(Answer::Opened("details".into())));
        assert!(list.take_opened(&PluginId::new("one").unwrap()).is_empty());
    }

    #[tokio::test(start_paused = true)]
    async fn one_that_does_not_wait_leaves_by_itself_and_one_that_waits_does_not() {
        let list = Arc::new(Notifications::default());
        let passing = list
            .post(NotificationSource::App, Notification::saying("Saved"))
            .unwrap();
        let staying = list
            .post(
                NotificationSource::App,
                Notification {
                    stays: true,
                    ..Notification::saying("Read this")
                },
            )
            .unwrap();
        assert_eq!(list.snapshot().len(), 2);
        tokio::time::sleep(PASSES_AFTER - Duration::from_millis(1)).await;
        assert_eq!(list.snapshot().len(), 2);
        tokio::time::sleep(Duration::from_millis(2)).await;
        tokio::task::yield_now().await;
        let left = list.snapshot();
        assert_eq!(left.len(), 1);
        assert_eq!(left[0].id, staying.id);
        // Nobody answered the one that left.
        assert!(passing.answer.await.is_err());
        tokio::time::sleep(PASSES_AFTER * 100).await;
        assert_eq!(list.snapshot().len(), 1);
        // One that only says something cannot be asked: there would be nothing to wait for.
        assert_eq!(
            list.ask(NotificationSource::App, Notification::saying("Saved"))
                .await,
            Err(Error::InvalidPayload)
        );
    }

    #[tokio::test(start_paused = true)]
    async fn an_extension_is_bounded_in_what_it_shows_and_how_often_and_takes_nothing_from_another()
    {
        let list = Arc::new(Notifications::default());
        let mut held = Vec::new();
        for _ in 0..MOST_OF_AN_EXTENSION {
            held.push(list.post(plugin("loud"), question()).unwrap());
        }
        assert_eq!(
            list.post(plugin("loud"), question()).err(),
            Some(Error::QueueFull)
        );
        // Another extension and the application still have their places.
        let other = list.post(plugin("quiet"), question()).unwrap();
        list.post(NotificationSource::App, question()).unwrap();
        // It cannot take back another's, and its own it can.
        assert!(!list.withdraw(&plugin("loud"), other.id));
        assert!(list.withdraw(&plugin("loud"), held[0].id));
        assert!(!list.withdraw(&plugin("loud"), held[0].id));
        // Asking and taking back in a loop meets the rate, whatever is on show.
        let loud = PluginId::new("loud").unwrap();
        let mut asked = 0;
        let refused = loop {
            match list.admit(&loud) {
                Ok(()) => {
                    asked += 1;
                    let again = list.post(plugin("loud"), question()).unwrap();
                    assert!(list.withdraw(&plugin("loud"), again.id));
                }
                Err(error) => break error,
            }
        };
        assert_eq!(refused, Error::RateLimited);
        assert_eq!(asked, MOST_IN_WINDOW);
        assert_eq!(list.admit(&PluginId::new("quiet").unwrap()), Ok(()));
        // What the application shows about it is not its request.
        assert!(list.post(plugin("loud"), question()).is_ok());
        // After the window it may ask again, and stopping it forgets what it asked.
        tokio::time::sleep(RATE_WINDOW).await;
        assert_eq!(list.admit(&loud), Ok(()));
        for _ in 1..MOST_IN_WINDOW {
            list.admit(&loud).unwrap();
        }
        assert_eq!(list.admit(&loud), Err(Error::RateLimited));
        list.revoke(&loud);
        assert_eq!(list.admit(&loud), Ok(()));
        // What the contract refuses is never shown.
        assert_eq!(
            list.post(NotificationSource::App, Notification::saying(" "))
                .err(),
            Some(Error::InvalidPayload)
        );
    }

    #[tokio::test]
    async fn what_an_extension_showed_leaves_with_it_and_with_a_caller_that_stopped_waiting() {
        let list = Arc::new(Notifications::default());
        let asked = tokio::spawn({
            let list = list.clone();
            async move { list.ask(plugin("gone"), question()).await }
        });
        on_show(&list, 1).await;
        list.post(plugin("stays"), question()).unwrap();
        list.revoke(&PluginId::new("gone").unwrap());
        assert_eq!(asked.await.unwrap(), Err(Error::Cancelled));
        let left = list.snapshot();
        assert_eq!(left.len(), 1);
        assert_eq!(left[0].source, plugin("stays"));

        let waiting = tokio::spawn({
            let list = list.clone();
            async move { list.ask(NotificationSource::App, question()).await }
        });
        on_show(&list, 2).await;
        waiting.abort();
        let _ = waiting.await;
        assert_eq!(list.snapshot().len(), 1);
    }

    #[tokio::test]
    async fn an_extension_is_answered_at_once_for_what_passes_and_with_the_persons_answer_for_what_waits()
     {
        use serde_json::json;
        let list = Arc::new(Notifications::default());
        let me = || PluginId::new("asks").unwrap();
        let code = |outcome: Outcome| match outcome {
            Outcome::Error { code, .. } => code,
            Outcome::Ok { value } => panic!("answered {value}"),
            Outcome::MissingPermission { .. } | Outcome::NotAccepted {} => {
                panic!("notification storage does not decide grants")
            }
        };

        let said = list.clone().show(me(), json!({"text": "Saved"})).await;
        assert_eq!(said, Outcome::ok(json!({})));
        let shown = list.snapshot();
        assert_eq!(shown.len(), 1);
        assert_eq!(shown[0].source, plugin("asks"));
        assert_eq!(shown[0].notification, Notification::saying("Saved"));
        // Taken off here so that what follows does not depend on its seven seconds.
        assert!(list.withdraw(&plugin("asks"), shown[0].id));

        let asked = tokio::spawn(list.clone().show(
            me(),
            json!({"text": "Send the file?", "reach": "outside", "buttons": [
                {"id": "send", "label": "Send it"}, {"id": "keep", "label": "Keep it here"}
            ]}),
        ));
        on_show(&list, 1).await;
        let question = list.snapshot().pop().unwrap();
        assert_eq!(question.notification.reach, Reach::Outside);
        list.answer(question.id, Some("keep".into())).unwrap();
        assert_eq!(
            asked.await.unwrap(),
            Outcome::ok(json!({"answer": "pressed", "button": "keep"}))
        );
        let stays = tokio::spawn(
            list.clone()
                .show(me(), json!({"text": "Read this", "stays": true})),
        );
        on_show(&list, 1).await;
        list.answer(list.snapshot().pop().unwrap().id, None)
            .unwrap();
        assert_eq!(
            stays.await.unwrap(),
            Outcome::ok(json!({"answer": "dismissed"}))
        );

        // Nothing is repaired: a field the contract does not have, two buttons of one id, what is no notification at all.
        for bad in [
            json!({"text": "Hello", "width": 900}),
            json!({"text": "Hello", "buttons": [{"id": "a", "label": "A"}, {"id": "a", "label": "B"}]}),
            json!("Hello"),
        ] {
            assert_eq!(code(list.clone().show(me(), bad).await), "refused");
        }
        assert!(list.snapshot().is_empty(), "nothing refused was shown");
        // Six requests so far, which is what a minute allows, and a refused one counted.
        assert_eq!(
            code(list.clone().show(me(), json!({"text": "Again"})).await),
            "rate-limited"
        );

        // As many on show as it may have: one more is told as busy and is not shown.
        let full = PluginId::new("full").unwrap();
        let mut waiting = Vec::new();
        for _ in 0..MOST_OF_AN_EXTENSION {
            waiting.push(tokio::spawn(
                list.clone()
                    .show(full.clone(), json!({"text": "Wait", "stays": true})),
            ));
        }
        on_show(&list, MOST_OF_AN_EXTENSION).await;
        assert_eq!(
            code(
                list.clone()
                    .show(full.clone(), json!({"text": "More"}))
                    .await
            ),
            "busy"
        );
        // It stops: what it asked ends as cancelled and leaves the screen.
        list.revoke(&full);
        for asked in waiting {
            assert_eq!(code(asked.await.unwrap()), "cancelled");
        }
        assert!(list.snapshot().is_empty());
    }

    #[tokio::test(start_paused = true)]
    async fn what_goes_by_itself_is_kept_when_it_is_said_and_stays_when_its_card_leaves() {
        let list = Arc::new(Notifications::default());
        let said = list
            .post(plugin("one"), Notification::saying("The backup is ready"))
            .unwrap();
        let entry = kept(said.id, plugin("one"), "The backup is ready", 1);
        // On show and kept at once, under one number.
        assert_eq!(list.snapshot().len(), 1);
        assert_eq!(list.kept(), std::slice::from_ref(&entry));
        tokio::time::sleep(PASSES_AFTER - Duration::from_millis(1)).await;
        assert_eq!(list.snapshot().len(), 1);
        tokio::time::sleep(Duration::from_millis(2)).await;
        tokio::task::yield_now().await;
        // Its time is up: the card has gone and its words have not, nor do they go later.
        assert!(list.snapshot().is_empty());
        assert_eq!(list.kept(), std::slice::from_ref(&entry));
        tokio::time::sleep(PASSES_AFTER * 100).await;
        assert_eq!(list.kept(), [entry]);
        // The application's own are kept the same way.
        let own = list
            .post(NotificationSource::App, Notification::saying("Saved"))
            .unwrap();
        assert_eq!(list.kept().len(), 2);
        assert_eq!(
            list.kept()[1],
            kept(own.id, NotificationSource::App, "Saved", 1)
        );
    }

    #[tokio::test]
    async fn a_temporary_one_and_one_that_stays_asks_or_opens_are_shown_and_never_kept() {
        let list = Arc::new(Notifications::default());
        let opens = |word: &str| Notification {
            opens: Some(word.into()),
            ..Notification::saying("New message")
        };
        for notification in [
            Notification::passing("Copied"),
            Notification {
                stays: true,
                ..Notification::saying("Read this")
            },
            question(),
            opens("room.1"),
            Notification {
                stays: true,
                ..opens("room.2")
            },
        ] {
            list.post(NotificationSource::App, notification).unwrap();
        }
        // An extension's are no different.
        list.post(plugin("one"), Notification::passing("Copied"))
            .unwrap();
        list.post(plugin("one"), question()).unwrap();
        assert_eq!(list.snapshot().len(), 7);
        assert!(list.kept().is_empty());
        // Beside them, one that only says something is kept, and it is the only one.
        list.post(plugin("two"), Notification::saying("Done"))
            .unwrap();
        assert_eq!(list.snapshot().len(), 8);
        assert_eq!(kept_of(&list, &plugin("two")), ["Done"]);
        assert_eq!(list.kept().len(), 1);
    }

    #[tokio::test(start_paused = true)]
    async fn a_repeat_is_counted_moves_to_the_end_and_takes_the_number_of_the_newest_card() {
        let list = Arc::new(Notifications::default());
        let app = NotificationSource::App;
        let first = list
            .post(app.clone(), Notification::saying("Copied"))
            .unwrap();
        let other = list
            .post(app.clone(), Notification::saying("Moved"))
            .unwrap();
        tokio::time::sleep(Duration::from_secs(3)).await;
        let again = list
            .post(app.clone(), Notification::saying("Copied"))
            .unwrap();
        assert!(first.id < other.id && other.id < again.id);
        // One entry for the words said twice: counted, at the end, under the number of the card now on show.
        assert_eq!(
            list.kept(),
            [
                kept(other.id, app.clone(), "Moved", 1),
                kept(again.id, app.clone(), "Copied", 2)
            ]
        );
        // The same words from another sender are an entry of their own.
        list.post(plugin("one"), Notification::saying("Copied"))
            .unwrap();
        assert_eq!(list.kept().len(), 3);
        // The first card's time is up, and the other's: they leave the screen, and no entry goes with them.
        tokio::time::sleep(PASSES_AFTER - Duration::from_secs(3) + Duration::from_millis(1)).await;
        tokio::task::yield_now().await;
        let showing: Vec<u64> = list.snapshot().iter().map(|posted| posted.id).collect();
        assert_eq!(showing.len(), 2);
        assert!(showing.contains(&again.id));
        assert_eq!(list.kept().len(), 3);
        assert_eq!(list.kept()[1], kept(again.id, app, "Copied", 2));
    }

    #[tokio::test(start_paused = true)]
    async fn the_oldest_gives_way_at_a_limit_and_an_extension_never_takes_the_applications() {
        let list = Arc::new(Notifications::default());
        let app = NotificationSource::App;
        // The application's own come first, so they are the oldest of all.
        for n in 0..MOST_KEPT_OF_A_SENDER {
            said_and_gone(&list, app.clone(), &format!("app {n}")).await;
        }
        // Past its own limit an extension's oldest gives way, and nobody else's.
        for n in 0..=MOST_KEPT_OF_A_SENDER {
            said_and_gone(&list, plugin("a"), &format!("a {n}")).await;
        }
        let a_from = |first: usize| -> Vec<String> {
            (first..=MOST_KEPT_OF_A_SENDER)
                .map(|n| format!("a {n}"))
                .collect()
        };
        assert_eq!(kept_of(&list, &plugin("a")), a_from(1));
        assert_eq!(kept_of(&list, &app).len(), MOST_KEPT_OF_A_SENDER);
        // Two more extensions fill the list.
        for sender in ["b", "c"] {
            for n in 0..MOST_KEPT_OF_A_SENDER {
                said_and_gone(&list, plugin(sender), &format!("{sender} {n}")).await;
            }
        }
        assert_eq!(list.kept().len(), MOST_KEPT);
        // Full: a fourth extension's words are kept, and the oldest of an extension gives way, not the application's older ones.
        said_and_gone(&list, plugin("d"), "d 0").await;
        assert_eq!(list.kept().len(), MOST_KEPT);
        assert_eq!(kept_of(&list, &plugin("d")), ["d 0"]);
        assert_eq!(kept_of(&list, &plugin("a")), a_from(2));
        assert_eq!(kept_of(&list, &app).len(), MOST_KEPT_OF_A_SENDER);
        // Past its own limit the application's oldest gives way, and no extension's.
        list.said("app 8");
        let own: Vec<String> = (1..=MOST_KEPT_OF_A_SENDER)
            .map(|n| format!("app {n}"))
            .collect();
        assert_eq!(kept_of(&list, &app), own);
        assert_eq!(kept_of(&list, &plugin("a")), a_from(2));
        assert_eq!(list.kept().len(), MOST_KEPT);
    }

    #[tokio::test(start_paused = true)]
    async fn the_application_takes_room_from_the_oldest_of_an_extension_when_the_list_is_full() {
        let list = Arc::new(Notifications::default());
        for sender in ["a", "b", "c", "d"] {
            for n in 0..MOST_KEPT_OF_A_SENDER {
                said_and_gone(&list, plugin(sender), &format!("{sender} {n}")).await;
            }
        }
        assert_eq!(list.kept().len(), MOST_KEPT);
        list.said("Could not open the file");
        assert_eq!(list.kept().len(), MOST_KEPT);
        assert_eq!(
            kept_of(&list, &NotificationSource::App),
            ["Could not open the file"]
        );
        let of_a = kept_of(&list, &plugin("a"));
        assert_eq!(of_a.len(), MOST_KEPT_OF_A_SENDER - 1);
        assert_eq!(of_a[0], "a 1");
    }

    #[tokio::test(start_paused = true)]
    async fn kept_words_are_closed_by_their_number_after_their_card_left_and_never_by_a_button() {
        let list = Arc::new(Notifications::default());
        let mut changes = list.subscribe();
        // Closing a card on show takes its words out with it; a button it does not have is refused and changes nothing.
        let first = list
            .post(plugin("one"), Notification::saying("Copied"))
            .unwrap();
        assert_eq!(
            list.answer(first.id, Some("ok".into())),
            Err("That notification has no such button")
        );
        assert_eq!((list.snapshot().len(), list.kept().len()), (1, 1));
        assert_eq!(list.answer(first.id, None), Ok(()));
        assert!(list.snapshot().is_empty() && list.kept().is_empty());
        // Once the card has gone by itself only the words are left, and they are closed by their number the same way.
        let second = list
            .post(plugin("one"), Notification::saying("Moved"))
            .unwrap();
        tokio::time::sleep(PASSES_AFTER + Duration::from_millis(1)).await;
        tokio::task::yield_now().await;
        assert!(list.snapshot().is_empty());
        drop(changes.borrow_and_update());
        assert_eq!(
            list.answer(second.id, Some("ok".into())),
            Err("That notification has no such button")
        );
        assert_eq!(list.kept().len(), 1);
        assert!(!changes.has_changed().unwrap(), "a refusal changes nothing");
        assert_eq!(list.answer(second.id, None), Ok(()));
        assert!(list.kept().is_empty());
        assert!(changes.has_changed().unwrap());
        // Once they are gone their number is refused as any number that is not there is, with a button or without.
        for id in [second.id, second.id + 100] {
            for button in [None, Some("ok".to_owned())] {
                assert_eq!(
                    list.answer(id, button),
                    Err("That notification is no longer shown")
                );
            }
        }
    }

    #[tokio::test(start_paused = true)]
    async fn clearing_takes_down_the_cards_of_what_was_kept_but_not_a_question_or_a_warning() {
        let list = Arc::new(Notifications::default());
        // Kept and gone from the screen; kept and still on show; kept with no card at all.
        list.post(plugin("one"), Notification::saying("Gone from the screen"))
            .unwrap();
        tokio::time::sleep(PASSES_AFTER + Duration::from_millis(1)).await;
        tokio::task::yield_now().await;
        let mut showing = list
            .post(
                NotificationSource::App,
                Notification::saying("Still on show"),
            )
            .unwrap();
        list.said("Could not open the file");
        // No part of the list: one that stays, one that waits, and the application's two warnings.
        let staying = list
            .post(
                NotificationSource::App,
                Notification {
                    stays: true,
                    ..Notification::saying("Read this")
                },
            )
            .unwrap();
        let mut asked = list.post(plugin("two"), question()).unwrap();
        list.missing_permission(MissingGrant {
            plugin: PluginId::new("two").unwrap(),
            permission: peersus_api::permission::Permission::new("host", "notify.show").unwrap(),
            peer: None,
        });
        list.unavailable_recipient(&PeerId("p".into()), "svc", 1);
        assert_eq!(list.snapshot().len(), 5);
        assert_eq!(list.kept().len(), 3);

        let before = *list.subscribe().borrow();
        list.clear();
        assert!(list.kept().is_empty());
        let left: Vec<u64> = list.snapshot().iter().map(|posted| posted.id).collect();
        assert_eq!(
            left.len(),
            4,
            "the card of a kept one went, and nothing else"
        );
        assert!(!left.contains(&showing.id));
        assert!(left.contains(&staying.id) && left.contains(&asked.id));
        assert_eq!(*list.subscribe().borrow(), before + 1, "told once");
        // Nobody was told: the card taken down was not answered, and the question still waits for its answer.
        assert!(matches!(
            showing.answer.try_recv(),
            Err(oneshot::error::TryRecvError::Closed)
        ));
        assert!(matches!(
            asked.answer.try_recv(),
            Err(oneshot::error::TryRecvError::Empty)
        ));
        // Clearing what is clear changes nothing and tells nobody.
        list.clear();
        assert_eq!(*list.subscribe().borrow(), before + 1);
    }

    #[tokio::test]
    async fn what_an_extension_said_stays_in_the_list_when_it_stops_though_its_cards_do_not() {
        let list = Arc::new(Notifications::default());
        list.post(plugin("gone"), Notification::saying("The backup is ready"))
            .unwrap();
        list.post(plugin("stays"), Notification::saying("Synced"))
            .unwrap();
        list.revoke(&PluginId::new("gone").unwrap());
        let showing = list.snapshot();
        assert_eq!(showing.len(), 1);
        assert_eq!(showing[0].source, plugin("stays"));
        assert_eq!(kept_of(&list, &plugin("gone")), ["The backup is ready"]);
        assert_eq!(kept_of(&list, &plugin("stays")), ["Synced"]);
    }

    #[tokio::test]
    async fn the_applications_sentence_is_kept_as_said_and_counted_when_it_is_said_again() {
        let list = Arc::new(Notifications::default());
        let changes = list.subscribe();
        list.said("Could not open the selected file");
        assert!(changes.has_changed().unwrap(), "subscribers are told");
        list.said("[sync] The extension stopped");
        list.said("Could not open the selected file");
        // One entry for the sentence said twice, now at the end, under the newest number; there is no card for it.
        let entries = list.kept();
        assert_eq!(entries.len(), 2);
        assert!(
            entries
                .iter()
                .all(|entry| entry.source == NotificationSource::App)
        );
        assert_eq!(
            (entries[0].text.as_str(), entries[0].count),
            ("[sync] The extension stopped", 1)
        );
        assert_eq!(
            (entries[1].text.as_str(), entries[1].count),
            ("Could not open the selected file", 2)
        );
        assert!(entries[0].id < entries[1].id);
        assert!(list.snapshot().is_empty());
        // The same words from an extension are an entry of their own, not a repeat of the application's.
        list.post(
            plugin("one"),
            Notification::saying("Could not open the selected file"),
        )
        .unwrap();
        assert_eq!(list.kept().len(), 3);
        // Closed by its number like any other.
        assert_eq!(list.answer(entries[0].id, None), Ok(()));
        assert_eq!(list.kept().len(), 2);
    }

    #[tokio::test(start_paused = true)]
    async fn what_is_refused_for_being_too_many_or_too_often_is_never_kept() {
        use serde_json::json;
        let list = Arc::new(Notifications::default());
        let me = PluginId::new("many").unwrap();
        let say = |notification: serde_json::Value| list.clone().show(me.clone(), notification);
        let code = |outcome: Outcome| match outcome {
            Outcome::Error { code, .. } => code,
            other => panic!("answered {other:?}"),
        };
        // Two on show is what an extension may have: a third is busy, and not kept, though it counts toward the rate. One that
        // says it is temporary is shown and answered like the rest, and is not kept either.
        assert_eq!(say(json!({"text": "a"})).await, Outcome::ok(json!({})));
        let temporary = json!({"text": "b", "lifetime": "temporary"});
        assert_eq!(say(temporary).await, Outcome::ok(json!({})));
        assert_eq!(list.snapshot()[1].notification, Notification::passing("b"));
        assert_eq!(code(say(json!({"text": "c"})).await), "busy");
        tokio::time::sleep(PASSES_AFTER + Duration::from_millis(1)).await;
        tokio::task::yield_now().await;
        assert_eq!(say(json!({"text": "d"})).await, Outcome::ok(json!({})));
        assert_eq!(say(json!({"text": "e"})).await, Outcome::ok(json!({})));
        assert_eq!(code(say(json!({"text": "f"})).await), "busy");
        // The seventh request within a minute is refused before it is looked at.
        assert_eq!(code(say(json!({"text": "g"})).await), "rate-limited");
        assert_eq!(kept_of(&list, &plugin("many")), ["a", "d", "e"]);
    }
}
