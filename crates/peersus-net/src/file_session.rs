//! One authenticated connection stream per explicitly accepted transfer item.
use crate::{
    announce::{self, Announcements},
    streams,
    transfer::{self, Offer, Source},
    transport,
};
use iroh::endpoint::{Connection, RecvStream, SendStream};
use peersus_core::model::{TransferKind, TransferText};
use serde::{Deserialize, Serialize};
use std::{
    path::PathBuf,
    sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed},
    time::Duration,
};
use tokio::sync::{oneshot, watch};

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
enum Reply {
    Accepted,
    /// Accepted, and the first `from` bytes of this very offer are held from a connection that broke: their digest follows on this
    /// stream, and the sender says whether to go on from there (see [`Source::send`]).
    Resume {
        from: u64,
    },
    Refused,
    Complete,
}

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("Transfer was refused or cancelled")]
    Refused,
    #[error("Transfer connection failed")]
    Connection,
    #[error(transparent)]
    Transport(#[from] transport::Error),
    #[error(transparent)]
    Transfer(#[from] transfer::Error),
}

/// Success means the receiver confirmed verified content.
/// `wait` is how long the other device may take to answer the offer: the same value, from the preferences, that the
/// receiving side waits for its person with, so that no time is chosen in here.
///
/// `announcements`, when there is one for this connection, is how the other device's own deadline is heard: a device that tells
/// how long it waits for its person (see [`announce`]) is waited for exactly that long, and `told` is called with it, so that what
/// is counted down is what is enforced. A device that tells nothing, as every older one, is waited for `wait`, which is what this
/// always was; nothing here depends on the announcement arriving.
pub async fn send(
    connection: &Connection,
    source: &mut Source,
    wait: Duration,
    announcements: Option<&Announcements>,
    mut told: impl FnMut(Duration),
    progress: impl FnMut(u64),
    pause: impl Future<Output = ()>,
) -> Result<(), Error> {
    let (mut tx, mut rx) = connection.open_bi().await.map_err(|_| Error::Connection)?;
    streams::send(
        &mut tx,
        &streams::Request::Transfer {
            offer: source.offer.clone(),
        },
    )
    .await?;
    let offered = tokio::time::Instant::now();
    let mut announced = announcements.map(|announcements| announcements.ask(&source.offer.id));
    // Watched from before the answer, so that the first count the other device tells is not told to nobody.
    let mut taken = announcements.map(|announcements| announcements.taken(&source.offer.id));
    // Whatever was kept for this offer is let go of however the wait ends: answered, refused, timed out, or an error on the way out.
    let _let_go =
        announcements.map(|announcements| announce::LetGo::new(announcements, &source.offer.id));
    let mut deadline = offered + wait;
    // The answer is read by ONE future for the whole wait: a frame that is half read when an announcement is heard must not be
    // started again from its first byte, and a read that is dropped mid-frame cannot be resumed. It lives in a block of its own, so
    // that the stream it borrows is free again for what is read after the answer.
    let reply = {
        let answer = transport::receive_with_timeout::<Reply>(
            &mut rx,
            Duration::from_secs(u64::from(peersus_core::config::MAX_OFFER_TIMEOUT)),
        );
        tokio::pin!(answer);
        loop {
            tokio::select! {
                // The answer, or the end of the wait: whichever the deadline in force allows.
                // An answer that never came by the end of the wait is a refusal: nobody accepted. So is the other device ending the
                // stream with no word while the connection stands: that is what a device does whose person presses Cancel on the
                // offer (every build so far), and it was recorded here as a failure of the network. Only a break in the connection
                // is a failure.
                reply = &mut answer => break reply.map_err(|error| match error {
                    transport::Error::Timeout | transport::Error::Closed => Error::Refused,
                    other => Error::Transport(other),
                })?,
                () = tokio::time::sleep_until(deadline) => return Err(Error::Refused),
                // The other device told its own deadline: from then on it is the one waited for, counted from the offer.
                Some(Ok(theirs)) = async { match announced.as_mut() { Some(rx) => Some(rx.await), None => std::future::pending().await } } => {
                    announced = None;
                    deadline = offered + theirs;
                    told(theirs);
                }
            }
        }
    };
    let from = match reply {
        Reply::Accepted => None,
        Reply::Resume { from } => Some(from),
        _ => return Err(Error::Refused),
    };
    // Paused by this device's person while the bytes move (`pause` is not looked at before or after): the other device is
    // told so, and keeps what arrived. The send lives in a block of its own, so that the stream it borrows is free to say it.
    //
    // WHAT IS SHOWN MEANWHILE. The other device tells how many bytes it has taken ([`announce::Took`]), and once that is heard
    // it is what counts: what this device handed to its transport runs megabytes ahead of it. A device that tells nothing (every
    // older one) is shown by what was handed over, after a moment given to hear from it. Never the whole file: that is counted
    // when the word says it was kept.
    let total = source.offer.bytes;
    // Shared by the sending and by what is heard beside it, which never run at once: both are parts of this one task.
    let progress = std::sync::Mutex::new(progress);
    let show = |bytes: u64| {
        if let Ok(mut progress) = progress.lock() {
            progress(bytes);
        }
    };
    // A device that is not listened to cannot tell anything: what was handed over is shown at once, as it always was.
    let (handed, heard) = (AtomicU64::new(0), AtomicBool::new(false));
    let unheard = AtomicBool::new(taken.is_none());
    // What the other device already held of this offer is with it, and is shown without waiting to hear so.
    let held = from.unwrap_or(0);
    let show_taken = |bytes: u64| {
        heard.store(true, Relaxed);
        show(bytes.min(total.saturating_sub(1)));
    };
    let sent = {
        let sending = source.send(&mut tx, from.map(|from| (from, &mut rx)), |bytes| {
            handed.store(bytes, Relaxed);
            if bytes <= held || (unheard.load(Relaxed) && !heard.load(Relaxed)) {
                show(bytes);
            }
        });
        let moment = tokio::time::sleep(HEAR_WITHIN);
        tokio::pin!(sending, pause, moment);
        loop {
            tokio::select! {
                sent = &mut sending => break Some(sent),
                () = &mut pause => break None,
                () = &mut moment, if !unheard.load(Relaxed) => {
                    unheard.store(true, Relaxed);
                    if !heard.load(Relaxed) {
                        show(handed.load(Relaxed));
                    }
                }
                Some(bytes) = next_taken(&mut taken) => show_taken(bytes),
            }
        }
    };
    match sent {
        Some(sent) => sent?,
        None => {
            Source::pause(&mut tx);
            return Err(Error::Transfer(transfer::Error::Paused));
        }
    }
    // Every byte is with the other device by now, or it stopped taking them (`Source::send` waited for that): what is left
    // is its own work on the file, and that is what this wait is for. Its word is also what counts the last byte: until
    // then the count says what was handed over, which is not yet a file the other device has.
    let word = transport::receive_with_timeout::<Reply>(&mut rx, transfer::kept_wait(total));
    tokio::pin!(word);
    let word = loop {
        tokio::select! {
            word = &mut word => break word,
            Some(bytes) = next_taken(&mut taken) => show_taken(bytes),
        }
    };
    match word {
        Ok(Reply::Complete) => {
            show(total);
            Ok(())
        }
        // It accepted, took the bytes, and then says no, in a word or by ending the stream: it could not keep the file (one of
        // that name in the way, a digest that did not match). Not a refusal of the offer, which was accepted.
        Ok(_) | Err(transport::Error::Closed) => Err(Error::Transfer(transfer::Error::Stopped)),
        Err(error) => Err(error.into()),
    }
}

/// How long a sending device gives the other one to say how many bytes it has taken before it shows what was handed over instead.
const HEAR_WITHIN: Duration = Duration::from_secs(1);

/// The next count the other device tells of what it has taken; never, when it tells none or is not listened to.
async fn next_taken(taken: &mut Option<watch::Receiver<Option<u64>>>) -> Option<u64> {
    let Some(told) = taken else {
        return std::future::pending().await;
    };
    if told.changed().await.is_err() {
        *taken = None;
        return None;
    }
    *told.borrow_and_update()
}

/// Called only for an authenticated, admitted peer. Dropped consent refuses.
pub async fn receive(
    tx: SendStream,
    mut rx: RecvStream,
    prompt: oneshot::Sender<Offer>,
    decision: oneshot::Receiver<Destination>,
    wait: Duration,
    progress: impl FnMut(u64),
) -> Result<Received, Error> {
    let streams::Request::Transfer { offer } = streams::receive(&mut rx).await? else {
        return Err(Error::Refused);
    };
    receive_offered(
        Incoming { tx, rx, offer },
        prompt,
        decision,
        wait,
        None,
        None,
        progress,
    )
    .await
}

#[derive(Debug)]
pub enum Destination {
    File(PathBuf),
    Text,
}

impl Destination {
    pub(crate) fn kind(&self) -> TransferKind {
        match self {
            Self::File(_) => TransferKind::File,
            Self::Text => TransferKind::Text,
        }
    }
}

#[derive(Debug)]
pub enum Received {
    File(PathBuf),
    Text(TransferText, Confirmation),
}

/// Text has no published file. Confirm it only after the owner retains its receipt.
#[derive(Debug)]
pub struct Confirmation(SendStream);

impl Confirmation {
    pub(crate) async fn finish(mut self, retained: bool) {
        if retained {
            let _ = complete(&mut self.0).await;
        } else {
            refuse(&mut self.0).await;
        }
    }
}

async fn complete(tx: &mut SendStream) -> Result<(), Error> {
    transport::send(tx, &Reply::Complete).await?;
    tx.finish().map_err(|_| Error::Connection)
}

async fn refuse(tx: &mut SendStream) {
    let _ = transport::send(tx, &Reply::Refused).await;
    let _ = tx.finish();
}

/// An offer that came in: the stream it came on (both halves) and what it offers. One value, since the three are only ever
/// handled together.
pub struct Incoming {
    pub tx: SendStream,
    pub rx: RecvStream,
    pub offer: Offer,
}

/// The host already consumed and routed the typed stream preamble. `announce`, when the host has the connection the offer came on,
/// is where this device tells the other how long it will wait for its person (see [`announce`]), beside the offer and never in it.
pub(crate) async fn receive_offered(
    Incoming {
        mut tx,
        mut rx,
        offer,
    }: Incoming,
    prompt: oneshot::Sender<Offer>,
    decision: oneshot::Receiver<Destination>,
    wait: Duration,
    announce: Option<Connection>,
    keeping: Option<transfer::Keeping>,
    mut progress: impl FnMut(u64),
) -> Result<Received, Error> {
    if let Err(error) = offer.validate() {
        refuse(&mut tx).await;
        return Err(error.into());
    }
    prompt.send(offer.clone()).map_err(|_| Error::Refused)?;
    // The connection the bytes taken are told on, while a file arrives: the one the deadline is told on.
    let mut counts = None;
    if let Some(connection) = announce {
        let (id, seconds) = (
            offer.id.clone(),
            u32::try_from(wait.as_secs()).unwrap_or(u32::MAX),
        );
        // Told on its own task and in its own time: the other device may not read it, and the offer does not wait to find out.
        let deadline = connection.clone();
        tokio::spawn(async move { announce::tell(&deadline, &id, seconds).await });
        counts = Some(connection);
    }
    let answered = tokio::select! {
        biased;
        answered = tokio::time::timeout(wait, decision) => answered.ok().and_then(Result::ok),
        // The sender stopped listening for the answer before anybody gave one: it took the offer back, and there is nobody to
        // answer to. (A stream that is let go of is ended, not reset, on its writing half; the reading half is what says so, by
        // asking this device to stop sending.) Without this the offer stayed on the screen until its time ran out. A connection
        // that broke ends it the same way, as what it is.
        gone = tx.stopped() => return Err(match gone {
            Ok(_) => Error::Refused,
            Err(_) => Error::Connection,
        }),
    };
    let Some(destination) = answered.filter(|destination| destination.kind() == offer.kind) else {
        refuse(&mut tx).await;
        return Err(Error::Refused);
    };
    let result = match destination {
        Destination::File(directory) => {
            // The folder is opened, and a part held of this offer looked for, before the answer: the answer says how much is held.
            let prepared = transfer::prepare(&offer, &directory, keeping).await;
            let reply = match prepared.as_ref().map(transfer::Receiving::from) {
                Ok(from) if from > 0 => Reply::Resume { from },
                _ => Reply::Accepted,
            };
            transport::send(&mut tx, &reply).await?;
            match prepared {
                Ok(receiving) => {
                    // Told for as long as this count lives, which is as long as the bytes arrive.
                    let taken = watch::Sender::new(0);
                    if let Some(connection) = counts {
                        let (offer, taken) = (offer.id.clone(), taken.subscribe());
                        tokio::spawn(announce::tell_taken(connection, offer, taken));
                    }
                    receiving
                        .receive(&mut rx, Some(&mut tx), |bytes| {
                            taken.send_replace(bytes);
                            progress(bytes);
                        })
                        .await
                        .map(Received::File)
                }
                Err(error) => Err(error),
            }
        }
        Destination::Text => {
            transport::send(&mut tx, &Reply::Accepted).await?;
            match transfer::receive_text(&mut rx, &offer, progress).await {
                Ok(text) => return Ok(Received::Text(text, Confirmation(tx))),
                Err(error) => Err(error),
            }
        }
    };
    let received = match result {
        Ok(received) => received,
        Err(error) => {
            // Said to the sender, which may have written everything and be waiting for the word that it arrived: without this
            // it read the end of the stream as a broken connection. Best effort: the failure here is what is returned.
            refuse(&mut tx).await;
            return Err(error.into());
        }
    };
    complete(&mut tx).await?;
    Ok(received)
}

#[cfg(test)]
mod tests {
    use super::*;
    use iroh::SecretKey;
    use peersus_core::config::NetworkSettings;

    async fn exercise(accept: bool) {
        let directory = tempfile::tempdir().unwrap();
        let source_path = directory.path().join("example.bin");
        let destination = directory.path().join("received");
        std::fs::create_dir(&destination).unwrap();
        let bytes = vec![42; 150_000];
        std::fs::write(&source_path, &bytes).unwrap();
        let mut source = Source::open(&source_path).await.unwrap();
        let policy = NetworkSettings {
            bind: Some("127.0.0.1".parse().unwrap()),
            allow_relay: false,
            ..NetworkSettings::default()
        };
        let a = transport::bind(SecretKey::generate(), &policy)
            .await
            .unwrap();
        let b = transport::bind(SecretKey::generate(), &policy)
            .await
            .unwrap();
        let (left, right) = tokio::join!(a.connect(b.addr(), transport::ALPN), async {
            b.accept().await.unwrap().await
        });
        let left = left.unwrap();
        let right = right.unwrap();
        let (prompt, shown) = oneshot::channel();
        let (decision, selected) = oneshot::channel();
        let (sent, received, ()) = tokio::join!(
            send(
                &left,
                &mut source,
                Duration::from_secs(30),
                None,
                |_| {},
                |_| {},
                std::future::pending(),
            ),
            async {
                let (tx, rx) = right.accept_bi().await.unwrap();
                receive(tx, rx, prompt, selected, Duration::from_secs(30), |_| {}).await
            },
            async {
                let offer = shown.await.unwrap();
                assert_eq!(offer.bytes, bytes.len() as u64);
                assert!(!destination.join("example.bin").exists());
                if accept {
                    decision
                        .send(Destination::File(destination.clone()))
                        .unwrap();
                } else {
                    drop(decision);
                }
            }
        );
        if accept {
            assert!(sent.is_ok());
            let Received::File(path) = received.unwrap() else {
                panic!("a file did not go into the selected directory");
            };
            assert_eq!(std::fs::read(path).unwrap(), bytes);
        } else {
            assert!(matches!(sent, Err(Error::Refused)));
            assert!(matches!(received, Err(Error::Refused)));
            assert_eq!(std::fs::read_dir(&destination).unwrap().count(), 0);
        }
        left.close(0_u32.into(), b"done");
        right.close(0_u32.into(), b"done");
        a.close().await;
        b.close().await;
    }

    #[tokio::test]
    async fn accepted_file_completes_only_after_verified_publication() {
        exercise(true).await;
    }

    #[tokio::test]
    async fn refused_file_never_creates_destination_content() {
        exercise(false).await;
    }

    #[tokio::test]
    async fn invalid_text_is_refused_without_a_file_or_a_completed_receipt() {
        use peersus_core::model::MAX_TRANSFER_TEXT_BYTES;
        use sha2::{Digest, Sha256};

        let (_a, _b, left, right) = connected().await;
        let directory = tempfile::tempdir().unwrap();
        for (bytes, folder, payload, refusal) in [
            (MAX_TRANSFER_TEXT_BYTES as u64 + 1, None, None, "metadata"),
            (1, Some(vec!["folder".into()]), None, "metadata"),
            (1, None, Some(&[0xff][..]), "encoding"),
            (1, None, Some(&b"too long"[..]), "framing"),
            (1, None, None, "destination"),
        ] {
            let (prompt, shown) = oneshot::channel();
            let (decision, selected) = oneshot::channel();
            let offer = Offer {
                id: "1".repeat(32),
                kind: TransferKind::Text,
                name: String::new(),
                bytes,
                folder,
            };
            let ((), received, ()) = tokio::time::timeout(SOON, async {
                tokio::join!(
                    async {
                        let (mut tx, mut rx) = left.open_bi().await.unwrap();
                        // Exercise the receive boundary, not the local offer producer.
                        transport::send(&mut tx, &streams::Request::Transfer { offer })
                            .await
                            .unwrap();
                        if let Some(payload) = payload {
                            assert!(matches!(
                                transport::receive(&mut rx).await.unwrap(),
                                Reply::Accepted
                            ));
                            tx.write_all(payload).await.unwrap();
                            tx.write_all(&Sha256::digest(payload)).await.unwrap();
                            tx.finish().unwrap();
                        }
                        assert!(matches!(
                            transport::receive(&mut rx).await.unwrap(),
                            Reply::Refused
                        ));
                    },
                    async {
                        let (tx, rx) = right.accept_bi().await.unwrap();
                        receive(tx, rx, prompt, selected, SOON, |_| {}).await
                    },
                    async {
                        if refusal == "metadata" {
                            assert!(shown.await.is_err());
                        } else {
                            assert_eq!(shown.await.unwrap().kind, TransferKind::Text);
                            let destination = if refusal == "destination" {
                                Destination::File(directory.path().to_owned())
                            } else {
                                Destination::Text
                            };
                            decision.send(destination).unwrap();
                        }
                    },
                )
            })
            .await
            .unwrap();
            match refusal {
                "metadata" => assert!(matches!(
                    received,
                    Err(Error::Transfer(transfer::Error::InvalidOffer))
                )),
                "encoding" => assert!(matches!(
                    received,
                    Err(Error::Transfer(transfer::Error::InvalidText))
                )),
                "destination" => assert!(matches!(received, Err(Error::Refused))),
                _ => assert!(matches!(
                    received,
                    Err(Error::Transfer(transfer::Error::Integrity))
                )),
            }
            assert_eq!(std::fs::read_dir(directory.path()).unwrap().count(), 0);
        }
    }

    /// Two endpoints on this machine and the connection between them, seen from each end.
    async fn connected() -> (iroh::Endpoint, iroh::Endpoint, Connection, Connection) {
        let policy = NetworkSettings {
            bind: Some("127.0.0.1".parse().unwrap()),
            allow_relay: false,
            ..NetworkSettings::default()
        };
        let a = transport::bind(SecretKey::generate(), &policy)
            .await
            .unwrap();
        let b = transport::bind(SecretKey::generate(), &policy)
            .await
            .unwrap();
        let (left, right) = tokio::join!(a.connect(b.addr(), transport::ALPN), async {
            b.accept().await.unwrap().await
        });
        (a, b, left.unwrap(), right.unwrap())
    }

    async fn file_of(directory: &std::path::Path, bytes: usize) -> Source {
        let path = directory.join("example.bin");
        std::fs::write(&path, vec![42; bytes]).unwrap();
        Source::open(&path).await.unwrap()
    }

    /// More than the connection lets a sender put on a stream nobody reads: a sending of it cannot have finished by itself.
    const MORE_THAN_GOES_UNREAD: usize = 48 * 1024 * 1024;
    const SOON: Duration = Duration::from_secs(10);

    /// A path that carries less in half a minute than the transport takes at once: the whole file is handed over in a moment
    /// and arrives slowly. The sender waited for the word that it arrived from the moment it had handed the last byte over, for
    /// a fixed time, so a transfer that was moving failed there as timed out, with every byte counted as sent.
    ///
    /// A test cannot make a slow loopback. Build the tests, then run this one where the loopback is held to 1 Mbit/s:
    /// `unshare -Urn sh -c 'ip link set lo up && tc qdisc replace dev lo root netem rate 1mbit && exec <test binary>
    /// a_file_that_arrives_slowly --ignored'`. On a fast loopback it passes either way and proves nothing.
    #[tokio::test]
    #[ignore = "needs a loopback held to 1 Mbit/s"]
    async fn a_file_that_arrives_slowly_is_waited_for_and_is_shown_by_what_arrived() {
        use std::sync::{Arc, Mutex, atomic::Ordering};
        // Some 45 s at 1 Mbit/s: longer than the word was waited for, and less than the transport holds unsent.
        const BYTES: u64 = 5_516_872;
        let directory = tempfile::tempdir().unwrap();
        let destination = directory.path().join("received");
        std::fs::create_dir(&destination).unwrap();
        let mut source = file_of(directory.path(), BYTES as usize).await;
        let (_a, _b, left, right) = connected().await;
        let announcements = Announcements::listen(&left);
        let (prompt, shown) = oneshot::channel();
        let (decision, selected) = oneshot::channel();
        let arrived = Arc::new(AtomicU64::new(0));
        // Each count the sender showed, with what had arrived at that moment.
        let counts = Mutex::new(Vec::new());
        let (taken, seen) = (arrived.clone(), arrived.clone());
        let began = std::time::Instant::now();
        let (sent, received, ()) = tokio::join!(
            send(
                &left,
                &mut source,
                Duration::from_secs(30),
                Some(&announcements),
                |_| {},
                |value| counts
                    .lock()
                    .unwrap()
                    .push((value, seen.load(Ordering::Relaxed))),
                std::future::pending(),
            ),
            async {
                let (tx, mut rx) = right.accept_bi().await.unwrap();
                let streams::Request::Transfer { offer } = streams::receive(&mut rx).await.unwrap()
                else {
                    panic!("not an offer of a file");
                };
                let incoming = Incoming { tx, rx, offer };
                let (wait, beside) = (Duration::from_secs(30), Some(right.clone()));
                let count = move |value| taken.store(value, Ordering::Relaxed);
                receive_offered(incoming, prompt, selected, wait, beside, None, count).await
            },
            async {
                shown.await.unwrap();
                decision
                    .send(Destination::File(destination.clone()))
                    .unwrap();
            }
        );
        let counts = counts.into_inner().unwrap();
        eprintln!(
            "slow path: {:?}; {} counts shown",
            began.elapsed(),
            counts.len()
        );
        assert!(sent.is_ok(), "the sender gave up: {sent:?}");
        assert!(matches!(received, Ok(Received::File(_))), "{received:?}");
        let kept = std::fs::metadata(destination.join("example.bin")).unwrap();
        assert_eq!(kept.len(), BYTES);
        let ahead = counts.iter().find(|(shown, arrived)| shown > arrived);
        assert!(ahead.is_none(), "shown and arrived: {ahead:?}");
        let between = counts
            .iter()
            .filter(|(shown, _)| (1..BYTES - 1).contains(shown));
        assert!(
            between.count() > 10,
            "the sender showed no progress: {counts:?}"
        );
        assert_eq!(counts.last(), Some(&(BYTES, BYTES)));
    }

    /// A file small enough for the transport to take whole, offered to a device that accepts it, takes none of it and then lets
    /// go. The sender counted every byte as sent the moment it had handed them over; nothing counts the whole file now until
    /// the other device says it kept it.
    #[tokio::test]
    async fn a_file_handed_over_whole_is_not_counted_whole_before_the_other_device_keeps_it() {
        const BYTES: u64 = 1024 * 1024;
        let directory = tempfile::tempdir().unwrap();
        let mut source = file_of(directory.path(), BYTES as usize).await;
        let (_a, _b, left, right) = connected().await;
        let counted = std::sync::atomic::AtomicU64::new(0);
        let (sent, ()) = tokio::join!(
            tokio::time::timeout(
                SOON,
                send(
                    &left,
                    &mut source,
                    Duration::from_secs(120),
                    None,
                    |_| {},
                    |value| counted.store(value, std::sync::atomic::Ordering::Relaxed),
                    std::future::pending(),
                )
            ),
            async {
                let (mut tx, mut rx) = right.accept_bi().await.unwrap();
                let streams::Request::Transfer { .. } = streams::receive(&mut rx).await.unwrap()
                else {
                    panic!("not an offer of a file");
                };
                transport::send(&mut tx, &Reply::Accepted).await.unwrap();
                // Long enough for all of it to be handed to the transport, which takes it unread.
                tokio::time::sleep(Duration::from_secs(1)).await;
                drop((tx, rx));
            }
        );
        let sent = sent.expect("the sender waited on for a device that had let go");
        assert!(
            matches!(sent, Err(Error::Transfer(transfer::Error::Stopped))),
            "{sent:?}"
        );
        let counted = counted.into_inner();
        assert!(
            counted < BYTES,
            "{counted} of {BYTES} bytes counted for a file the other device never kept"
        );
    }

    /// The other device says how many bytes it has taken: that is what the sender shows, and not what it handed to its own
    /// transport, which is the whole file long before any of it arrived.
    #[tokio::test]
    async fn a_sender_shows_what_the_other_device_says_it_has_taken() {
        const BYTES: u64 = 1024 * 1024;
        let directory = tempfile::tempdir().unwrap();
        let mut source = file_of(directory.path(), BYTES as usize).await;
        let offer = source.offer.id.clone();
        let (_a, _b, left, right) = connected().await;
        let announcements = Announcements::listen(&left);
        let shown = std::sync::Mutex::new(Vec::new());
        let (sent, ()) = tokio::join!(
            tokio::time::timeout(
                SOON,
                send(
                    &left,
                    &mut source,
                    Duration::from_secs(120),
                    Some(&announcements),
                    |_| {},
                    |value| shown.lock().unwrap().push(value),
                    std::future::pending(),
                )
            ),
            async {
                let (mut tx, mut rx) = right.accept_bi().await.unwrap();
                let streams::Request::Transfer { .. } = streams::receive(&mut rx).await.unwrap()
                else {
                    panic!("not an offer of a file");
                };
                transport::send(&mut tx, &Reply::Accepted).await.unwrap();
                let mut beside = right.open_uni().await.unwrap();
                let took = announce::Took { offer, bytes: 1234 };
                transport::send(&mut beside, &took).await.unwrap();
                // Past the moment the sender gives to hear a count, by which all of the file was handed to its transport.
                tokio::time::sleep(HEAR_WITHIN + Duration::from_millis(500)).await;
                drop((tx, rx, beside));
            }
        );
        let sent = sent.expect("the sender waited on for a device that had let go");
        assert!(
            matches!(sent, Err(Error::Transfer(transfer::Error::Stopped))),
            "{sent:?}"
        );
        assert_eq!(shown.into_inner().unwrap(), [1234]);
    }

    /// The person at the receiving device presses Cancel on an offer: its task is stopped and its streams let go of with no word
    /// (that is what every build does). At the sender that is a refusal. It was recorded as a failure of the network.
    #[tokio::test]
    async fn an_offer_the_receiver_lets_go_of_without_a_word_is_a_refusal_and_not_a_broken_network()
    {
        let directory = tempfile::tempdir().unwrap();
        let mut source = file_of(directory.path(), 150_000).await;
        let (_a, _b, left, right) = connected().await;
        let (sent, ()) = tokio::join!(
            tokio::time::timeout(
                SOON,
                send(
                    &left,
                    &mut source,
                    Duration::from_secs(120),
                    None,
                    |_| {},
                    |_| {},
                    std::future::pending(),
                )
            ),
            async {
                let (tx, mut rx) = right.accept_bi().await.unwrap();
                let streams::Request::Transfer { .. } = streams::receive(&mut rx).await.unwrap()
                else {
                    panic!("not an offer of a file");
                };
                drop((tx, rx));
            }
        );
        let sent = sent.expect("the sender waited on for an offer the other device had let go of");
        assert!(matches!(sent, Err(Error::Refused)), "{sent:?}");
    }

    /// The sender takes back an offer nobody answered: at the receiver it ends at once. It stayed on the screen until its time ran out.
    #[tokio::test]
    async fn an_offer_the_sender_takes_back_ends_at_the_receiver_at_once() {
        let directory = tempfile::tempdir().unwrap();
        let mut source = file_of(directory.path(), 150_000).await;
        let (_a, _b, left, right) = connected().await;
        // The connection outlives the sending, as it does in the application: only the offer is taken back.
        let on = left.clone();
        let sending = tokio::spawn(async move {
            send(
                &on,
                &mut source,
                Duration::from_secs(120),
                None,
                |_| {},
                |_| {},
                std::future::pending(),
            )
            .await
        });
        let (prompt, shown) = oneshot::channel();
        // Kept: the person has not answered, and never does.
        let (_decision, selected) = oneshot::channel();
        let receiving = tokio::spawn(async move {
            let (tx, rx) = right.accept_bi().await.unwrap();
            receive(tx, rx, prompt, selected, Duration::from_secs(120), |_| {}).await
        });
        shown.await.expect("the offer was never shown");
        sending.abort();
        let received = tokio::time::timeout(SOON, receiving)
            .await
            .expect("an offer that was taken back was still waiting for an answer")
            .unwrap();
        assert!(matches!(received, Err(Error::Refused)), "{received:?}");
    }

    /// A file that was accepted and is moving, and the receiving device lets go of it (stopped by its person, or it cannot go on):
    /// the sender says the other device stopped it, not that the transfer was interrupted or timed out.
    #[tokio::test]
    async fn a_moving_file_the_receiver_lets_go_of_is_stopped_by_it_at_the_sender() {
        let directory = tempfile::tempdir().unwrap();
        let mut source = file_of(directory.path(), MORE_THAN_GOES_UNREAD).await;
        let (_a, _b, left, right) = connected().await;
        let (sent, ()) = tokio::join!(
            tokio::time::timeout(
                SOON,
                send(
                    &left,
                    &mut source,
                    Duration::from_secs(120),
                    None,
                    |_| {},
                    |_| {},
                    std::future::pending(),
                )
            ),
            async {
                let (mut tx, mut rx) = right.accept_bi().await.unwrap();
                streams::receive(&mut rx).await.unwrap();
                transport::send(&mut tx, &Reply::Accepted).await.unwrap();
                let mut some = [0_u8; 4096];
                rx.read_exact(&mut some).await.unwrap();
                drop((tx, rx));
            }
        );
        let sent = sent.expect("the sender went on writing to a device that had let go");
        assert!(
            matches!(sent, Err(Error::Transfer(transfer::Error::Stopped))),
            "{sent:?}"
        );
    }

    /// The other way round: the sender lets go of a file that is moving. The receiver says the other device stopped it, and nothing
    /// of the file is left where it was going.
    #[tokio::test]
    async fn a_moving_file_the_sender_lets_go_of_is_stopped_by_it_at_the_receiver_and_leaves_nothing()
     {
        let directory = tempfile::tempdir().unwrap();
        let destination = directory.path().join("received");
        std::fs::create_dir(&destination).unwrap();
        let mut source = file_of(directory.path(), MORE_THAN_GOES_UNREAD).await;
        let (_a, _b, left, right) = connected().await;
        // The connection outlives the sending, as it does in the application: only this file is let go of.
        let on = left.clone();
        let sending = tokio::spawn(async move {
            send(
                &on,
                &mut source,
                Duration::from_secs(120),
                None,
                |_| {},
                |_| {},
                std::future::pending(),
            )
            .await
        });
        let (prompt, shown) = oneshot::channel();
        let (decision, selected) = oneshot::channel();
        let (moving, mut moved) = tokio::sync::mpsc::unbounded_channel();
        let receiving = tokio::spawn(async move {
            let (tx, rx) = right.accept_bi().await.unwrap();
            receive(
                tx,
                rx,
                prompt,
                selected,
                Duration::from_secs(120),
                move |bytes| {
                    let _ = moving.send(bytes);
                },
            )
            .await
        });
        shown.await.expect("the offer was never shown");
        decision
            .send(Destination::File(destination.clone()))
            .unwrap();
        moved
            .recv()
            .await
            .expect("nothing of the file ever arrived");
        sending.abort();
        let received = tokio::time::timeout(SOON, receiving)
            .await
            .expect("the receiver waited on for a file its sender had let go of")
            .unwrap();
        assert!(
            matches!(received, Err(Error::Transfer(transfer::Error::Stopped))),
            "{received:?}"
        );
        assert_eq!(
            std::fs::read_dir(&destination).unwrap().count(),
            0,
            "part of a file that was stopped was left in the folder"
        );
    }

    /// A file that was accepted and wholly sent, with one of its name already in the folder: the receiver keeps what was there and
    /// says why, and the sender is told that the other device stopped it. It read that as a broken network.
    #[tokio::test]
    async fn a_file_the_receiver_cannot_keep_is_said_to_the_sender_and_what_was_there_stays() {
        let directory = tempfile::tempdir().unwrap();
        let destination = directory.path().join("received");
        std::fs::create_dir(&destination).unwrap();
        std::fs::write(destination.join("example.bin"), b"what was there").unwrap();
        let mut source = file_of(directory.path(), 150_000).await;
        let (_a, _b, left, right) = connected().await;
        let (prompt, shown) = oneshot::channel();
        let (decision, selected) = oneshot::channel();
        let (sent, received, ()) = tokio::join!(
            tokio::time::timeout(
                SOON,
                send(
                    &left,
                    &mut source,
                    Duration::from_secs(120),
                    None,
                    |_| {},
                    |_| {},
                    std::future::pending(),
                )
            ),
            async {
                let (tx, rx) = right.accept_bi().await.unwrap();
                receive(tx, rx, prompt, selected, Duration::from_secs(120), |_| {}).await
            },
            async {
                shown.await.unwrap();
                decision
                    .send(Destination::File(destination.clone()))
                    .unwrap();
            }
        );
        assert!(
            matches!(received, Err(Error::Transfer(transfer::Error::Exists))),
            "{received:?}"
        );
        let sent = sent.expect("the sender was never told");
        assert!(
            matches!(sent, Err(Error::Transfer(transfer::Error::Stopped))),
            "{sent:?}"
        );
        assert_eq!(
            std::fs::read(destination.join("example.bin")).unwrap(),
            b"what was there"
        );
    }

    const WHOLE: usize = 32 * 1024 * 1024;
    const CUT: u64 = 12 * 1024 * 1024;

    /// Bytes that are not all alike, so that a part put in the wrong place or taken from another file is seen.
    fn pattern(length: usize, salt: u32) -> Vec<u8> {
        (0..length as u32)
            .map(|index| ((index ^ salt).wrapping_mul(2_654_435_761) >> 24) as u8)
            .collect()
    }

    struct Bench {
        directory: tempfile::TempDir,
        path: PathBuf,
        destination: PathBuf,
        kept: std::sync::Arc<transfer::Kept>,
        source: Source,
    }

    impl Bench {
        async fn new() -> Self {
            let directory = tempfile::tempdir().unwrap();
            let path = directory.path().join("film.bin");
            std::fs::write(&path, pattern(WHOLE, 0)).unwrap();
            let destination = directory.path().join("received");
            std::fs::create_dir(&destination).unwrap();
            let parts = crate::parts::Parts::open(directory.path().join("parts.json")).unwrap();
            Self {
                source: Source::open(&path).await.unwrap(),
                kept: transfer::Kept::new(parts),
                directory,
                path,
                destination,
            }
        }

        fn keeping(&self) -> Option<transfer::Keeping> {
            Some(transfer::Keeping {
                kept: std::sync::Arc::clone(&self.kept),
                peer: peersus_core::model::PeerId("the-sender".into()),
            })
        }

        fn lines(&self) -> Vec<crate::parts::Part> {
            self.kept.with(|parts| parts.entries().to_vec())
        }

        /// The names in the folder the file is received into.
        fn left_behind(&self) -> Vec<String> {
            let mut names: Vec<String> = std::fs::read_dir(&self.destination)
                .unwrap()
                .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
                .collect();
            names.sort();
            names
        }

        /// One sending of the source over a connection of its own, accepted at once into the destination. `cut`: the connection
        /// is closed by the sender once that many bytes went out. Returns both ends' results and the first progress the sender saw.
        async fn exchange(
            &mut self,
            cut: Option<u64>,
        ) -> (Result<(), Error>, Result<Received, Error>, u64) {
            self.exchange_until(cut, None).await
        }

        /// [`Self::exchange`], with `pause`: the sender's person pauses it once that many bytes went out.
        async fn exchange_until(
            &mut self,
            cut: Option<u64>,
            pause: Option<u64>,
        ) -> (Result<(), Error>, Result<Received, Error>, u64) {
            let paused = tokio::sync::Notify::new();
            let (_a, _b, left, right) = connected().await;
            let (keeping, destination) = (self.keeping(), self.destination.clone());
            let closer = left.clone();
            let mut first = None;
            let (sent, received) = tokio::join!(
                send(
                    &left,
                    &mut self.source,
                    Duration::from_secs(60),
                    None,
                    |_| {},
                    |sent| {
                        first.get_or_insert(sent);
                        if cut.is_some_and(|cut| sent >= cut) {
                            closer.close(0_u32.into(), b"cut");
                        }
                        if pause.is_some_and(|pause| sent >= pause) {
                            paused.notify_one();
                        }
                    },
                    paused.notified(),
                ),
                take(&right, destination, keeping)
            );
            (sent, received, first.unwrap_or(0))
        }
    }

    async fn take(
        right: &Connection,
        destination: PathBuf,
        keeping: Option<transfer::Keeping>,
    ) -> Result<Received, Error> {
        let (tx, mut rx) = right.accept_bi().await.unwrap();
        let streams::Request::Transfer { offer } = streams::receive(&mut rx).await.unwrap() else {
            panic!("not an offer of a file");
        };
        let (prompt, _shown) = oneshot::channel();
        let (decision, selected) = oneshot::channel();
        decision.send(Destination::File(destination)).unwrap();
        receive_offered(
            Incoming { tx, rx, offer },
            prompt,
            selected,
            Duration::from_secs(60),
            None,
            keeping,
            |_| {},
        )
        .await
    }

    /// The connection breaks while a file moves: what arrived is kept under the record, the same offer goes on from there on a
    /// new connection, and the file published is the whole file, with nothing else left in the folder or in the record.
    #[tokio::test]
    async fn a_file_cut_off_by_its_connection_goes_on_from_what_arrived_and_is_whole() {
        let mut bench = Bench::new().await;
        let (sent, received, _) = bench.exchange(Some(CUT)).await;
        assert!(sent.is_err(), "{sent:?}");
        assert!(
            matches!(received, Err(Error::Transfer(transfer::Error::Interrupted))),
            "{received:?}"
        );
        let lines = bench.lines();
        assert_eq!(lines.len(), 1);
        let held = lines[0].durable;
        assert!(held > 0 && held <= WHOLE as u64, "{held}");
        assert_eq!(bench.left_behind(), [lines[0].staged.clone()]);
        assert!(transfer::part_exists(&lines[0]));

        let (sent, received, first) = bench.exchange(None).await;
        sent.unwrap();
        assert!(matches!(received, Ok(Received::File(_))), "{received:?}");
        assert_eq!(first, held, "the sender began again instead of going on");
        assert_eq!(bench.left_behind(), ["film.bin"]);
        assert!(bench.lines().is_empty());
        assert!(std::fs::read(bench.destination.join("film.bin")).unwrap() == pattern(WHOLE, 0));
    }

    /// The sender's person pauses a file while it moves, the connection standing: the receiver is told so and keeps what
    /// arrived exactly as for a break, and the same offer goes on from there to the whole file.
    #[tokio::test]
    async fn a_file_paused_by_its_sender_keeps_what_arrived_and_goes_on_from_it() {
        let mut bench = Bench::new().await;
        let (sent, received, _) = bench.exchange_until(None, Some(CUT)).await;
        assert!(
            matches!(sent, Err(Error::Transfer(transfer::Error::Paused))),
            "{sent:?}"
        );
        assert!(
            matches!(received, Err(Error::Transfer(transfer::Error::Paused))),
            "{received:?}"
        );
        let lines = bench.lines();
        assert_eq!(lines.len(), 1);
        let held = lines[0].durable;
        assert!(held > 0 && held < WHOLE as u64, "{held}");
        assert_eq!(bench.left_behind(), [lines[0].staged.clone()]);

        let (sent, received, first) = bench.exchange(None).await;
        sent.unwrap();
        assert!(matches!(received, Ok(Received::File(_))), "{received:?}");
        assert_eq!(first, held, "the sender began again instead of going on");
        assert_eq!(bench.left_behind(), ["film.bin"]);
        assert!(bench.lines().is_empty());
        assert!(std::fs::read(bench.destination.join("film.bin")).unwrap() == pattern(WHOLE, 0));
    }

    /// The file is changed, at the same length, between the break and the going on: the part is of another file. The sender
    /// says so, everything is sent again, and what is published is the file as it is now, never a mix of the two.
    #[tokio::test]
    async fn a_part_of_a_file_that_changed_since_is_not_gone_on_from() {
        let mut bench = Bench::new().await;
        let (_, received, _) = bench.exchange(Some(CUT)).await;
        assert!(received.is_err());
        assert_eq!(bench.lines().len(), 1);
        // Written in place: the source holds this very file open.
        let changed = pattern(WHOLE, 7);
        {
            use std::io::Write;
            let mut file = std::fs::OpenOptions::new()
                .write(true)
                .open(&bench.path)
                .unwrap();
            file.write_all(&changed).unwrap();
        }
        let (sent, received, first) = bench.exchange(None).await;
        sent.unwrap();
        assert!(matches!(received, Ok(Received::File(_))), "{received:?}");
        assert!(first < CUT / 2, "a part of the old file was gone on from");
        assert_eq!(bench.left_behind(), ["film.bin"]);
        assert!(bench.lines().is_empty());
        assert!(std::fs::read(bench.destination.join("film.bin")).unwrap() == changed);
    }

    /// The first regression rule: a part is kept ONLY when the connection broke. A sender that lets go of the transfer while the
    /// connection stands, a receiving that is stopped by its person, and a file that cannot be published leave no file behind,
    /// and a start afterwards leaves no line either.
    #[tokio::test]
    async fn nothing_is_kept_when_the_transfer_ends_for_any_reason_but_a_broken_connection() {
        // The sender lets go while the connection stands.
        let mut bench = Bench::new().await;
        let (_a, _b, left, right) = connected().await;
        let (keeping, destination) = (bench.keeping(), bench.destination.clone());
        let on = left.clone();
        let mut source = Source::open(&bench.path).await.unwrap();
        let (go, gone) = oneshot::channel::<()>();
        let mut go = Some(go);
        let sending = tokio::spawn(async move {
            send(
                &on,
                &mut source,
                Duration::from_secs(60),
                None,
                |_| {},
                |sent| {
                    if sent >= CUT
                        && let Some(go) = go.take()
                    {
                        let _ = go.send(());
                    }
                },
                std::future::pending(),
            )
            .await
        });
        let receiving = tokio::spawn(async move { take(&right, destination, keeping).await });
        gone.await.unwrap();
        sending.abort();
        let received = tokio::time::timeout(SOON, receiving)
            .await
            .unwrap()
            .unwrap();
        assert!(
            matches!(received, Err(Error::Transfer(transfer::Error::Stopped))),
            "{received:?}"
        );
        assert!(bench.left_behind().is_empty(), "{:?}", bench.left_behind());
        assert!(bench.lines().is_empty());
        drop(left);

        // The person at the receiving device stops it: its task is dropped mid-file.
        let (_a, _b, left, right) = connected().await;
        let (keeping, destination) = (bench.keeping(), bench.destination.clone());
        let (go, gone) = oneshot::channel::<()>();
        let mut go = Some(go);
        let sending = send(
            &left,
            &mut bench.source,
            Duration::from_secs(60),
            None,
            |_| {},
            |sent| {
                if sent >= CUT
                    && let Some(go) = go.take()
                {
                    let _ = go.send(());
                }
            },
            std::future::pending(),
        );
        let receiving = tokio::spawn(async move { take(&right, destination, keeping).await });
        let stop = async {
            gone.await.unwrap();
            receiving.abort();
            let _ = receiving.await;
        };
        let (sent, ()) = tokio::join!(sending, stop);
        assert!(sent.is_err());
        assert!(bench.left_behind().is_empty(), "{:?}", bench.left_behind());
        // Its line may outlive a task that was dropped; the next start drops a line that has no file.
        bench.kept.sweep(0).unwrap();
        assert!(bench.lines().is_empty());

        // A file of that name is in the way: everything arrives, nothing can be published, nothing is kept.
        std::fs::write(bench.destination.join("film.bin"), b"what was there").unwrap();
        let (sent, received, _) = bench.exchange(None).await;
        assert!(sent.is_err());
        assert!(
            matches!(received, Err(Error::Transfer(transfer::Error::Exists))),
            "{received:?}"
        );
        assert_eq!(bench.left_behind(), ["film.bin"]);
        assert!(bench.lines().is_empty());
        assert_eq!(
            std::fs::read(bench.destination.join("film.bin")).unwrap(),
            b"what was there"
        );
        drop(bench.directory);
    }

    /// With parts not kept, a broken connection leaves what it always left: nothing.
    #[tokio::test]
    async fn a_broken_connection_leaves_nothing_while_parts_are_not_kept() {
        let mut bench = Bench::new().await;
        let (_a, _b, left, right) = connected().await;
        let closer = left.clone();
        let destination = bench.destination.clone();
        let (_, received) = tokio::join!(
            send(
                &left,
                &mut bench.source,
                Duration::from_secs(60),
                None,
                |_| {},
                |sent| {
                    if sent >= CUT {
                        closer.close(0_u32.into(), b"cut");
                    }
                },
                std::future::pending(),
            ),
            take(&right, destination, None)
        );
        assert!(received.is_err());
        assert!(bench.left_behind().is_empty(), "{:?}", bench.left_behind());
        assert!(bench.lines().is_empty());
    }
}
