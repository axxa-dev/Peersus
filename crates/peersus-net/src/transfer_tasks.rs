//! Bounded transfer ownership shared by CLI and graphical hosts.
use crate::{
    announce::Readers,
    file_session::{self, Destination, Incoming, Received},
    history::History,
    transfer::{Keeping, Kept, Offer, Source},
};
use iroh::endpoint::Connection;
use peersus_core::model::{PeerId, ReceivedText, Transfer, TransferItem, TransferState};
use std::{
    collections::{BTreeMap, VecDeque},
    io,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};
use tokio::{
    sync::{Notify, mpsc, oneshot},
    task::{AbortHandle, JoinSet},
};

// Each direction has its own bounded window: full senders must still be able
// to receive each other's offers, or simultaneous selections deadlock.
const LIMIT: usize = 16;
pub(crate) const QUEUED_LIMIT: usize = 500;
/// How many transfers cut off by their connection are held to go on, and for how long. Each holds its file open.
const HELD_LIMIT: usize = 16;
/// How many ids [`TransferTasks::take_cut`] keeps between two askings.
const CUT_LIMIT: usize = 64;
pub(crate) const HELD_FOR: Duration = Duration::from_secs(24 * 60 * 60);

/// A transfer sent from here that its connection cut off: what is needed to offer the same item again.
struct Held {
    record: Transfer,
    source: Source,
    until: tokio::time::Instant,
    /// Stopped for now by this device's person, not by its connection: offered again only when that person asks.
    paused: bool,
    /// The connection it was moving on when it was cut off: it is not offered again by itself on that one.
    on: Option<usize>,
}

struct Queued {
    record: Transfer,
    connection: Connection,
    source: Source,
    since: Instant,
}

struct Pending {
    record: Transfer,
    shown: bool,
    decision: Option<oneshot::Sender<Destination>>,
    progress: Arc<AtomicU64>,
    abort: AbortHandle,
    /// How this device's person pauses it: only for one sent from here whose part the other device could keep.
    pause: Option<Arc<Notify>>,
    /// The connection one sent from here goes on.
    on: Option<usize>,
}

/// How a transfer's task ends: its id, what came of it, and for one sent from here its source, to be held if the way broke.
type Ended = (
    String,
    Result<Option<Received>, file_session::Error>,
    Option<Source>,
);

pub struct TransferTasks {
    pending: BTreeMap<String, Pending>,
    queued: VecDeque<Queued>,
    tasks: JoinSet<Ended>,
    /// Transfers held to go on (see [`Held`]). Empty while parts are not kept.
    held: Vec<Held>,
    /// The parts this device keeps of what it receives; `None` while the preference is off, and then nothing is held either.
    kept: Option<Arc<Kept>>,
    /// See [`Self::take_cut`].
    cut: Vec<String>,
    offers_tx: mpsc::Sender<(String, Offer)>,
    offers_rx: mpsc::Receiver<(String, Offer)>,
    /// The announcement readers of the connections offers go out on: one for each connection, shared by every offer on it.
    readers: Readers,
    /// A deadline that the other device told for an offer made here: the offer's id, and how long that device waits. Read by `next`,
    /// which puts it on the offer's record, so that what is counted down is what is waited for.
    told_tx: mpsc::Sender<(String, Duration)>,
    told_rx: mpsc::Receiver<(String, Duration)>,
    /// How long an offer waits for an answer, from the preferences: set by the host whenever they are applied, and read when
    /// an offer is made, so that a change reaches the next offer at once and no offer already waiting is cut short by it.
    wait: Duration,
}

impl Default for TransferTasks {
    fn default() -> Self {
        let (offers_tx, offers_rx) = mpsc::channel(LIMIT);
        let (told_tx, told_rx) = mpsc::channel(LIMIT);
        Self {
            pending: BTreeMap::new(),
            queued: VecDeque::new(),
            tasks: JoinSet::new(),
            held: Vec::new(),
            kept: None,
            cut: Vec::new(),
            offers_tx,
            offers_rx,
            readers: Readers::default(),
            told_tx,
            told_rx,
            wait: Duration::from_secs(u64::from(peersus_core::config::DEFAULT_OFFER_TIMEOUT)),
        }
    }
}

impl TransferTasks {
    /// The wait for an answer to an offer, for the offers made from now on.
    pub fn set_wait(&mut self, seconds: u32) {
        self.wait = Duration::from_secs(u64::from(seconds));
    }

    /// Whether transfers go on after a break in the connection, and where the parts of received files are recorded. Turning it
    /// off lets go of nothing that is held or kept: what is there finishes or runs out as it would have.
    pub fn set_keeping(&mut self, kept: Option<Arc<Kept>>) {
        self.kept = kept;
    }

    /// Whether transfers go on after a break in the connection.
    pub fn keeping(&self) -> bool {
        self.kept.is_some()
    }

    /// The transfers sent from here that failed since this was last asked only because their connection broke, and are not held:
    /// each had nothing kept at the other device, so sending it anew loses nothing. At most [`CUT_LIMIT`], the oldest let go.
    pub fn take_cut(&mut self) -> Vec<String> {
        std::mem::take(&mut self.cut)
    }

    /// Whether `id` is a transfer this still has to finish: waiting, moving or in line. One that is held is not.
    pub fn going(&self, id: &str) -> bool {
        self.pending.contains_key(id) || self.queued.iter().any(|queued| queued.record.id == id)
    }

