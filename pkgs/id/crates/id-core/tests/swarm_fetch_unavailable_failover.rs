#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::holders::HeldRanges;
use id_core::swarm::{CHUNK_GROUP_BYTES, Scheduler};
use id_core::swarm_fetch::{FetchOutcome, drive_to_completion};

#[tokio::test]
async fn all_unavailable_holders_terminate_cleanly_without_completion() {
    let blob_size = 2 * CHUNK_GROUP_BYTES;
    let mut sched = Scheduler::new(
        blob_size,
        vec![
            ("dead-a".to_owned(), HeldRanges::Complete),
            ("dead-b".to_owned(), HeldRanges::Complete),
        ],
    );

    let stats = drive_to_completion(&mut sched, blob_size, |_, _| async {
        FetchOutcome::Unavailable
    })
    .await;

    assert!(!stats.complete);
    assert_eq!(stats.verified_groups, 0);
    assert!(sched.uncovered().is_some());
}
