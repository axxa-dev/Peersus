use super::*;
use tokio::io::AsyncReadExt;

#[tokio::test]
async fn opening_the_claim_is_not_acceptance_and_rejection_sends_no_ready_prefix() {
    for approve in [false, true] {
        let (mut owner, mut peer) = tokio::io::duplex(16);
        let (claim, local) = oneshot::channel();
        let (answer, approved) = oneshot::channel();
        let task = tokio::spawn(async move { admit_stream(&mut owner, local, approved).await });
        claim.send(42).unwrap();
        let mut bytes = [0; fs::LANE_READY.len()];
        assert!(
            tokio::time::timeout(Duration::from_millis(20), peer.read(&mut bytes))
                .await
                .is_err()
        );
        if approve {
            answer.send(()).unwrap();
            peer.read_exact(&mut bytes).await.unwrap();
            assert_eq!(&bytes, fs::LANE_READY);
            assert_eq!(task.await.unwrap(), Some(42));
        } else {
            drop(answer);
            assert_eq!(peer.read(&mut bytes).await.unwrap(), 0);
            assert_eq!(task.await.unwrap(), None);
        }
    }
}
