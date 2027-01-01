//! Integration tests for `id_sync::serving_limits` public-share caps,
//! rate limiting, owner aggregate budgets, and serving gate composition.
//!
//! Refs #5802.

use id_sync::serving_limits::{
    DEFAULT_MAX_BYTES_PER_FETCH, DEFAULT_MAX_OBJECTS_PER_FETCH, DEFAULT_MAX_REQUESTS_PER_MINUTE,
    FetchCap, FetchPage, LimitsError, OwnerAggregateLimits, OwnerAggregateTracker, RATE_WINDOW_MS,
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
fn share_limits_defaults_effective_clamping_and_validation() {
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

    let ceilings = share_limits(500, 1_000_000, 30);
    // No owner tuning starts from v1 defaults and clamps to ceilings.
    let from_none = ShareServingLimits::effective(None, &ceilings);
    assert_eq!(from_none, ceilings);

    // Owner tuning below ceiling is preserved; above ceiling is clamped.
    let tuned = share_limits(250, 5_000_000, 15);
    let effective = ShareServingLimits::effective(Some(&tuned), &ceilings);
    assert_eq!(effective, share_limits(250, 1_000_000, 15));

    assert_eq!(
        share_limits(0, 100, 10).validate(),
        Err(LimitsError::Zero("max_objects_per_fetch"))
    );
    assert_eq!(
        share_limits(10, 0, 10).validate(),
        Err(LimitsError::Zero("max_bytes_per_fetch"))
    );
    assert_eq!(
        share_limits(10, 100, 0).validate(),
        Err(LimitsError::Zero("max_requests_per_minute"))
    );
    assert_eq!(
        LimitsError::Zero("max_bytes_per_fetch").to_string(),
        "max_bytes_per_fetch must be nonzero"
    );

    assert_eq!(owner_limits(10, 100, 1_000, 2).validate(), Ok(()));
    assert_eq!(
        owner_limits(0, 100, 1_000, 2).validate(),
        Err(LimitsError::Zero("max_objects_per_window"))
    );
    assert_eq!(
        owner_limits(10, 0, 1_000, 2).validate(),
        Err(LimitsError::Zero("max_bytes_per_window"))
    );
    assert_eq!(
        owner_limits(10, 100, 0, 2).validate(),
        Err(LimitsError::Zero("window_ms"))
    );
    assert_eq!(
        owner_limits(10, 100, 1_000, 0).validate(),
        Err(LimitsError::Zero("max_concurrent_fetches"))
    );
}

#[test]
fn plan_fetch_partitions_snapshot_exactly_and_serves_oversized_atomically() {
    let lim = share_limits(2, 100, 60);

    // Empty snapshot and out-of-range resume return an empty complete page.
    let empty_page = plan_fetch(&[], 0, &lim);
    assert!(empty_page.is_empty());
    assert!(empty_page.is_complete());
    assert!(!empty_page.is_capped());
    assert_eq!(empty_page.end(), 0);

    // Snapshot with an oversized atomic object (250 > 100) followed by normal objects.
    let sizes = [40_u64, 50, 250, 30, 70];
    let p1 = plan_fetch(&sizes, 0, &lim);
    assert_eq!(
        p1,
        FetchPage {
            start: 0,
            objects: 2,
            bytes: 90,
            capped_by: Some(FetchCap::Objects),
            resume_from: Some(2),
        }
    );
    assert!(p1.is_capped());
    assert!(!p1.is_complete());
    assert_eq!(p1.end(), 2);
    assert_eq!(FetchCap::Objects.name(), "objects");
    assert_eq!(FetchCap::Bytes.name(), "bytes");

    // Oversized single object is served alone, capped by bytes because more objects follow.
    let p2 = plan_fetch(&sizes, 2, &lim);
    assert_eq!(
        p2,
        FetchPage {
            start: 2,
            objects: 1,
            bytes: 250,
            capped_by: Some(FetchCap::Bytes),
            resume_from: Some(3),
        }
    );
    assert_eq!(p2.end(), 3);

    // Remaining two objects land exactly on both caps (2 objects, 100 bytes) with none left: complete.
    let p3 = plan_fetch(&sizes, 3, &lim);
    assert_eq!(
        p3,
        FetchPage {
            start: 3,
            objects: 2,
            bytes: 100,
            capped_by: None,
            resume_from: None,
        }
    );
    assert!(p3.is_complete());
    assert!(!p3.is_capped());
    assert_eq!(p3.end(), 5);
}

#[test]
fn rate_limiter_window_rollover_refusal_isolation_and_pruning() {
    let mut limiter = RateLimiter::new();
    let lim = share_limits(10, 1_000, 2);

    assert_eq!(limiter.tracked_windows(), 0);
    assert_eq!(
        limiter.remaining_requests("share-a", "reader-1", &lim, 1_000),
        2
    );

    assert_eq!(limiter.check("share-a", "reader-1", &lim, 1_000), Ok(()));
    assert_eq!(
        limiter.remaining_requests("share-a", "reader-1", &lim, 1_000),
        1
    );
    assert_eq!(limiter.check("share-a", "reader-1", &lim, 10_000), Ok(()));
    assert_eq!(
        limiter.remaining_requests("share-a", "reader-1", &lim, 10_000),
        0
    );

    let refused = limiter.check("share-a", "reader-1", &lim, 25_000);
    assert_eq!(
        refused,
        Err(ServingRefusal::RateLimited {
            retry_after_ms: 1_000 + RATE_WINDOW_MS - 25_000,
        })
    );
    if let Err(err) = refused {
        assert!(err.is_rate_limited());
        assert_eq!(err.name(), "rate_limited");
        assert_eq!(err.retry_after_ms(), Some(36_000));
    }

    // Other readers on the same share remain unaffected.
    assert_eq!(limiter.check("share-a", "reader-2", &lim, 25_000), Ok(()));
    assert_eq!(limiter.tracked_windows(), 2);

    // At window rollover (1_000 + RATE_WINDOW_MS), reader-1 resets while reader-2 is still active.
    let rollover = 1_000 + RATE_WINDOW_MS;
    assert_eq!(
        limiter.remaining_requests("share-a", "reader-1", &lim, rollover),
        2
    );
    limiter.prune(rollover);
    assert_eq!(limiter.tracked_windows(), 1);
    assert_eq!(limiter.check("share-a", "reader-1", &lim, rollover), Ok(()));
}

#[test]
fn owner_aggregate_tracker_all_or_nothing_charging_and_concurrency() {
    let lim = owner_limits(5, 500, 10_000, 2);
    let mut tracker = OwnerAggregateTracker::new(lim);
    assert_eq!(*tracker.limits(), lim);
    assert_eq!(tracker.remaining_budget("owner-1", 0), (5, 500));
    assert_eq!(tracker.remaining_concurrent_fetches("owner-1"), 2);

    assert_eq!(tracker.charge("owner-1", 3, 300, 1_000), Ok(()));
    assert_eq!(tracker.remaining_budget("owner-1", 1_000), (2, 200));

    // Over-budget charge is refused whole without mutating remaining budget.
    let agg_err = tracker.charge("owner-1", 1, 250, 2_000);
    assert_eq!(agg_err, Err(ServingRefusal::OwnerAggregateExceeded));
    assert_eq!(tracker.remaining_budget("owner-1", 2_000), (2, 200));
    if let Err(err) = agg_err {
        assert!(!err.is_rate_limited());
        assert_eq!(err.name(), "owner_aggregate_exceeded");
        assert_eq!(err.retry_after_ms(), None);
    }

    // Concurrency admission and release.
    assert_eq!(tracker.begin_fetch("owner-1"), Ok(()));
    assert_eq!(tracker.begin_fetch("owner-1"), Ok(()));
    assert_eq!(tracker.in_flight_count("owner-1"), 2);
    assert_eq!(tracker.remaining_concurrent_fetches("owner-1"), 0);
    let conc_err = tracker.begin_fetch("owner-1");
    assert_eq!(conc_err, Err(ServingRefusal::OwnerConcurrencyExceeded));
    if let Err(err) = conc_err {
        assert_eq!(err.name(), "owner_concurrency_exceeded");
        assert_eq!(err.retry_after_ms(), None);
    }

    // Prune after window expiry retains owner window while fetches are in flight.
    tracker.prune(20_000);
    assert_eq!(tracker.tracked_windows(), 1);
    assert_eq!(tracker.remaining_budget("owner-1", 20_000), (5, 500));

    tracker.end_fetch("owner-1");
    tracker.end_fetch("owner-1");
    // Extra end_fetch is a safe no-op.
    tracker.end_fetch("owner-1");
    assert_eq!(tracker.in_flight_count("owner-1"), 0);

    tracker.prune(20_000);
    assert_eq!(tracker.tracked_windows(), 0);
}

#[test]
fn serving_gate_preserves_rate_slot_on_aggregate_refusal_and_serde_wire_vocab() {
    let mut gate = ServingGate::new(owner_limits(2, 100, 30_000, 1));
    let share_lim = share_limits(5, 500, 1);

    // Aggregate refuses a 3-object/150-byte fetch, leaving the reader's 1/min rate slot intact.
    let refused = gate.serve_fetch(
        "owner-a",
        "share-1",
        "reader-x",
        &[60, 60, 60],
        0,
        &share_lim,
        5_000,
    );
    assert_eq!(refused, Err(ServingRefusal::OwnerAggregateExceeded));
    assert_eq!(
        gate.remaining_requests("share-1", "reader-x", &share_lim, 5_000),
        1
    );
    assert_eq!(gate.tracked_rate_windows(), 0);
    assert_eq!(gate.tracked_owner_windows(), 1);
    assert_eq!(gate.owner_remaining_budget("owner-a", 5_000), (2, 100));

    // A smaller fetch from the same reader now succeeds using the preserved rate slot.
    let admitted = gate.serve_fetch(
        "owner-a",
        "share-1",
        "reader-x",
        &[40, 40],
        0,
        &share_lim,
        5_000,
    );
    assert!(admitted.is_ok());
    assert_eq!(
        gate.remaining_requests("share-1", "reader-x", &share_lim, 5_000),
        0
    );
    assert_eq!(gate.owner_remaining_budget("owner-a", 5_000), (0, 20));
    assert_eq!(gate.tracked_rate_windows(), 1);

    // Concurrency helpers round-trip cleanly through ServingGate.
    assert_eq!(gate.begin_owner_fetch("owner-a"), Ok(()));
    assert_eq!(gate.owner_in_flight_count("owner-a"), 1);
    gate.end_owner_fetch("owner-a");
    assert_eq!(gate.owner_in_flight_count("owner-a"), 0);
    gate.prune(100_000);
    assert_eq!(gate.tracked_rate_windows(), 0);
    assert_eq!(gate.tracked_owner_windows(), 0);

    // Serde wire vocabulary and deny_unknown_fields checks.
    let refusal_json = serde_json::to_string(&ServingRefusal::RateLimited {
        retry_after_ms: 4_200,
    });
    assert!(refusal_json.is_ok());
    if let Ok(json) = refusal_json {
        assert!(json.contains("rate_limited"));
        let decoded: Result<ServingRefusal, _> = serde_json::from_str(&json);
        assert_eq!(
            decoded.ok(),
            Some(ServingRefusal::RateLimited {
                retry_after_ms: 4_200,
            })
        );
    }

    let unknown_field_res: Result<ShareServingLimits, _> = serde_json::from_str(
        r#"{"max_objects_per_fetch":1,"max_bytes_per_fetch":1,"max_requests_per_minute":1,"extra":true}"#,
    );
    assert!(unknown_field_res.is_err());
}
