//! The `peersus_v1` imports: freestanding in the WebAssembly build, and the same calls through the native host's table
//! in a native build. These are the only unsafe calls in the guest; all memory is borrowed from a live slice with the
//! exact capacity passed to the host.
use crate::{
    guest::{Guest, Port},
    protocol::{Data, FResult, Handle},
};
use peersus_api::{
    message::{Delivery, MAX_PAYLOAD, Operation},
    serde_json,
};

#[cfg(target_family = "wasm")]
mod import {
    #[link(wasm_import_module = "peersus_v1")]
    unsafe extern "C" {
        pub fn receive(buffer: *mut u8, capacity: usize) -> i32;
        pub fn send(buffer: *const u8, length: usize) -> i32;
        pub fn poll(handles: *const i32, count: usize, timeout_ms: i32) -> i32;
        pub fn data_open(kind: i32, number: u64) -> i32;
        pub fn data_close(handle: i32) -> i32;
        pub fn data_read(handle: i32, output: *mut u8, capacity: usize) -> i32;
        pub fn data_write(handle: i32, input: *const u8, length: usize) -> i32;
    }
}
#[cfg(all(feature = "native", not(target_family = "wasm")))]
use crate::native as import;
use import::{data_close, data_open, data_read, data_write, poll, receive, send};

struct Host {
    control: Box<[u8]>,
}

impl Port for Host {
    fn say(&mut self, message: Operation) -> FResult<()> {
        let bytes =
            serde_json::to_vec(&message).map_err(|_| "Could not encode the broker operation")?;
        if bytes.len() > MAX_PAYLOAD {
            return Err("Oversized broker operation");
        }
        // SAFETY: the live encoded message has exactly the supplied length.
        if unsafe { send(bytes.as_ptr(), bytes.len()) } != 0 {
            return Err("The broker stopped accepting requests");
        }
        Ok(())
    }

    fn receive(&mut self) -> FResult<Delivery> {
        // SAFETY: control is a live writable slice that spans the supplied capacity.
        let read = unsafe { receive(self.control.as_mut_ptr(), self.control.len()) };
        let read = usize::try_from(read)
            .ok()
            .filter(|n| (1..=self.control.len()).contains(n))
            .ok_or("The broker disconnected")?;
        serde_json::from_slice(&self.control[..read]).map_err(|_| "Malformed broker message")
    }
    fn poll(&mut self, handles: &[Handle], timeout: i32) -> FResult<Option<Handle>> {
        if handles.len() > 32 {
            return Err("Too many data handles");
        }
        // SAFETY: the handle array lives throughout the wait and its count is bounded.
        let handle = unsafe { poll(handles.as_ptr(), handles.len(), timeout) };
        if handle == -1 && timeout >= 0 {
            Ok(None)
        } else if handle == 0 || handles.contains(&handle) {
            Ok(Some(handle))
        } else {
            Err("The broker stopped polling")
        }
    }
}

impl Data for Host {
    fn open(&mut self, claim: u64) -> FResult<Handle> {
        // SAFETY: scalar ABI arguments only; kind 1 denotes an app-issued claim.
        let handle = unsafe { data_open(1, claim) };
        (handle > 0)
            .then_some(handle)
            .ok_or("The broker did not open the data claim")
    }

    fn close(&mut self, handle: Handle) {
        // SAFETY: scalar ABI argument for a tracked data handle.
        let _ = unsafe { data_close(handle) };
    }

    fn read(&mut self, handle: Handle, into: &mut [u8]) -> FResult<usize> {
        // SAFETY: the mutable slice has exactly the capacity declared to the host.
        let got = unsafe { data_read(handle, into.as_mut_ptr(), into.len()) };
        usize::try_from(got)
            .ok()
            .filter(|got| *got <= into.len())
            .ok_or("The data stream failed")
    }

    fn write(&mut self, handle: Handle, bytes: &[u8]) -> FResult<usize> {
        // SAFETY: the immutable slice has exactly the length passed to the host.
        let wrote = unsafe { data_write(handle, bytes.as_ptr(), bytes.len()) };
        usize::try_from(wrote)
            .ok()
            .filter(|wrote| *wrote <= bytes.len())
            .ok_or("The data stream failed")
    }
}

pub(crate) fn run() -> i32 {
    let host = Host {
        control: vec![0; MAX_PAYLOAD].into_boxed_slice(),
    };
    if Guest::new(host).run().is_ok() { 0 } else { 1 }
}
