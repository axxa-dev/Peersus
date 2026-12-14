//! The optional raster backend, linked only into workers that render canvases, decode pictures or decode sounds.
#![forbid(unsafe_code)]

use peersus_plugin_runtime::{RunError, Transport, run_worker};

mod sound;
mod streams;

pub fn run<T: Transport>(bytes: impl AsRef<[u8]>, transport: &mut T) -> Result<(), RunError> {
    run_with_startup_hook(bytes, transport, || {})
}

/// Run the raster worker with the platform's one-shot post-instantiation callback.
pub fn run_with_startup_hook<T: Transport>(
    bytes: impl AsRef<[u8]>,
    transport: &mut T,
    after_instantiate: impl FnOnce(),
) -> Result<(), RunError> {
    run_worker(
        bytes,
        transport,
        Some(&mut streams::Streams::new()),
        after_instantiate,
    )
}
