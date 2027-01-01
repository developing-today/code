#![forbid(unsafe_code)]
//! Integration contract tests for `id_sync::serving_limits` (#5802, #14841).
//!
//! Refs #5802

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

    let ceilings = ShareServingLimits {
        max_objects_per_fetch: 500,
        max_bytes_per_fetch: 10_000,
        max_requests_per_minute: 30,
    };
    let owner_tuned = ShareServingLimits {
        max_objects_per_fetch: 1_000, // above ceiling -> clamped
        max_bytes_per_fetch: 4_000,   // below ceiling -> kept
        max_requests_per_minute: 60,  // above ceiling -> clamped
    };
    let effective = ShareServingLimits::effective(Some(&owner_tuned), &ceilings);
    assert_eq!(
        effective,
        ShareServingLimits {
            max_objects_per_fetch: 500,
            max_bytes_per_fetch: 4_000,
            max_requests_per_minute: 30,
        }
    );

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

    let owner_limits = OwnerAggregateLimits {
        max_objects_per_window: 100,
        max_bytes_per_window: 10_000,
        window_ms: 60_000,
        max_concurrent_fetches: 4,
    };
    assert_eq!(owner_limits.validate(), Ok(()));
    assert_eq!(
        OwnerAggregateLimits {
            window_ms: 0,
            ..owner_limits
        }
        .validate(),
        Err(LimitsError::Zero("window_ms"))
    );
    assert_eq!(
        OwnerAggregateLimits {
            max_concurrent_fetches: 0,
            ..owner_limits
        }
        .validate(),
        Err(LimitsError::Zero("max_concurrent_fetches"))
    );
}

#[test]
fn plan_fetch_partitions_cleanly_and_preserves_atomic_oversize_objects() {
    let limits = ShareServingLimits {
        max_objects_per_fetch: 2,
        max_bytes_per_fetch: 80,
        max_requests_per_minute: 10,
    };
    let sizes = [30u64, 40, 50, 20];

    let p0 = plan_fetch(&sizes, 0, &limits);
    assert_eq!(p0.start, 0);
    assert_eq!(p0.objects, 2);
    assert_eq!(p0.bytes, 70);
    assert_eq!(p0.end(), 2);
    assert!(p0.is_capped());
    assert!(!p0.is_complete());
    assert_eq!(p0.capped_by, Some(FetchCap::Objects));
    assert_eq!(FetchCap::Objects.name(), "objects");
    assert_eq!(p0.resume_from, Some(2));

    let p1 = plan_fetch(&sizes, 2, &limits);
    assert_eq!(p1.start, 2);
    assert_eq!(p1.objects, 2);
    assert_eq!(p1.bytes, 70);
    assert!(p1.is_complete());
    assert_eq!(p1.capped_by, None);
    assert_eq!(p1.resume_from, None);

    // Oversize single object is served whole without splitting, then resumes.
    let oversize = [200u64, 10];
    let o0 = plan_fetch(&oversize, 0, &limits);
    assert_eq!(o0.objects, 1);
    assert_eq!(o0.bytes, 200);
    assert_eq!(o0.capped_by, Some(FetchCap::Bytes));
    assert_eq!(FetchCap::Bytes.name(), "bytes");
    assert_eq!(o0.resume_from, Some(1));

    let o1 = plan_fetch(&oversize, 1, &limits);
    assert_eq!(o1.objects, 1);
    assert_eq!(o1.bytes, 10);
    assert!(o1.is_complete());
}