    /// Offer again, on `connection`, every transfer to `peer` that a break cut off: the same item under the same record, so
    /// that the other device goes on from the part it kept. Called when a connection to `peer` is admitted, and when a transfer
    /// is cut off while another connection to `peer` is already up. Never on the connection a transfer was cut off on: what
    /// ended it there (a wait that ran out on a connection still open) would end it again, with nobody having asked.
    /// Returns how many.
    pub fn resume_peer(
        &mut self,
        peer: &PeerId,
        connection: &Connection,
        history: &mut History,
        now: u64,
    ) -> io::Result<usize> {
        let mut resumed = 0;
        // One that its person paused waits for that person, not for the device.
        while let Some(index) = self.held.iter().position(|held| {
            !held.paused && &held.record.peer == peer && held.on != Some(connection.stable_id())
        }) {
            self.offer_again(index, connection.clone(), history, now)?;
            resumed += 1;
        }
        Ok(resumed)
    }

    /// Stop for now the transfer `id`, which is moving from here, so that the other device keeps what arrived and
    /// [`Self::resume`] goes on from there. Only while transfers go on after a break, for a file large enough for its part to
    /// be kept, and once some of it has gone; anything else is refused and left moving. The transfer is held when its task ends,
    /// which `next` reads; one that finishes first is simply complete.
    pub fn pause(&mut self, id: &str) -> io::Result<()> {
        let refused =
            || io::Error::new(io::ErrorKind::Unsupported, "This transfer cannot be paused");
        let pending = self.pending.get(id).ok_or_else(missing)?;
        let pause = pending.pause.as_ref().ok_or_else(refused)?;
        if self.kept.is_none()
            || self.held.len() >= HELD_LIMIT
            || pending.progress.load(Ordering::Relaxed) == 0
        {
            return Err(refused());
        }
        pause.notify_one();
        Ok(())
    }

    /// [`Self::resume_peer`] for one transfer, by its id: what a person's "Continue" does.
    pub fn resume(
        &mut self,
        id: &str,
        connection: Connection,
        history: &mut History,
        now: u64,
    ) -> io::Result<()> {
        let index = self
            .held
            .iter()
            .position(|held| held.record.id == id)
            .ok_or_else(missing)?;
        if PeerId(connection.remote_id().to_string()) != self.held[index].record.peer {
            return Err(missing());
        }
        self.offer_again(index, connection, history, now)
    }

    fn offer_again(
        &mut self,
        index: usize,
        connection: Connection,
        history: &mut History,
        now: u64,
    ) -> io::Result<()> {
        let mut record = self.held[index].record.clone();
        record.state = TransferState::Offered;
        record.started_at = now;
        record.expires_at = self
            .has_room()
            .then(|| now.saturating_add(self.wait.as_secs()));
        // Kept held if the record cannot be written: nothing is offered that the history does not show.
        history.record(record.clone())?;
        let Held { source, .. } = self.held.remove(index);
        if self.has_room() {
            self.start_send(record, connection, source);
        } else {
            self.queued.push_back(Queued {
                record,
                connection,
                source,
                since: Instant::now(),
            });
        }
        Ok(())
    }

    /// Call only after the host admits the connection: as a remembered peer, or as one that was admitted to carry files for
    /// this one transfer and is not remembered. `peer_name` is what that device called itself while it crossed, kept as a
    /// label of the history record (a paired device's name is the paired record's, and is not copied here).
    ///
    /// `code` is the generation of the files code the connection was admitted with, and `None` when it was not admitted by one:
    /// it is recorded on the transfer, so that a screen that drew that code can tell which transfers came of it.
    pub fn send(
        &mut self,
        connection: Connection,
        peer_name: Option<String>,
        code: Option<u64>,
        source: Source,
        history: &mut History,
        now: u64,
    ) -> io::Result<String> {
        self.send_as(
            Self::fresh_id(),
            connection,
            peer_name,
            code,
            source,
            history,
            now,
        )
    }

    /// The identifier of a transfer that is not made yet: for one that is promised before its connection is admitted
    /// (see [`Self::send_as`]).
    pub fn fresh_id() -> String {
        hex::encode(rand::random::<[u8; 16]>())
    }

    /// [`Self::send`] with the identifier the transfer was promised under, so that who was told the identifier when
    /// the files were taken finds the transfer by it once the connection is admitted.
    #[allow(clippy::too_many_arguments)]
    pub fn send_as(
        &mut self,
        id: String,
        connection: Connection,
        peer_name: Option<String>,
        code: Option<u64>,
        source: Source,
        history: &mut History,
        now: u64,
    ) -> io::Result<String> {
        if !self.has_room() && self.queued.len() >= QUEUED_LIMIT {
            return Err(io::Error::other("The transfer queue is full"));
        }
        let record = Transfer {
            id: id.clone(),
            peer: PeerId(connection.remote_id().to_string()),
            peer_name,
            item: TransferItem::of(source.offer.kind),
            name: source.offer.name.clone(),
            folders: source.offer.folders().to_vec(),
            bytes: source.offer.bytes,
            completed_bytes: 0,
            incoming: false,
            state: TransferState::Offered,
            started_at: now,
            code,
            // A queued file has not been offered yet: its answer deadline starts only when a stream becomes available.
            expires_at: self
                .has_room()
                .then(|| now.saturating_add(self.wait.as_secs())),
            saved_as: None,
            placed_at: None,
        };
        history.record(record.clone())?;
        if self.has_room() {
            self.start_send(record, connection, source);
        } else {
            self.queued.push_back(Queued {
                record,
                connection,
                source,
                since: Instant::now(),
            });
        }
        Ok(id)
    }

