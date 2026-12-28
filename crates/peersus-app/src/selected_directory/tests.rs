use super::*;
use peersus_api::filesystem::Access;
use std::{
    fs,
    os::unix::{
        fs::{FileExt, symlink},
        net::UnixListener,
    },
};

fn fixture() -> (tempfile::TempDir, PathBuf) {
    let scratch = tempfile::tempdir().unwrap();
    let shared = scratch.path().join("shared");
    fs::create_dir(&shared).unwrap();
    (scratch, shared)
}

fn read_only(path: PathBuf) -> Reader {
    Reader::new(Arc::new(Directory::select(path).unwrap()), Access::ReadOnly)
}

impl Reader {
    fn read_operation(&mut self, op: Op) -> (Answer, Vec<u8>) {
        self.execute(op, &[], &|| true)
    }
}

fn name(bytes: &[u8]) -> Name {
    Name::new(bytes.to_vec()).unwrap()
}

#[test]
fn links_and_special_files_are_never_opened() {
    let (scratch, shared) = fixture();
    let outside = scratch.path().join("outside");
    fs::write(&outside, b"not shared").unwrap();
    symlink(&outside, shared.join("symlink")).unwrap();
    fs::hard_link(&outside, shared.join("hardlink")).unwrap();
    let _socket = UnixListener::bind(shared.join("socket")).unwrap();
    let mut reader = read_only(shared);
    for component in [b"symlink".as_slice(), b"hardlink", b"socket"] {
        assert_eq!(
            reader.read_operation(Op::Lookup {
                parent: ROOT,
                name: name(component)
            }),
            (
                Answer::Error {
                    fault: Fault::Access
                },
                vec![]
            )
        );
    }
    let (answer, _) = reader.read_operation(Op::ReadDir {
        inode: ROOT,
        after: 0,
    });
    assert!(matches!(answer, Answer::Directory { entries, eof: true, .. } if entries.is_empty()));
}

#[test]
fn replaced_root_cannot_be_reopened() {
    let (scratch, shared) = fixture();
    let mut reader = read_only(shared.clone());
    fs::rename(&shared, scratch.path().join("renamed")).unwrap();
    fs::create_dir(&shared).unwrap();
    fs::write(shared.join("new-file"), b"not shared").unwrap();
    assert_eq!(
        reader
            .read_operation(Op::Lookup {
                parent: ROOT,
                name: name(b"new-file")
            })
            .0,
        Answer::Error {
            fault: Fault::Stale
        }
    );
}

#[test]
fn reading_past_four_gib_is_bounded_and_an_out_of_tree_move_invalidates_the_handle() {
    let (scratch, shared) = fixture();
    let raw = OsStr::from_bytes(b"video\xff");
    let offset = (1_u64 << 32) + 77;
    let expected = b"sparse range";
    let file = fs::File::create(shared.join(raw)).unwrap();
    file.write_all_at(expected, offset).unwrap();
    let mut reader = read_only(shared.clone());
    let (Answer::Attributes { attr }, _) = reader.read_operation(Op::Lookup {
        parent: ROOT,
        name: name(raw.as_bytes()),
    }) else {
        panic!("lookup did not return a file")
    };
    let inode = attr.inode;
    let (Answer::Opened { handle }, _) = reader.read_operation(Op::Open {
        inode,
        mode: OpenMode::Read,
        append: false,
    }) else {
        panic!("file did not open")
    };
    let read = Op::Read {
        inode,
        handle,
        offset,
        size: 32,
    };
    assert_eq!(
        reader.read_operation(read.clone()),
        (
            Answer::Data {
                len: expected.len() as u32
            },
            expected.to_vec()
        )
    );
    fs::rename(shared.join(raw), scratch.path().join("outside")).unwrap();
    fs::write(shared.join(raw), b"replacement").unwrap();
    assert_eq!(
        reader.read_operation(read),
        (
            Answer::Error {
                fault: Fault::Stale
            },
            vec![]
        )
    );
}

#[test]
fn excluded_entries_do_not_turn_a_page_into_false_eof() {
    let (_scratch, shared) = fixture();
    for index in 0..=MAX_SCANNED_PER_PAGE + 16 {
        symlink("nowhere", shared.join(format!("excluded-{index}"))).unwrap();
    }
    fs::write(shared.join("visible"), b"permitted").unwrap();
    let mut reader = read_only(shared);
    let mut after = 0;
    let mut names = Vec::new();
    for _ in 0..5 {
        let (
            Answer::Directory {
                entries, next, eof, ..
            },
            _,
        ) = reader.read_operation(Op::ReadDir { inode: ROOT, after })
        else {
            panic!("directory continuation failed")
        };
        names.extend(entries.into_iter().map(|entry| entry.name));
        if eof {
            assert_eq!(names, [name(b"visible")]);
            assert_eq!(
                reader
                    .read_operation(Op::ReadDir {
                        inode: ROOT,
                        after: next
                    })
                    .0,
                Answer::Directory {
                    parent: ROOT,
                    entries: Vec::new(),
                    next,
                    eof: true
                }
            );
            return;
        }
        assert!(next > after);
        after = next;
    }
    panic!("never reached EOF");
}

