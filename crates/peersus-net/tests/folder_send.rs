//! A folder sent from one host to another that are really paired: every file arrives, in the folders it sat in, however many there are.
//!
//! What this shows that the pieces' own tests do not: that a folder with more files than a connection carries at once is sent all
//! the same (the files wait for room and go as it comes), that nothing is held as a list or kept open while it waits, and that
//! the other side ends with the same tree.

use iroh::SecretKey;
use peersus_core::{
    config::NetworkSettings,
    model::{PeerId, TransferState},
};
use peersus_net::{
    history::History,
    network_host::{Event, NetworkHost},
    peers::Peers,
    transport,
};
use std::{
    path::{Path, PathBuf},
    time::Duration,
};

struct Paired {
    directory: tempfile::TempDir,
    sender: NetworkHost,
    receiver: NetworkHost,
    receiver_id: PeerId,
    /// The receiver's identity, for a test that starts that device again.
    receiver_key: SecretKey,
}

/// Pump both hosts until `done`, offering the next file of any folder as room comes. The receiver answers NOTHING until the sender has
/// filled every place it has (so that the files past that number have to WAIT, which is what is being shown), and from then on it
/// accepts every file it is offered into `into` as it appears. Returns the most transfers the sender had going at one moment.
/// Fails after a time: a folder that stops going is a failure of this.
async fn run(
    pair: &mut Paired,
    into: &Path,
    mut done: impl FnMut(&NetworkHost, &NetworkHost) -> bool,
) -> usize {
    let mut most = 0;
    let mut answering = false;
    tokio::time::timeout(Duration::from_secs(60), async {
        loop {
            // One more file of the folder goes out if there is room; asked until it says there is nothing to offer now.
            while pair.sender.feed_folders(101).await {}
            let going = pair
                .sender
                .transfers()
                .iter()
                .filter(|t| t.state.is_active())
                .count();
            most = most.max(going);
            // Once the sender has no more room, or its folder has no more files to offer, the receiver begins to answer.
            if going >= 16
                || pair
                    .sender
                    .folder_state()
                    .iter()
                    .all(|(_, _, _, _, done)| *done)
            {
                answering = true;
            }
            if answering {
                let waiting: Vec<String> = pair
                    .receiver
                    .transfers()
                    .into_iter()
                    .filter(|t| t.incoming && t.state == TransferState::Offered)
                    .map(|t| t.id)
                    .collect();
                for id in waiting {
                    // An offer whose connection broke is over before it can be answered; nothing else may refuse an answer.
                    if let Err(error) = pair.receiver.accept(&id, into.to_owned()) {
                        assert_eq!(error.kind(), std::io::ErrorKind::NotFound, "{error}");
                    }
                }
            }
            if done(&pair.sender, &pair.receiver) {
                return;
            }
            let event = tokio::select! {
                event = pair.sender.next(101) => event,
                event = pair.receiver.next(101) => event,
                // The hosts are quiet while a file goes; look again soon.
                () = tokio::time::sleep(Duration::from_millis(50)) => Event::Changed,
            };
            match event {
                Event::Changed => {}
                Event::Error(reason) => panic!("Unexpected host failure: {reason}"),
                Event::Plugin { .. } => panic!("No plugin stream expected"),
                Event::Picture { .. } => panic!("No picture expected"),
            }
        }
    })
    .await
    .expect("the folder did not finish in time");
    most
}

async fn paired() -> Paired {
    paired_with(false).await
}

/// [`paired`], and with `resume` both devices go on after a break in the connection, each with a ledger of parts of its own.
async fn paired_with(resume: bool) -> Paired {
    paired_as(resume, SecretKey::generate(), SecretKey::generate()).await
}

