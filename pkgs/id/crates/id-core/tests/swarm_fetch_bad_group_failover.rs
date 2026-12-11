#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::holders::HeldRanges;
use id_core::swarm::{CHUNK_GROUP_BYTES, Scheduler};
use id_core::swarm_fetch::{FetchOutcome, drive_with_accounting};

#[tokio::test]
async fn bad_group_from_corrupt_holder_fails_over_to_healthy_holder() {
    let blob_size = 3 * CHUNK_GROUP_BYTES;
    let mut sched = Scheduler::new(
        blob_size,
        vec![
            ("bad".to_owned(), HeldRanges::Complete),
            ("good".to_owned(), HeldRanges::Complete),
        ],
    );

    let (stats, provenance) =
        drive_with_accounting(&mut sched, blob_size, |holder, range| async move {
            if holder == 0 {
                (FetchOutcome::BadGroup, range.end - range.start)
            } else {
                (FetchOutcome::Verified, range.end - range.start)
            }
        })
        .await;

    assert!(stats.complete);
    assert_eq!(stats.verified_groups, 3);
    assert_eq!(provenance.len(), 3);
    assert!(
        provenance
            .iter()
            .all(|line| line.ends_with("<- holder good")),
        "corrupt holder must not appear in provenance: {provenance:?}"
    );
}
