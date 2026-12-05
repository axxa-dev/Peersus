use peersus_api::filesystem::*;

#[test]
fn paths_preserve_raw_linux_names_without_admitting_traversal() {
    let good = Name::new(vec![b'a', 0xff]).unwrap();
    let encoded = peersus_api::serde_json::to_vec(&good).unwrap();
    assert_eq!(
        peersus_api::serde_json::from_slice::<Name>(&encoded).unwrap(),
        good
    );
    for value in [b"".as_slice(), b".", b"..", b"a/b", b"a\0b"] {
        assert!(Name::new(value.to_vec()).is_err());
        let encoded = peersus_api::serde_json::to_vec(value).unwrap();
        assert!(peersus_api::serde_json::from_slice::<Name>(&encoded).is_err());
    }
    assert!(Name::new(vec![b'x'; 256]).is_err());
}

#[test]
fn read_requests_and_replies_must_match_size_epoch_and_operation() {
    let request = Request {
        id: 2,
        epoch: 5,
        op: Op::Read {
            inode: 4,
            handle: 2,
            offset: 1 << 33,
            size: 32,
        },
    };
    assert!(request.valid());
    assert!(
        !Request {
            op: Op::Read {
                inode: 4,
                handle: 2,
                offset: u64::MAX,
                size: 1
            },
            ..request.clone()
        }
        .valid()
    );
    assert!(
        !Request {
            op: Op::Read {
                inode: 4,
                handle: 2,
                offset: 0,
                size: MAX_READ + 1
            },
            ..request.clone()
        }
        .valid()
    );
    let response = request.reply(Answer::Data { len: 32 });
    assert!(response.matches(&request));
    assert!(
        !Response {
            epoch: 6,
            ..response.clone()
        }
        .matches(&request)
    );
    assert!(
        !Response {
            id: 3,
            ..response.clone()
        }
        .matches(&request)
    );
    assert!(!request.reply(Answer::Data { len: 33 }).matches(&request));
    assert!(!request.reply(Answer::Released).matches(&request));
}

#[test]
fn directory_pages_cannot_loop_disguise_eof_or_repeat_names() {
    let request = Request {
        id: 1,
        epoch: 2,
        op: Op::ReadDir {
            inode: ROOT,
            after: 12,
        },
    };
    let attr = Attr {
        inode: 3,
        kind: Kind::File,
        size: 1,
        blocks: 1,
        modified: Timestamp {
            seconds: 0,
            nanos: 0,
        },
        accessed: Timestamp {
            seconds: 0,
            nanos: 0,
        },
        changed: Timestamp {
            seconds: 0,
            nanos: 0,
        },
        executable: true,
    };
    let entry = Entry {
        name: Name::new(b"data".to_vec()).unwrap(),
        attr,
        cookie: 13,
    };
    let page = |entries, next, eof| {
        request.reply(Answer::Directory {
            parent: ROOT,
            entries,
            next,
            eof,
        })
    };
    assert!(page(vec![entry.clone()], 13, false).matches(&request));
    assert!(page(vec![], 13, false).matches(&request));
    assert!(!page(vec![], 12, false).matches(&request));
    assert!(
        !page(
            vec![Entry {
                cookie: 12,
                ..entry.clone()
            }],
            12,
            true
        )
        .matches(&request)
    );
    assert!(
        !page(
            vec![
                entry.clone(),
                Entry {
                    cookie: 14,
                    ..entry
                }
            ],
            14,
            true
        )
        .matches(&request)
    );
}

#[test]
fn writes_match_only_bounded_nonempty_binary_payloads_and_real_progress() {
    let request = Request {
        id: 2,
        epoch: 5,
        op: Op::Write {
            inode: 4,
            handle: 2,
            offset: 1 << 33,
            size: MAX_WRITE,
        },
    };
    assert!(request.valid());
    assert_eq!(request.data_len(), MAX_WRITE as usize);
    for (offset, size) in [(0, 0), (0, MAX_WRITE + 1), (i64::MAX as u64, 1)] {
        let invalid = Op::Write {
            inode: 4,
            handle: 2,
            offset,
            size,
        };
        assert!(
            !Request {
                op: invalid,
                ..request.clone()
            }
            .valid()
        );
    }
    for len in [0, MAX_WRITE + 1] {
        assert!(!request.reply(Answer::Written { len }).matches(&request));
    }
    let partial = request.reply(Answer::Written { len: 8 });
    assert!(partial.matches(&request));
    assert_eq!(partial.data_len(), 0);
    assert!(!request.reply(Answer::Data { len: 8 }).matches(&request));
}

#[test]
fn mount_admission_describes_an_optional_distinct_replaced_mount() {
    use peersus_api::serde_json::{self, json};
    let reply = MountStart {
        mount: 10,
        epoch: 11,
        claim: 12,
        saved: None,
        access: Access::ReadWrite,
        replaces: Some(5),
    };
    assert!(reply.valid());
    let value = serde_json::to_value(&reply).unwrap();
    assert_eq!(
        value,
        json!({
            "mount":10, "epoch":11, "claim":12, "saved":null, "access":"read-write", "replaces":5,
        })
    );
    assert_eq!(serde_json::from_value::<MountStart>(value).unwrap(), reply);
    for replaces in [Some(0), Some(10)] {
        assert!(
            !MountStart {
                replaces,
                ..reply.clone()
            }
            .valid()
        );
    }
    let first = MountStart {
        replaces: None,
        ..reply
    };
    assert!(first.valid());
    assert_eq!(
        serde_json::to_value(first).unwrap()["replaces"],
        serde_json::Value::Null
    );
}
