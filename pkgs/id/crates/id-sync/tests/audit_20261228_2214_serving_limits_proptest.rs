#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Property-based and boundary tests for [`id_sync::serving_limits`]
//! (per-share snapshot pagination, rate-limiter windows, owner aggregate
//! budgets/concurrency, and `ServingGate` composition).

use id_sync::serving_limits::{
    DEFAULT_MAX_BYTES_PER_FETCH, DEFAULT_MAX_OBJECTS_PER_FETCH, DEFAULT_MAX_REQUESTS_PER_MINUTE,
    FetchCap, LimitsError, OwnerAggregateLimits, OwnerAggregateTracker, RATE_WINDOW_MS,
    RateLimiter, ServingGate, ServingRefusal, ShareServingLimits, plan_fetch,
};
use proptest::prelude::*;

fn arb_share_limits() -> impl Strategy<Value = ShareServingLimits> {
    (1u64..=16, 1u64..=512, 1u32..=12).prop_map(
        |(max_objects_per_fetch, max_bytes_per_fetch, max_requests_per_minute)| {
            ShareServingLimits {
                max_objects_per_fetch,
                max_bytes_per_fetch,
                max_requests_per_minute,
            }
        },
    )
}

fn arb_owner_limits() -> impl Strategy<Value = OwnerAggregateLimits> {
    (1u64..=32, 1u64..=1024, 1u64..=60_000, 1u32..=8).prop_map(
        |(max_objects_per_window, max_bytes_per_window, window_ms, max_concurrent_fetches)| {
            OwnerAggregateLimits {
                max_objects_per_window,
                max_bytes_per_window,
                window_ms,
                max_concurrent_fetches,
            }
        },
    )
}

proptest! {
    #[test]
    fn prop_effective_limits_always_clamped_to_platform_ceilings(
        owner in proptest::option::of(arb_share_limits()),
        ceiling in arb_share_limits(),
    ) {
        let eff = ShareServingLimits::effective(owner.as_ref(), &ceiling);
        prop_assert!(eff.max_objects_per_fetch <= ceiling.max_objects_per_fetch);
        prop_assert!(eff.max_bytes_per_fetch <= ceiling.max_bytes_per_fetch);
        prop_assert!(eff.max_requests_per_minute <= ceiling.max_requests_per_minute);
        prop_assert!(eff.validate().is_ok());

        if let Some(o) = owner {
            prop_assert!(eff.max_objects_per_fetch <= o.max_objects_per_fetch);
            prop_assert!(eff.max_bytes_per_fetch <= o.max_bytes_per_fetch);
            prop_assert!(eff.max_requests_per_minute <= o.max_requests_per_minute);
        }
    }

    #[test]
    fn prop_plan_fetch_partitions_snapshot_exactly_without_silent_truncation(
        sizes in prop::collection::vec(0u64..=1024, 0..48),
        limits in arb_share_limits(),
    ) {
        let mut cursor = 0u64;
        let mut total_objects = 0u64;
        let mut total_bytes = 0u64;
        let mut pages = 0usize;

        loop {
            let page = plan_fetch(&sizes, cursor, &limits);
            prop_assert_eq!(page.start, cursor);
            prop_assert_eq!(page.end(), cursor.saturating_add(page.objects));
            prop_assert_eq!(page.is_capped(), page.capped_by.is_some());
            prop_assert_eq!(page.is_complete(), page.capped_by.is_none());
            prop_assert_eq!(page.capped_by.is_some(), page.resume_from.is_some());

            // Multi-object pages must respect both caps; single oversized objects
            // are served atomically alone.
            if page.objects > 1 {
                prop_assert!(page.objects <= limits.max_objects_per_fetch);
                prop_assert!(page.bytes <= limits.max_bytes_per_fetch);
            }

            let slice_start = usize::try_from(page.start).unwrap();
            let slice_end = usize::try_from(page.end()).unwrap();
            let expected_bytes: u64 = sizes[slice_start..slice_end]
                .iter()
                .copied()
                .fold(0u64, u64::saturating_add);
            prop_assert_eq!(page.bytes, expected_bytes);

            total_objects += page.objects;
            total_bytes = total_bytes.saturating_add(page.bytes);
            pages += 1;

            match page.resume_from {
                Some(next) => {
                    prop_assert!(next > cursor);
                    prop_assert_eq!(next, page.end());
                    prop_assert!(page.objects >= 1);
                    cursor = next;
                }
                None => break,
            }
            prop_assert!(pages <= sizes.len() + 1);
        }

        prop_assert_eq!(total_objects, sizes.len() as u64);
        let all_bytes: u64 = sizes.iter().copied().fold(0u64, u64::saturating_add);
        prop_assert_eq!(total_bytes, all_bytes);
    }

    #[test]
    fn prop_rate_limiter_enforces_exact_cap_and_window_reset(
        max_rpm in 1u32..=12,
        start_ms in 0u64..1_000_000,
        offset_ms in 0u64..RATE_WINDOW_MS,
    ) {
        let limits = ShareServingLimits {
            max_objects_per_fetch: 10,
            max_bytes_per_fetch: 1024,
            max_requests_per_minute: max_rpm,
        };
        let mut limiter = RateLimiter::new();
        for i in 0..max_rpm {
            prop_assert_eq!(
                limiter.remaining_requests("s1", "r1", &limits, start_ms),
                max_rpm - i
            );
            prop_assert!(limiter.check("s1", "r1", &limits, start_ms).is_ok());
        }
        prop_assert_eq!(limiter.remaining_requests("s1", "r1", &limits, start_ms), 0);

        let now = start_ms + offset_ms;
        let err = limiter.check("s1", "r1", &limits, now).unwrap_err();
        prop_assert!(err.is_rate_limited());
        prop_assert_eq!(err.name(), "rate_limited");
        prop_assert_eq!(err.retry_after_ms(), Some(RATE_WINDOW_MS - offset_ms));

        // After the full window elapses, pruning clears the window and fresh requests pass.
        let next_window = start_ms + RATE_WINDOW_MS;
        limiter.prune(next_window);
        prop_assert_eq!(limiter.tracked_windows(), 0);
        prop_assert!(limiter.check("s1", "r1", &limits, next_window).is_ok());
    }

    #[test]
    fn prop_owner_aggregate_tracker_all_or_nothing_budget_and_concurrency(
        limits in arb_owner_limits(),
        start_ms in 0u64..1_000_000,
        charge_objs in 0u64..=40,
        charge_bytes in 0u64..=1200,
    ) {
        let mut tracker = OwnerAggregateTracker::new(limits);
        prop_assert_eq!(tracker.limits(), &limits);
        prop_assert_eq!(
            tracker.remaining_budget("owner-a", start_ms),
            (limits.max_objects_per_window, limits.max_bytes_per_window)
        );

        let charge_res = tracker.charge("owner-a", charge_objs, charge_bytes, start_ms);
        if charge_objs <= limits.max_objects_per_window
            && charge_bytes <= limits.max_bytes_per_window
        {
            prop_assert!(charge_res.is_ok());
            prop_assert_eq!(
                tracker.remaining_budget("owner-a", start_ms),
                (
                    limits.max_objects_per_window - charge_objs,
                    limits.max_bytes_per_window - charge_bytes,
                )
            );
        } else {
            prop_assert_eq!(charge_res.unwrap_err(), ServingRefusal::OwnerAggregateExceeded);
            // Refused charge must apply nothing.
            prop_assert_eq!(
                tracker.remaining_budget("owner-a", start_ms),
                (limits.max_objects_per_window, limits.max_bytes_per_window)
            );
        }

        // Concurrency ceiling and clean drain via end_fetch.
        for _ in 0..limits.max_concurrent_fetches {
            prop_assert!(tracker.begin_fetch("owner-a").is_ok());
        }
        prop_assert_eq!(
            tracker.in_flight_count("owner-a"),
            limits.max_concurrent_fetches
        );
        prop_assert_eq!(tracker.remaining_concurrent_fetches("owner-a"), 0);
        prop_assert_eq!(
            tracker.begin_fetch("owner-a").unwrap_err(),
            ServingRefusal::OwnerConcurrencyExceeded
        );
        for _ in 0..limits.max_concurrent_fetches {
            tracker.end_fetch("owner-a");
        }
        tracker.end_fetch("owner-a"); // extra end_fetch is a no-op
        prop_assert_eq!(tracker.in_flight_count("owner-a"), 0);
    }
}

