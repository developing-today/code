#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_sync::serving_limits::{FetchCap, OwnerAggregateLimits, ServingRefusal, ShareServingLimits};
use id_sync::snapshot_serving::{SnapshotReadContext, SnapshotServing};

fn default_owner_limits() -> OwnerAggregateLimits {
    OwnerAggregateLimits {
        max_objects_per_window: 100,
        max_bytes_per_window: 10_000,
        window_ms: 60_000,
        max_concurrent_fetches: 1,
    }
}

#[test]
fn serve_page_paginates_snapshot_and_resumes_to_completion() {
    let ceilings = ShareServingLimits {
        max_objects_per_fetch: 2,
        max_bytes_per_fetch: 1_024,
        max_requests_per_minute: 10,
    };
    let mut serving = SnapshotServing::new(default_owner_limits(), ceilings);
    let snapshot = [b"aaa".as_slice(), b"bbb".as_slice(), b"ccc".as_slice()];
    let ctx = SnapshotReadContext {
        owner: "alice",
        share: "share-1",
        reader: "bob",
        owner_tuned_limits: None,
        now_ms: 1_000,
    };

    let page1 = serving.serve_page(&ctx, &snapshot, 0).unwrap();
    assert_eq!(page1.objects.len(), 2);
    assert_eq!(page1.fetch.capped_by, Some(FetchCap::Objects));
    assert_eq!(page1.fetch.resume_from, Some(2));

    let page2 = serving.serve_page(&ctx, &snapshot, 2).unwrap();
    assert_eq!(page2.objects.len(), 1);
    assert_eq!(page2.objects[0], b"ccc");
    assert_eq!(page2.fetch.resume_from, None);
}

#[test]
fn owner_tuned_limits_narrow_page_without_exceeding_ceiling() {
    let ceilings = ShareServingLimits {
        max_objects_per_fetch: 10,
        max_bytes_per_fetch: 1_024,
        max_requests_per_minute: 10,
    };
    let tuned = ShareServingLimits {
        max_objects_per_fetch: 1,
        max_bytes_per_fetch: 2_048,
        max_requests_per_minute: 10,
    };
    let mut serving = SnapshotServing::new(default_owner_limits(), ceilings);
    let snapshot = [b"one".as_slice(), b"two".as_slice()];
    let ctx = SnapshotReadContext {
        owner: "alice",
        share: "share-2",
        reader: "carol",
        owner_tuned_limits: Some(&tuned),
        now_ms: 2_000,
    };

    let page = serving.serve_page(&ctx, &snapshot, 0).unwrap();
    assert_eq!(page.objects.len(), 1);
    assert_eq!(page.fetch.resume_from, Some(1));
}

#[test]
fn owner_concurrency_gate_and_prune_behave_consistently() {
    let mut serving =
        SnapshotServing::new(default_owner_limits(), ShareServingLimits::v1_defaults());
    serving.begin_owner_fetch("alice").unwrap();
    assert_eq!(
        serving.begin_owner_fetch("alice"),
        Err(ServingRefusal::OwnerConcurrencyExceeded)
    );
    serving.end_owner_fetch("alice");
    serving.begin_owner_fetch("alice").unwrap();
    serving.end_owner_fetch("alice");
    serving.prune(120_000);
}