    fn start_send(&mut self, record: Transfer, connection: Connection, mut source: Source) {
        let id = record.id.clone();
        // What a transfer offered again had done stays its count until it moves: one cut off a second time before a byte
        // more went is still one that had gone some way, and is held again.
        let progress = Arc::new(AtomicU64::new(record.completed_bytes));
        let counter = Arc::clone(&progress);
        let wait = self.wait;
        let task_id = id.clone();
        let announcements = self.readers.of(&connection);
        let told = self.told_tx.clone();
        let pause = source.resumable().then(|| Arc::new(Notify::new()));
        let paused = pause.clone();
        let on = Some(connection.stable_id());
        let abort = self.tasks.spawn(async move {
            let told_id = task_id.clone();
            let result = file_session::send(
                &connection,
                &mut source,
                wait,
                Some(&announcements),
                // Best effort: if the channel is full the deadline is not put on the record, and what is shown stays the sender's own wait.
                move |theirs| {
                    let _ = told.try_send((told_id.clone(), theirs));
                },
                |value| counter.store(value, Ordering::Relaxed),
                async {
                    match &paused {
                        Some(paused) => paused.notified().await,
                        None => std::future::pending().await,
                    }
                },
            )
            .await;
            (task_id, result.map(|()| None), Some(source))
        });
        self.pending.insert(
            id.clone(),
            Pending {
                record,
                shown: true,
                decision: None,
                progress,
                abort,
                pause,
                on,
            },
        );
    }

    /// Stream metadata is untrusted; local IDs prevent cross-peer history collisions.
    pub fn receive(
        &mut self,
        peer: PeerId,
        peer_name: Option<String>,
        incoming: Incoming,
        connection: Connection,
        now: u64,
    ) -> io::Result<String> {
        self.capacity()?;
        let id = hex::encode(rand::random::<[u8; 16]>());
        let record = Transfer {
            id: id.clone(),
            peer,
            peer_name,
            item: TransferItem::of(incoming.offer.kind),
            name: String::new(),
            folders: Vec::new(),
            bytes: 0,
            completed_bytes: 0,
            incoming: true,
            state: TransferState::Offered,
            started_at: now,
            code: None,
            // The wait begins here, with the offer: the same instant `receive_offered` starts its own clock from.
            expires_at: Some(now.saturating_add(self.wait.as_secs())),
            saved_as: None,
            placed_at: None,
        };
        let (decision, selected) = oneshot::channel();
        let progress = Arc::new(AtomicU64::new(0));
        let counter = Arc::clone(&progress);
        let task_id = id.clone();
        let offers = self.offers_tx.clone();
        let wait = self.wait;
        let keeping = self.kept.clone().map(|kept| Keeping {
            kept,
            peer: record.peer.clone(),
        });
        let abort = self.tasks.spawn(async move {
            let (prompt, shown) = oneshot::channel();
            let (result, ()) = tokio::join!(
                file_session::receive_offered(
                    incoming,
                    prompt,
                    selected,
                    wait,
                    Some(connection),
                    keeping,
                    |value| counter.store(value, Ordering::Relaxed)
                ),
                async {
                    if let Ok(offer) = shown.await {
                        let _ = offers.send((task_id.clone(), offer)).await;
                    }
                }
            );
            (task_id, result.map(Some), None)
        });
        self.pending.insert(
            id.clone(),
            Pending {
                record,
                shown: false,
                decision: Some(decision),
                progress,
                abort,
                pause: None,
                on: None,
            },
        );
        Ok(id)
    }