#[test]
fn zero_limits_validation_and_serving_gate_refusal_isolation() {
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
    assert!(defaults.validate().is_ok());

    assert_eq!(
        ShareServingLimits {
            max_objects_per_fetch: 0,
            ..defaults
        }
        .validate()
        .unwrap_err(),
        LimitsError::Zero("max_objects_per_fetch")
    );
    assert_eq!(
        ShareServingLimits {
            max_bytes_per_fetch: 0,
            ..defaults
        }
        .validate()
        .unwrap_err(),
        LimitsError::Zero("max_bytes_per_fetch")
    );
    assert_eq!(
        ShareServingLimits {
            max_requests_per_minute: 0,
            ..defaults
        }
        .validate()
        .unwrap_err(),
        LimitsError::Zero("max_requests_per_minute")
    );

    let owner_limits = OwnerAggregateLimits {
        max_objects_per_window: 2,
        max_bytes_per_window: 100,
        window_ms: 10_000,
        max_concurrent_fetches: 2,
    };
    assert!(owner_limits.validate().is_ok());
    assert_eq!(
        OwnerAggregateLimits {
            window_ms: 0,
            ..owner_limits
        }
        .validate()
        .unwrap_err(),
        LimitsError::Zero("window_ms")
    );

    // Aggregate refusal must NOT consume the reader's rate slot.
    let share_limits = ShareServingLimits {
        max_objects_per_fetch: 10,
        max_bytes_per_fetch: 1000,
        max_requests_per_minute: 1,
    };
    let mut gate = ServingGate::new(owner_limits);
    let refused = gate
        .serve_fetch("o1", "s1", "r1", &[200], 0, &share_limits, 1_000)
        .unwrap_err();
    assert_eq!(refused, ServingRefusal::OwnerAggregateExceeded);
    assert_eq!(refused.name(), "owner_aggregate_exceeded");
    assert_eq!(refused.retry_after_ms(), None);

    // Same reader in the same window still has their 1 rate slot available.
    let ok_page = gate
        .serve_fetch("o1", "s1", "r1", &[50], 0, &share_limits, 1_001)
        .unwrap();
    assert_eq!(ok_page.objects, 1);
    assert_eq!(ok_page.bytes, 50);
    assert!(ok_page.is_complete());
    assert!(!ok_page.is_empty());
    assert_eq!(FetchCap::Objects.name(), "objects");
    assert_eq!(FetchCap::Bytes.name(), "bytes");
}
