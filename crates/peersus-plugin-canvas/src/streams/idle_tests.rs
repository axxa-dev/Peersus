use super::*;
use peersus_api::canvas::{CANVAS_DATA_KIND, FRAME_PREFIX_BYTES, display as dl};
use peersus_plugin::frame;
use peersus_plugin_runtime::{DataRequest, run_with_canvas, socket::SocketTransport};
use std::{io::Read, net::Shutdown, os::unix::net::UnixStream};

fn scene() -> (Vec<u8>, usize, usize) {
    let mut list = b"PSD1\x01\x03map".to_vec();
    let handle_at = list.len();
    list.extend(1_i32.to_le_bytes());
    list.extend(1_u64.to_le_bytes());
    list.extend(0_u64.to_le_bytes());
    for value in [4_u32, 3, 1000] {
        list.extend(value.to_le_bytes());
    }
    list.extend([0; dl::PALETTE_BYTES]);
    list.extend([dl::CLEAR, 0]);
    let color_at = list.len();
    list.extend([0; 4]); // the guest fills this once, before its first frame
    list.push(dl::END);
    (list, handle_at, color_at)
}

// A real socket-backed WASM guest keeps its drawing in its own memory across both claims.
// Closing or presenting its old handle is exactly what existing guests do on the next Open.
fn exercise_idle_canvas(wait_on_data: bool) {
    let color = [20, 40, 60, 255];
    let (list, handle_at, color_at) = scene();
    let data: String = list.iter().map(|b| format!("\\{b:02x}")).collect();
    let (first_wait, acknowledge) = if wait_on_data {
        (
            "(i32.store (i32.const 2048) (call $open (i32.const 0) (i64.const 42)))
             (if (i32.ne (call $poll (i32.const 2048) (i32.const 1) (i32.const -1))
                         (i32.load (i32.const 2048))) (then unreachable))",
            format!(
                "(if (i32.ne (call $draw) (i32.const {PRESENT_STREAM_FAILED})) (then unreachable))
                     (if (i32.ne (call $draw) (i32.const {PRESENT_INVALID})) (then unreachable))"
            ),
        )
    } else {
        (
            "(call $event)",
            "(if (call $close (i32.const 1)) (then unreachable))".into(),
        )
    };
    let module = wat::parse_str(format!(r#"(module
        (import "peersus_v1" "receive" (func $recv (param i32 i32) (result i32)))
        (import "peersus_v1" "send" (func $send (param i32 i32) (result i32)))
        (import "peersus_v1" "poll" (func $poll (param i32 i32 i32) (result i32)))
        (import "peersus_v1" "data_open" (func $open (param i32 i64) (result i32)))
        (import "peersus_v1" "data_close" (func $close (param i32) (result i32)))
        (import "peersus_v1" "canvas_present" (func $present (param i32 i32) (result i32)))
        (memory (export "memory") 1)
        (data (i32.const 0) "{data}")
        (func $draw (result i32) (call $present (i32.const 0) (i32.const {len})))
        (func $event (if (i32.ne (call $recv (i32.const 1024) (i32.const 1)) (i32.const 1)) (then unreachable)))
        (func (export "peersus_main") (result i32)
          (if (i32.ne (call $open (i32.const {CANVAS_DATA_KIND}) (i64.const 10)) (i32.const 1)) (then unreachable))
          (i32.store (i32.const {color_at}) (i32.const {rgba}))
          (if (call $draw) (then unreachable))
          {first_wait}
          {acknowledge}
          (i32.store (i32.const {handle_at}) (call $open (i32.const {CANVAS_DATA_KIND}) (i64.const 11)))
          (if (call $draw) (then unreachable))
          (call $event)
          (if (i32.ne (call $poll (i32.const 0) (i32.const 0) (i32.const 0)) (i32.const -1)) (then unreachable))
          (call $send (i32.const 1024) (i32.const 1))))"#,
        rgba = i32::from_le_bytes(color), len = list.len(),
    )).unwrap();

    let (control, mut owner) = UnixStream::pair().unwrap();
    let (first, mut view) = UnixStream::pair().unwrap();
    let (second, mut reopened) = UnixStream::pair().unwrap();
    let (data, mut peer) = UnixStream::pair().unwrap();
    let mut data = Some(data);
    for socket in [&owner, &view, &reopened] {
        socket
            .set_read_timeout(Some(Duration::from_secs(3)))
            .unwrap();
    }
    let mut claims = [(10, first), (11, second)].into_iter();
    let mut transport =
        SocketTransport::from_connected(control, "fixture".into(), move |request| {
            if request == DataRequest::Ticket(42) {
                return Ok(data.take().expect("only one selected data handle"));
            }
            let (claim, socket) = claims.next().expect("only two claims");
            assert_eq!(request, DataRequest::CanvasClaim(claim));
            Ok(socket)
        })
        .unwrap();
    let mut streams = Streams::fixture();
    std::thread::scope(|scope| {
        let window = scope.spawn(move || {
            let mut hello = [0; 128];
            frame::read_blocking_into(&mut owner, &mut hello, 128).unwrap();
            read_frame(&mut view, 10, color);
            // No control event, timer, present or close. Keep the read half solely as a witness:
            // EOF can only arrive after the waiting interpreter drops its end of the stream.
            view.shutdown(Shutdown::Write).unwrap();
            assert_eq!(
                view.read(&mut [0])
                    .expect("idle helper must release its socket"),
                0
            );
            if wait_on_data {
                peer.write_all(b"ready").unwrap();
            } else {
                frame::write_blocking_bytes(&mut owner, b"O", 1).unwrap();
            }
            read_frame(&mut reopened, 11, color);
            drop(reopened); // a normal full unmount, this time
            frame::write_blocking_bytes(&mut owner, b"X", 1).unwrap();
            let mut ack = [0]; // keep control connected until the final zero-time poll completes
            assert_eq!(
                frame::read_blocking_into(&mut owner, &mut ack, 1).unwrap(),
                1
            );
            assert_eq!(&ack, b"X");
        });
        let result = run_with_canvas(&module, &mut transport, &mut streams);
        window.join().unwrap();
        result.unwrap();
    });
    assert!(streams.open.is_empty());
    assert_eq!(streams.renderer.raster_capacity(), 0);
    assert_eq!(
        streams.count(),
        1,
        "only the second guest handle is outstanding"
    );
}

