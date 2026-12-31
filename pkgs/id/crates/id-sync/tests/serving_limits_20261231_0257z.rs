//! Additive contract tests for `id_sync::serving_limits` (Refs #5802).

use id_sync::serving_limits::{
    DEFAULT_MAX_BYTES_PER_FETCH, DEFAULT_MAX_OBJECTS_PER_FETCH, DEFAULT_MAX_REQUESTS_PER_MINUTE,
    FetchCap, LimitsError, OwnerAggregateLimits, OwnerAggregateTracker, RATE_WINDOW_MS,
    RateLimiter, ServingGate, ServingRefusal, ShareServingLimits, plan_fetch,
};

#[test]
fn share_and_owner_limits_validate_and_clamp_to_platform_ceilings() {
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

    let ceilings = ShareServingLimits {
        max_objects_per_fetch: 500,
        max_bytes_per_fetch: 2_000_000,
        max_requests_per_minute: 30,
    };
    let tuned = ShareServingLimits {
        max_objects_per_fetch: 1_000,
        max_bytes_per_fetch: 1_000_000,
        max_requests_per_minute: 60,
    };
    let effective = ShareServingLimits::effective(Some(&tuned), &ceilings);
    assert_eq!(effective.max_objects_per_fetch, 500);
    assert_eq!(effective.max_bytes_per_fetch, 1_000_000);
    assert_eq!(effective.max_requests_per_minute, 30);

    let zero_obj = ShareServingLimits {
        max_objects_per_fetch: 0,
        ..ceilings
    };
    assert_eq!(
        zero_obj.validate(),
        Err(LimitsError::Zero("max_objects_per_fetch"))
    );

    let zero_owner = OwnerAggregateLimits {
        max_objects_per_window: 100,
        max_bytes_per_window: 1_000,
        window_ms: 0,
        max_concurrent_fetches: 2,
    };
    assert_eq!(zero_owner.validate(), Err(LimitsError::Zero("window_ms")));
}

#[test]
fn plan_fetch_partitions_snapshot_and_serves_oversized_object_atomically() {
    let limits = ShareServingLimits {
        max_objects_per_fetch: 2,
        max_bytes_per_fetch: 100,
        max_requests_per_minute: 10,
    };
    // Object 2 (250 bytes) exceeds max_bytes_per_fetch; it must be served alone atomically.
    let sizes = [40_u64, 50, 250, 30];

    let p1 = plan_fetch(&sizes, 0, &limits);
    assert_eq!(p1.start, 0);
    assert_eq!(p1.objects, 2);
    assert_eq!(p1.bytes, 90);
    assert_eq!(p1.end(), 2);
    assert!(p1.is_capped());
    assert_eq!(p1.capped_by, Some(FetchCap::Objects));
    assert_eq!(p1.resume_from, Some(2));
    assert_eq!(FetchCap::Objects.name(), "objects");

    let p2 = plan_fetch(&sizes, 2, &limits);
    assert_eq!(p2.start, 2);
    assert_eq!(p2.objects, 1);
    assert_eq!(p2.bytes, 250);
    assert_eq!(p2.end(), 3);
    assert!(p2.is_capped());
    assert_eq!(p2.capped_by, Some(FetchCap::Bytes));
    assert_eq!(p2.resume_from, Some(3));
    assert_eq!(FetchCap::Bytes.name(), "bytes");

    let p3 = plan_fetch(&sizes, 3, &limits);
    assert_eq!(p3.start, 3);
    assert_eq!(p3.objects, 1);
    assert_eq!(p3.bytes, 30);
    assert!(p3.is_complete());
    assert!(!p3.is_empty());
    assert_eq!(p3.capped_by, None);
    assert_eq!(p3.resume_from, None);
}

#[test]
fn rate_limiter_owner_tracker_and_serving_gate_enforce_bounds_and_atomicity() {
    let share_limits = ShareServingLimits {
        max_objects_per_fetch: 5,
        max_bytes_per_fetch: 500,
        max_requests_per_minute: 2,
    };

    // RateLimiter window, headroom, refusal, and pruning.
    let mut rl = RateLimiter::new();
    assert_eq!(rl.remaining_requests("s1", "r1", &share_limits, 1_000), 2);
    assert_eq!(rl.check("s1", "r1", &share_limits, 1_000), Ok(()));
    assert_eq!(rl.check("s1", "r1", &share_limits, 1_500), Ok(()));
    assert_eq!(rl.remaining_requests("s1", "r1", &share_limits, 2_000), 0);
    let refused = rl.check("s1", "r1", &share_limits, 2_000);
    assert_eq!(
        refused,
        Err(ServingRefusal::RateLimited {
            retry_after_ms: RATE_WINDOW_MS - 1_000
        })
    );
    if let Err(err) = refused {
        assert!(err.is_rate_limited());
        assert_eq!(err.name(), "rate_limited");
        assert_eq!(err.retry_after_ms(), Some(RATE_WINDOW_MS - 1_000));
    }
    assert_eq!(rl.tracked_windows(), 1);
    rl.prune(1_000 + RATE_WINDOW_MS);
    assert_eq!(rl.tracked_windows(), 0);

    // OwnerAggregateTracker concurrency, all-or-nothing budget, and pruning.
    let owner_limits = OwnerAggregateLimits {
        max_objects_per_window: 3,
        max_bytes_per_window: 300,
        window_ms: 10_000,
        max_concurrent_fetches: 1,
    };
    let mut tracker = OwnerAggregateTracker::new(owner_limits);
    assert_eq!(tracker.remaining_concurrent_fetches("owner-a"), 1);
    assert_eq!(tracker.begin_fetch("owner-a"), Ok(()));
    assert_eq!(tracker.in_flight_count("owner-a"), 1);
    assert_eq!(
        tracker.begin_fetch("owner-a"),
        Err(ServingRefusal::OwnerConcurrencyExceeded)
    );
    assert_eq!(tracker.charge("owner-a", 2, 200, 1_000), Ok(()));
    // Over-ceiling charge fails whole without mutating remaining budget.
    assert_eq!(
        tracker.charge("owner-a", 2, 50, 1_500),
        Err(ServingRefusal::OwnerAggregateExceeded)
    );
    assert_eq!(tracker.remaining_budget("owner-a", 1_500), (1, 100));
    tracker.end_fetch("owner-a");
    assert_eq!(tracker.in_flight_count("owner-a"), 0);
    tracker.prune(11_000);
    assert_eq!(tracker.tracked_windows(), 0);

    // ServingGate: aggregate refusal must not consume a reader rate slot.
    let mut gate = ServingGate::new(owner_limits);
    let too_big = [150_u64, 150, 150];
    assert_eq!(
        gate.serve_fetch("owner-a", "s1", "r1", &too_big, 0, &share_limits, 5_000),
        Err(ServingRefusal::OwnerAggregateExceeded)
    );
    // Reader still has full 2-request rate allowance for smaller fetches.
    let small = [50_u64];
    assert!(
        gate.serve_fetch("owner-a", "s1", "r1", &small, 0, &share_limits, 5_100)
            .is_ok()
    );
    assert!(
        gate.serve_fetch("owner-a", "s1", "r1", &small, 0, &share_limits, 5_200)
            .is_ok()
    );
    assert!(matches!(
        gate.serve_fetch("owner-a", "s1", "r1", &small, 0, &share_limits, 5_300),
        Err(ServingRefusal::RateLimited { .. })
    ));
}
