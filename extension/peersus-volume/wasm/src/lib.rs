//! Portable volume guest; platform filesystem authority stays in the application.
// The canonical guest glue uses serde_json directly; use the SDK's re-export.
#[cfg(any(test, target_family = "wasm", feature = "native"))]
extern crate self as serde_json;
#[cfg(any(test, target_family = "wasm", feature = "native"))]
pub(crate) use peersus_api::serde_json::{Value, from_slice, json, to_vec};

#[cfg(any(target_family = "wasm", feature = "native"))]
mod abi;
#[cfg(any(test, target_family = "wasm", feature = "native"))]
mod guest;
#[cfg(any(test, target_family = "wasm", feature = "native"))]
#[allow(unexpected_cfgs)] // The shared glue also supports optional development diagnostics.
mod host;
#[cfg(all(not(target_family = "wasm"), feature = "native"))]
mod native;
#[cfg(any(test, target_family = "wasm", feature = "native"))]
mod protocol;

/// The broker closes all of this guest's lease-owned resources when the WASM worker exits.
#[cfg(target_family = "wasm")]
#[unsafe(no_mangle)]
pub extern "C" fn peersus_main() -> i32 {
    abi::run()
}

#[cfg(all(not(target_family = "wasm"), feature = "native"))]
#[unsafe(no_mangle)]
/// # Safety
/// `table` must point to the native SDK table for the duration of this call.
pub unsafe extern "C" fn peersus_plugin_main(table: *const native::HostV1) -> i32 {
    if !native::enter(table) {
        return 1;
    }
    let code = abi::run();
    native::leave();
    code
}
