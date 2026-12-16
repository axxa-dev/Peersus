use super::*;

fn serve_bad_response(mut socket: UnixStream, wrong_epoch: bool) {
    let mut prefix = [0; 4];
    socket.read_exact(&mut prefix).unwrap();
    let mut header = vec![0; u32::from_be_bytes(prefix) as usize];
    socket.read_exact(&mut header).unwrap();
    let request: Request = serde_json::from_slice(&header).unwrap();
    let mut reply = request.reply(Answer::Data { len: 8 });
    if wrong_epoch {
        reply.epoch += 1;
    }
    let header = serde_json::to_vec(&reply).unwrap();
    let mut wire = (header.len() as u32).to_be_bytes().to_vec();
    wire.extend(header);
    // Wrong epoch, or an otherwise well-formed response whose bytes vanished mid-read.
    wire.extend(b"part");
    socket.write_all(&wire).unwrap();
}

#[test]
fn invalid_or_truncated_data_is_not_a_short_read_and_old_lease_stays_dead() {
    for wrong_epoch in [true, false] {
        let (fuse, app) = UnixStream::pair().unwrap();
        let app = std::thread::spawn(move || serve_bad_response(app, wrong_epoch));
        let mut rpc = Rpc {
            socket: Some(fuse),
            epoch: 5,
            next: 0,
        };
        let request = Op::Read {
            inode: 3,
            handle: 10,
            offset: 1 << 32,
            size: 8,
        };
        assert_eq!(
            rpc.call(request.clone(), Instant::now() + DEADLINE),
            Err(Errno::EIO)
        );
        assert_eq!(
            rpc.call(request, Instant::now() + DEADLINE),
            Err(Errno::ENOTCONN)
        );
        app.join().unwrap();
    }
}

#[test]
fn provider_silence_hits_the_absolute_deadline() {
    let (fuse, _app) = UnixStream::pair().unwrap();
    let mut rpc = Rpc {
        socket: Some(fuse),
        epoch: 5,
        next: 0,
    };
    assert_eq!(
        rpc.call(
            Op::Getattr { inode: 1 },
            Instant::now() + Duration::from_millis(30)
        ),
        Err(Errno::EIO)
    );
    assert!(rpc.socket.is_none());
}

#[test]
fn directory_continuations_belong_to_an_open_handle_and_rewind_restarts() {
    let mut directories = Directories::default();
    let root = INodeNo(1);
    let first = directories.open(root).unwrap();
    let other = directories.open(root).unwrap();
    let position = directories.position(root, first).unwrap();
    assert_eq!(position.resume(2), 0);
    position.continuation = Some((2, 1000));
    assert_eq!(position.resume(2), 1000);
    assert_eq!(position.resume(0), 0);
    assert_eq!(directories.position(root, other).unwrap().resume(2), 0);
    assert!(matches!(
        directories.position(INodeNo(2), first),
        Err(Errno::ESTALE)
    ));
}
