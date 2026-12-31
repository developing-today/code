//! Integration contract tests for [`id_sync::serving_limits`].
//!
//! Verifies `ShareServingLimits` clamping and validation, `plan_fetch` exact
//! snapshot partitioning, `OwnerAggregateTracker` cross-share budgets and
//! concurrency slots, and `ServingGate` layered admission + observability.
//! Refs #5802.

use id_sync::serving_limits::{
    DEFAULT_MAX_BYTES_PER_FETCH, DEFAULT_MAX_OBJECTS_PER_FETCH, DEFAULT_MAX_REQUESTS_PER_MINUTE,
    FetchCap, LimitsError, OwnerAggregateLimits, OwnerAggregateTracker, RATE_WINDOW_MS,
    RateLimiter, ServingGate, ServingRefusal, ShareServingLimits, plan_fetch,
};

const fn share_limits(objects: u64, bytes: u64, rpm: u32) -> ShareServingLimits {
    ShareServingLimits {
        max_objects_per_fetch: objects,
        max_bytes_per_fetch: bytes,
        max_requests_per_minute: rpm,
    }
}

const fn owner_limits(
    objects: u64,
    bytes: u64,
    window_ms: u64,
    concurrent: u32,
) -> OwnerAggregateLimits {
    OwnerAggregateLimits {
        max_objects_per_window: objects,
        max_bytes_per_window: bytes,
        window_ms,
        max_concurrent_fetches: concurrent,
    }
}

#[test]
fn share_and_owner_limits_validate_nonzero_and_clamp_to_ceilings() {
    let defaults = ShareServingLimits::v1_defaults();
    assert_eq!(
        defaults.max_objects_per_fetch,
        DEFAULT_MAX_OBJECTS_PER_FETCH
    );
    assert_eq!(defaults.max_bytes_per_fetch, DEFAULT_MAX_BYTES_PER_FETCH);
    assert_eq!(
        defaults.max_requests_per_minute,
        DEFAULT_MAX_REQUESTS_PER_MINUTE
    );
    assert_eq!(defaults.validate(), Ok(()));

    assert_eq!(
        share_limits(10, 0, 5).validate(),
        Err(LimitsError::Zero("max_bytes_per_fetch"))
    );
    assert_eq!(
        share_limits(10, 100, 0).validate(),
        Err(LimitsError::Zero("max_requests_per_minute"))
    );
    assert_eq!(
        owner_limits(10, 100, 60_000, 0).validate(),
        Err(LimitsError::Zero("max_concurrent_fetches"))
    );

    let ceilings = share_limits(500, 50_000, 20);
    let tuned = share_limits(1_000, 10_000, 15);
    assert_eq!(
        ShareServingLimits::effective(Some(&tuned), &ceilings),
        share_limits(500, 10_000, 15)
    );
}

#[test]
fn plan_fetch_partitions_snapshot_and_isolates_oversize_objects() {
    let sizes = [40, 40, 250, 30, 30];
    let lim = share_limits(2, 100, 60);

    let p1 = plan_fetch(&sizes, 0, &lim);
    assert_eq!((p1.start, p1.objects, p1.bytes, p1.end()), (0, 2, 80, 2));
    assert_eq!(p1.capped_by, Some(FetchCap::Objects));
    assert_eq!(p1.resume_from, Some(2));
    assert!(p1.is_capped());

    // Oversize object (250 > 100) is served alone rather than dropped or split.
    let p2 = plan_fetch(&sizes, 2, &lim);
    assert_eq!((p2.start, p2.objects, p2.bytes, p2.end()), (2, 1, 250, 3));
    assert_eq!(p2.capped_by, Some(FetchCap::Bytes));
    assert_eq!(p2.resume_from, Some(3));

    // Final two objects land exactly on max_objects_per_fetch with nothing left -> complete.
    let p3 = plan_fetch(&sizes, 3, &lim);
    assert_eq!((p3.start, p3.objects, p3.bytes, p3.end()), (3, 2, 60, 5));
    assert!(p3.is_complete());
    assert_eq!(p3.capped_by, None);
    assert_eq!(p3.resume_from, None);
}

