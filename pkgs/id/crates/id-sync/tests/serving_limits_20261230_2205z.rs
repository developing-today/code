//! Integration tests for `id_sync::serving_limits` per-share paging,
//! rate-limit windows, owner aggregate budgets, concurrency guards, and
//! `ServingGate` atomic refusal semantics.
//!
//! Refs #5802.

use id_sync::serving_limits::{
    DEFAULT_MAX_BYTES_PER_FETCH, DEFAULT_MAX_OBJECTS_PER_FETCH, DEFAULT_MAX_REQUESTS_PER_MINUTE,
    FetchCap, LimitsError, OwnerAggregateLimits, OwnerAggregateTracker, RATE_WINDOW_MS,
    RateLimiter, ServingGate, ServingRefusal, ShareServingLimits, plan_fetch,
};

#[test]
fn share_limits_effective_clamps_to_platform_ceilings_and_validates_nonzero() {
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
    let owner_high = ShareServingLimits {
        max_objects_per_fetch: 1_000,
        max_bytes_per_fetch: 4_000,
        max_requests_per_minute: 60,
    };
    let effective = ShareServingLimits::effective(Some(&owner_high), &ceilings);
    assert_eq!(
        effective,
        ShareServingLimits {
            max_objects_per_fetch: 500,
            max_bytes_per_fetch: 4_000,
            max_requests_per_minute: 30,
        }
    );

    let zero_obj = ShareServingLimits {
        max_objects_per_fetch: 0,
        ..ceilings
    };
    assert_eq!(
        zero_obj.validate(),
        Err(LimitsError::Zero("max_objects_per_fetch"))
    );

    let bad_owner = OwnerAggregateLimits {
        max_objects_per_window: 100,
        max_bytes_per_window: 0,
        window_ms: 60_000,
        max_concurrent_fetches: 4,
    };
    assert_eq!(
        bad_owner.validate(),
        Err(LimitsError::Zero("max_bytes_per_window"))
    );
}

#[test]
fn plan_fetch_partitions_snapshot_exactly_and_serves_oversized_object_atomically() {
    let limits = ShareServingLimits {
        max_objects_per_fetch: 2,
        max_bytes_per_fetch: 100,
        max_requests_per_minute: 60,
    };
    // Index 2 (size 250) exceeds max_bytes_per_fetch and must be served alone atomically.
    let sizes = [40_u64, 40, 250, 30, 30, 30];

    let p1 = plan_fetch(&sizes, 0, &limits);
    assert_eq!(p1.start, 0);
    assert_eq!(p1.objects, 2);
    assert_eq!(p1.bytes, 80);
    assert_eq!(p1.capped_by, Some(FetchCap::Objects));
    assert_eq!(p1.resume_from, Some(2));
    assert!(p1.is_capped());
    assert!(!p1.is_complete());
    assert_eq!(p1.end(), 2);

    let p2 = plan_fetch(&sizes, 2, &limits);
    assert_eq!(p2.start, 2);
    assert_eq!(p2.objects, 1);
    assert_eq!(p2.bytes, 250);
    assert_eq!(p2.capped_by, Some(FetchCap::Bytes));
    assert_eq!(p2.resume_from, Some(3));
    assert_eq!(p2.end(), 3);

    let p3 = plan_fetch(&sizes, 3, &limits);
    assert_eq!(p3.start, 3);
    assert_eq!(p3.objects, 2);
    assert_eq!(p3.bytes, 60);
    assert_eq!(p3.capped_by, Some(FetchCap::Objects));
    assert_eq!(p3.resume_from, Some(5));

    let p4 = plan_fetch(&sizes, 5, &limits);
    assert_eq!(p4.start, 5);
    assert_eq!(p4.objects, 1);
    assert_eq!(p4.bytes, 30);
    assert!(p4.is_complete());
    assert!(!p4.is_capped());
    assert_eq!(p4.resume_from, None);

    let past_end = plan_fetch(&sizes, 6, &limits);
    assert!(past_end.is_empty());
    assert!(past_end.is_complete());
}

#[test]
fn rate_limiter_enforces_window_refusal_retry_after_and_prune() {
    let limits = ShareServingLimits {
        max_objects_per_fetch: 100,
        max_bytes_per_fetch: 10_000,
        max_requests_per_minute: 2,
    };
    let mut rl = RateLimiter::new();

    assert_eq!(
        rl.remaining_requests("share-a", "reader-1", &limits, 1_000),
        2
    );
    assert_eq!(rl.check("share-a", "reader-1", &limits, 1_000), Ok(()));
    assert_eq!(rl.check("share-a", "reader-1", &limits, 10_000), Ok(()));
    assert_eq!(
        rl.remaining_requests("share-a", "reader-1", &limits, 10_000),
        0
    );

    let third = rl.check("share-a", "reader-1", &limits, 25_000);
    assert_eq!(
        third,
        Err(ServingRefusal::RateLimited {
            retry_after_ms: RATE_WINDOW_MS - 24_000,
        })
    );
    if let Err(refusal) = third {
        assert!(refusal.is_rate_limited());
        assert_eq!(refusal.retry_after_ms(), Some(RATE_WINDOW_MS - 24_000));
    }

    assert_eq!(rl.tracked_windows(), 1);
    rl.prune(1_000 + RATE_WINDOW_MS);
    assert_eq!(rl.tracked_windows(), 0);
    assert_eq!(
        rl.check("share-a", "reader-1", &limits, 1_000 + RATE_WINDOW_MS),
        Ok(())
    );
}

