//! Integration tests for `id_sync::serving_limits` (Refs #5802, Refs #14841).
//!
//! Verifies `ShareServingLimits` clamping and zero validation, `plan_fetch`
//! pagination and atomic oversized-object semantics, `RateLimiter` windowing,
//! headroom, and pruning, and `OwnerAggregateTracker` concurrency/budget checks.

use id_sync::serving_limits::{
    DEFAULT_MAX_BYTES_PER_FETCH, DEFAULT_MAX_OBJECTS_PER_FETCH, DEFAULT_MAX_REQUESTS_PER_MINUTE,
    FetchCap, LimitsError, OwnerAggregateLimits, OwnerAggregateTracker, RATE_WINDOW_MS,
    RateLimiter, ServingRefusal, ShareServingLimits, plan_fetch,
};

#[test]
fn share_limits_defaults_clamping_and_validation() {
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
        max_bytes_per_fetch: 10_000_000,
        max_requests_per_minute: 30,
    };
    let owner_tuned = ShareServingLimits {
        max_objects_per_fetch: 1_000,   // clamped to 500
        max_bytes_per_fetch: 5_000_000, // kept below ceiling
        max_requests_per_minute: 90,    // clamped to 30
    };
    let eff = ShareServingLimits::effective(Some(&owner_tuned), &ceilings);
    assert_eq!(eff.max_objects_per_fetch, 500);
    assert_eq!(eff.max_bytes_per_fetch, 5_000_000);
    assert_eq!(eff.max_requests_per_minute, 30);

    // Zero limits are rejected by field name.
    assert_eq!(
        ShareServingLimits {
            max_objects_per_fetch: 0,
            ..ceilings
        }
        .validate(),
        Err(LimitsError::Zero("max_objects_per_fetch"))
    );
    assert_eq!(
        ShareServingLimits {
            max_bytes_per_fetch: 0,
            ..ceilings
        }
        .validate(),
        Err(LimitsError::Zero("max_bytes_per_fetch"))
    );
    assert_eq!(
        ShareServingLimits {
            max_requests_per_minute: 0,
            ..ceilings
        }
        .validate(),
        Err(LimitsError::Zero("max_requests_per_minute"))
    );
}

#[test]
fn plan_fetch_partitions_snapshot_without_truncating_oversized_objects() {
    let limits = ShareServingLimits {
        max_objects_per_fetch: 2,
        max_bytes_per_fetch: 100,
        max_requests_per_minute: 60,
    };
    // Object 0 (60) + Object 1 (50) would exceed 100 bytes -> capped by Bytes at idx 1.
    // Object 1 (50) + Object 2 (40) fits within 2 objects and 90 bytes -> capped by Objects at idx 3.
    // Object 3 (250) exceeds max_bytes_per_fetch alone -> served atomically in its own page.
    let sizes = [60_u64, 50, 40, 250, 10];

    let p1 = plan_fetch(&sizes, 0, &limits);
    assert_eq!(p1.start, 0);
    assert_eq!(p1.objects, 1);
    assert_eq!(p1.bytes, 60);
    assert_eq!(p1.end(), 1);
    assert!(p1.is_capped());
    assert!(!p1.is_complete());
    assert_eq!(p1.capped_by, Some(FetchCap::Bytes));
    assert_eq!(FetchCap::Bytes.name(), "bytes");
    assert_eq!(p1.resume_from, Some(1));

    let p2 = plan_fetch(&sizes, 1, &limits);
    assert_eq!(p2.start, 1);
    assert_eq!(p2.objects, 2);
    assert_eq!(p2.bytes, 90);
    assert_eq!(p2.end(), 3);
    assert_eq!(p2.capped_by, Some(FetchCap::Objects));
    assert_eq!(FetchCap::Objects.name(), "objects");
    assert_eq!(p2.resume_from, Some(3));

    // Oversized object is served alone and still reports capped because object 4 remains.
    let p3 = plan_fetch(&sizes, 3, &limits);
    assert_eq!(p3.start, 3);
    assert_eq!(p3.objects, 1);
    assert_eq!(p3.bytes, 250);
    assert_eq!(p3.capped_by, Some(FetchCap::Bytes));
    assert_eq!(p3.resume_from, Some(4));

    let p4 = plan_fetch(&sizes, 4, &limits);
    assert_eq!(p4.start, 4);
    assert_eq!(p4.objects, 1);
    assert_eq!(p4.bytes, 10);
    assert!(p4.is_complete());
    assert!(!p4.is_capped());
    assert_eq!(p4.capped_by, None);
    assert_eq!(p4.resume_from, None);

    // Starting past the end yields an empty complete page.
    let p5 = plan_fetch(&sizes, 5, &limits);
    assert!(p5.is_empty());
    assert!(p5.is_complete());
}