#[test]
fn rate_limiter_enforces_fixed_window_and_prunes_expired() {
    let mut limiter = RateLimiter::new();
    let limits = ShareServingLimits {
        max_objects_per_fetch: 10,
        max_bytes_per_fetch: 1_000,
        max_requests_per_minute: 2,
    };

    assert_eq!(limiter.remaining_requests("s1", "r1", &limits, 1_000), 2);
    assert_eq!(limiter.check("s1", "r1", &limits, 1_000), Ok(()));
    assert_eq!(limiter.remaining_requests("s1", "r1", &limits, 1_500), 1);
    assert_eq!(limiter.check("s1", "r1", &limits, 2_000), Ok(()));
    assert_eq!(limiter.remaining_requests("s1", "r1", &limits, 2_000), 0);

    let refused = limiter.check("s1", "r1", &limits, 10_000);
    assert_eq!(
        refused,
        Err(ServingRefusal::RateLimited {
            retry_after_ms: RATE_WINDOW_MS - 9_000,
        })
    );
    if let Err(err) = refused {
        assert_eq!(err.name(), "rate_limited");
        assert!(err.is_rate_limited());
        assert_eq!(err.retry_after_ms(), Some(RATE_WINDOW_MS - 9_000));
    }

    assert_eq!(limiter.tracked_windows(), 1);
    limiter.prune(1_000 + RATE_WINDOW_MS);
    assert_eq!(limiter.tracked_windows(), 0);
    assert_eq!(
        limiter.remaining_requests("s1", "r1", &limits, 1_000 + RATE_WINDOW_MS),
        2
    );
}

#[test]
fn owner_aggregate_tracker_enforces_budget_concurrency_and_prune() {
    let limits = OwnerAggregateLimits {
        max_objects_per_window: 5,
        max_bytes_per_window: 100,
        window_ms: 10_000,
        max_concurrent_fetches: 2,
    };
    let mut tracker = OwnerAggregateTracker::new(limits);

    assert_eq!(tracker.remaining_budget("owner-a", 0), (5, 100));
    assert_eq!(tracker.charge("owner-a", 3, 60, 0), Ok(()));
    assert_eq!(tracker.remaining_budget("owner-a", 1_000), (2, 40));

    // All-or-nothing: over-ceiling charge applies nothing.
    assert_eq!(
        tracker.charge("owner-a", 1, 50, 1_000),
        Err(ServingRefusal::OwnerAggregateExceeded)
    );
    assert_eq!(tracker.remaining_budget("owner-a", 1_000), (2, 40));

    // Concurrency ceiling.
    assert_eq!(tracker.begin_fetch("owner-a"), Ok(()));
    assert_eq!(tracker.begin_fetch("owner-a"), Ok(()));
    assert_eq!(
        tracker.begin_fetch("owner-a"),
        Err(ServingRefusal::OwnerConcurrencyExceeded)
    );
    assert_eq!(tracker.in_flight_count("owner-a"), 2);
    assert_eq!(tracker.remaining_concurrent_fetches("owner-a"), 0);

    // Prune retains window while in-flight fetches remain active.
    tracker.prune(20_000);
    assert_eq!(tracker.tracked_windows(), 1);

    tracker.end_fetch("owner-a");
    tracker.end_fetch("owner-a");
    tracker.end_fetch("owner-a"); // extra end_fetch is a safe no-op
    assert_eq!(tracker.in_flight_count("owner-a"), 0);

    tracker.prune(20_000);
    assert_eq!(tracker.tracked_windows(), 0);
}

#[test]
fn serving_gate_aggregate_refusal_preserves_reader_rate_slot() {
    let owner_limits = OwnerAggregateLimits {
        max_objects_per_window: 10,
        max_bytes_per_window: 100,
        window_ms: 60_000,
        max_concurrent_fetches: 4,
    };
    let share_limits = ShareServingLimits {
        max_objects_per_fetch: 10,
        max_bytes_per_fetch: 100,
        max_requests_per_minute: 2,
    };
    let mut gate = ServingGate::new(owner_limits);

    let first = gate.serve_fetch("o1", "s1", "r1", &[60], 0, &share_limits, 0);
    assert!(first.is_ok());

    // Refused by owner aggregate budget (60 + 60 > 100); must not burn rate slot #2.
    let refused = gate.serve_fetch("o1", "s1", "r1", &[60], 0, &share_limits, 1_000);
    assert_eq!(refused, Err(ServingRefusal::OwnerAggregateExceeded));

    // A smaller 40-byte fetch still fits in both the owner aggregate and rate slot #2.
    let second = gate.serve_fetch("o1", "s1", "r1", &[40], 0, &share_limits, 2_000);
    assert!(second.is_ok());

    // Now both rate slots are consumed.
    let third = gate.serve_fetch("o1", "s1", "r1", &[1], 0, &share_limits, 3_000);
    assert!(matches!(third, Err(ServingRefusal::RateLimited { .. })));
}