/// [`paired_with`], the sender and the receiver each with the identity given.
async fn paired_as(resume: bool, sender_key: SecretKey, receiver_key: SecretKey) -> Paired {
    let directory = tempfile::tempdir().unwrap();
    let policy = NetworkSettings {
        bind: Some("127.0.0.1".parse().unwrap()),
        allow_relay: false,
        ..NetworkSettings::default()
    };
    let endpoint_a = transport::bind(sender_key, &policy).await.unwrap();
    let endpoint_b = transport::bind(receiver_key.clone(), &policy)
        .await
        .unwrap();
    let receiver_id = PeerId(endpoint_b.id().to_string());
    let mut sender = NetworkHost::new(
        endpoint_a,
        "Sender".into(),
        Peers::open(directory.path().join("peers-a.json")).unwrap(),
        History::open(directory.path().join("history-a.json")).unwrap(),
    );
    let mut receiver = NetworkHost::new(
        endpoint_b,
        "Receiver".into(),
        Peers::open(directory.path().join("peers-b.json")).unwrap(),
        History::open(directory.path().join("history-b.json")).unwrap(),
    );
    if resume {
        let parts =
            |name: &str| peersus_net::parts::Parts::open(directory.path().join(name)).unwrap();
        sender = sender.with_parts(parts("parts-a.json"));
        receiver = receiver.with_parts(parts("parts-b.json"));
        sender.set_resume(true);
        receiver.set_resume(true);
    }
    sender.join(receiver.invite(100).unwrap()).unwrap();
    pump(&mut sender, &mut receiver, |a, b| {
        !a.pairing().is_empty() && !b.pairing().is_empty()
    })
    .await;
    let (pa, pb) = (sender.pairing().remove(0), receiver.pairing().remove(0));
    sender.choose(&pa.id, pa.options[0]).unwrap();
    receiver.choose(&pb.id, pa.options[0]).unwrap();
    pump(&mut sender, &mut receiver, |a, b| {
        a.peers().iter().any(|p| p.online) && b.peers().iter().any(|p| p.online)
    })
    .await;
    Paired {
        directory,
        sender,
        receiver,
        receiver_id,
        receiver_key,
    }
}

async fn pump(
    a: &mut NetworkHost,
    b: &mut NetworkHost,
    done: impl Fn(&NetworkHost, &NetworkHost) -> bool,
) {
    tokio::time::timeout(Duration::from_secs(10), async {
        while !done(a, b) {
            let event =
                tokio::select! { event = a.next(101) => event, event = b.next(101) => event };
            if let Event::Error(reason) = event {
                panic!("Unexpected host failure: {reason}");
            }
        }
    })
    .await
    .unwrap();
}

/// A tree of `count` files, spread over `pictures`, `pictures/2024` and `pictures/2024/summer`, each with content of its own.
fn make_tree(base: &Path, count: usize) -> (PathBuf, Vec<(PathBuf, Vec<u8>)>) {
    let root = base.join("pictures");
    let places = [
        root.clone(),
        root.join("2024"),
        root.join("2024").join("summer"),
    ];
    for place in &places {
        std::fs::create_dir_all(place).unwrap();
    }
    let mut expected = Vec::new();
    for n in 0..count {
        let place = &places[n % places.len()];
        let bytes = format!("file number {n} ").repeat(1 + n % 7).into_bytes();
        let path = place.join(format!("f{n:03}.txt"));
        std::fs::write(&path, &bytes).unwrap();
        expected.push((path.strip_prefix(base).unwrap().to_owned(), bytes));
    }
    (root, expected)
}

#[tokio::test]
async fn a_folder_of_more_files_than_go_at_once_arrives_whole_in_the_folders_it_sat_in() {
    let mut pair = paired().await;
    // Forty files, more than the sixteen a connection carries at once, in three levels of folders.
    let (root, expected) = make_tree(pair.directory.path(), 40);
    let received = pair.directory.path().join("received");
    std::fs::create_dir(&received).unwrap();
    let id = pair.sender.send_folder(&pair.receiver_id, &root).unwrap();
    let into = received.clone();
    let most = run(&mut pair, &into, |sender, receiver| {
        let state = sender.folder_state();
        let finished = state.iter().all(|(_, _, _, _, done)| *done);
        finished
            && receiver.transfers().len() == 40
            && receiver
                .transfers()
                .iter()
                .all(|t| t.state == TransferState::Complete)
            && sender
                .transfers()
                .iter()
                .all(|t| t.state == TransferState::Complete)
    })
    .await;
    // The limit was FILLED (sixteen went at once, so the other twenty-four had to wait their turn) and never passed.
    assert_eq!(
        most, 16,
        "the files did not wait for room: {most} were going at once"
    );
    // Every file is there, with its own content, under the folders it sat in, and the chosen folder is the top.
    for (relative, bytes) in &expected {
        let arrived = std::fs::read(received.join(relative))
            .unwrap_or_else(|_| panic!("{} did not arrive", relative.display()));
        assert_eq!(
            &arrived,
            bytes,
            "{} arrived with other content",
            relative.display()
        );
    }
    let state = pair.sender.folder_state();
    let (_, _, sent, passed, done) = state
        .iter()
        .find(|(folder, ..)| *folder == id)
        .cloned()
        .unwrap();
    assert!(done);
    assert_eq!(
        (sent.started, sent.failed),
        (40, 0),
        "a file was lost or failed"
    );
    assert_eq!(
        (passed.not_plain, passed.unreadable, passed.too_deep),
        (0, 0, 0)
    );
    // Nothing is left half written in what was received: no staging file stayed behind.
    fn leftovers(folder: &Path, found: &mut Vec<PathBuf>) {
        for entry in std::fs::read_dir(folder).unwrap().flatten() {
            let path = entry.path();
            if path.is_dir() {
                leftovers(&path, found);
            } else if path
                .file_name()
                .is_some_and(|name| name.to_string_lossy().ends_with(".part"))
            {
                found.push(path);
            }
        }
    }
    let mut stray = Vec::new();
    leftovers(&received, &mut stray);
    assert!(
        stray.is_empty(),
        "staging files were left behind: {stray:?}"
    );
    pair.sender.close().await;
    pair.receiver.close().await;
}