    pub fn accept(
        &mut self,
        id: &str,
        destination: Destination,
        history: &mut History,
    ) -> io::Result<()> {
        let pending = self.pending.get_mut(id).ok_or_else(missing)?;
        if !pending.shown || pending.decision.is_none() || pending.abort.is_finished() {
            return Err(missing());
        }
        if pending.record.item != TransferItem::of(destination.kind()) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "Transfer kind does not match the destination",
            ));
        }
        let mut record = pending.record.clone();
        record.state = TransferState::Running;
        record.expires_at = None;
        history.record(record.clone())?;
        pending.record = record;
        pending
            .decision
            .take()
            .ok_or_else(missing)?
            .send(destination)
            .map_err(|_| missing())
    }

    /// Cancellation is best effort near completion; never deletes a published file.
    pub fn cancel(&mut self, id: &str, history: &mut History) -> io::Result<()> {
        if let Some(index) = self.queued.iter().position(|queued| queued.record.id == id) {
            let mut record = self.queued[index].record.clone();
            record.state = TransferState::Cancelled;
            history.record(record)?;
            self.queued.remove(index);
            return Ok(());
        }
        if let Some(index) = self.held.iter().position(|held| held.record.id == id) {
            let mut record = self.held[index].record.clone();
            record.state = TransferState::Cancelled;
            history.record(record)?;
            self.held.remove(index);
            return Ok(());
        }
        let pending = self.pending.get(id).ok_or_else(missing)?;
        if pending.abort.is_finished() {
            return Err(missing());
        }
        let mut record = pending.record.clone();
        record.state = TransferState::Cancelled;
        record.expires_at = None;
        record.completed_bytes = pending.progress.load(Ordering::Relaxed);
        if pending.shown {
            history.record(record)?;
        }
        if let Some(pending) = self.pending.remove(id) {
            pending.abort.abort();
        }
        Ok(())
    }

    /// Stop every transfer still going with `peer` (waiting or moving), by the same path as one person's Cancel: each is recorded as
    /// cancelled, its task is aborted and removed, so that nothing of it is written after this. What `peer`'s device being forgotten
    /// needs, so that a task closing later cannot bring back a record that was forgotten. Returns how many were stopped.
    ///
    /// A history that cannot be written is an error and is NOT skipped: a transfer that could not be recorded as cancelled is still
    /// registered, and the caller must not go on to forget the device's records as if nothing of it were left to write.
    pub fn cancel_peer(&mut self, peer: &PeerId, history: &mut History) -> io::Result<usize> {
        let ids: Vec<String> = self
            .pending
            .iter()
            .filter(|(_, pending)| &pending.record.peer == peer)
            .map(|(id, _)| id.clone())
            .chain(
                self.queued
                    .iter()
                    .filter(|queued| &queued.record.peer == peer)
                    .map(|queued| queued.record.id.clone()),
            )
            .chain(
                self.held
                    .iter()
                    .filter(|held| &held.record.peer == peer)
                    .map(|held| held.record.id.clone()),
            )
            .collect();
        let mut stopped = 0;
        for id in ids {
            match self.cancel(&id, history) {
                Ok(()) => stopped += 1,
                // One that already finished has a result still waiting to be read by `next`, which would write its last state
                // here and bring the device's history back. Its entry is removed: with no entry, that result is ignored.
                Err(error) if error.kind() == io::ErrorKind::NotFound => {
                    self.pending.remove(&id);
                }
                Err(error) => return Err(error),
            }
        }
        Ok(stopped)
    }

    /// Whether any transfer is in a state `wanted` names, by the same rule as [`Self::snapshot`] and with nothing copied: this is
    /// asked every second for as long as the application runs, and the history may be long.
    pub fn any(&self, history: &History, wanted: impl Fn(&TransferState) -> bool) -> bool {
        history.entries().iter().any(|record| {
            let moving = self
                .pending
                .get(&record.id)
                .is_some_and(|pending| pending.progress.load(Ordering::Relaxed) > 0);
            wanted(if moving {
                &TransferState::Running
            } else {
                &record.state
            })
        })
    }

    /// Merge volatile counters without writing history for every data chunk.
    pub fn snapshot(&self, history: &History) -> Vec<Transfer> {
        history
            .entries()
            .iter()
            .map(|record| {
                let mut record = record.clone();
                if let Some(pending) = self.pending.get(&record.id) {
                    record.completed_bytes = pending.progress.load(Ordering::Relaxed);
                    if record.completed_bytes > 0 {
                        record.state = TransferState::Running;
                        // Bytes are moving: the other device answered, and nothing is waited for any more.
                        record.expires_at = None;
                    }
                }
                record
            })
            .collect()
    }

    pub async fn next(&mut self, history: &mut History) -> io::Result<Transfer> {
        loop {
            if let Some(started) = self.start_queued(history)? {
                return Ok(started);
            }
            let run_out = self.held.iter().map(|held| held.until).min();
            tokio::select! {
                biased;
                // A transfer held to go on whose device did not come back in time: over, and its file let go of.
                () = async { match run_out { Some(at) => tokio::time::sleep_until(at).await, None => std::future::pending().await } } => {
                    let now = tokio::time::Instant::now();
                    let Some(index) = self.held.iter().position(|held| held.until <= now) else { continue };
                    let mut record = self.held[index].record.clone();
                    record.state = TransferState::Failed { reason: crate::transfer::Error::Interrupted.to_string() };
                    history.record(record.clone())?;
                    self.held.remove(index);
                    return Ok(record);
                }
                Some((id, offer)) = self.offers_rx.recv() => {
                    let Some(pending) = self.pending.get_mut(&id) else { continue };
                    pending.record.folders = offer.folders().to_vec();
                    pending.record.name = offer.name;
                    pending.record.bytes = offer.bytes;
                    if let Err(error) = history.record(pending.record.clone()) {
                        pending.abort.abort();
                        self.pending.remove(&id);
                        return Err(error);
                    }
                    pending.shown = true;
                    return Ok(pending.record.clone());
                }
                Some((id, theirs)) = self.told_rx.recv() => {
                    let Some(pending) = self.pending.get_mut(&id) else { continue };
                    // Only an offer made here that is still waiting for its answer takes it: one that is moving or over has no deadline.
                    if !put_told_deadline(&mut pending.record, theirs) { continue }
                    if let Err(error) = history.record(pending.record.clone()) {
                        pending.abort.abort();
                        self.pending.remove(&id);
                        return Err(error);
                    }
                    return Ok(pending.record.clone());
                }
                Some(result) = self.tasks.join_next(), if !self.tasks.is_empty() => {
                    let (id, result, source) = match result {
                        Ok(result) => result,
                        Err(error) => {
                            let id = self.pending.iter().find(|(_, pending)| pending.abort.id() == error.id()).map(|(id, _)| id.clone());
                            let Some(id) = id else { continue };
                            (id, Err(file_session::Error::Connection), None)
                        }
                    };
                    let Some(mut pending) = self.pending.remove(&id) else { continue };
                    if !pending.shown {
                        if matches!(result, Err(file_session::Error::Transfer(crate::transfer::Error::InvalidOffer))) {
                            continue;
                        }
                        return Err(io::Error::other("Invalid or interrupted incoming offer"));
                    }
                    pending.record.completed_bytes = pending.progress.load(Ordering::Relaxed);
                    pending.record.expires_at = None;
                    let mut confirm = None;
                    pending.record.state = match result {
                        Ok(received) => {
                            match received {
                                Some(Received::File(path)) => pending.record.saved_as = Some(path),
                                Some(Received::Text(text, reply)) => {
                                    confirm = Some(reply);
                                    pending.record.item = TransferItem::Text {
                                        received: Some(ReceivedText { text, dismissed: false }),
                                    };
                                }
                                None => {}
                            }
                            TransferState::Complete
                        }
                        Err(file_session::Error::Refused) => TransferState::Cancelled,
                        // Accepted, moving, and cut off by the connection: held, with its file, to go on when the device is back.
                        // Or paused by this device's person: held the same way, and that was asked for, so it is held
                        // whatever the preference and the count have become since.
                        Err(error) => match source.filter(|source| {
                            pending.record.completed_bytes > 0
                                && source.resumable()
                                && (paused(&error)
                                    || (self.kept.is_some()
                                        && self.held.len() < HELD_LIMIT
                                        && cut_off(&error)))
                        }) {
                            Some(source) => {
                                let paused = paused(&error);
                                self.held.push(Held {
                                    record: pending.record.clone(),
                                    source,
                                    until: tokio::time::Instant::now() + HELD_FOR,
                                    paused,
                                    on: pending.on,
                                });
                                if paused { TransferState::Paused } else { TransferState::Interrupted }
                            }
                            None => {
                                // Sent from here, never held, and ended only because the way broke: whoever produced it may send it anew.
                                if self.kept.is_some() && !pending.record.incoming && cut_off(&error) {
                                    if self.cut.len() == CUT_LIMIT {
                                        self.cut.remove(0);
                                    }
                                    self.cut.push(pending.record.id.clone());
                                }
                                TransferState::Failed { reason: failure_reason(&error) }
                            }
                        },
                    };
                    if let Some(held) = self.held.last_mut().filter(|held| held.record.id == pending.record.id) {
                        held.record.state = pending.record.state.clone();
                    }
                    let recorded = history.record(pending.record.clone());
                    if let Some(confirm) = confirm {
                        // Schedule the bounded reply without awaiting it here: the event pump
                        // can be cancelled after a command arrives.
                        tokio::spawn(confirm.finish(recorded.is_ok()));
                    }
                    recorded?;
                    return Ok(pending.record);
                }
            }
        }
    }

    /// Whether a lazy producer can start a file now, without overtaking already selected files.
    pub fn has_room(&self) -> bool {
        self.active_in_direction(false) < LIMIT && self.queued.is_empty()
    }

    /// Capacity for an atomic producer batch without consuming any of its sources.
    pub(crate) fn can_queue(&self, count: usize) -> bool {
        let active = self.active_in_direction(false);
        let immediately = if self.queued.is_empty() {
            LIMIT.saturating_sub(active)
        } else {
            0
        };
        count <= QUEUED_LIMIT.saturating_sub(self.queued.len()) + immediately
    }

    pub(crate) fn can_receive(&self) -> bool {
        self.active_in_direction(true) < LIMIT
    }

    fn active_in_direction(&self, incoming: bool) -> usize {
        self.pending
            .values()
            .filter(|pending| pending.record.incoming == incoming)
            .count()
    }

    fn capacity(&self) -> io::Result<()> {
        if self.can_receive() {
            Ok(())
        } else {
            Err(io::Error::other("Too many active transfers"))
        }
    }

    fn start_queued(&mut self, history: &mut History) -> io::Result<Option<Transfer>> {
        let mut started = None;
        while self.active_in_direction(false) < LIMIT {
            let Some(queued) = self.queued.front() else {
                break;
            };
            let mut record = queued.record.clone();
            record.started_at = record
                .started_at
                .saturating_add(queued.since.elapsed().as_secs());
            record.expires_at = Some(record.started_at.saturating_add(self.wait.as_secs()));
            // Retain the source and its place in the queue if persistence fails.
            history.record(record.clone())?;
            let queued = self
                .queued
                .pop_front()
                .expect("front was retained while recording");
            started = Some(record.clone());
            self.start_send(record, queued.connection, queued.source);
        }
        Ok(started)
    }
}

