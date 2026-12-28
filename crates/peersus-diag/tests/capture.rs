//! The helper against real crashes: this test binary runs itself again as the watched program, which starts
//! `peersus-diag` through `peersus_diagnostics::crash_watch` exactly as the owner and the window do, then crashes.
#![cfg(target_os = "linux")]

use std::{
    path::Path,
    process::{Command, ExitStatus},
    time::Duration,
};

const ROLE: &str = "PEERSUS_DIAG_TEST_ROLE";
const FOLDER: &str = "PEERSUS_DIAG_TEST_FOLDER";
/// A made-up key: the watched program has it among its arguments, in its environment and on its stack, and nothing that is
/// kept of its crash may hold it.
const KEY: &str = "a-made-up-key-7f3a9c";
/// A file of a person's, which the watched program has open.
const LETTER: &str = "a-made-up-letter.txt";

#[allow(unconditional_recursion)]
fn deeper(depth: u64) -> u64 {
    let pad = std::hint::black_box([depth; 64]);
    deeper(depth.wrapping_add(pad[(depth % 64) as usize])).wrapping_add(1)
}

/// The watched program: starts capture, starts a few threads, then does what its role says.
fn watched(role: &str) {
    let folder = std::env::var(FOLDER).expect("the folder is given");
    let helper = Path::new(env!("CARGO_BIN_EXE_peersus-diag"));
    let watch =
        peersus_diagnostics::crash_watch::start_with(helper, "peersus-test", Path::new(&folder))
            .expect("capture starts");
    for n in 0..3u64 {
        std::thread::spawn(move || {
            loop {
                std::thread::sleep(Duration::from_millis(5 + n));
            }
        });
    }
    // Open, and no longer in the folder, where only what the helper writes is looked for.
    let letter = Path::new(&folder).join(LETTER);
    let open = std::fs::File::create_new(&letter).expect("a file");
    std::fs::remove_file(&letter).expect("the file is there");
    let mut on_the_stack = [0u8; KEY.len()];
    on_the_stack.copy_from_slice(KEY.as_bytes());
    std::hint::black_box(&mut on_the_stack);
    std::thread::sleep(Duration::from_millis(100));
    match role {
        "abort" => std::process::abort(),
        // A fatal signal sent from outside (`kill -ABRT`), which no instruction would send again by itself.
        "killed" => {
            let _ = Command::new("kill")
                .args(["-ABRT", &std::process::id().to_string()])
                .status();
            std::thread::sleep(Duration::from_secs(10));
        }
        "overflow" => {
            let _ = std::thread::Builder::new()
                .name("deep".into())
                .spawn(|| deeper(1))
                .expect("a thread")
                .join();
        }
        "stop" => {
            drop(watch);
            std::thread::sleep(Duration::from_millis(100));
            std::process::abort();
        }
        _ => {}
    }
    std::hint::black_box((&on_the_stack, &open));
}

/// Runs this test binary again as the watched program with `role`, and returns how it ended and the folder.
fn run(role: &str) -> (ExitStatus, tempfile::TempDir) {
    let folder = tempfile::tempdir().unwrap();
    let status = Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "watched_program",
            // One more name of a test, which there is none of.
            KEY,
            "--nocapture",
            "--test-threads",
            "1",
        ])
        .env(ROLE, role)
        .env(FOLDER, folder.path())
        .env("PEERSUS_DIAG_TEST_KEY", KEY)
        .status()
        .unwrap();
    (status, folder)
}

fn files(folder: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(folder)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    names
}

fn word(dump: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(dump[at..at + 4].try_into().unwrap())
}

/// Where the stream of this type begins in a minidump. See `report::finish` for the layout.
fn stream(dump: &[u8], kind: u32) -> usize {
    let directory = word(dump, 12) as usize;
    (0..word(dump, 8) as usize)
        .map(|index| directory + index * 12)
        .find(|entry| word(dump, *entry) == kind)
        .map(|entry| word(dump, entry + 8) as usize)
        .expect("the stream is there")
}

/// The minidump's exception record: (thread id, code).
fn exception(dump: &[u8]) -> (u32, u32) {
    let stream = stream(dump, 6);
    (word(dump, stream), word(dump, stream + 8))
}

/// The registers and the stack of every thread in a minidump.
fn threads(dump: &[u8]) -> Vec<(&[u8], &[u8])> {
    let list = stream(dump, 3);
    let part = |at: usize| {
        let (bytes, place) = (word(dump, at) as usize, word(dump, at + 4) as usize);
        &dump[place..place + bytes]
    };
    (0..word(dump, list) as usize)
        .map(|index| list + 4 + index * 48)
        .map(|thread| (part(thread + 40), part(thread + 32)))
        .collect()
}

