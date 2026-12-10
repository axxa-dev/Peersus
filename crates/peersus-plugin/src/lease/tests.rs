use super::*;

#[tokio::test]
async fn closing_a_lease_wakes_its_users_and_cannot_be_undone() {
    let lease = Lease::new();
    let expired = lease.clone();
    lease.end(End::Revoked);
    lease.end(End::Disconnected);
    assert_eq!(expired.ended().await, End::Revoked);
    assert!(!lease.active());
}

#[tokio::test]
async fn stalled_writer_cannot_queue_unbounded_bytes_and_revocation_interrupts_it() {
    use tokio::io::AsyncWriteExt;
    let lease = Lease::new();
    let held = lease.clone();
    let (mut guest, local) = tokio::io::duplex(16);
    let (network, _do_not_read) = tokio::io::duplex(16);
    let (tx, rx) = tokio::io::split(network);
    // Put the correct ends in each direction; neither mock transport can hold more than 16 bytes.
    let bridge = tokio::spawn(async move { bridge(&held, local, tx, rx).await });
    assert!(
        tokio::time::timeout(
            std::time::Duration::from_millis(50),
            guest.write_all(&vec![0; 4 * BLOCK])
        )
        .await
        .is_err()
    );
    lease.end(End::Revoked);
    assert_eq!(
        tokio::time::timeout(std::time::Duration::from_secs(1), bridge)
            .await
            .unwrap()
            .unwrap(),
        End::Revoked
    );
    assert!(guest.write_all(&[0]).await.is_err());
}

#[tokio::test]
async fn guest_or_peer_eof_tears_down_both_directions() {
    use tokio::io::AsyncReadExt;
    for guest_dies in [true, false] {
        let lease = Lease::new();
        let (guest, local) = tokio::io::duplex(16);
        let (network, peer) = tokio::io::duplex(16);
        let (tx, rx) = tokio::io::split(network);
        let (dead, mut survivor) = if guest_dies {
            (guest, peer)
        } else {
            (peer, guest)
        };
        drop(dead);
        assert_eq!(bridge(&lease, local, tx, rx).await, End::Disconnected);
        assert_eq!(survivor.read(&mut [0]).await.unwrap(), 0);
    }
}
