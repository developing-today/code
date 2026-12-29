//! Integration tests for `id_sync::serving_limits` covering per-share
//! snapshot pagination caps, rate limiting, owner aggregate concurrency and
//! byte/object budgets, and `ServingGate` non-charging refusal isolation.
//!
//! Refs #5802.

use id_sync::serving_limits::{
    DEFAULT_MAX_BYTES_PER_FETCH, DEFAULT_MAX_OBJECTS_PER_FETCH, DEFAULT_MAX_REQUESTS_PER_MINUTE,
    FetchCap, LimitsError, OwnerAggregateLimits, OwnerAggregateTracker, RATE_WINDOW_MS,
    RateLimiter, ServingGate, ServingRefusal, ShareServingLimits, plan_fetch,
};

#[test]
fn defaults_clamping_and_zero_validation() {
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

    // Owner-tuned values above platform ceilings clamp to platform ceilings.
    let tuned = ShareServingLimits {
        max_objects_per_fetch: DEFAULT_MAX_OBJECTS_PER_FETCH + 500,
        max_bytes_per_fetch: 1024,
        max_requests_per_minute: DEFAULT_MAX_REQUESTS_PER_MINUTE + 10,
    };
    let effective = ShareServingLimits::effective(Some(&tuned), &defaults);
    assert_eq!(
        effective.max_objects_per_fetch,
        DEFAULT_MAX_OBJECTS_PER_FETCH
    );
    assert_eq!(effective.max_bytes_per_fetch, 1024);
    assert_eq!(
        effective.max_requests_per_minute,
        DEFAULT_MAX_REQUESTS_PER_MINUTE
    );
    assert_eq!(ShareServingLimits::effective(None, &defaults), defaults);

    let zero_obj = ShareServingLimits {
        max_objects_per_fetch: 0,
        ..defaults
    };
    assert_eq!(
        zero_obj.validate(),
        Err(LimitsError::Zero("max_objects_per_fetch"))
    );

    let zero_owner = OwnerAggregateLimits {
        max_objects_per_window: 10,
        max_bytes_per_window: 1024,
        window_ms: 0,
        max_concurrent_fetches: 2,
    };
    assert_eq!(zero_owner.validate(), Err(LimitsError::Zero("window_ms")));
}

#[test]
fn plan_fetch_partitions_snapshot_exactly_and_preserves_atomic_oversized_objects() {
    let limits = ShareServingLimits {
        max_objects_per_fetch: 2,
        max_bytes_per_fetch: 100,
        max_requests_per_minute: 10,
    };
    // Object 2 (250 bytes) exceeds max_bytes_per_fetch and must be served alone.
    let sizes = [40, 50, 250, 30, 30, 30];

    let p0 = plan_fetch(&sizes, 0, &limits);
    assert_eq!(p0.start, 0);
    assert_eq!(p0.objects, 2);
    assert_eq!(p0.bytes, 90);
    assert_eq!(p0.end(), 2);
    assert!(p0.is_capped());
    assert!(!p0.is_complete());
    assert!(!p0.is_empty());
    assert_eq!(p0.capped_by, Some(FetchCap::Objects));
    assert_eq!(p0.resume_from, Some(2));
    assert_eq!(FetchCap::Objects.name(), "objects");
    assert_eq!(FetchCap::Bytes.name(), "bytes");

    // Atomic oversized object served alone, still marked capped by Bytes because more follow.
    let p1 = plan_fetch(&sizes, 2, &limits);
    assert_eq!(p1.start, 2);
    assert_eq!(p1.objects, 1);
    assert_eq!(p1.bytes, 250);
    assert_eq!(p1.end(), 3);
    assert_eq!(p1.capped_by, Some(FetchCap::Bytes));
    assert_eq!(p1.resume_from, Some(3));

    let p2 = plan_fetch(&sizes, 3, &limits);
    assert_eq!(p2.objects, 2);
    assert_eq!(p2.bytes, 60);
    assert_eq!(p2.resume_from, Some(5));

    let p3 = plan_fetch(&sizes, 5, &limits);
    assert_eq!(p3.objects, 1);
    assert_eq!(p3.bytes, 30);
    assert!(p3.is_complete());
    assert!(!p3.is_capped());
    assert_eq!(p3.resume_from, None);

    // Past-the-end resume produces an empty complete page.
    let empty = plan_fetch(&sizes, 99, &limits);
    assert!(empty.is_empty());
    assert!(empty.is_complete());
}

