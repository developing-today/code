#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::holders::HeldRanges;
use id_core::swarm::{CHUNK_GROUP_BYTES, Scheduler};
use id_core::swarm_fetch::{FetchOutcome, drive_with_accounting};

#[tokio::test]
async fn disjoint_partial_holders_complete_blob_with_attributed_provenance() {
    let g = CHUNK_GROUP_BYTES;
    let blob_size = 3 * g;
    let mut sched = Scheduler::new(
        blob_size,
        vec![
            ("h-zero".to_owned(), HeldRanges::Ranges(vec![(0, g)])),
            ("h-one".to_owned(), HeldRanges::Ranges(vec![(g, 2 * g)])),
            ("h-two".to_owned(), HeldRanges::Ranges(vec![(2 * g, 3 * g)])),
        ],
    );

    let (stats, provenance) = drive_with_accounting(&mut sched, blob_size, |_, r| async move {
        (FetchOutcome::Verified, r.end - r.start)
    })
    .await;

    assert!(stats.complete);
    assert_eq!(stats.verified_groups, 3);
    assert_eq!(stats.duplicated_bytes, 0);
    assert!(
        provenance
            .iter()
            .any(|l| l == &format!("range 0-{g} <- holder h-zero"))
    );
    assert!(
        provenance
            .iter()
            .any(|l| l == &format!("range {g}-{} <- holder h-one", 2 * g))
    );
    assert!(
        provenance
            .iter()
            .any(|l| l == &format!("range {}-{} <- holder h-two", 2 * g, 3 * g))
    );
}