fn read_frame(stream: &mut UnixStream, claim: u64, color: [u8; 4]) {
    let mut hello = [0; 128];
    let len = frame::read_blocking_into(stream, &mut hello, 128).unwrap();
    assert_eq!(
        serde_json::from_slice::<serde_json::Value>(&hello[..len]).unwrap()["claim"],
        claim
    );
    let mut header = [0; MAX_FRAME_HEADER_BYTES];
    stream
        .read_exact(&mut header[..FRAME_PREFIX_BYTES])
        .unwrap();
    let len = FrameHeader::encoded_len(header[..FRAME_PREFIX_BYTES].try_into().unwrap()).unwrap();
    stream
        .read_exact(&mut header[FRAME_PREFIX_BYTES..len])
        .unwrap();
    let header = FrameHeader::decode(&header[..len]).unwrap();
    assert_eq!(
        (
            header.id,
            header.seq,
            header.layout.width(),
            header.layout.height()
        ),
        ("map", 1, 4, 3)
    );
    let mut pixels = [0; 4 * 3 * 4];
    stream.read_exact(&mut pixels).unwrap();
    assert_eq!(pixels.as_slice(), color.repeat(12));
}

#[test]
fn idle_canvas_retires_during_receive_and_old_handle_closes_on_reopen() {
    exercise_idle_canvas(false);
}

#[test]
fn idle_canvas_retires_inside_poll_without_waking_guest_and_reopens() {
    exercise_idle_canvas(true);
}

#[test]
fn idle_canvas_releases_only_after_the_last_live_stream_and_counts_unacknowledged_handles() {
    let (list, _, _) = scene();
    let mut streams = Streams::fixture();
    streams.open(1, Vec::new());
    streams.open(2, Vec::new());
    assert_eq!(streams.present(&list), PRESENT_OK);
    let allocated = streams.renderer.raster_capacity();
    assert!(allocated >= 4 * 3 * 4);
    assert!(streams.retire(1));
    assert_eq!(streams.renderer.raster_capacity(), allocated);
    assert!(streams.retire(2));
    assert_eq!(streams.renderer.raster_capacity(), 0);
    assert_eq!(streams.count(), 2);
    assert_eq!(streams.present(&list), PRESENT_STREAM_FAILED);
    assert!(!streams.close(1));
    assert!(streams.close(2));
    assert_eq!(streams.count(), 0);
}