#[test]
fn continuation_is_stale_after_the_directory_changes() {
    let (_scratch, shared) = fixture();
    for i in 0..MAX_PAGE + 1 {
        fs::write(shared.join(format!("item-{i}")), []).unwrap();
    }
    let mut reader = read_only(shared.clone());
    let (
        Answer::Directory {
            next, eof: false, ..
        },
        _,
    ) = reader.read_operation(Op::ReadDir {
        inode: ROOT,
        after: 0,
    })
    else {
        panic!("expected a continuation")
    };
    // A change is seen by the directory's own timestamps, which the kernel takes from a coarse clock: a rename in the
    // same tick as the last creation leaves them as they were. Change it again until the clock has moved.
    let stamp = |path: &std::path::Path| {
        use std::os::unix::fs::MetadataExt;
        let found = fs::metadata(path).unwrap();
        (
            found.mtime(),
            found.mtime_nsec(),
            found.ctime(),
            found.ctime_nsec(),
        )
    };
    let listed = stamp(&shared);
    let (mut from, mut to) = (shared.join("item-0"), shared.join("renamed"));
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    loop {
        fs::rename(&from, &to).unwrap();
        if stamp(&shared) != listed {
            break;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "the directory's timestamps never moved"
        );
        std::mem::swap(&mut from, &mut to);
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    assert_eq!(
        reader
            .read_operation(Op::ReadDir {
                inode: ROOT,
                after: next
            })
            .0,
        Answer::Error {
            fault: Fault::Stale
        }
    );
}

#[test]
fn a_handle_observed_outside_the_root_cannot_be_brought_back_into_use() {
    let (scratch, shared) = fixture();
    let nested = shared.join("nested");
    let away = scratch.path().join("away");
    fs::create_dir(&nested).unwrap();
    fs::write(nested.join("file"), b"original").unwrap();
    let mut reader = read_only(shared);
    let (Answer::Attributes { attr: directory }, _) = reader.read_operation(Op::Lookup {
        parent: ROOT,
        name: name(b"nested"),
    }) else {
        panic!("no directory")
    };
    let (Answer::Attributes { attr: file }, _) = reader.read_operation(Op::Lookup {
        parent: directory.inode,
        name: name(b"file"),
    }) else {
        panic!("no file")
    };
    let inode = file.inode;
    let (Answer::Opened { handle }, _) = reader.read_operation(Op::Open {
        inode,
        mode: OpenMode::Read,
        append: false,
    }) else {
        panic!("no handle")
    };
    let read = Op::Read {
        inode,
        handle,
        offset: 0,
        size: 8,
    };
    fs::rename(&nested, &away).unwrap();
    assert!(matches!(
        reader.read_operation(read.clone()).0,
        Answer::Error {
            fault: Fault::NotFound | Fault::Stale
        }
    ));
    fs::rename(&away, &nested).unwrap();
    assert_eq!(
        reader.read_operation(read).0,
        Answer::Error {
            fault: Fault::Stale
        }
    );
}

#[test]
fn an_unrelated_fuse_root_is_distinct_from_a_provider_or_its_bind_alias() {
    let rows = b"10 1 0:40 / /source rw - fuse.ovnfs work rw\n\
                 11 1 0:41 / /own ro - fuse.peersus-provider peersus-provider ro\n\
                 12 1 0:41 /inside /alias ro - fuse peersus-provider ro\n\
                 13 1 0:42 / /proc rw - proc proc rw\n";
    assert_eq!(mount_allowed(rows, 10), Some(true));
    assert_eq!(mount_allowed(rows, 11), Some(false));
    assert_eq!(mount_allowed(rows, 12), Some(false));
    assert_eq!(mount_allowed(rows, 13), Some(false));
    assert_eq!(mount_allowed(rows, 14), None);
}

/// A folder of projects holds more files than are known by number at a time, and stays mounted for weeks.
#[test]
fn a_share_with_more_files_than_are_known_at_a_time_never_refuses_one() {
    let (_scratch, shared) = fixture();
    let many = shared.join("many");
    fs::create_dir(&many).unwrap();
    fs::write(shared.join("open"), b"still open").unwrap();
    for i in 0..=MAX_NODES {
        fs::File::create(many.join(i.to_string())).unwrap();
    }
    let root = Arc::new(Directory::select(shared).unwrap());
    let mut reader = Reader::new(root, Access::ReadWrite);
    let find = |reader: &mut Reader, parent: u64, file: &str| {
        let lookup = Op::Lookup {
            parent,
            name: name(file.as_bytes()),
        };
        match reader.read_operation(lookup).0 {
            Answer::Attributes { attr } => attr.inode,
            refused => panic!("{file}, with {} known: {refused:?}", reader.nodes.len()),
        }
    };
    let open = find(&mut reader, ROOT, "open");
    let (Answer::Opened { handle }, _) = reader.read_operation(Op::Open {
        inode: open,
        mode: OpenMode::Read,
        append: false,
    }) else {
        panic!("the file was not opened");
    };
    let many = find(&mut reader, ROOT, "many");
    let first = find(&mut reader, many, "0");
    for i in 1..=MAX_NODES {
        find(&mut reader, many, &i.to_string());
    }
    assert!(reader.nodes.len() <= MAX_NODES);
    assert_eq!(
        reader.read_operation(Op::Getattr { inode: first }).0,
        Answer::Error {
            fault: Fault::Stale
        },
        "the one used longest ago is let go of"
    );
    assert_ne!(
        find(&mut reader, many, "0"),
        first,
        "and is found again by its name"
    );
    assert_eq!(
        reader.read_operation(Op::Read {
            inode: open,
            handle,
            offset: 0,
            size: 64,
        }),
        (Answer::Data { len: 10 }, b"still open".to_vec()),
        "a file that is open is never let go of"
    );
    // As full as it gets: a new file finds a place too.
    let mut again = 0;
    while reader.nodes.len() < MAX_NODES {
        again += 1;
        find(&mut reader, many, &again.to_string());
    }
    let create = Op::Create {
        parent: many,
        name: name(b"new"),
        mode: OpenMode::ReadWrite,
        append: false,
        executable: false,
    };
    assert!(matches!(
        reader.read_operation(create).0,
        Answer::Created { .. }
    ));
    let widest = reader.nodes.capacity().max(reader.children.capacity());
    assert!(
        widest <= MAX_NODES,
        "a table that was full and emptied in part does not double: {widest} places"
    );
}

#[test]
fn writer_can_replace_only_confined_entries_and_open_handles_follow_its_rename() {
    let (scratch, shared) = fixture();
    let outside = scratch.path().join("outside");
    fs::write(&outside, b"private").unwrap();
    fs::hard_link(&outside, shared.join("hard")).unwrap();
    symlink(&outside, shared.join("link")).unwrap();
    fs::write(shared.join("replace"), b"old").unwrap();
    let root = Arc::new(Directory::select(shared.clone()).unwrap());
    let create = Op::Create {
        parent: ROOT,
        name: name(b"new"),
        mode: OpenMode::ReadWrite,
        append: false,
        executable: false,
    };
    let mut read_only = Reader::new(root.clone(), Access::ReadOnly);
    assert_eq!(
        read_only.execute(create.clone(), &[], &|| true).0,
        Answer::Error {
            fault: Fault::ReadOnly
        }
    );
    let mut reader = Reader::new(root, Access::ReadWrite);
    let (Answer::Created { attr, handle }, _) = reader.execute(create.clone(), &[], &|| true)
    else {
        panic!("exclusive create was refused");
    };
    assert_eq!(
        reader.execute(create, &[], &|| true).0,
        Answer::Error {
            fault: Fault::AlreadyExists
        }
    );
    for (target, expected) in [
        (b"link".as_slice(), Fault::Access),
        (b"hard", Fault::Access),
    ] {
        assert_eq!(
            reader
                .execute(
                    Op::Rename {
                        parent: ROOT,
                        name: name(b"new"),
                        new_parent: ROOT,
                        new_name: name(target),
                        replace: true
                    },
                    &[],
                    &|| true
                )
                .0,
            Answer::Error { fault: expected }
        );
    }
    assert_eq!(
        reader
            .execute(
                Op::Rename {
                    parent: ROOT,
                    name: name(b"new"),
                    new_parent: ROOT,
                    new_name: name(b"replace"),
                    replace: true
                },
                &[],
                &|| true
            )
            .0,
        Answer::Completed
    );
    let write = Op::Write {
        inode: attr.inode,
        handle,
        offset: 0,
        size: 3,
    };
    assert_eq!(
        reader.execute(write.clone(), b"bad", &|| false).0,
        Answer::Error {
            fault: Fault::Disconnected
        }
    );
    assert_eq!(fs::read(shared.join("replace")).unwrap(), b"");
    assert_eq!(
        reader.execute(write, b"new", &|| true).0,
        Answer::Written { len: 3 }
    );
    assert_eq!(fs::read(shared.join("replace")).unwrap(), b"new");
    assert_eq!(fs::read(outside).unwrap(), b"private");
}

#[test]
fn concurrent_local_replacement_does_not_turn_a_committed_rename_into_a_false_failure() {
    let (_scratch, shared) = fixture();
    fs::write(shared.join("source"), b"original").unwrap();
    fs::write(shared.join("local"), b"local process").unwrap();
    let root = Arc::new(Directory::select(shared.clone()).unwrap());
    let mut reader = Reader::new(root, Access::ReadWrite);
    let calls = std::cell::Cell::new(0);
    let live = || {
        if calls.replace(calls.get() + 1) == 1 {
            fs::rename(shared.join("local"), shared.join("source")).unwrap();
        }
        true
    };
    let result = reader.execute(
        Op::Rename {
            parent: ROOT,
            name: name(b"source"),
            new_parent: ROOT,
            new_name: name(b"destination"),
            replace: false,
        },
        &[],
        &live,
    );
    assert_eq!(result.0, Answer::Completed);
    assert_eq!(
        fs::read(shared.join("destination")).unwrap(),
        b"local process"
    );
    assert!(!shared.join("source").exists());
}
