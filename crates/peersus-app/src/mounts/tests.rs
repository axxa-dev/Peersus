use super::*;
use peersus_api::filesystem::{Answer, Op, ROOT};
use std::os::unix::fs::PermissionsExt;

#[test]
fn a_location_never_points_to_an_unprotected_slot_even_when_replaced() {
    let scratch = tempfile::tempdir().unwrap();
    let location = scratch.path().join("visible").join("shared");
    let first = Slot::prepare(scratch.path(), None).unwrap();
    let lease = Lease::new();
    let details = Mutex::new(Details::default());
    std::fs::create_dir_all(&location).unwrap();
    first
        .expose(&location, None, &lease, None, &details)
        .unwrap();
    let metadata = std::fs::metadata(&location).unwrap();
    assert_eq!(metadata.permissions().mode() & 0o777, 0);
    if !rustix::process::geteuid().is_root() {
        assert_eq!(
            std::fs::write(location.join("accidental-write"), b"data")
                .unwrap_err()
                .kind(),
            io::ErrorKind::PermissionDenied
        );
        assert_eq!(
            std::fs::read_dir(&location).unwrap_err().kind(),
            io::ErrorKind::PermissionDenied
        );
    }
    let second = Slot::prepare(scratch.path(), None).unwrap();
    lease.end(End::Revoked);
    assert!(
        second
            .expose(&location, Some(&first.mountpoint), &lease, None, &details)
            .is_err()
    );
    assert_eq!(std::fs::read_link(&location).unwrap(), first.mountpoint);
    second
        .expose(
            &location,
            Some(&first.mountpoint),
            &Lease::new(),
            None,
            &details,
        )
        .unwrap();
    assert_eq!(std::fs::read_link(&location).unwrap(), second.mountpoint);
    assert_eq!(
        std::fs::metadata(&location).unwrap().permissions().mode() & 0o777,
        0
    );
    // Let the test fixture remove its own directory after checking it as an ordinary user.
    fs::fchmod(&second.backing, Mode::RWXU).unwrap();
}

#[tokio::test]
async fn helper_or_provider_loss_closes_the_other_endpoint() {
    for lose_helper in [true, false] {
        let (bridge_helper, helper) = UnixStream::pair().unwrap();
        let (bridge_guest, guest) = UnixStream::pair().unwrap();
        let bridge = tokio::spawn(forward(bridge_helper, bridge_guest, 4, Access::ReadOnly));
        let (dead, mut surviving) = if lose_helper {
            (helper, guest)
        } else {
            (guest, helper)
        };
        drop(dead);
        assert_eq!(
            time::timeout(Duration::from_secs(1), surviving.read(&mut [0]))
                .await
                .unwrap()
                .unwrap(),
            0
        );
        assert!(bridge.await.unwrap().is_err());
    }
}

#[tokio::test]
async fn unsolicited_or_wrong_epoch_replies_are_never_returned_to_the_kernel() {
    let (bridge_helper, mut helper) = UnixStream::pair().unwrap();
    let (bridge_guest, mut guest) = UnixStream::pair().unwrap();
    let bridge = tokio::spawn(forward(bridge_helper, bridge_guest, 4, Access::ReadOnly));
    let request = Request {
        id: 1,
        epoch: 4,
        op: Op::Read {
            inode: ROOT,
            handle: 10,
            offset: 1 << 32,
            size: 15,
        },
    };
    frame::write(&mut helper, &request, MAX_HEADER)
        .await
        .unwrap();
    assert_eq!(
        frame::read::<Request>(&mut guest, MAX_HEADER)
            .await
            .unwrap(),
        request
    );
    let wrong = Response {
        epoch: 3,
        ..request.reply(Answer::Data { len: 0 })
    };
    frame::write(&mut guest, &wrong, MAX_HEADER).await.unwrap();
    assert_eq!(
        time::timeout(Duration::from_secs(1), helper.read(&mut [0]))
            .await
            .unwrap()
            .unwrap(),
        0
    );
    assert_eq!(
        bridge.await.unwrap().unwrap_err().kind(),
        io::ErrorKind::InvalidData
    );
}

#[tokio::test]
async fn pipelined_reads_cannot_exceed_the_reserved_response_window() {
    let (bridge_helper, mut helper) = UnixStream::pair().unwrap();
    let (bridge_guest, mut guest) = UnixStream::pair().unwrap();
    let bridge = tokio::spawn(forward(bridge_helper, bridge_guest, 4, Access::ReadOnly));
    let n = peersus_api::filesystem::MAX_IN_FLIGHT as u64;
    for id in 1..=n + 1 {
        let request = Request {
            id,
            epoch: 4,
            op: Op::Read {
                inode: 3,
                handle: 10,
                offset: id << 32,
                size: 2,
            },
        };
        frame::write(&mut helper, &request, MAX_HEADER)
            .await
            .unwrap();
    }
    let mut queue = Vec::new();
    for id in 1..=n {
        let request = frame::read::<Request>(&mut guest, MAX_HEADER)
            .await
            .unwrap();
        assert_eq!(request.id, id);
        queue.push(request);
    }
    assert!(
        time::timeout(Duration::from_millis(20), guest.read(&mut [0]))
            .await
            .is_err()
    );
    let arrived = queue[0].reply(Answer::Data { len: 2 });
    frame::write(&mut guest, &arrived, MAX_HEADER)
        .await
        .unwrap();
    guest.write_all(&[0x01, 0xff]).await.unwrap();
    assert_eq!(
        frame::read::<Response>(&mut helper, MAX_HEADER)
            .await
            .unwrap(),
        arrived
    );
    let mut response = [0; 2];
    helper.read_exact(&mut response).await.unwrap();
    assert_eq!(response, [0x01, 0xff]);
    assert_eq!(
        frame::read::<Request>(&mut guest, MAX_HEADER)
            .await
            .unwrap()
            .id,
        n + 1
    );
    drop(helper);
    assert!(bridge.await.unwrap().is_err());
}
