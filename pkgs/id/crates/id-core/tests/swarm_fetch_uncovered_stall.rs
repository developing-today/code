#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::holders::HeldRanges;
use id_core::swarm::{CHUNK_GROUP_BYTES, Scheduler};
use id_core::swarm_fetch::{FetchOutcome, drive_with_accounting};

#[tokio::test]
async fn pre_existing_uncovered_gap_stops_driver_before_issuing_waves() {
    let g = CHUNK_GROUP_BYTES;
    let blob_size = 3 * g;
    // Middle group [g, 2g) is held by nobody.
    let mut sched = Scheduler::new(
        blob_size,
        vec![
            ("left".to_owned(), HeldRanges::Ranges(vec![(0, g)])),
            ("right".to_owned(), HeldRanges::Ranges(vec![(2 * g, 3 * g)])),
        ],
    );

    assert!(sched.uncovered().is_some());
    let (stats, provenance) = drive_with_accounting(&mut sched, blob_size, |_, r| async move {
        (FetchOutcome::Verified, r.end - r.start)
    })
    .await;

    assert!(!stats.complete);
    assert_eq!(stats.waves, 0);
    assert_eq!(stats.verified_groups, 0);
    assert_eq!(provenance, [] as [std::string::String; 0]);
}