impl Drop for TransferTasks {
    fn drop(&mut self) {
        self.tasks.abort_all();
    }
}

/// Preserve actionable failure categories, never provider messages that may contain private paths.
fn failure_reason(error: &file_session::Error) -> String {
    if let file_session::Error::Transfer(crate::transfer::Error::Io(error)) = error {
        return match error.raw_os_error() {
            Some(code) => format!("Could not read or write the selected file (OS error {code})"),
            None => format!(
                "Could not read or write the selected file ({:?})",
                error.kind()
            ),
        };
    }
    error.to_string()
}

/// Whether a transfer ended because the way to the other device broke, and for no other reason: only then is it gone on with.
fn cut_off(error: &file_session::Error) -> bool {
    matches!(
        error,
        file_session::Error::Connection
            | file_session::Error::Transport(
                crate::transport::Error::Network | crate::transport::Error::Timeout
            )
            | file_session::Error::Transfer(
                crate::transfer::Error::Interrupted
                    | crate::transfer::Error::Control(
                        crate::transport::Error::Network | crate::transport::Error::Timeout
                    )
            )
    )
}

/// Whether a transfer sent from here ended because this device's person paused it.
fn paused(error: &file_session::Error) -> bool {
    matches!(
        error,
        file_session::Error::Transfer(crate::transfer::Error::Paused)
    )
}

