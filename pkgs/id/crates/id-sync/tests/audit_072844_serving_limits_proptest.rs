//! Property-based audit tests for `id_sync::serving_limits` (Run 195).
//!
//! Covers `ShareServingLimits` defaults/clamping/validation,
//! `OwnerAggregateLimits` validation, `plan_fetch` pagination invariants,
//! `RateLimiter` fixed-window accounting and non-counting refusals,
//! `OwnerAggregateTracker` atomic budget and concurrency tracking, and
//! `ServingGate` cross-layer refusal isolation (Refs #5802, #5800, #14841,
//! #4406, #25105).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_sync::serving_limits::{
    DEFAULT_MAX_BYTES_PER_FETCH, DEFAULT_MAX_OBJECTS_PER_FETCH, DEFAULT_MAX_REQUESTS_PER_MINUTE,
    FetchCap, LimitsError, OwnerAggregateLimits, OwnerAggregateTracker, RATE_WINDOW_MS,
    RateLimiter, ServingGate, ServingRefusal, ShareServingLimits, plan_fetch,
};
use proptest::prelude::*;

fn valid_share_limits_strategy() -> impl Strategy<Value = ShareServingLimits> {
    (1u64..=50u64, 1u64..=4_096u64, 1u32..=32u32).prop_map(
        |(max_objects_per_fetch, max_bytes_per_fetch, max_requests_per_minute)| {
            ShareServingLimits {
                max_objects_per_fetch,
                max_bytes_per_fetch,
                max_requests_per_minute,
            }
        },
    )
}