#[tokio::test]
async fn a_folder_sent_to_a_device_that_is_not_paired_or_not_a_folder_is_refused_at_once() {
    let mut pair = paired().await;
    let (root, _) = make_tree(pair.directory.path(), 3);
    // A device that is not there.
    let stranger = PeerId("not-a-device".into());
    assert!(
        pair.sender.send_folder(&stranger, &root).is_err(),
        "a folder was begun for a device that is not paired"
    );
    // A file is not a folder to send.
    assert!(
        pair.sender
            .send_folder(&pair.receiver_id, &root.join("f000.txt"))
            .is_err(),
        "a file was taken as a folder"
    );
    assert!(
        pair.sender.folder_state().is_empty(),
        "a refused folder was kept"
    );
    pair.sender.close().await;
    pair.receiver.close().await;
}

/// Every file under `folder`, as paths relative to it.
fn files_under(folder: &Path) -> Vec<PathBuf> {
    fn walk(top: &Path, folder: &Path, found: &mut Vec<PathBuf>) {
        for entry in std::fs::read_dir(folder).unwrap().flatten() {
            let path = entry.path();
            if path.is_dir() {
                walk(top, &path, found);
            } else {
                found.push(path.strip_prefix(top).unwrap().to_owned());
            }
        }
    }
    let mut found = Vec::new();
    walk(folder, folder, &mut found);
    found
}

#[tokio::test]
async fn a_folder_whose_connection_breaks_goes_on_when_the_device_is_back_and_no_file_is_lost() {
    let mut pair = paired_with(true).await;
    let (root, expected) = make_tree(pair.directory.path(), 40);
    let received = pair.directory.path().join("received");
    std::fs::create_dir(&received).unwrap();
    let id = pair.sender.send_folder(&pair.receiver_id, &root).unwrap();
    let into = received.clone();
    let peer = pair.receiver_id.clone();
    let broken = std::cell::Cell::new(false);
    let wanted: Vec<PathBuf> = expected.iter().map(|(path, _)| path.clone()).collect();
    run(&mut pair, &into, |sender, receiver| {
        let arrived = receiver
            .transfers()
            .iter()
            .filter(|t| t.state == TransferState::Complete)
            .count();
        // Some files are over, others are offered or moving, and the rest were not reached: the connection is closed under them.
        if !broken.get() && arrived >= 10 {
            sender
                .connection(&peer)
                .expect("the devices were not connected")
                .close(0_u32.into(), b"test break");
            broken.set(true);
        }
        broken.get()
            && sender.folder_state().iter().all(|(_, _, _, _, done)| *done)
            && sender.transfers().iter().all(|t| !t.state.is_active())
            && wanted.iter().all(|path| received.join(path).is_file())
    })
    .await;
    for (relative, bytes) in &expected {
        assert_eq!(
            &std::fs::read(received.join(relative)).unwrap(),
            bytes,
            "{} arrived with other content",
            relative.display()
        );
    }
    let state = pair.sender.folder_state();
    let (_, _, sent, _, done) = state
        .iter()
        .find(|(folder, ..)| *folder == id)
        .cloned()
        .unwrap();
    assert!(done);
    assert_eq!(
        (sent.started, sent.failed),
        (40, 0),
        "a file was lost, failed or counted twice"
    );
    // A file that had arrived whole when the break took its last confirmation is sent again and saved beside the first under
    // another name: more than was sent is allowed only as such a copy, never as a part or as other content.
    for extra in files_under(&received) {
        if wanted.contains(&extra) {
            continue;
        }
        let bytes = std::fs::read(received.join(&extra)).unwrap();
        assert!(
            expected
                .iter()
                .any(|(path, content)| { path.parent() == extra.parent() && content == &bytes }),
            "{} is neither a file that was sent nor a whole second copy of one",
            extra.display()
        );
    }
    pair.sender.close().await;
    pair.receiver.close().await;
}

