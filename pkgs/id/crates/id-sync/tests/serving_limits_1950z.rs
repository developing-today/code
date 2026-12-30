//! Integration tests for `id_sync::serving_limits`.
//!
//! Verifies platform ceiling clamping, zero-limit rejection, exact snapshot
//! page partitioning, oversized atomic objects, and `ServingGate` refusal
//! ordering so aggregate refusals never consume reader rate-limit slots.

use id_sync::serving_limits::{
    DEFAULT_MAX_BYTES_PER_FETCH, DEFAULT_MAX_OBJECTS_PER_FETCH, DEFAULT_MAX_REQUESTS_PER_MINUTE,
    FetchCap, FetchPage, LimitsError, OwnerAggregateLimits, OwnerAggregateTracker, RATE_WINDOW_MS,
    RateLimiter, ServingGate, ServingRefusal, ShareServingLimits, plan_fetch,
};

fn share_limits(objects: u64, bytes: u64, rpm: u32) -> ShareServingLimits {
    ShareServingLimits {
        max_objects_per_fetch: objects,
        max_bytes_per_fetch: bytes,
        max_requests_per_minute: rpm,
    }
}

fn owner_limits(objects: u64, bytes: u64, window_ms: u64, concurrent: u32) -> OwnerAggregateLimits {
    OwnerAggregateLimits {
        max_objects_per_window: objects,
        max_bytes_per_window: bytes,
        window_ms,
        max_concurrent_fetches: concurrent,
    }
}

#[test]
fn effective_clamps_owner_tuning_to_platform_ceilings_and_validates_zeros() {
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

    let ceilings = share_limits(500, 50_000, 30);
    let tuned = share_limits(1_000, 20_000, 60);
    let eff = ShareServingLimits::effective(Some(&tuned), &ceilings);
    assert_eq!(eff, share_limits(500, 20_000, 30));

    let eff_default = ShareServingLimits::effective(None, &ceilings);
    assert_eq!(eff_default, ceilings);

    assert_eq!(
        share_limits(0, 10, 1).validate(),
        Err(LimitsError::Zero("max_objects_per_fetch"))
    );
    assert_eq!(
        share_limits(1, 0, 1).validate(),
        Err(LimitsError::Zero("max_bytes_per_fetch"))
    );
    assert_eq!(
        share_limits(1, 10, 0).validate(),
        Err(LimitsError::Zero("max_requests_per_minute"))
    );

    assert_eq!(
        owner_limits(0, 10, 1_000, 1).validate(),
        Err(LimitsError::Zero("max_objects_per_window"))
    );
    assert_eq!(
        owner_limits(1, 0, 1_000, 1).validate(),
        Err(LimitsError::Zero("max_bytes_per_window"))
    );
    assert_eq!(
        owner_limits(1, 10, 0, 1).validate(),
        Err(LimitsError::Zero("window_ms"))
    );
    assert_eq!(
        owner_limits(1, 10, 1_000, 0).validate(),
        Err(LimitsError::Zero("max_concurrent_fetches"))
    );
}

#[test]
fn plan_fetch_partitions_exactly_and_serves_oversized_object_atomically() {
    let sizes = [250_u64, 40, 60, 50];
    let limits = share_limits(2, 100, 10);

    // First object exceeds byte cap (250 > 100), so it is served alone and capped by bytes.
    let p1 = plan_fetch(&sizes, 0, &limits);
    assert_eq!(
        p1,
        FetchPage {
            start: 0,
            objects: 1,
            bytes: 250,
            capped_by: Some(FetchCap::Bytes),
            resume_from: Some(1),
        }
    );
    assert!(p1.is_capped());
    assert!(!p1.is_complete());
    assert!(!p1.is_empty());
    assert_eq!(p1.end(), 1);
    assert_eq!(FetchCap::Bytes.name(), "bytes");

    // Next two objects (40 + 60 = 100) hit object cap before the 4th object.
    let p2 = plan_fetch(&sizes, 1, &limits);
    assert_eq!(
        p2,
        FetchPage {
            start: 1,
            objects: 2,
            bytes: 100,
            capped_by: Some(FetchCap::Objects),
            resume_from: Some(3),
        }
    );
    assert_eq!(FetchCap::Objects.name(), "objects");
    assert_eq!(p2.end(), 3);

    // Final page completes the snapshot cut cleanly with no cap reported.
    let p3 = plan_fetch(&sizes, 3, &limits);
    assert_eq!(
        p3,
        FetchPage {
            start: 3,
            objects: 1,
            bytes: 50,
            capped_by: None,
            resume_from: None,
        }
    );
    assert!(p3.is_complete());
    assert!(!p3.is_capped());
    assert_eq!(p3.end(), 4);

    // Starting at or past end yields an empty complete page.
    let empty = plan_fetch(&sizes, 4, &limits);
    assert!(empty.is_empty());
    assert!(empty.is_complete());
}