#[test]
fn rate_limiter_tracks_headroom_enforces_retry_after_and_prunes_expired() {
    let limits = ShareServingLimits {
        max_objects_per_fetch: 10,
        max_bytes_per_fetch: 1024,
        max_requests_per_minute: 2,
    };
    let mut limiter = RateLimiter::new();
    assert_eq!(limiter.tracked_windows(), 0);
    assert_eq!(
        limiter.remaining_requests("share-a", "reader-1", &limits, 1_000),
        2
    );

    assert_eq!(limiter.check("share-a", "reader-1", &limits, 1_000), Ok(()));
    assert_eq!(
        limiter.remaining_requests("share-a", "reader-1", &limits, 1_000),
        1
    );
    assert_eq!(
        limiter.check("share-a", "reader-1", &limits, 10_000),
        Ok(())
    );
    assert_eq!(
        limiter.remaining_requests("share-a", "reader-1", &limits, 10_000),
        0
    );

    // Third request in same window is refused with remaining delay until window opens.
    let err = limiter.check("share-a", "reader-1", &limits, 25_000);
    assert_eq!(
        err,
        Err(ServingRefusal::RateLimited {
            retry_after_ms: 1_000 + RATE_WINDOW_MS - 25_000
        })
    );
    if let Err(refusal) = err {
        assert!(refusal.is_rate_limited());
        assert_eq!(refusal.name(), "rate_limited");
        assert_eq!(refusal.retry_after_ms(), Some(36_000));
    }

    // Distinct reader on same share is unaffected.
    assert_eq!(
        limiter.check("share-a", "reader-2", &limits, 25_000),
        Ok(())
    );
    assert_eq!(limiter.tracked_windows(), 2);

    // Once reader-1's window expires, headroom resets and prune evicts only expired entries.
    let t_after_r1 = 1_000 + RATE_WINDOW_MS;
    assert_eq!(
        limiter.remaining_requests("share-a", "reader-1", &limits, t_after_r1),
        2
    );
    limiter.prune(t_after_r1);
    assert_eq!(limiter.tracked_windows(), 1);
}

#[test]
fn owner_aggregate_tracker_enforces_concurrency_and_validates_limits() {
    let agg_limits = OwnerAggregateLimits {
        max_objects_per_window: 100,
        max_bytes_per_window: 4096,
        window_ms: 60_000,
        max_concurrent_fetches: 2,
    };
    assert_eq!(agg_limits.validate(), Ok(()));
    assert_eq!(
        OwnerAggregateLimits {
            max_concurrent_fetches: 0,
            ..agg_limits
        }
        .validate(),
        Err(LimitsError::Zero("max_concurrent_fetches"))
    );

    let mut tracker = OwnerAggregateTracker::new(agg_limits);
    assert_eq!(tracker.limits(), &agg_limits);
    assert_eq!(tracker.in_flight_count("owner-1"), 0);
    assert_eq!(tracker.remaining_concurrent_fetches("owner-1"), 2);
    assert_eq!(tracker.remaining_budget("owner-1", 0), (100, 4096));

    assert_eq!(tracker.begin_fetch("owner-1"), Ok(()));
    assert_eq!(tracker.begin_fetch("owner-1"), Ok(()));
    assert_eq!(tracker.in_flight_count("owner-1"), 2);
    assert_eq!(tracker.remaining_concurrent_fetches("owner-1"), 0);

    let overflow = tracker.begin_fetch("owner-1");
    assert_eq!(overflow, Err(ServingRefusal::OwnerConcurrencyExceeded));
    if let Err(refusal) = overflow {
        assert!(!refusal.is_rate_limited());
        assert_eq!(refusal.name(), "owner_concurrency_exceeded");
        assert_eq!(refusal.retry_after_ms(), None);
    }

    tracker.end_fetch("owner-1");
    assert_eq!(tracker.in_flight_count("owner-1"), 1);
    assert_eq!(tracker.remaining_concurrent_fetches("owner-1"), 1);
    assert_eq!(tracker.begin_fetch("owner-1"), Ok(()));
    tracker.prune(120_000);
    assert_eq!(tracker.tracked_windows(), 0);
}