#[test]
fn watched_program() {
    if let Ok(role) = std::env::var(ROLE) {
        watched(&role);
    }
}

fn crashed_with_report(role: &str, signal: i32) {
    use std::os::unix::process::ExitStatusExt;
    let (status, folder) = run(role);
    // The program ends exactly as it would have without the helper.
    assert_eq!(status.signal(), Some(libc_sigabrt()), "{role}: {status:?}");
    let names = files(folder.path());
    assert_eq!(names.len(), 2, "{role}: {names:?}");
    let dump_name = names.iter().find(|name| name.ends_with(".dmp")).unwrap();
    assert!(dump_name.starts_with("crash-peersus-test-"));
    let dump = std::fs::read(folder.path().join(dump_name)).unwrap();
    assert_eq!(&dump[..4], b"MDMP");
    let (thread, code) = exception(&dump);
    assert_eq!(code, signal as u32, "{role}: the dump names the signal");
    assert_ne!(thread, 0);
    let text =
        std::fs::read_to_string(folder.path().join(dump_name).with_extension("txt")).unwrap();
    assert!(text.contains("program: peersus-test"), "{text}");
    assert!(
        text.contains("minidump beside this file was written"),
        "{text}"
    );
    // A minidump has the names of files in UTF-16.
    let holds = |kept: &[u8], what: &str| {
        let wide: Vec<u8> = what.encode_utf16().flat_map(u16::to_le_bytes).collect();
        let has = |what: &[u8]| kept.windows(what.len()).any(|part| part == what);
        has(what.as_bytes()) || has(&wide)
    };
    let program = std::env::current_exe().unwrap();
    let home = program.parent().unwrap().to_str().unwrap();
    for kept in [&dump[..], text.as_bytes()] {
        for mine in [KEY, LETTER, home, folder.path().to_str().unwrap()] {
            assert!(!holds(kept, mine), "{role}: {mine} is kept");
        }
    }
    // What was left out is said to be, and a reader still finds the functions of the program.
    let name = program.file_name().unwrap().to_str().unwrap();
    for left in [
        "\0PEERSUS_DIAG_TEST_KEY=[redacted]\0",
        "[redacted]\0--exact\0[redacted]\0",
        &format!("[redacted]/{name}"),
    ] {
        assert!(holds(&dump, left), "{role}: {left:?}");
    }
    // What is left still says where every thread was: the place in the code, and the addresses on its stack.
    let threads = threads(&dump);
    assert!(threads.len() >= 5, "{role}: {} threads", threads.len());
    for (registers, stack) in threads {
        let (place, wide) = if cfg!(target_arch = "x86_64") {
            (0xf8, 0x100..0x4a0)
        } else {
            (0x108, 0x11c..0x31c)
        };
        assert_ne!(registers[place..place + 8], [0; 8], "{role}");
        assert!(registers[wide].iter().all(|byte| *byte == 0), "{role}");
        let addresses = stack.as_chunks::<8>().0.iter().filter(|word| {
            let word = u64::from_le_bytes(**word);
            word > 4096 && word != 0x0def_aced_0def_aced
        });
        assert!(addresses.count() > 0, "{role}: a stack without addresses");
    }
    use std::os::unix::fs::PermissionsExt;
    for name in &names {
        let mode = std::fs::metadata(folder.path().join(name))
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o600, "{name}");
    }
}

fn libc_sigabrt() -> i32 {
    6
}

#[test]
fn an_abort_is_captured_and_the_program_still_ends_with_it() {
    crashed_with_report("abort", 6);
}

/// The program would have ended at a `kill -ABRT`; with capture on it still does, after the dump.
#[test]
fn a_fatal_signal_sent_from_outside_is_captured_and_still_ends_the_program() {
    crashed_with_report("killed", 6);
}

/// A real segmentation fault on the guard page. Rust's own handler catches it and aborts; the helper hands the fault
/// back to the program and captures the abort, from the thread that overflowed.
#[test]
fn a_stack_overflow_is_left_to_the_program_and_its_abort_is_captured() {
    crashed_with_report("overflow", 6);
}

#[test]
fn a_program_that_ends_normally_leaves_nothing() {
    let (status, folder) = run("clean");
    assert!(status.success(), "{status:?}");
    assert!(files(folder.path()).is_empty());
}

#[test]
fn after_capture_is_stopped_a_crash_is_not_captured() {
    use std::os::unix::process::ExitStatusExt;
    let (status, folder) = run("stop");
    assert_eq!(status.signal(), Some(libc_sigabrt()));
    assert!(files(folder.path()).is_empty());
}