#[test]
fn serving_gate_aggregate_refusal_preserves_reader_rate_headroom() {
    let mut gate = ServingGate::new(owner_limits(5, 100, 10_000, 2));
    let s_limits = share_limits(10, 1_000, 2);

    assert_eq!(gate.remaining_requests("s1", "r1", &s_limits, 1_000), 2);
    assert_eq!(gate.owner_remaining_budget("owner-a", 1_000), (5, 100));

    // Fetch 1 uses 60 bytes and 1 rate slot.
    let page1 = gate.serve_fetch("owner-a", "s1", "r1", &[60], 0, &s_limits, 1_000);
    assert!(page1.is_ok());
    assert_eq!(gate.owner_remaining_budget("owner-a", 1_000), (4, 40));
    assert_eq!(gate.remaining_requests("s1", "r1", &s_limits, 1_000), 1);

    // Fetch 2 would exceed owner byte budget (60 + 50 > 100); must refuse
    // without consuming the reader's remaining rate slot.
    let refused = gate.serve_fetch("owner-a", "s1", "r1", &[50], 0, &s_limits, 1_500);
    assert_eq!(refused, Err(ServingRefusal::OwnerAggregateExceeded));
    assert_eq!(
        ServingRefusal::OwnerAggregateExceeded.name(),
        "owner_aggregate_exceeded"
    );
    assert_eq!(
        ServingRefusal::OwnerAggregateExceeded.retry_after_ms(),
        None
    );
    assert!(!ServingRefusal::OwnerAggregateExceeded.is_rate_limited());
    assert_eq!(gate.remaining_requests("s1", "r1", &s_limits, 1_500), 1);

    // A smaller fetch (40 bytes) still fits in both aggregate budget and rate slot.
    let page2 = gate.serve_fetch("owner-a", "s1", "r1", &[40], 0, &s_limits, 2_000);
    assert!(page2.is_ok());
    assert_eq!(gate.remaining_requests("s1", "r1", &s_limits, 2_000), 0);

    // Third request in same rate window is refused with exact retry_after_ms.
    let rate_refused = gate.serve_fetch("owner-a", "s1", "r1", &[1], 0, &s_limits, 11_000);
    assert_eq!(
        rate_refused,
        Err(ServingRefusal::RateLimited {
            retry_after_ms: RATE_WINDOW_MS - 10_000,
        })
    );
    assert_eq!(
        ServingRefusal::RateLimited { retry_after_ms: 50 }.name(),
        "rate_limited"
    );
    assert_eq!(
        ServingRefusal::RateLimited { retry_after_ms: 50 }.retry_after_ms(),
        Some(50)
    );
    assert!(ServingRefusal::RateLimited { retry_after_ms: 50 }.is_rate_limited());
}

#[test]
fn concurrency_tracking_and_pruning_bound_retained_windows() {
    let mut gate = ServingGate::new(owner_limits(10, 1_000, 5_000, 1));
    let s_limits = share_limits(10, 1_000, 5);

    assert!(
        gate.serve_fetch("owner-a", "s1", "r1", &[10], 0, &s_limits, 0)
            .is_ok()
    );
    assert_eq!(gate.tracked_rate_windows(), 1);
    assert_eq!(gate.tracked_owner_windows(), 1);

    // Concurrency ceiling of 1 admits first fetch and refuses second.
    assert_eq!(gate.begin_owner_fetch("owner-a"), Ok(()));
    assert_eq!(gate.owner_in_flight_count("owner-a"), 1);
    assert_eq!(
        gate.begin_owner_fetch("owner-a"),
        Err(ServingRefusal::OwnerConcurrencyExceeded)
    );
    assert_eq!(
        ServingRefusal::OwnerConcurrencyExceeded.name(),
        "owner_concurrency_exceeded"
    );

    // Pruning after window expiry retains owner window while a fetch is in flight.
    gate.prune(RATE_WINDOW_MS + 1);
    assert_eq!(gate.tracked_rate_windows(), 0);
    assert_eq!(gate.tracked_owner_windows(), 1);

    // Once the in-flight fetch finishes, pruning reclaims the expired owner window.
    gate.end_owner_fetch("owner-a");
    gate.end_owner_fetch("owner-a"); // extra end_fetch is a safe no-op
    assert_eq!(gate.owner_in_flight_count("owner-a"), 0);
    gate.prune(RATE_WINDOW_MS + 1);
    assert_eq!(gate.tracked_owner_windows(), 0);

    // Direct RateLimiter & OwnerAggregateTracker helpers stay consistent.
    let mut rl = RateLimiter::new();
    assert_eq!(rl.tracked_windows(), 0);
    assert_eq!(rl.check("s1", "r1", &s_limits, 100), Ok(()));
    assert_eq!(rl.remaining_requests("s1", "r1", &s_limits, 100), 4);
    rl.prune(100 + RATE_WINDOW_MS);
    assert_eq!(rl.tracked_windows(), 0);

    let mut agg = OwnerAggregateTracker::new(owner_limits(10, 1_000, 5_000, 2));
    assert_eq!(agg.limits().max_concurrent_fetches, 2);
    assert_eq!(agg.remaining_concurrent_fetches("owner-b"), 2);
    assert_eq!(agg.begin_fetch("owner-b"), Ok(()));
    assert_eq!(agg.remaining_concurrent_fetches("owner-b"), 1);
    agg.end_fetch("owner-b");
    assert_eq!(agg.remaining_concurrent_fetches("owner-b"), 2);
}
