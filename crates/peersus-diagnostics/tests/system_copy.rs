//! What the system is asked to keep of a crash, seen in real processes.
#![cfg(target_os = "linux")]

use peersus_diagnostics::system_copy::{as_before, leave_no_core};
use std::{os::unix::process::ExitStatusExt, process::Command};

const CRASH: &str = "PEERSUS_SYSTEM_COPY_TEST_CRASH";

/// The limit on a core file that a program is started with now, and the most it may be raised to.
fn limit_of_a_new_program() -> (String, String) {
    let limits = Command::new("cat")
        .arg("/proc/self/limits")
        .output()
        .unwrap();
    let limits = String::from_utf8(limits.stdout).unwrap();
    let line = limits
        .lines()
        .find_map(|line| line.strip_prefix("Max core file size"))
        .unwrap();
    let mut words = line.split_whitespace().map(str::to_owned);
    (words.next().unwrap(), words.next().unwrap())
}

#[test]
fn a_helper_leaves_no_copy_and_a_program_of_the_persons_is_started_as_it_would_have_been() {
    let before = limit_of_a_new_program();
    leave_no_core();
    // One byte: with none the system still writes the arguments and the environment down.
    let least = if before.1 == "0" { "0" } else { "1" };
    let helper = (least.to_owned(), before.1.clone());
    assert_eq!(limit_of_a_new_program(), helper);
    assert_eq!(as_before(limit_of_a_new_program), before);
    assert_eq!(limit_of_a_new_program(), helper);
}

#[test]
fn a_crash_still_ends_the_program_and_the_system_keeps_nothing_of_it() {
    if std::env::var_os(CRASH).is_some() {
        leave_no_core();
        std::process::abort();
    }
    let status = Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "a_crash_still_ends_the_program_and_the_system_keeps_nothing_of_it",
        ])
        .env(CRASH, "1")
        .status()
        .unwrap();
    assert_eq!(status.signal(), Some(6), "{status:?}");
    assert!(!status.core_dumped(), "{status:?}");
}
