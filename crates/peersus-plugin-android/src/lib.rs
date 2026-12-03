//! Isolated interpreter, CPU rasterizer, and JNI transport. No UI, networking identity, or native loader.
#![cfg(target_os = "android")]
#![allow(unsafe_code)]
mod java;

use java::{JObject, JString, NativeEnv, jint};
use peersus_plugin_runtime::{DataRequest, MAX_MODULE_BYTES, socket::SocketTransport};
use std::{
    fs::File,
    io::{self, Read},
    os::{fd::FromRawFd, unix::net::UnixStream},
    panic::{AssertUnwindSafe, catch_unwind},
};

/// SAFETY: Java detaches each descriptor exactly once before this call; Rust owns both
/// even if validation fails. The module runs only in the manifest's isolated service.
#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_peersus_app_WasmPluginService_nativeRun(
    mut env: NativeEnv<'_>,
    object: JObject<'_>,
    module: jint,
    control: jint,
    token: JString<'_>,
) -> jint {
    let _diagnostics = peersus_diagnostics::init("wasm-worker").ok();
    if module < 0 || control < 0 || module == control {
        return 1;
    }
    // SAFETY: ownership transferred from ParcelFileDescriptor.detachFd, no duplicate owners.
    let module = unsafe { File::from_raw_fd(module) };
    // SAFETY: the worker likewise owns this distinct, already-connected control descriptor.
    let control = unsafe { UnixStream::from_raw_fd(control) };
    let mut failed_stage = 2;
    let outcome = catch_unwind(AssertUnwindSafe(|| -> Option<()> {
        if !java::frame(&mut env, |java| java.is_worker_process(&object))? {
            return None;
        }
        failed_stage = 3;
        let token = java::frame(&mut env, |java| java.text(&token))?;
        if token.len() != 64
            || !token
                .bytes()
                .all(|byte| byte.is_ascii_hexdigit() && !byte.is_ascii_uppercase())
        {
            return None;
        }
        failed_stage = 4;
        let mut bytes = Vec::new();
        module
            .take((MAX_MODULE_BYTES + 1) as u64)
            .read_to_end(&mut bytes)
            .ok()?;
        if bytes.len() > MAX_MODULE_BYTES {
            return None;
        }
        failed_stage = 5;
        let service = java::frame(&mut env, |java| java.service(&object))?;
        failed_stage = 6;
        let mut transport = SocketTransport::from_connected(control, token, move |request| {
            service
                .open_data(matches!(request, DataRequest::CanvasClaim(_)))
                // SAFETY: openData detaches one newly received Binder descriptor to this worker.
                .map(|descriptor| unsafe { UnixStream::from_raw_fd(descriptor) })
                .ok_or_else(|| io::Error::other("data descriptor unavailable"))
        })
        .map_err(|error| {
            failed_stage = 600 + error.raw_os_error().unwrap_or(99).clamp(0, 255);
        })
        .ok()?;
        failed_stage = 7;
        peersus_plugin_canvas::run(&bytes, &mut transport).ok()
    }));
    match outcome {
        Ok(Some(())) => 0,
        Ok(None) => failed_stage,
        Err(_) => 8,
    }
}
