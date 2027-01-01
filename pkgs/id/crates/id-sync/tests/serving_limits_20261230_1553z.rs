//! Integration tests for `id_sync::serving_limits` (#5802, #14841).
//!
//! Covers configuration clamping and validation, object-boundary snapshot
//! pagination, per-(share, reader) fixed-window rate limiting, per-owner
//! aggregate budget and concurrency ceilings, `ServingGate` refusal isolation,
//! pruning, and wire-vocabulary serde round-trips.

use id_sync::serving_limits::{
    DEFAULT_MAX_BYTES_PER_FETCH, DEFAULT_MAX_OBJECTS_PER_FETCH, DEFAULT_MAX_REQUESTS_PER_MINUTE,
    FetchCap, FetchPage, LimitsError, OwnerAggregateLimits, OwnerAggregateTracker, RATE_WINDOW_MS,
    RateLimiter, ServingGate, ServingRefusal, ShareServingLimits, plan_fetch,
};

type TestResult = Result<(), Box<dyn std::error::Error>>;

// `ServingRefusal` (crates/id-sync/src/serving_limits.rs:362) implements
// neither `Display` nor `std::error::Error` (only `LimitsError` does, at
// serving_limits.rs:178), so `?` cannot lift it into `Box<dyn Error>`;
// map it to its `Debug` form test-side instead of widening production API.
fn admitted<T>(result: Result<T, ServingRefusal>) -> Result<T, Box<dyn std::error::Error>> {
    result.map_err(|refusal| format!("unexpected serving refusal: {refusal:?}").into())
}

#[test]
fn share_and_owner_limits_validate_and_clamp_to_platform_ceilings() -> TestResult {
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
    defaults.validate()?;

    let ceilings = ShareServingLimits {
        max_objects_per_fetch: 500,
        max_bytes_per_fetch: 10_000,
        max_requests_per_minute: 30,
    };
    let owner_tuned = ShareServingLimits {
        max_objects_per_fetch: 200,
        max_bytes_per_fetch: 50_000,
        max_requests_per_minute: 45,
    };
    let eff = ShareServingLimits::effective(Some(&owner_tuned), &ceilings);
    assert_eq!(eff.max_objects_per_fetch, 200);
    assert_eq!(eff.max_bytes_per_fetch, 10_000);
    assert_eq!(eff.max_requests_per_minute, 30);

    let default_clamped = ShareServingLimits::effective(None, &ceilings);
    assert_eq!(default_clamped, ceilings);

    let zero_obj = ShareServingLimits {
        max_objects_per_fetch: 0,
        ..ceilings
    };
    assert_eq!(
        zero_obj.validate(),
        Err(LimitsError::Zero("max_objects_per_fetch"))
    );
    let zero_bytes = ShareServingLimits {
        max_bytes_per_fetch: 0,
        ..ceilings
    };
    assert_eq!(
        zero_bytes.validate(),
        Err(LimitsError::Zero("max_bytes_per_fetch"))
    );
    let zero_rpm = ShareServingLimits {
        max_requests_per_minute: 0,
        ..ceilings
    };
    assert_eq!(
        zero_rpm.validate(),
        Err(LimitsError::Zero("max_requests_per_minute"))
    );

    let owner = OwnerAggregateLimits {
        max_objects_per_window: 100,
        max_bytes_per_window: 4096,
        window_ms: 60_000,
        max_concurrent_fetches: 4,
    };
    owner.validate()?;
    assert_eq!(
        OwnerAggregateLimits {
            window_ms: 0,
            ..owner
        }
        .validate(),
        Err(LimitsError::Zero("window_ms"))
    );
    assert_eq!(
        OwnerAggregateLimits {
            max_concurrent_fetches: 0,
            ..owner
        }
        .validate(),
        Err(LimitsError::Zero("max_concurrent_fetches"))
    );
    assert_eq!(
        LimitsError::Zero("window_ms").to_string(),
        "window_ms must be nonzero"
    );
    Ok(())
}

