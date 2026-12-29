//! What the system itself keeps of a program that a signal ends.
//!
//! Many a Linux gives such a program to `systemd-coredump`: its whole memory goes to the disk, its arguments and its
//! environment to the journal, with the keys in them and whatever a person had open. The system makes that copy, so nothing
//! in it can be written over. Peersus has none made of itself; where it crashed is told by a copy of its own, which holds
//! none of that ([`crate::crash_watch`]). On other systems nothing is done here.
#[cfg(target_os = "linux")]
use {
    rustix::process::{Resource, Rlimit, getrlimit, setrlimit},
    std::sync::{Mutex, MutexGuard, PoisonError},
};

/// The limit on that copy which this program was started with, once it has another.
#[cfg(target_os = "linux")]
static BEFORE: Mutex<Option<Rlimit>> = Mutex::new(None);

#[cfg(target_os = "linux")]
fn before() -> MutexGuard<'static, Option<Rlimit>> {
    BEFORE.lock().unwrap_or_else(PoisonError::into_inner)
}

/// One byte, which the kernel takes for no copy at all, whether it writes one itself or gives the program to another. With
/// none, `systemd-coredump` is still started and writes the arguments and the environment down.
#[cfg(target_os = "linux")]
fn lower(limit: Rlimit) {
    let least = limit.maximum.map_or(1, |most| most.min(1));
    // Anyone may lower it: there is nothing that could be refused.
    let _ = setrlimit(
        Resource::Core,
        Rlimit {
            current: Some(least),
            ..limit
        },
    );
}

/// Has the system keep nothing of this program, however it ends. Called first, before there is a secret in it. What it starts
/// is treated the same, but for what is started [as before](as_before).
pub fn leave_no_core() {
    #[cfg(target_os = "linux")]
    {
        let now = getrlimit(Resource::Core);
        before().get_or_insert(now);
        lower(now);
    }
}

/// Starts a program as this one was started: one that is the person's, or one of ours that starts such programs in turn and
/// calls [`leave_no_core`] itself. `start` does nothing else, and has started it when it returns.
///
/// Until `start` returns this program has the other limit too: it is one for all its threads, and a program is started
/// with its starter's. Setting it for the started one from outside, once it runs, would be worse: what holds its own copy back has done
/// so by then, or does it later, and nobody can say which came last.
pub fn as_before<T>(start: impl FnOnce() -> T) -> T {
    #[cfg(target_os = "linux")]
    let _lowered = {
        // One at a time: the limit is the whole program's.
        let before = before();
        if let Some(before) = *before {
            let _ = setrlimit(Resource::Core, before);
        }
        Lowered(before)
    };
    start()
}

/// Lowers the limit again when it goes.
#[cfg(target_os = "linux")]
struct Lowered(MutexGuard<'static, Option<Rlimit>>);

#[cfg(target_os = "linux")]
impl Drop for Lowered {
    fn drop(&mut self) {
        if let Some(before) = *self.0 {
            lower(before);
        }
    }
}
