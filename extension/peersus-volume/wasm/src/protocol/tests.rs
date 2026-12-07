use super::*;
use std::collections::VecDeque;

#[derive(Default)]
struct Fragments {
    buffer: VecDeque<u8>,
    limit: usize,
}

impl Data for Fragments {
    fn open(&mut self, _: u64) -> FResult<Handle> {
        Ok(3)
    }
    fn close(&mut self, _: Handle) {
        self.buffer.clear();
    }
    fn read(&mut self, _: Handle, into: &mut [u8]) -> FResult<usize> {
        let count = into.len().min(self.limit).min(self.buffer.len());
        for byte in &mut into[..count] {
            *byte = self.buffer.pop_front().unwrap();
        }
        Ok(count)
    }
    fn write(&mut self, _: Handle, bytes: &[u8]) -> FResult<usize> {
        let count = bytes.len().min(self.limit);
        self.buffer.extend(&bytes[..count]);
        Ok(count)
    }
}

#[test]
fn a_split_binary_reply_is_returned_only_after_its_entire_body() {
    let mut pipe = Pipe::new(3, Wire::Peer, None);
    let mut io = Fragments {
        limit: 3,
        ..Default::default()
    };
    let bytes = [0, 255, 14, 0, 1];
    let request = fs::Request {
        id: 5,
        epoch: 3,
        op: fs::Op::Read {
            inode: 4,
            handle: 2,
            offset: 1 << 33,
            size: 5,
        },
    };
    send(
        &mut io,
        3,
        &Packet::Result {
            response: request.reply(fs::Answer::Data { len: 5 }),
        },
        &bytes,
    )
    .unwrap();
    for _ in 0..100 {
        if let Some(Item::Frame(Message::Peer(Packet::Result { response }), read)) =
            pipe.receive(&mut io).unwrap()
        {
            assert!(response.matches(&request));
            assert_eq!(read, bytes);
            assert!(io.buffer.is_empty());
            return;
        }
    }
    panic!("a complete checked read was never produced");
}

#[test]
fn an_oversize_prefix_does_not_read_or_allocate_a_payload() {
    let mut pipe = Pipe::new(3, Wire::Mount, None);
    let mut io = Fragments {
        limit: usize::MAX,
        ..Default::default()
    };
    io.buffer.extend(u32::MAX.to_be_bytes());
    io.buffer.extend(b"unread");
    assert!(pipe.receive(&mut io).is_err());
    assert_eq!(io.buffer, b"unread".as_slice());
}

#[test]
fn losing_the_directory_in_the_middle_of_a_ready_prefix_is_not_ready() {
    let mut pipe = Pipe::new(3, Wire::Directory, Some(fs::LANE_READY));
    let mut io = Fragments {
        limit: 2,
        ..Default::default()
    };
    let handle = io.open(44).unwrap();
    io.write(handle, b"PS").unwrap();
    assert!(pipe.receive(&mut io).unwrap().is_none());
    io.close(handle);
    assert!(pipe.receive(&mut io).is_err());
}

#[test]
fn a_catalogue_cannot_offer_one_volume_twice() {
    let ad = Offered {
        id: VolumeId::try_from("a".repeat(64)).unwrap(),
        label: "Data".into(),
        access: fs::Access::ReadOnly,
    };
    assert!(valid_catalog(std::slice::from_ref(&ad)));
    assert!(!valid_catalog(&[ad.clone(), ad]));
}

#[test]
fn the_mount_adapter_request_keeps_the_full_read_offset() {
    let mut pipe = Pipe::new(4, Wire::Mount, None);
    let mut io = Fragments {
        limit: usize::MAX,
        ..Default::default()
    };
    let request = fs::Request {
        id: 5,
        epoch: 15,
        op: fs::Op::Read {
            inode: 4,
            handle: 2,
            offset: 1 << 33,
            size: 5,
        },
    };
    send(&mut io, 4, &request, &[]).unwrap();
    assert!(pipe.receive(&mut io).unwrap().is_none());
    let Some(Item::Frame(Message::Mount(got), bytes)) = pipe.receive(&mut io).unwrap() else {
        panic!("no request")
    };
    assert_eq!(got, request);
    assert!(bytes.is_empty());
}

#[test]
fn write_payload_is_framed_separately_and_bounded_before_allocation() {
    let mut pipe = Pipe::new(4, Wire::Peer, None);
    let mut io = Fragments {
        limit: 3,
        ..Default::default()
    };
    let data = b"\xff\0abc";
    let mut request = fs::Request {
        id: 1,
        epoch: 5,
        op: fs::Op::Write {
            inode: 3,
            handle: 10,
            offset: 1 << 32,
            size: 5,
        },
    };
    send(
        &mut io,
        4,
        &Packet::Operation {
            request: request.clone(),
        },
        data,
    )
    .unwrap();
    let mut received = None;
    for _ in 0..200 {
        if let Some(Item::Frame(Message::Peer(Packet::Operation { request }), bytes)) =
            pipe.receive(&mut io).unwrap()
        {
            received = Some((request, bytes));
            break;
        }
    }
    assert_eq!(received, Some((request.clone(), data.to_vec())));
    let packet = Packet::Operation {
        request: request.clone(),
    };
    assert!(send(&mut io, 4, &packet, &data[..4]).is_err());
    assert!(send(&mut io, 4, &Packet::Catalog, data).is_err());
    assert!(
        io.buffer.is_empty(),
        "a malformed outgoing frame wrote a partial header"
    );
    request.op = fs::Op::Write {
        inode: 3,
        handle: 10,
        offset: 0,
        size: fs::MAX_WRITE + 1,
    };
    let invalid = serde_json::to_vec(&Packet::Operation { request }).unwrap();
    io.buffer
        .extend(u32::try_from(invalid.len()).unwrap().to_be_bytes());
    io.buffer.extend(invalid);
    io.buffer.extend(b"not admitted");
    assert!((0..200).any(|_| pipe.receive(&mut io).is_err()));
    assert_eq!(io.buffer, b"not admitted".as_slice());
}
