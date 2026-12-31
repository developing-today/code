//! Contract tests for public-share serving limits, paging, rate limits, and owner concurrency (`#5802`, `#14841`).
//!
//! Exercises `id_sync::serving_limits`: limit validation and platform ceiling
//! clamping, exact snapshot partitioning via `plan_fetch` (including atomic
//! single-oversized-object handling), `RateLimiter` window transitions, and
//! `OwnerAggregateTracker` budget + concurrency enforcement.

use id_sync::serving_limits::{
    DEFAULT_MAX_BYTES_PER_FETCH, DEFAULT_MAX_OBJECTS_PER_FETCH, DEFAULT_MAX_REQUESTS_PER_MINUTE,
    FetchCap, LimitsError, OwnerAggregateLimits, OwnerAggregateTracker, RATE_WINDOW_MS,
    RateLimiter, ServingRefusal, ShareServingLimits, plan_fetch,
};

#[test]
fn limits_validation_and_platform_ceiling_clamping() {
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

    let zero_obj = ShareServingLimits {
        max_objects_per_fetch: 0,
        ..defaults
    };
    assert_eq!(
        zero_obj.validate(),
        Err(LimitsError::Zero("max_objects_per_fetch"))
    );

    let ceilings = ShareServingLimits {
        max_objects_per_fetch: 100,
        max_bytes_per_fetch: 50_000,
        max_requests_per_minute: 10,
    };
    let owner_high = ShareServingLimits {
        max_objects_per_fetch: 500,
        max_bytes_per_fetch: 20_000,
        max_requests_per_minute: 30,
    };
    let eff = ShareServingLimits::effective(Some(&owner_high), &ceilings);
    assert_eq!(eff.max_objects_per_fetch, 100);
    assert_eq!(eff.max_bytes_per_fetch, 20_000);
    assert_eq!(eff.max_requests_per_minute, 10);

    let owner_limits = OwnerAggregateLimits {
        max_objects_per_window: 0,
        max_bytes_per_window: 1_000,
        window_ms: 60_000,
        max_concurrent_fetches: 2,
    };
    assert_eq!(
        owner_limits.validate(),
        Err(LimitsError::Zero("max_objects_per_window"))
    );
}

#[test]
fn plan_fetch_partitions_snapshot_without_dropping_or_splitting_oversized_objects() {
    let limits = ShareServingLimits {
        max_objects_per_fetch: 2,
        max_bytes_per_fetch: 100,
        max_requests_per_minute: 60,
    };
    let sizes = [40_u64, 50, 250, 30, 30, 30];

    let p1 = plan_fetch(&sizes, 0, &limits);
    assert_eq!(p1.start, 0);
    assert_eq!(p1.objects, 2);
    assert_eq!(p1.bytes, 90);
    assert_eq!(p1.capped_by, Some(FetchCap::Objects));
    assert_eq!(p1.resume_from, Some(2));
    assert!(p1.is_capped());
    assert!(!p1.is_complete());
    assert_eq!(p1.end(), 2);

    // Oversized single object (250 > 100) is served alone without truncation.
    let p2 = plan_fetch(&sizes, 2, &limits);
    assert_eq!(p2.start, 2);
    assert_eq!(p2.objects, 1);
    assert_eq!(p2.bytes, 250);
    assert_eq!(p2.capped_by, Some(FetchCap::Bytes));
    assert_eq!(p2.resume_from, Some(3));
    assert_eq!(FetchCap::Bytes.name(), "bytes");
    assert_eq!(FetchCap::Objects.name(), "objects");

    let p3 = plan_fetch(&sizes, 3, &limits);
    assert_eq!(p3.objects, 2);
    assert_eq!(p3.resume_from, Some(5));

    let p4 = plan_fetch(&sizes, 5, &limits);
    assert_eq!(p4.objects, 1);
    assert_eq!(p4.bytes, 30);
    assert!(!p4.is_capped());
    assert!(p4.is_complete());
    assert_eq!(p4.resume_from, None);
    assert_eq!(p4.end(), 6);
}

#[test]
fn rate_limiter_and_owner_aggregate_tracker_enforce_windows_and_concurrency() {
    let limits = ShareServingLimits {
        max_objects_per_fetch: 10,
        max_bytes_per_fetch: 1_000,
        max_requests_per_minute: 2,
    };
    let mut rl = RateLimiter::new();
    assert_eq!(rl.remaining_requests("s1", "r1", &limits, 1_000), 2);
    assert_eq!(rl.check("s1", "r1", &limits, 1_000), Ok(()));
    assert_eq!(rl.check("s1", "r1", &limits, 2_000), Ok(()));
    assert_eq!(rl.remaining_requests("s1", "r1", &limits, 2_000), 0);

    let refused = rl.check("s1", "r1", &limits, 11_000);
    assert_eq!(
        refused,
        Err(ServingRefusal::RateLimited {
            retry_after_ms: RATE_WINDOW_MS - 10_000
        })
    );
    if let Err(err) = refused {
        assert!(err.is_rate_limited());
        assert_eq!(err.name(), "rate_limited");
        assert_eq!(err.retry_after_ms(), Some(RATE_WINDOW_MS - 10_000));
    }

    rl.prune(1_000 + RATE_WINDOW_MS);
    assert_eq!(rl.tracked_windows(), 0);
    assert_eq!(
        rl.remaining_requests("s1", "r1", &limits, 1_000 + RATE_WINDOW_MS),
        2
    );

    let owner_limits = OwnerAggregateLimits {
        max_objects_per_window: 5,
        max_bytes_per_window: 500,
        window_ms: 10_000,
        max_concurrent_fetches: 2,
    };
    let mut tracker = OwnerAggregateTracker::new(owner_limits);
    assert_eq!(tracker.begin_fetch("owner-a"), Ok(()));
    assert_eq!(tracker.begin_fetch("owner-a"), Ok(()));
    assert_eq!(
        tracker.begin_fetch("owner-a"),
        Err(ServingRefusal::OwnerConcurrencyExceeded)
    );
    assert_eq!(tracker.in_flight_count("owner-a"), 2);
    assert_eq!(tracker.remaining_concurrent_fetches("owner-a"), 0);

    tracker.end_fetch("owner-a");
    assert_eq!(tracker.in_flight_count("owner-a"), 1);
    assert_eq!(tracker.remaining_concurrent_fetches("owner-a"), 1);

    assert_eq!(tracker.charge("owner-a", 3, 300, 1_000), Ok(()));
    assert_eq!(tracker.remaining_budget("owner-a", 1_000), (2, 200));
    assert_eq!(
        tracker.charge("owner-a", 3, 100, 2_000),
        Err(ServingRefusal::OwnerAggregateExceeded)
    );
    assert_eq!(tracker.remaining_budget("owner-a", 2_000), (2, 200));
    assert_eq!(
        ServingRefusal::OwnerAggregateExceeded.name(),
        "owner_aggregate_exceeded"
    );
    assert_eq!(
        ServingRefusal::OwnerAggregateExceeded.retry_after_ms(),
        None
    );
}