#[tokio::test]
async fn a_folder_whose_connection_breaks_is_let_go_of_while_going_on_is_off() {
    let mut pair = paired().await;
    let (root, _) = make_tree(pair.directory.path(), 40);
    let received = pair.directory.path().join("received");
    std::fs::create_dir(&received).unwrap();
    pair.sender.send_folder(&pair.receiver_id, &root).unwrap();
    let into = received.clone();
    let peer = pair.receiver_id.clone();
    let broken = std::cell::Cell::new(false);
    run(&mut pair, &into, |sender, receiver| {
        let arrived = receiver
            .transfers()
            .iter()
            .filter(|t| t.state == TransferState::Complete)
            .count();
        if !broken.get() && arrived >= 10 {
            sender
                .connection(&peer)
                .expect("the devices were not connected")
                .close(0_u32.into(), b"test break");
            broken.set(true);
        }
        // Let go of: the folder is no longer among those being sent, and nothing of it is still going.
        broken.get()
            && sender.folder_state().is_empty()
            && sender.transfers().iter().all(|t| !t.state.is_active())
    })
    .await;
    assert!(
        files_under(&received).len() < 40,
        "the whole folder arrived although nothing goes on after a break"
    );
    pair.sender.close().await;
    pair.receiver.close().await;
}

#[tokio::test]
async fn forgetting_a_device_lets_go_of_a_folder_kept_to_go_on_and_nothing_brings_it_back() {
    let mut pair = paired_with(true).await;
    let (root, _) = make_tree(pair.directory.path(), 40);
    let received = pair.directory.path().join("received");
    std::fs::create_dir(&received).unwrap();
    pair.sender.send_folder(&pair.receiver_id, &root).unwrap();
    let into = received.clone();
    let peer = pair.receiver_id.clone();
    let broken = std::cell::Cell::new(false);
    run(&mut pair, &into, |sender, receiver| {
        let arrived = receiver
            .transfers()
            .iter()
            .filter(|t| t.state == TransferState::Complete)
            .count();
        if !broken.get() && arrived >= 10 {
            sender
                .connection(&peer)
                .expect("the devices were not connected")
                .close(0_u32.into(), b"test break");
            broken.set(true);
        }
        broken.get()
    })
    .await;
    assert!(
        pair.sender.sending_folder_to(&peer),
        "the folder was not kept to go on"
    );
    pair.sender.forget(&peer).unwrap();
    assert!(!pair.sender.sending_folder_to(&peer));
    assert!(pair.sender.folder_state().is_empty());
    while pair.sender.feed_folders(101).await {}
    assert!(pair.sender.folder_state().is_empty());
    assert!(
        pair.sender.transfers().iter().all(|t| !t.state.is_held()),
        "a transfer of the forgotten device is still going or held"
    );
    pair.sender.close().await;
    pair.receiver.close().await;
}

/// A file that is moving is paused by the person sending it: it stops, the receiver keeps what arrived, it does not go on by
/// itself, and when that person asks it goes on from there to the whole file.
#[tokio::test]
async fn a_file_paused_while_it_moves_waits_for_its_person_and_then_arrives_whole() {
    const BYTES: usize = 96 * 1024 * 1024;
    let mut pair = paired_with(true).await;
    let path = pair.directory.path().join("film.bin");
    let whole: Vec<u8> = (0..BYTES).map(|at| (at / 4096 % 251) as u8).collect();
    std::fs::write(&path, &whole).unwrap();
    let received = pair.directory.path().join("received");
    std::fs::create_dir(&received).unwrap();
    let peer = pair.receiver_id.clone();
    let state = |host: &NetworkHost, id: &str| {
        host.transfers()
            .into_iter()
            .find(|t| t.id == id)
            .map(|t| (t.state, t.completed_bytes))
            .unwrap()
    };
    let into = received.clone();
    let mut tries = 0;
    let (id, done) = loop {
        tries += 1;
        assert!(tries <= 10, "every file was over before it was paused");
        let source = peersus_net::transfer::Source::open(&path).await.unwrap();
        let id = pair.sender.send(&peer, source, 101).unwrap();
        // Not moving yet: nothing arrived that could be kept, so there is nothing to pause.
        assert!(pair.sender.pause(&id).is_err());
        run(&mut pair, &into, |sender, _| {
            let (now, done) = state(sender, &id);
            now == TransferState::Complete || (now == TransferState::Running && done > 0)
        })
        .await;
        // The whole file can be there before this looked again: then it is simply complete, and another one is sent.
        if pair.sender.pause(&id).is_ok() {
            run(&mut pair, &into, |sender, receiver| {
                !state(sender, &id).0.is_active()
                    && receiver.transfers().iter().all(|t| !t.state.is_active())
            })
            .await;
        }
        match state(&pair.sender, &id) {
            (TransferState::Paused, done) => break (id, done),
            (other, _) => assert_eq!(other, TransferState::Complete),
        }
        std::fs::remove_file(received.join("film.bin")).unwrap();
    };
    assert!(done > 0 && done < BYTES as u64, "paused at {done}");
    assert!(!received.join("film.bin").exists());

    // Left alone it stays paused: nothing offers it again.
    for _ in 0..10 {
        while pair.sender.feed_folders(102).await {}
        tokio::select! {
            _ = pair.sender.next(102) => {}
            _ = pair.receiver.next(102) => {}
            () = tokio::time::sleep(Duration::from_millis(30)) => {}
        }
    }
    assert_eq!(state(&pair.sender, &id).0, TransferState::Paused);

    pair.sender.resume(&id, 103).unwrap();
    let first = std::cell::Cell::new(None);
    run(&mut pair, &into, |sender, _| {
        let (now, done) = state(sender, &id);
        if now == TransferState::Running && first.get().is_none() {
            first.set(Some(done));
        }
        now == TransferState::Complete
    })
    .await;
    eprintln!("paused at {done}, went on from {:?}", first.get());
    assert!(std::fs::read(received.join("film.bin")).unwrap() == whole);
    let names: Vec<_> = std::fs::read_dir(&received)
        .unwrap()
        .map(|entry| entry.unwrap().file_name())
        .collect();
    assert_eq!(names, ["film.bin"], "something was left beside the file");
    pair.sender.close().await;
    pair.receiver.close().await;
}

