//! Fonts of the system, found once per process: the monospace face of the small labels, and a face for
//! any character the application's own typeface does not have (a name in another script, a symbol).
//!
//! The search runs beside the rest of the start, which takes longer than it does (the window and its
//! renderer), so the first frame does not wait for it. A process that never starts the search (a test,
//! a measured demo window) draws with the application's own typeface alone and stays the same on
//! every machine.

use std::sync::{Mutex, OnceLock};

use xen::{FontProvider, Typeface};
use xen_fonts::{Family, Fonts};

pub(in crate::native) struct System {
    pub(in crate::native) mono: Option<Typeface>,
    pub(in crate::native) fallback: FontProvider,
}

static SEARCH: Mutex<Option<std::thread::JoinHandle<System>>> = Mutex::new(None);
static FOUND: OnceLock<Option<System>> = OnceLock::new();

/// Starts the search. Only the first call does anything.
pub(in crate::native) fn prepare() {
    let mut search = SEARCH.lock().unwrap_or_else(|e| e.into_inner());
    if search.is_some() || FOUND.get().is_some() {
        return;
    }
    // A thread that cannot be started leaves the application's own typeface, as a failed search does.
    *search = std::thread::Builder::new()
        .name("fonts".to_owned())
        .spawn(|| {
            let mut fonts = Fonts::system();
            let mono = fonts.query(&[Family::Monospace], 400, false);
            System {
                mono,
                fallback: FontProvider::new(fonts.into_fallback()),
            }
        })
        .ok();
}

/// What the search found, waiting for it while it still runs; nothing when it was never started or failed.
pub(in crate::native) fn system() -> Option<&'static System> {
    FOUND
        .get_or_init(|| {
            let search = SEARCH.lock().unwrap_or_else(|e| e.into_inner()).take();
            search.and_then(|search| search.join().ok())
        })
        .as_ref()
}
