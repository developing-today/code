#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::holders::HeldRanges;
use id_core::swarm::{CHUNK_GROUP_BYTES, Scheduler};
use id_core::swarm_fetch::{FetchOutcome, drive_to_completion};

#[tokio::test]
async fn drive_to_completion_verifies_all_groups_for_single_and_multi_holders() {
    let blob_size = 3 * CHUNK_GROUP_BYTES;
    let mut single = Scheduler::new(blob_size, vec![("solo".to_owned(), HeldRanges::Complete)]);
    let stats = drive_to_completion(&mut single, blob_size, |_, _| async {
        FetchOutcome::Verified
    })
    .await;
    assert!(stats.complete);
    assert_eq!(stats.verified_groups, 3);
    assert!(stats.waves >= 1);
    assert_eq!(stats.duplicated_bytes, 0);

    let mut multi = Scheduler::new(
        blob_size,
        vec![
            ("h0".to_owned(), HeldRanges::Complete),
            ("h1".to_owned(), HeldRanges::Complete),
        ],
    );
    let mstats = drive_to_completion(&mut multi, blob_size, |_, _| async {
        FetchOutcome::Verified
    })
    .await;
    assert!(mstats.complete);
    assert_eq!(mstats.verified_groups, 3);
    assert_eq!(mstats.duplicated_bytes, 0);
}