fn valid_owner_limits_strategy() -> impl Strategy<Value = OwnerAggregateLimits> {
    (
        1u64..=100u64,
        1u64..=10_000u64,
        100u64..=120_000u64,
        1u32..=16u32,
    )
        .prop_map(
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
    #![proptest_config(ProptestConfig { cases: 128, ..ProptestConfig::default() })]

    #[test]
    fn prop_share_limits_defaults_effective_clamping_and_validation(
        owner in valid_share_limits_strategy(),
        ceiling in valid_share_limits_strategy(),
    ) {
        let defaults = ShareServingLimits::v1_defaults();
        prop_assert_eq!(defaults.max_objects_per_fetch, DEFAULT_MAX_OBJECTS_PER_FETCH);
        prop_assert_eq!(defaults.max_bytes_per_fetch, DEFAULT_MAX_BYTES_PER_FETCH);
        prop_assert_eq!(defaults.max_requests_per_minute, DEFAULT_MAX_REQUESTS_PER_MINUTE);
        prop_assert_eq!(defaults.validate(), Ok(()));

        prop_assert_eq!(ShareServingLimits::effective(None, &ceiling), ceiling);

        let eff = ShareServingLimits::effective(Some(&owner), &ceiling);
        prop_assert_eq!(
            eff.max_objects_per_fetch,
            owner.max_objects_per_fetch.min(ceiling.max_objects_per_fetch)
        );
        prop_assert_eq!(
            eff.max_bytes_per_fetch,
            owner.max_bytes_per_fetch.min(ceiling.max_bytes_per_fetch)
        );
        prop_assert_eq!(
            eff.max_requests_per_minute,
            owner.max_requests_per_minute.min(ceiling.max_requests_per_minute)
        );
        prop_assert_eq!(eff.validate(), Ok(()));

        let mut z1 = owner;
        z1.max_objects_per_fetch = 0;
        prop_assert_eq!(z1.validate(), Err(LimitsError::Zero("max_objects_per_fetch")));

        let mut z2 = owner;
        z2.max_bytes_per_fetch = 0;
        prop_assert_eq!(z2.validate(), Err(LimitsError::Zero("max_bytes_per_fetch")));

        let mut z3 = owner;
        z3.max_requests_per_minute = 0;
        prop_assert_eq!(z3.validate(), Err(LimitsError::Zero("max_requests_per_minute")));
    }

    #[test]
    fn prop_owner_aggregate_limits_validation_zero_fields(
        limits in valid_owner_limits_strategy(),
    ) {
        prop_assert_eq!(limits.validate(), Ok(()));

        let mut z1 = limits;
        z1.max_objects_per_window = 0;
        prop_assert_eq!(z1.validate(), Err(LimitsError::Zero("max_objects_per_window")));

        let mut z2 = limits;
        z2.max_bytes_per_window = 0;
        prop_assert_eq!(z2.validate(), Err(LimitsError::Zero("max_bytes_per_window")));

        let mut z3 = limits;
        z3.window_ms = 0;
        prop_assert_eq!(z3.validate(), Err(LimitsError::Zero("window_ms")));

        let mut z4 = limits;
        z4.max_concurrent_fetches = 0;
        prop_assert_eq!(z4.validate(), Err(LimitsError::Zero("max_concurrent_fetches")));
    }

    #[test]
    fn prop_plan_fetch_pagination_covers_snapshot_without_overlap_or_loss(
        sizes in prop::collection::vec(1u64..=256u64, 0..=80),
        max_objects in 1u64..=12u64,
        max_bytes in 256u64..=2_048u64,
    ) {
        let limits = ShareServingLimits {
            max_objects_per_fetch: max_objects,
            max_bytes_per_fetch: max_bytes,
            max_requests_per_minute: 60,
        };

        let mut cursor = 0u64;
        let mut total_objects = 0u64;
        let mut total_bytes = 0u64;
        let mut steps = 0usize;

        loop {
            steps += 1;
            prop_assert!(steps <= sizes.len() + 2, "pagination must terminate");
            let page = plan_fetch(&sizes, cursor, &limits);
            prop_assert_eq!(page.start, cursor);
            prop_assert_eq!(page.end(), page.start + page.objects);
            prop_assert!(page.objects <= limits.max_objects_per_fetch);
            prop_assert!(page.bytes <= limits.max_bytes_per_fetch);

            total_objects += page.objects;
            total_bytes += page.bytes;

            if page.is_complete() {
                prop_assert!(!page.is_capped());
                prop_assert_eq!(page.capped_by, None);
                prop_assert_eq!(page.resume_from, None);
                break;
            }
            prop_assert!(page.is_capped());
            prop_assert!(!page.is_empty());
            match page.capped_by {
                Some(FetchCap::Objects) => {
                    prop_assert_eq!(FetchCap::Objects.name(), "objects");
                    prop_assert_eq!(page.objects, limits.max_objects_per_fetch);
                }
                Some(FetchCap::Bytes) => {
                    prop_assert_eq!(FetchCap::Bytes.name(), "bytes");
                }
                None => return Err(TestCaseError::fail("capped page must report capped_by")),
            }
            let next = match page.resume_from {
                Some(n) => n,
                None => return Err(TestCaseError::fail("capped page must report resume_from")),
            };
            prop_assert_eq!(next, page.end());
            prop_assert!(next > cursor);
            cursor = next;
        }

        prop_assert_eq!(total_objects, sizes.len() as u64);
        prop_assert_eq!(total_bytes, sizes.iter().copied().sum::<u64>());

        // Past-the-end cursor always returns an empty, complete page.
        let past_end = plan_fetch(&sizes, (sizes.len() as u64).saturating_add(5), &limits);
        prop_assert!(past_end.is_empty());
        prop_assert!(past_end.is_complete());
        prop_assert!(!past_end.is_capped());
    }

    #[test]
    fn prop_rate_limiter_window_budget_refusal_non_counting_and_reset(
        max_rpm in 1u32..=12u32,
        t0 in 1_000u64..1_000_000u64,
        offset in 0u64..(RATE_WINDOW_MS - 1),
    ) {
        let limits = ShareServingLimits {
            max_objects_per_fetch: 100,
            max_bytes_per_fetch: 10_000,
            max_requests_per_minute: max_rpm,
        };
        let mut limiter = RateLimiter::new();
        prop_assert_eq!(limiter.tracked_windows(), 0);
        prop_assert_eq!(limiter.remaining_requests("s1", "r1", &limits, t0), max_rpm);

        for i in 0..max_rpm {
            prop_assert_eq!(limiter.check("s1", "r1", &limits, t0), Ok(()));
            prop_assert_eq!(
                limiter.remaining_requests("s1", "r1", &limits, t0),
                max_rpm - i - 1
            );
        }
        prop_assert_eq!(limiter.tracked_windows(), 1);

        // Refused request returns exact retry_after_ms and does not extend window.
        let t_refuse = t0 + offset;
        let refusal = limiter.check("s1", "r1", &limits, t_refuse).unwrap_err();
        let expected_retry = t0 + RATE_WINDOW_MS - t_refuse;
        prop_assert_eq!(
            refusal,
            ServingRefusal::RateLimited {
                retry_after_ms: expected_retry,
            }
        );
        prop_assert!(refusal.is_rate_limited());
        prop_assert_eq!(refusal.name(), "rate_limited");
        prop_assert_eq!(refusal.retry_after_ms(), Some(expected_retry));

        // Window opens at t0 + RATE_WINDOW_MS and prune drops expired windows.
        let t_reset = t0 + RATE_WINDOW_MS;
        prop_assert_eq!(
            limiter.remaining_requests("s1", "r1", &limits, t_reset),
            max_rpm
        );
        limiter.prune(t_reset);
        prop_assert_eq!(limiter.tracked_windows(), 0);
        prop_assert_eq!(limiter.check("s1", "r1", &limits, t_reset), Ok(()));
    }

    #[test]
    fn prop_owner_aggregate_tracker_budget_atomic_refusal_and_concurrency(
        limits in valid_owner_limits_strategy(),
        t0 in 1_000u64..1_000_000u64,
        obj_frac in 0u64..=100u64,
        byte_frac in 0u64..=100u64,
    ) {
        let mut tracker = OwnerAggregateTracker::new(limits);
        prop_assert_eq!(tracker.limits(), &limits);
        prop_assert_eq!(
            tracker.remaining_budget("owner-a", t0),
            (limits.max_objects_per_window, limits.max_bytes_per_window)
        );

        let charge_objs = (limits.max_objects_per_window * obj_frac) / 100;
        let charge_bytes = (limits.max_bytes_per_window * byte_frac) / 100;
        prop_assert_eq!(
            tracker.charge("owner-a", charge_objs, charge_bytes, t0),
            Ok(())
        );
        let rem_after = tracker.remaining_budget("owner-a", t0);
        prop_assert_eq!(
            rem_after,
            (
                limits.max_objects_per_window - charge_objs,
                limits.max_bytes_per_window - charge_bytes,
            )
        );

        // Exceeding object budget refuses atomically without mutating remaining budget.
        let over = tracker.charge("owner-a", rem_after.0.saturating_add(1), 0, t0);
        prop_assert_eq!(over, Err(ServingRefusal::OwnerAggregateExceeded));
        let err = over.unwrap_err();
        prop_assert!(!err.is_rate_limited());
        prop_assert_eq!(err.retry_after_ms(), None);
        prop_assert_eq!(err.name(), "owner_aggregate_exceeded");
        prop_assert_eq!(tracker.remaining_budget("owner-a", t0), rem_after);

        // Concurrency accounting saturates cleanly.
        for i in 0..limits.max_concurrent_fetches {
            prop_assert_eq!(tracker.begin_fetch("owner-a"), Ok(()));
            prop_assert_eq!(tracker.in_flight_count("owner-a"), i + 1);
            prop_assert_eq!(
                tracker.remaining_concurrent_fetches("owner-a"),
                limits.max_concurrent_fetches - i - 1
            );
        }
        let conc_err = tracker.begin_fetch("owner-a").unwrap_err();
        prop_assert_eq!(conc_err, ServingRefusal::OwnerConcurrencyExceeded);
        prop_assert_eq!(conc_err.name(), "owner_concurrency_exceeded");

        for _ in 0..(limits.max_concurrent_fetches + 2) {
            tracker.end_fetch("owner-a");
        }
        prop_assert_eq!(tracker.in_flight_count("owner-a"), 0);
        prop_assert_eq!(
            tracker.remaining_concurrent_fetches("owner-a"),
            limits.max_concurrent_fetches
        );
    }

    #[test]
    fn prop_serving_gate_aggregate_refusal_preserves_rate_window(
        max_rpm in 1u32..=10u32,
        t0 in 1_000u64..1_000_000u64,
        obj_size in 50u64..=500u64,
    ) {
        let share_limits = ShareServingLimits {
            max_objects_per_fetch: 10,
            max_bytes_per_fetch: 10_000,
            max_requests_per_minute: max_rpm,
        };
        let owner_limits = OwnerAggregateLimits {
            max_objects_per_window: 10,
            max_bytes_per_window: obj_size - 1,
            window_ms: 60_000,
            max_concurrent_fetches: 2,
        };
        let mut gate = ServingGate::new(owner_limits);

        let res = gate.serve_fetch(
            "owner-1",
            "share-1",
            "reader-1",
            &[obj_size],
            0,
            &share_limits,
            t0,
        );
        prop_assert_eq!(res, Err(ServingRefusal::OwnerAggregateExceeded));
        // Rate window must remain completely untouched after an aggregate refusal.
        prop_assert_eq!(
            gate.remaining_requests("share-1", "reader-1", &share_limits, t0),
            max_rpm
        );
        prop_assert_eq!(gate.tracked_rate_windows(), 0);
    }
}