#[test]
fn serving_gate_enforces_layered_admission_concurrency_and_pruning() -> Result<(), ServingRefusal> {
    let mut gate = ServingGate::new(owner_limits(3, 500, RATE_WINDOW_MS, 2));
    let lim = share_limits(2, 400, 2);
    let sizes = [100, 100, 100, 100];

    gate.begin_owner_fetch("owner-1")?;
    gate.begin_owner_fetch("owner-1")?;
    assert_eq!(
        gate.begin_owner_fetch("owner-1"),
        Err(ServingRefusal::OwnerConcurrencyExceeded)
    );
    assert_eq!(gate.owner_in_flight_count("owner-1"), 2);

    // First fetch consumes 2 objects / 200 bytes and 1 rate slot.
    let p1 = gate.serve_fetch("owner-1", "share-a", "reader-1", &sizes, 0, &lim, 1_000)?;
    assert_eq!(p1.objects, 2);
    assert_eq!(gate.owner_remaining_budget("owner-1", 1_000), (1, 300));
    assert_eq!(
        gate.remaining_requests("share-a", "reader-1", &lim, 1_000),
        1
    );

    // Second fetch needs 2 objects, exceeding remaining 1 object -> aggregate refusal,
    // which must NOT consume the reader's remaining rate slot.
    let agg_err = gate.serve_fetch("owner-1", "share-a", "reader-1", &sizes, 2, &lim, 1_500);
    assert_eq!(agg_err, Err(ServingRefusal::OwnerAggregateExceeded));
    assert_eq!(
        gate.remaining_requests("share-a", "reader-1", &lim, 1_500),
        1
    );

    // A 1-object fetch fits the aggregate budget and consumes the second rate slot.
    let p_small = gate.serve_fetch("owner-1", "share-a", "reader-1", &[50], 0, &lim, 2_000)?;
    assert_eq!(p_small.objects, 1);
    assert_eq!(
        gate.remaining_requests("share-a", "reader-1", &lim, 2_000),
        0
    );

    // Third fetch in the same window is rate-limited with exact retry_after_ms.
    let rl_err = gate.serve_fetch("owner-1", "share-a", "reader-1", &[50], 0, &lim, 2_500);
    assert_eq!(
        rl_err,
        Err(ServingRefusal::RateLimited {
            retry_after_ms: 1_000 + RATE_WINDOW_MS - 2_500,
        })
    );

    // After window expiry, prune drops rate window immediately, keeps owner window
    // while fetches are in flight, and drops owner window once fetches finish.
    let after_window = 1_000 + RATE_WINDOW_MS;
    gate.prune(after_window);
    assert_eq!(gate.tracked_rate_windows(), 0);
    assert_eq!(gate.tracked_owner_windows(), 1);

    gate.end_owner_fetch("owner-1");
    gate.end_owner_fetch("owner-1");
    gate.prune(after_window);
    assert_eq!(gate.tracked_owner_windows(), 0);

    // Standalone trackers expose consistent headroom queries.
    let mut tracker = OwnerAggregateTracker::new(owner_limits(5, 500, 10_000, 3));
    assert_eq!(tracker.remaining_concurrent_fetches("owner-2"), 3);
    tracker.begin_fetch("owner-2")?;
    assert_eq!(tracker.remaining_concurrent_fetches("owner-2"), 2);
    tracker.end_fetch("owner-2");

    let mut rl = RateLimiter::new();
    assert_eq!(rl.remaining_requests("share-x", "reader-x", &lim, 0), 2);
    rl.check("share-x", "reader-x", &lim, 0)?;
    assert_eq!(rl.tracked_windows(), 1);
    rl.prune(RATE_WINDOW_MS);
    assert_eq!(rl.tracked_windows(), 0);
    Ok(())
}