/// The receiving device is back on a new connection before the sender has noticed that the old one is dead (its program was
/// stopped and started again, or it changed network): the new connection takes the old one's place while the file is still
/// counted as moving, and only then does the file's own task learn of the break. The file goes on by itself all the same,
/// without its person asking.
#[tokio::test]
async fn a_file_whose_device_is_back_before_the_break_is_noticed_goes_on_by_itself() {
    const BYTES: usize = 96 * 1024 * 1024;
    // The receiver has the lower id: the connection it dials when it is back is the one both devices keep.
    let (sender_key, receiver_key) = loop {
        let (a, b) = (SecretKey::generate(), SecretKey::generate());
        if b.public() < a.public() {
            break (a, b);
        }
    };
    let mut pair = paired_as(true, sender_key, receiver_key).await;
    let path = pair.directory.path().join("film.bin");
    let whole: Vec<u8> = (0..BYTES).map(|at| (at / 4096 % 251) as u8).collect();
    std::fs::write(&path, &whole).unwrap();
    let received = pair.directory.path().join("received");
    std::fs::create_dir(&received).unwrap();
    let peer = pair.receiver_id.clone();
    let source = peersus_net::transfer::Source::open(&path).await.unwrap();
    let id = pair.sender.send(&peer, source, 101).unwrap();
    let state = |host: &NetworkHost, id: &str| {
        host.transfers()
            .into_iter()
            .find(|t| t.id == id)
            .map(|t| (t.state, t.completed_bytes))
            .unwrap()
    };
    let into = received.clone();
    run(&mut pair, &into, |sender, _| {
        let (now, done) = state(sender, &id);
        now == TransferState::Running && done > 0
    })
    .await;

    // The same device, started again: its own identity and files, a new endpoint. The first is not asked anything more.
    let first = pair.sender.connection(&peer).unwrap().stable_id();
    let policy = NetworkSettings {
        bind: Some("127.0.0.1".parse().unwrap()),
        allow_relay: false,
        ..NetworkSettings::default()
    };
    let file = |name: &str| pair.directory.path().join(name);
    let mut again = NetworkHost::new(
        transport::bind(pair.receiver_key.clone(), &policy)
            .await
            .unwrap(),
        "Receiver".into(),
        Peers::open(file("peers-b.json")).unwrap(),
        History::open(file("history-b.json")).unwrap(),
    )
    .with_parts(peersus_net::parts::Parts::open(file("parts-b.json")).unwrap());
    again.set_resume(true);
    pump(&mut pair.sender, &mut again, |sender, _| {
        sender
            .connection(&peer)
            .is_some_and(|connection| connection.stable_id() != first)
    })
    .await;
    std::mem::replace(&mut pair.receiver, again).close().await;

    // Nobody asks for it to go on.
    run(&mut pair, &into, |sender, _| {
        state(sender, &id).0 == TransferState::Complete
    })
    .await;
    assert!(std::fs::read(received.join("film.bin")).unwrap() == whole);
    pair.sender.close().await;
    pair.receiver.close().await;
}