#[test]
fn rate_limiter_window_expiry_and_pruning() {
    let limits = ShareServingLimits {
        max_objects_per_fetch: 10,
        max_bytes_per_fetch: 1000,
        max_requests_per_minute: 2,
    };
    let mut limiter = RateLimiter::new();
    assert_eq!(limiter.tracked_windows(), 0);
    assert_eq!(limiter.remaining_requests("s1", "r1", &limits, 1_000), 2);

    assert_eq!(limiter.check("s1", "r1", &limits, 1_000), Ok(()));
    assert_eq!(limiter.check("s1", "r1", &limits, 1_500), Ok(()));
    assert_eq!(limiter.remaining_requests("s1", "r1", &limits, 1_500), 0);

    let refused = limiter.check("s1", "r1", &limits, 2_000);
    assert_eq!(
        refused,
        Err(ServingRefusal::RateLimited {
            retry_after_ms: RATE_WINDOW_MS - 1_000,
        })
    );
    if let Err(r) = refused {
        assert!(r.is_rate_limited());
        assert_eq!(r.name(), "rate_limited");
        assert_eq!(r.retry_after_ms(), Some(RATE_WINDOW_MS - 1_000));
    }

    // Pruning after window expiry evicts the stale entry and restores quota.
    limiter.prune(1_000 + RATE_WINDOW_MS);
    assert_eq!(limiter.tracked_windows(), 0);
    assert_eq!(
        limiter.check("s1", "r1", &limits, 1_000 + RATE_WINDOW_MS),
        Ok(())
    );
}

#[test]
fn serving_gate_aggregate_refusal_preserves_reader_rate_quota_and_tracks_concurrency() {
    let owner_limits = OwnerAggregateLimits {
        max_objects_per_window: 10,
        max_bytes_per_window: 100,
        window_ms: 60_000,
        max_concurrent_fetches: 1,
    };
    let share_limits = ShareServingLimits {
        max_objects_per_fetch: 5,
        max_bytes_per_fetch: 80,
        max_requests_per_minute: 2,
    };
    let mut gate = ServingGate::new(owner_limits);

    // First fetch consumes 60 bytes of the owner's 100-byte window budget and 1 rate slot.
    let first = gate.serve_fetch(
        "owner-1",
        "share-a",
        "reader-1",
        &[30, 30],
        0,
        &share_limits,
        5_000,
    );
    assert!(first.is_ok());
    assert_eq!(gate.owner_remaining_budget("owner-1", 5_000), (8, 40));
    assert_eq!(
        gate.remaining_requests("share-a", "reader-1", &share_limits, 5_000),
        1
    );

    // Second fetch needs 50 bytes (> 40 remaining) -> OwnerAggregateExceeded,
    // and reader-1's remaining rate slot must remain untouched at 1.
    let refused = gate.serve_fetch(
        "owner-1",
        "share-a",
        "reader-1",
        &[50],
        0,
        &share_limits,
        5_100,
    );
    assert_eq!(refused, Err(ServingRefusal::OwnerAggregateExceeded));
    if let Err(r) = refused {
        assert_eq!(r.name(), "owner_aggregate_exceeded");
        assert_eq!(r.retry_after_ms(), None);
        assert!(!r.is_rate_limited());
    }
    assert_eq!(
        gate.remaining_requests("share-a", "reader-1", &share_limits, 5_100),
        1
    );

    // Concurrency ceiling allows 1 in-flight fetch and rejects a 2nd until end_owner_fetch.
    assert_eq!(gate.begin_owner_fetch("owner-1"), Ok(()));
    assert_eq!(gate.owner_in_flight_count("owner-1"), 1);
    assert_eq!(
        gate.begin_owner_fetch("owner-1"),
        Err(ServingRefusal::OwnerConcurrencyExceeded)
    );
    gate.end_owner_fetch("owner-1");
    assert_eq!(gate.owner_in_flight_count("owner-1"), 0);

    // Prune after window expires clears both rate and owner windows.
    gate.prune(5_000 + 60_000);
    assert_eq!(gate.tracked_rate_windows(), 0);
    assert_eq!(gate.tracked_owner_windows(), 0);

    let mut tracker = OwnerAggregateTracker::new(owner_limits);
    assert_eq!(tracker.remaining_concurrent_fetches("owner-1"), 1);
    assert_eq!(tracker.begin_fetch("owner-1"), Ok(()));
    assert_eq!(tracker.remaining_concurrent_fetches("owner-1"), 0);
    tracker.end_fetch("owner-1");
    assert_eq!(tracker.remaining_concurrent_fetches("owner-1"), 1);
}