#[test]
fn plan_fetch_partitions_snapshot_exactly_and_serves_oversized_object_atomically() {
    let limits = ShareServingLimits {
        max_objects_per_fetch: 2,
        max_bytes_per_fetch: 100,
        max_requests_per_minute: 10,
    };
    // Object 0 (60) + Object 1 (50) exceeds byte cap -> page 1 serves [0] capped by Bytes.
    // Object 1 (50) + Object 2 (40) fits -> page 2 serves [1, 2] capped by Objects (object 3 remains).
    // Object 3 (250) exceeds byte cap alone -> served atomically as [3], capped by Bytes (object 4 remains).
    // Object 4 (10) completes the snapshot.
    let sizes = [60u64, 50, 40, 250, 10];

    let p1 = plan_fetch(&sizes, 0, &limits);
    assert_eq!(p1.start, 0);
    assert_eq!(p1.objects, 1);
    assert_eq!(p1.bytes, 60);
    assert_eq!(p1.end(), 1);
    assert!(p1.is_capped());
    assert!(!p1.is_complete());
    assert!(!p1.is_empty());
    assert_eq!(p1.capped_by, Some(FetchCap::Bytes));
    assert_eq!(p1.resume_from, Some(1));

    let p2 = plan_fetch(&sizes, 1, &limits);
    assert_eq!(p2.start, 1);
    assert_eq!(p2.objects, 2);
    assert_eq!(p2.bytes, 90);
    assert_eq!(p2.end(), 3);
    assert_eq!(p2.capped_by, Some(FetchCap::Objects));
    assert_eq!(p2.resume_from, Some(3));

    let p3 = plan_fetch(&sizes, 3, &limits);
    assert_eq!(p3.start, 3);
    assert_eq!(p3.objects, 1);
    assert_eq!(p3.bytes, 250);
    assert_eq!(p3.end(), 4);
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

    let past_end = plan_fetch(&sizes, 5, &limits);
    assert!(past_end.is_empty());
    assert!(past_end.is_complete());
}

#[test]
fn rate_limiter_window_rollover_pruning_and_headroom() -> TestResult {
    let limits = ShareServingLimits {
        max_objects_per_fetch: 10,
        max_bytes_per_fetch: 1000,
        max_requests_per_minute: 2,
    };
    let mut rl = RateLimiter::new();
    assert_eq!(rl.tracked_windows(), 0);
    assert_eq!(
        rl.remaining_requests("share-a", "reader-1", &limits, 1_000),
        2
    );

    admitted(rl.check("share-a", "reader-1", &limits, 1_000))?;
    admitted(rl.check("share-a", "reader-1", &limits, 2_000))?;
    assert_eq!(rl.tracked_windows(), 1);
    assert_eq!(
        rl.remaining_requests("share-a", "reader-1", &limits, 2_000),
        0
    );

    let refused = rl.check("share-a", "reader-1", &limits, 11_000);
    assert_eq!(
        refused,
        Err(ServingRefusal::RateLimited {
            retry_after_ms: RATE_WINDOW_MS - 10_000,
        })
    );
    if let Err(err) = refused {
        assert!(err.is_rate_limited());
        assert_eq!(err.name(), "rate_limited");
        assert_eq!(err.retry_after_ms(), Some(50_000));
    }

    // Window rolls over at start_ms + RATE_WINDOW_MS = 61_000.
    assert_eq!(
        rl.remaining_requests("share-a", "reader-1", &limits, 61_000),
        2
    );
    rl.prune(61_000);
    assert_eq!(rl.tracked_windows(), 0);
    admitted(rl.check("share-a", "reader-1", &limits, 61_000))?;
    assert_eq!(rl.tracked_windows(), 1);
    Ok(())
}

