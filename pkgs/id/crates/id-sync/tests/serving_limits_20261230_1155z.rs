//! Integration tests for `id_sync::serving_limits` clamping, validation,
//! deterministic fetch paging, per-share rate limiting, and owner aggregate
//! concurrency/budget tracking (Refs #5802).

use id_sync::serving_limits::{
    FetchCap, LimitsError, OwnerAggregateLimits, OwnerAggregateTracker, RATE_WINDOW_MS,
    RateLimiter, ServingRefusal, ShareServingLimits, plan_fetch,
};

#[test]
fn share_limits_effective_clamps_to_platform_ceilings_and_rejects_zeros() {
    let ceilings = ShareServingLimits {
        max_objects_per_fetch: 500,
        max_bytes_per_fetch: 10_000,
        max_requests_per_minute: 30,
    };
    let tuned = ShareServingLimits {
        max_objects_per_fetch: 1_000,
        max_bytes_per_fetch: 4_000,
        max_requests_per_minute: 60,
    };

    let effective = ShareServingLimits::effective(Some(&tuned), &ceilings);
    assert_eq!(effective.max_objects_per_fetch, 500);
    assert_eq!(effective.max_bytes_per_fetch, 4_000);
    assert_eq!(effective.max_requests_per_minute, 30);
    assert_eq!(effective.validate(), Ok(()));

    let zero_obj = ShareServingLimits {
        max_objects_per_fetch: 0,
        ..ceilings
    };
    assert_eq!(
        zero_obj.validate(),
        Err(LimitsError::Zero("max_objects_per_fetch"))
    );
}

#[test]
fn plan_fetch_partitions_snapshot_and_serves_oversize_object_atomically() {
    let limits = ShareServingLimits {
        max_objects_per_fetch: 2,
        max_bytes_per_fetch: 100,
        max_requests_per_minute: 10,
    };
    let sizes = [60_u64, 50, 250, 40];

    // Page 1: object 0 (60 bytes); object 1 (50) would exceed 100 bytes.
    let p1 = plan_fetch(&sizes, 0, &limits);
    assert_eq!(p1.start, 0);
    assert_eq!(p1.objects, 1);
    assert_eq!(p1.bytes, 60);
    assert_eq!(p1.capped_by, Some(FetchCap::Bytes));
    assert_eq!(p1.resume_from, Some(1));
    assert!(p1.is_capped());
    assert!(!p1.is_complete());
    assert_eq!(p1.end(), 1);
    assert_eq!(FetchCap::Bytes.name(), "bytes");

    // Page 2: object 1 (50 bytes); object 2 (250) would exceed 100 bytes.
    let p2 = plan_fetch(&sizes, 1, &limits);
    assert_eq!(p2.objects, 1);
    assert_eq!(p2.bytes, 50);
    assert_eq!(p2.capped_by, Some(FetchCap::Bytes));
    assert_eq!(p2.resume_from, Some(2));

    // Page 3: oversize object 2 (250 > 100) is served alone rather than split.
    let p3 = plan_fetch(&sizes, 2, &limits);
    assert_eq!(p3.objects, 1);
    assert_eq!(p3.bytes, 250);
    assert!(p3.is_capped());
    assert_eq!(p3.resume_from, Some(3));

    // Page 4: final object completes the snapshot.
    let p4 = plan_fetch(&sizes, 3, &limits);
    assert_eq!(p4.objects, 1);
    assert_eq!(p4.bytes, 40);
    assert!(p4.is_complete());
    assert_eq!(p4.capped_by, None);
    assert_eq!(p4.resume_from, None);
}

#[test]
fn rate_limiter_enforces_window_refusal_headroom_and_pruning() {
    let limits = ShareServingLimits {
        max_objects_per_fetch: 100,
        max_bytes_per_fetch: 10_000,
        max_requests_per_minute: 2,
    };
    let mut limiter = RateLimiter::new();
    assert_eq!(limiter.tracked_windows(), 0);
    assert_eq!(limiter.remaining_requests("s1", "r1", &limits, 1_000), 2);

    assert_eq!(limiter.check("s1", "r1", &limits, 1_000), Ok(()));
    assert_eq!(limiter.check("s1", "r1", &limits, 2_000), Ok(()));
    assert_eq!(limiter.remaining_requests("s1", "r1", &limits, 2_000), 0);

    let refused = limiter.check("s1", "r1", &limits, 11_000);
    assert_eq!(
        refused,
        Err(ServingRefusal::RateLimited {
            retry_after_ms: RATE_WINDOW_MS - 10_000,
        })
    );
    if let Err(err) = refused {
        assert!(err.is_rate_limited());
        assert_eq!(err.name(), "rate_limited");
        assert_eq!(err.retry_after_ms(), Some(RATE_WINDOW_MS - 10_000));
    }

    // After the window expires, pruning drops the window and headroom resets.
    let after_window = 1_000 + RATE_WINDOW_MS;
    assert_eq!(
        limiter.remaining_requests("s1", "r1", &limits, after_window),
        2
    );
    limiter.prune(after_window);
    assert_eq!(limiter.tracked_windows(), 0);
}

#[test]
fn owner_aggregate_tracker_enforces_concurrency_and_atomic_window_budget() {
    let limits = OwnerAggregateLimits {
        max_objects_per_window: 5,
        max_bytes_per_window: 1_000,
        window_ms: 10_000,
        max_concurrent_fetches: 2,
    };
    assert_eq!(limits.validate(), Ok(()));

    let mut tracker = OwnerAggregateTracker::new(limits);
    assert_eq!(tracker.remaining_concurrent_fetches("owner-a"), 2);
    assert_eq!(tracker.begin_fetch("owner-a"), Ok(()));
    assert_eq!(tracker.begin_fetch("owner-a"), Ok(()));
    assert_eq!(tracker.in_flight_count("owner-a"), 2);
    assert_eq!(
        tracker.begin_fetch("owner-a"),
        Err(ServingRefusal::OwnerConcurrencyExceeded)
    );
    assert_eq!(
        ServingRefusal::OwnerConcurrencyExceeded.name(),
        "owner_concurrency_exceeded"
    );

    assert_eq!(tracker.charge("owner-a", 3, 600, 1_000), Ok(()));
    assert_eq!(tracker.remaining_budget("owner-a", 1_000), (2, 400));

    // Over-ceiling charge is refused atomically without mutating remaining budget.
    assert_eq!(
        tracker.charge("owner-a", 1, 500, 2_000),
        Err(ServingRefusal::OwnerAggregateExceeded)
    );
    assert_eq!(tracker.remaining_budget("owner-a", 2_000), (2, 400));

    // Window stays retained while fetches are in flight, then prunes once drained.
    tracker.prune(20_000);
    assert_eq!(tracker.tracked_windows(), 1);
    tracker.end_fetch("owner-a");
    tracker.end_fetch("owner-a");
    assert_eq!(tracker.in_flight_count("owner-a"), 0);
    tracker.prune(20_000);
    assert_eq!(tracker.tracked_windows(), 0);
}