fn missing() -> io::Error {
    io::Error::new(
        io::ErrorKind::NotFound,
        "Transfer is no longer awaiting this action",
    )
}

/// Put the deadline the other device told on the record of an offer made here, if that offer is still waiting for its answer: the
/// moment it was made plus how long that device waits. Anything else (an offer that came in, one already moving or over) takes
/// nothing. Returns whether the record changed.
fn put_told_deadline(record: &mut Transfer, theirs: Duration) -> bool {
    if record.incoming || record.state != TransferState::Offered || record.expires_at.is_none() {
        return false;
    }
    let deadline = record.started_at.saturating_add(theirs.as_secs());
    if record.expires_at == Some(deadline) {
        return false;
    }
    record.expires_at = Some(deadline);
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn failure_diagnostics_preserve_categories_without_leaking_provider_paths() {
        let private = io::Error::new(
            io::ErrorKind::PermissionDenied,
            "/private/provider/document",
        );
        let reason = failure_reason(&file_session::Error::Transfer(crate::transfer::Error::Io(
            private,
        )));
        assert!(reason.contains("PermissionDenied"));
        assert!(!reason.contains("/private"));
        let numeric = failure_reason(&file_session::Error::Transfer(crate::transfer::Error::Io(
            io::Error::from_raw_os_error(13),
        )));
        assert!(numeric.contains("OS error 13"));
        assert!(
            failure_reason(&file_session::Error::Transfer(
                crate::transfer::Error::Integrity
            ))
            .contains("checksum")
        );
        assert!(
            failure_reason(&file_session::Error::Transport(
                crate::transport::Error::Timeout
            ))
            .contains("timed out")
        );
    }

    fn record(id: &str, peer: &str, state: TransferState) -> Transfer {
        Transfer {
            id: id.into(),
            peer: PeerId(peer.into()),
            peer_name: None,
            item: TransferItem::File,
            name: format!("{id}.bin"),
            folders: Vec::new(),
            bytes: 10,
            completed_bytes: 0,
            incoming: false,
            state,
            started_at: 1,
            code: None,
            expires_at: None,
            saved_as: None,
            placed_at: None,
        }
    }

    /// A transfer that is registered with a task: one that is still waiting, or one whose task has finished and whose result nobody
    /// has read yet (what `next` finds queued in the `JoinSet`).
    fn register(tasks: &mut TransferTasks, id: &str, peer: &str, finished: bool) {
        let task_id = id.to_owned();
        let abort = if finished {
            tasks.tasks.spawn(async move { (task_id, Ok(None), None) })
        } else {
            tasks.tasks.spawn(async move {
                std::future::pending::<()>().await;
                (task_id, Ok(None), None)
            })
        };
        tasks.pending.insert(
            id.to_owned(),
            Pending {
                record: record(id, peer, TransferState::Offered),
                shown: true,
                decision: None,
                progress: Arc::new(AtomicU64::new(0)),
                abort,
                pause: None,
                on: None,
            },
        );
    }

    /// A transfer cut off by its connection and held with its file, as `next` leaves one.
    async fn hold(
        tasks: &mut TransferTasks,
        history: &mut History,
        directory: &std::path::Path,
        id: &str,
        peer: &str,
        until: tokio::time::Instant,
    ) {
        let path = directory.join(format!("{id}.bin"));
        std::fs::write(&path, b"held").unwrap();
        let source = Source::open(&path).await.unwrap();
        let record = record(id, peer, TransferState::Interrupted);
        history.record(record.clone()).unwrap();
        tasks.held.push(Held {
            record,
            source,
            until,
            paused: false,
            on: None,
        });
    }

    fn state_of(history: &History, id: &str) -> TransferState {
        history
            .entries()
            .iter()
            .find(|item| item.id == id)
            .map(|item| item.state.clone())
            .unwrap()
    }

    #[tokio::test]
    async fn a_held_transfer_is_stopped_by_cancel_and_by_stopping_its_device_and_another_devices_stays_held()
     {
        let directory = tempfile::tempdir().unwrap();
        let mut history = History::open(directory.path().join("history.json")).unwrap();
        let mut tasks = TransferTasks::default();
        let later = tokio::time::Instant::now() + HELD_FOR;
        for (id, peer) in [("one-a", "a"), ("two-a", "a"), ("one-b", "b")] {
            hold(&mut tasks, &mut history, directory.path(), id, peer, later).await;
        }

        tasks.cancel("one-a", &mut history).unwrap();
        assert_eq!(state_of(&history, "one-a"), TransferState::Cancelled);
        assert_eq!(
            tasks.cancel("one-a", &mut history).unwrap_err().kind(),
            io::ErrorKind::NotFound,
            "a held transfer could be cancelled twice"
        );

        assert_eq!(
            tasks
                .cancel_peer(&PeerId("a".into()), &mut history)
                .unwrap(),
            1
        );
        assert_eq!(state_of(&history, "two-a"), TransferState::Cancelled);
        assert_eq!(state_of(&history, "one-b"), TransferState::Interrupted);
        let held: Vec<_> = tasks
            .held
            .iter()
            .map(|held| held.record.id.as_str())
            .collect();
        assert_eq!(held, ["one-b"]);
    }

    #[tokio::test]
    async fn a_held_transfer_whose_device_never_returns_ends_as_failed_and_one_with_time_left_stays()
     {
        let directory = tempfile::tempdir().unwrap();
        let mut history = History::open(directory.path().join("history.json")).unwrap();
        let mut tasks = TransferTasks::default();
        let now = tokio::time::Instant::now();
        hold(&mut tasks, &mut history, directory.path(), "late", "a", now).await;
        hold(
            &mut tasks,
            &mut history,
            directory.path(),
            "fresh",
            "a",
            now + HELD_FOR,
        )
        .await;

        let ended = tokio::time::timeout(Duration::from_secs(5), tasks.next(&mut history))
            .await
            .expect("the held transfer that ran out was never ended")
            .unwrap();
        assert_eq!(ended.id, "late");
        assert!(matches!(ended.state, TransferState::Failed { .. }));
        assert!(matches!(
            state_of(&history, "late"),
            TransferState::Failed { .. }
        ));
        assert_eq!(state_of(&history, "fresh"), TransferState::Interrupted);
        assert_eq!(tasks.held.len(), 1);
        // Nothing else runs out: no further change is made of the one that still has time.
        assert!(
            tokio::time::timeout(Duration::from_millis(200), tasks.next(&mut history))
                .await
                .is_err()
        );
    }

    /// A transfer sent from here whose task ends now with a broken connection, having done `done` bytes of a file large enough
    /// to go on with: what `next` reads when the way breaks.
    async fn cut(
        tasks: &mut TransferTasks,
        history: &mut History,
        directory: &std::path::Path,
        id: &str,
        done: u64,
    ) {
        ended(
            tasks,
            history,
            directory,
            id,
            done,
            file_session::Error::Connection,
        )
        .await;
    }

    /// [`cut`], ending with `error`.
    async fn ended(
        tasks: &mut TransferTasks,
        history: &mut History,
        directory: &std::path::Path,
        id: &str,
        done: u64,
        error: file_session::Error,
    ) {
        let path = directory.join(format!("{id}.bin"));
        let file = std::fs::File::create(&path).unwrap();
        file.set_len(crate::transfer::RESUME_MIN).unwrap();
        drop(file);
        let source = Source::open(&path).await.unwrap();
        assert!(source.resumable());
        let task_id = id.to_owned();
        let abort = tasks
            .tasks
            .spawn(async move { (task_id, Err(error), Some(source)) });
        let mut record = record(id, "a", TransferState::Running);
        record.bytes = crate::transfer::RESUME_MIN;
        history.record(record.clone()).unwrap();
        tasks.pending.insert(
            id.to_owned(),
            Pending {
                record,
                shown: true,
                decision: None,
                progress: Arc::new(AtomicU64::new(done)),
                abort,
                pause: None,
                on: None,
            },
        );
    }

    #[tokio::test]
    async fn a_transfer_its_person_paused_is_held_as_paused_and_one_with_no_way_to_be_told_is_refused()
     {
        let directory = tempfile::tempdir().unwrap();
        let mut history = History::open(directory.path().join("history.json")).unwrap();
        let mut tasks = TransferTasks::default();
        let paused = || file_session::Error::Transfer(crate::transfer::Error::Paused);

        // Nothing here can be paused: none is known, and one whose part could not be kept has no way to be told.
        assert_eq!(
            tasks.pause("none").unwrap_err().kind(),
            io::ErrorKind::NotFound
        );
        cut(&mut tasks, &mut history, directory.path(), "untold", 5).await;
        assert_eq!(
            tasks.pause("untold").unwrap_err().kind(),
            io::ErrorKind::Unsupported
        );
        tasks.next(&mut history).await.unwrap();

        // Its task ends as paused: held with what it had done, as paused, and it is the person's to go on with or to stop.
        ended(
            &mut tasks,
            &mut history,
            directory.path(),
            "film",
            7,
            paused(),
        )
        .await;
        let record = tasks.next(&mut history).await.unwrap();
        assert_eq!(record.state, TransferState::Paused);
        assert_eq!(record.completed_bytes, 7);
        assert_eq!(state_of(&history, "film"), TransferState::Paused);
        assert!(tasks.held.len() == 1 && tasks.held[0].paused);
        assert!(tasks.take_cut().is_empty());
        tasks.cancel("film", &mut history).unwrap();
        assert_eq!(state_of(&history, "film"), TransferState::Cancelled);
        assert!(tasks.held.is_empty());
    }

    #[tokio::test]
    async fn a_moving_transfer_whose_connection_breaks_is_held_only_while_going_on_is_on_and_only_if_it_had_gone_some_way()
     {
        let directory = tempfile::tempdir().unwrap();
        let mut history = History::open(directory.path().join("history.json")).unwrap();
        let mut tasks = TransferTasks::default();
        let kept =
            Kept::new(crate::parts::Parts::open(directory.path().join("parts.json")).unwrap());

        // Off: it fails, nothing is held, and nobody is told to send it anew.
        cut(&mut tasks, &mut history, directory.path(), "off", 5).await;
        let ended = tasks.next(&mut history).await.unwrap();
        assert!(matches!(ended.state, TransferState::Failed { .. }));
        assert!(tasks.held.is_empty() && tasks.take_cut().is_empty());

        tasks.set_keeping(Some(kept));
        // On, and some of it had gone: held, to go on. Its count is what it had done, which is what it starts from when it is
        // offered again, so that a second break before another byte holds it again.
        cut(&mut tasks, &mut history, directory.path(), "moved", 5).await;
        let ended = tasks.next(&mut history).await.unwrap();
        assert_eq!(ended.state, TransferState::Interrupted);
        assert_eq!(ended.completed_bytes, 5);
        assert_eq!(tasks.held.len(), 1);
        assert_eq!(tasks.held[0].record.completed_bytes, 5);
        assert!(tasks.take_cut().is_empty());

        // On, and nothing of it had gone: the other device keeps nothing of it, so it fails and may be sent anew.
        cut(&mut tasks, &mut history, directory.path(), "still", 0).await;
        let ended = tasks.next(&mut history).await.unwrap();
        assert!(matches!(ended.state, TransferState::Failed { .. }));
        assert_eq!(tasks.held.len(), 1);
        assert_eq!(tasks.take_cut(), ["still"]);

        // A held transfer can still be let go of by the person.
        tasks.cancel("moved", &mut history).unwrap();
        assert_eq!(state_of(&history, "moved"), TransferState::Cancelled);
    }

    #[tokio::test]
    async fn a_held_transfer_reopens_as_failed_since_its_file_is_no_longer_held() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("history.json");
        let mut history = History::open(&path).unwrap();
        let mut tasks = TransferTasks::default();
        let later = tokio::time::Instant::now() + HELD_FOR;
        hold(
            &mut tasks,
            &mut history,
            directory.path(),
            "held",
            "a",
            later,
        )
        .await;
        drop(tasks);
        let reopened = History::open(&path).unwrap();
        assert!(matches!(
            state_of(&reopened, "held"),
            TransferState::Failed { .. }
        ));
    }

    #[tokio::test]
    async fn stopping_a_device_removes_its_transfers_even_one_whose_task_finished_unread_and_leaves_another_device_alone()
     {
        let directory = tempfile::tempdir().unwrap();
        let mut history = History::open(directory.path().join("history.json")).unwrap();
        let mut tasks = TransferTasks::default();
        register(&mut tasks, "waiting-a", "a", false);
        register(&mut tasks, "finished-a", "a", true);
        register(&mut tasks, "waiting-b", "b", false);
        for id in ["waiting-a", "finished-a", "waiting-b"] {
            history
                .record(record(
                    id,
                    if id.ends_with('b') { "b" } else { "a" },
                    TransferState::Offered,
                ))
                .unwrap();
        }
        // Let the finished task actually finish, with its result left unread in the set.
        tokio::task::yield_now().await;
        tokio::task::yield_now().await;

        tasks
            .cancel_peer(&PeerId("a".into()), &mut history)
            .unwrap();

        assert!(
            !tasks.pending.contains_key("waiting-a"),
            "a waiting transfer of the device was left registered"
        );
        assert!(
            !tasks.pending.contains_key("finished-a"),
            "a finished task of the device was left registered, to be written later"
        );
        assert!(
            tasks.pending.contains_key("waiting-b"),
            "another device's transfer was stopped"
        );
        // The queued result of the finished task finds no entry: it is read and ignored, and writes nothing to the history.
        let before: Vec<_> = history
            .entries()
            .iter()
            .map(|item| (item.id.clone(), item.state.clone()))
            .collect();
        let read = tokio::time::timeout(Duration::from_millis(200), tasks.next(&mut history)).await;
        assert!(
            read.is_err(),
            "a result of the stopped device was turned into a change"
        );
        let after: Vec<_> = history
            .entries()
            .iter()
            .map(|item| (item.id.clone(), item.state.clone()))
            .collect();
        assert_eq!(
            before, after,
            "the history changed when the finished task's result was read"
        );
        // The device's rows go too, all of them: none is left with no task to end it, to open as failed at the next start and be
        // noted again. The other device's row stays, here and after the history is opened again from its file.
        history.forget_peer(&PeerId("a".into())).unwrap();
        let rows = |history: &History| {
            history
                .entries()
                .iter()
                .map(|item| item.peer.0.clone())
                .collect::<Vec<_>>()
        };
        assert_eq!(
            rows(&history),
            ["b"],
            "a row of the forgotten device was left in the list"
        );
        let reopened = History::open(directory.path().join("history.json")).unwrap();
        assert_eq!(
            rows(&reopened),
            ["b"],
            "a row of the forgotten device came back when the history was opened again"
        );
    }
}