#[test]
fn serving_gate_aggregate_refusal_preserves_rate_window_and_tracks_concurrency() -> TestResult {
    let owner_limits = OwnerAggregateLimits {
        max_objects_per_window: 3,
        max_bytes_per_window: 200,
        window_ms: 10_000,
        max_concurrent_fetches: 2,
    };
    let share_limits = ShareServingLimits {
        max_objects_per_fetch: 5,
        max_bytes_per_fetch: 500,
        max_requests_per_minute: 2,
    };

    let mut gate = ServingGate::new(owner_limits);
    assert_eq!(gate.owner_remaining_budget("owner-1", 0), (3, 200));
    assert_eq!(gate.owner_in_flight_count("owner-1"), 0);

    // Concurrency admission & release.
    admitted(gate.begin_owner_fetch("owner-1"))?;
    admitted(gate.begin_owner_fetch("owner-1"))?;
    assert_eq!(gate.owner_in_flight_count("owner-1"), 2);
    assert_eq!(
        gate.begin_owner_fetch("owner-1"),
        Err(ServingRefusal::OwnerConcurrencyExceeded)
    );
    gate.end_owner_fetch("owner-1");
    assert_eq!(gate.owner_in_flight_count("owner-1"), 1);

    // First fetch consumes 2 objects and 150 bytes and 1 rate slot.
    let page = admitted(gate.serve_fetch(
        "owner-1",
        "share-1",
        "r1",
        &[100, 50],
        0,
        &share_limits,
        1_000,
    ))?;
    assert_eq!(page.objects, 2);
    assert_eq!(page.bytes, 150);
    assert_eq!(gate.owner_remaining_budget("owner-1", 1_000), (1, 50));
    assert_eq!(
        gate.remaining_requests("share-1", "r1", &share_limits, 1_000),
        1
    );

    // Second fetch would exceed owner byte budget (150 + 60 > 200).
    // Refusal must NOT consume the reader's remaining rate slot!
    let agg_err = gate.serve_fetch("owner-1", "share-1", "r1", &[60], 0, &share_limits, 2_000);
    assert_eq!(agg_err, Err(ServingRefusal::OwnerAggregateExceeded));
    assert_eq!(
        gate.remaining_requests("share-1", "r1", &share_limits, 2_000),
        1
    );

    // A smaller fetch (1 object, 40 bytes) still fits in both owner budget and rate window.
    let small =
        admitted(gate.serve_fetch("owner-1", "share-1", "r1", &[40], 0, &share_limits, 2_500))?;
    assert_eq!(small.bytes, 40);
    assert_eq!(gate.owner_remaining_budget("owner-1", 2_500), (0, 10));
    assert_eq!(
        gate.remaining_requests("share-1", "r1", &share_limits, 2_500),
        0
    );

    // Pruning after window expiry keeps owner window while fetch is in flight, then drops it once ended.
    gate.prune(15_000);
    assert_eq!(gate.tracked_owner_windows(), 1);
    gate.end_owner_fetch("owner-1");
    gate.prune(15_000);
    assert_eq!(gate.tracked_owner_windows(), 0);
    assert_eq!(gate.tracked_rate_windows(), 1);
    gate.prune(70_000);
    assert_eq!(gate.tracked_rate_windows(), 0);
    Ok(())
}

#[test]
fn owner_aggregate_tracker_end_fetch_underflow_is_noop_and_serde_roundtrips() -> TestResult {
    let limits = OwnerAggregateLimits {
        max_objects_per_window: 10,
        max_bytes_per_window: 1000,
        window_ms: 5_000,
        max_concurrent_fetches: 1,
    };
    let mut tracker = OwnerAggregateTracker::new(limits);
    assert_eq!(*tracker.limits(), limits);
    assert_eq!(tracker.remaining_concurrent_fetches("o1"), 1);
    tracker.end_fetch("o1");
    assert_eq!(tracker.in_flight_count("o1"), 0);
    assert_eq!(tracker.remaining_concurrent_fetches("o1"), 1);

    assert_eq!(FetchCap::Objects.name(), "objects");
    assert_eq!(FetchCap::Bytes.name(), "bytes");
    assert_eq!(
        ServingRefusal::OwnerAggregateExceeded.name(),
        "owner_aggregate_exceeded"
    );
    assert_eq!(
        ServingRefusal::OwnerConcurrencyExceeded.name(),
        "owner_concurrency_exceeded"
    );
    assert_eq!(
        ServingRefusal::OwnerAggregateExceeded.retry_after_ms(),
        None
    );

    let page = FetchPage {
        start: 0,
        objects: 2,
        bytes: 128,
        capped_by: Some(FetchCap::Bytes),
        resume_from: Some(2),
    };
    let json = serde_json::to_string(&page)?;
    let decoded: FetchPage = serde_json::from_str(&json)?;
    assert_eq!(decoded, page);

    let refusal = ServingRefusal::RateLimited {
        retry_after_ms: 1234,
    };
    let rjson = serde_json::to_string(&refusal)?;
    let rdecoded: ServingRefusal = serde_json::from_str(&rjson)?;
    assert_eq!(rdecoded, refusal);
    Ok(())
}
