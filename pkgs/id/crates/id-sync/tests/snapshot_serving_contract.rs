#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_sync::serving_limits::{OwnerAggregateLimits, ServingRefusal, ShareServingLimits};
use id_sync::snapshot_serving::{SnapshotReadContext, SnapshotServing};

#[test]
fn snapshot_serving_paginates_and_enforces_concurrency() {
    let owner_limits = OwnerAggregateLimits {
        max_objects_per_window: 100,
        max_bytes_per_window: 10_000,
        window_ms: 60_000,
        max_concurrent_fetches: 1,
    };
    let ceilings = ShareServingLimits {
        max_objects_per_fetch: 2,
        max_bytes_per_fetch: 1_000,
        max_requests_per_minute: 30,
    };
    let mut serving = SnapshotServing::new(owner_limits, ceilings);
    let snapshot: Vec<&[u8]> = vec![b"one", b"two", b"three"];
    let ctx = SnapshotReadContext {
        owner: "owner-1",
        share: "share-1",
        reader: "reader-1",
        owner_tuned_limits: None,
        now_ms: 1_000,
    };

    let page1 = serving.serve_page(&ctx, &snapshot, 0).unwrap();
    assert_eq!(page1.objects, &[b"one".as_slice(), b"two".as_slice()]);
    assert_eq!(page1.fetch.resume_from, Some(2));

    let page2 = serving.serve_page(&ctx, &snapshot, 2).unwrap();
    assert_eq!(page2.objects, &[b"three".as_slice()]);
    assert_eq!(page2.fetch.resume_from, None);

    serving.begin_owner_fetch("owner-1").unwrap();
    assert_eq!(
        serving.begin_owner_fetch("owner-1"),
        Err(ServingRefusal::OwnerConcurrencyExceeded)
    );
    serving.end_owner_fetch("owner-1");
}