#[test]
fn owner_aggregate_tracker_enforces_concurrency_and_cross_share_window_budget() {
    let limits = OwnerAggregateLimits {
        max_objects_per_window: 10,
        max_bytes_per_window: 1_000,
        window_ms: 60_000,
        max_concurrent_fetches: 2,
    };
    let mut tracker = OwnerAggregateTracker::new(limits);

    assert_eq!(tracker.remaining_concurrent_fetches("owner-1"), 2);
    assert_eq!(tracker.begin_fetch("owner-1"), Ok(()));
    assert_eq!(tracker.begin_fetch("owner-1"), Ok(()));
    assert_eq!(tracker.in_flight_count("owner-1"), 2);
    assert_eq!(
        tracker.begin_fetch("owner-1"),
        Err(ServingRefusal::OwnerConcurrencyExceeded)
    );
    tracker.end_fetch("owner-1");
    assert_eq!(tracker.in_flight_count("owner-1"), 1);
    assert_eq!(tracker.remaining_concurrent_fetches("owner-1"), 1);

    assert_eq!(tracker.charge("owner-1", 4, 600, 5_000), Ok(()));
    assert_eq!(tracker.remaining_budget("owner-1", 5_000), (6, 400));
    assert_eq!(
        tracker.charge("owner-1", 1, 500, 6_000),
        Err(ServingRefusal::OwnerAggregateExceeded)
    );
    // Refused charge must not consume remaining budget.
    assert_eq!(tracker.remaining_budget("owner-1", 6_000), (6, 400));

    assert_eq!(tracker.tracked_windows(), 1);
    // Production prune retains an expired window that still holds an
    // in-flight fetch (serving_limits.rs:646-656: retain while
    // `in_flight.contains_key(owner)`); one fetch is still open above.
    tracker.prune(5_000 + 60_000);
    assert_eq!(tracker.tracked_windows(), 1);
    tracker.end_fetch("owner-1");
    assert_eq!(tracker.in_flight_count("owner-1"), 0);
    tracker.prune(5_000 + 60_000);
    assert_eq!(tracker.tracked_windows(), 0);
    assert_eq!(tracker.remaining_budget("owner-1", 65_000), (10, 1_000));
}

#[test]
fn serving_gate_aggregate_refusal_preserves_reader_rate_slot() {
    let owner_limits = OwnerAggregateLimits {
        max_objects_per_window: 5,
        max_bytes_per_window: 500,
        window_ms: 60_000,
        max_concurrent_fetches: 2,
    };
    let share_limits = ShareServingLimits {
        max_objects_per_fetch: 5,
        max_bytes_per_fetch: 500,
        max_requests_per_minute: 2,
    };
    let mut gate = ServingGate::new(owner_limits);

    let first = gate.serve_fetch(
        "owner-a",
        "share-1",
        "reader-x",
        &[200, 200],
        0,
        &share_limits,
        1_000,
    );
    assert!(first.is_ok());
    assert_eq!(gate.owner_remaining_budget("owner-a", 1_000), (3, 100));
    assert_eq!(
        gate.remaining_requests("share-2", "reader-y", &share_limits, 2_000),
        2
    );

    // Second fetch on another share exceeds owner byte ceiling (200 > 100 remaining).
    let second = gate.serve_fetch(
        "owner-a",
        "share-2",
        "reader-y",
        &[200],
        0,
        &share_limits,
        2_000,
    );
    assert_eq!(second, Err(ServingRefusal::OwnerAggregateExceeded));
    // Reader-y's rate limit slot must remain untouched after an aggregate refusal.
    assert_eq!(
        gate.remaining_requests("share-2", "reader-y", &share_limits, 2_000),
        2
    );
    assert_eq!(gate.tracked_rate_windows(), 1);
    assert_eq!(gate.tracked_owner_windows(), 1);

    assert_eq!(gate.begin_owner_fetch("owner-a"), Ok(()));
    assert_eq!(gate.owner_in_flight_count("owner-a"), 1);
    gate.end_owner_fetch("owner-a");
    assert_eq!(gate.owner_in_flight_count("owner-a"), 0);

    gate.prune(1_000 + RATE_WINDOW_MS);
    assert_eq!(gate.tracked_rate_windows(), 0);
    assert_eq!(gate.tracked_owner_windows(), 0);
}
