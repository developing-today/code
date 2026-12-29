//! Property-based tests for `id_sync::serving_limits`.
//!
//! Covers `ShareServingLimits::effective` ceiling clamping, zero-field
//! validation ordering for `ShareServingLimits` and `OwnerAggregateLimits`,
//! exact snapshot partitioning by `plan_fetch`, fixed-window `RateLimiter`
//! invariants, all-or-nothing `OwnerAggregateTracker` accounting and
//! concurrency balance, and `ServingGate::serve_fetch` refusal isolation.

use id_sync::serving_limits::{
    DEFAULT_MAX_BYTES_PER_FETCH, DEFAULT_MAX_OBJECTS_PER_FETCH, DEFAULT_MAX_REQUESTS_PER_MINUTE,
    FetchCap, LimitsError, OwnerAggregateLimits, OwnerAggregateTracker, RATE_WINDOW_MS,
    RateLimiter, ServingGate, ServingRefusal, ShareServingLimits, plan_fetch,
};
use proptest::prelude::*;

fn arb_nonzero_share_limits() -> impl Strategy<Value = ShareServingLimits> {
    (1u64..=32, 1u64..=4096, 1u32..=16).prop_map(|(objs, bytes, rpm)| ShareServingLimits {
        max_objects_per_fetch: objs,
        max_bytes_per_fetch: bytes,
        max_requests_per_minute: rpm,
    })
}

fn arb_owner_limits() -> impl Strategy<Value = OwnerAggregateLimits> {
    (1u64..=64, 1u64..=8192, 1u64..=120_000, 1u32..=8).prop_map(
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
    #![proptest_config(ProptestConfig::with_cases(96))]

    #[test]
    fn share_limits_effective_clamps_to_platform_ceilings_and_is_idempotent(
        owner_objs in 0u64..=20_000,
        owner_bytes in 0u64..=200_000_000,
        owner_rpm in 0u32..=200,
        ceil_objs in 1u64..=20_000,
        ceil_bytes in 1u64..=200_000_000,
        ceil_rpm in 1u32..=200,
    ) {
        let owner = ShareServingLimits {
            max_objects_per_fetch: owner_objs,
            max_bytes_per_fetch: owner_bytes,
            max_requests_per_minute: owner_rpm,
        };
        let ceilings = ShareServingLimits {
            max_objects_per_fetch: ceil_objs,
            max_bytes_per_fetch: ceil_bytes,
            max_requests_per_minute: ceil_rpm,
        };

        let eff = ShareServingLimits::effective(Some(&owner), &ceilings);
        prop_assert_eq!(eff.max_objects_per_fetch, owner_objs.min(ceil_objs));
        prop_assert_eq!(eff.max_bytes_per_fetch, owner_bytes.min(ceil_bytes));
        prop_assert_eq!(eff.max_requests_per_minute, owner_rpm.min(ceil_rpm));
        prop_assert_eq!(ShareServingLimits::effective(Some(&eff), &ceilings), eff);

        let default_eff = ShareServingLimits::effective(None, &ceilings);
        prop_assert_eq!(
            default_eff.max_objects_per_fetch,
            DEFAULT_MAX_OBJECTS_PER_FETCH.min(ceil_objs)
        );
        prop_assert_eq!(
            default_eff.max_bytes_per_fetch,
            DEFAULT_MAX_BYTES_PER_FETCH.min(ceil_bytes)
        );
        prop_assert_eq!(
            default_eff.max_requests_per_minute,
            DEFAULT_MAX_REQUESTS_PER_MINUTE.min(ceil_rpm)
        );
    }

    #[test]
    fn limits_validate_reports_first_zero_field_deterministically(
        s_objs in 0u64..=3,
        s_bytes in 0u64..=3,
        s_rpm in 0u32..=3,
        o_objs in 0u64..=3,
        o_bytes in 0u64..=3,
        o_win in 0u64..=3,
        o_conc in 0u32..=3,
    ) {
        let share = ShareServingLimits {
            max_objects_per_fetch: s_objs,
            max_bytes_per_fetch: s_bytes,
            max_requests_per_minute: s_rpm,
        };
        let expected_share = if s_objs == 0 {
            Err(LimitsError::Zero("max_objects_per_fetch"))
        } else if s_bytes == 0 {
            Err(LimitsError::Zero("max_bytes_per_fetch"))
        } else if s_rpm == 0 {
            Err(LimitsError::Zero("max_requests_per_minute"))
        } else {
            Ok(())
        };
        prop_assert_eq!(share.validate(), expected_share);

        let owner = OwnerAggregateLimits {
            max_objects_per_window: o_objs,
            max_bytes_per_window: o_bytes,
            window_ms: o_win,
            max_concurrent_fetches: o_conc,
        };
        let expected_owner = if o_objs == 0 {
            Err(LimitsError::Zero("max_objects_per_window"))
        } else if o_bytes == 0 {
            Err(LimitsError::Zero("max_bytes_per_window"))
        } else if o_win == 0 {
            Err(LimitsError::Zero("window_ms"))
        } else if o_conc == 0 {
            Err(LimitsError::Zero("max_concurrent_fetches"))
        } else {
            Ok(())
        };
        prop_assert_eq!(owner.validate(), expected_owner);
    }

    #[test]
    fn plan_fetch_partitions_snapshot_exactly_and_enforces_caps(
        sizes in prop::collection::vec(0u64..=1024, 0..=40),
        limits in arb_nonzero_share_limits(),
    ) {
        let mut cursor = 0u64;
        let mut total_objects = 0u64;
        let mut total_bytes = 0u64;
        let expected_objects = u64::try_from(sizes.len()).unwrap_or(u64::MAX);
        let expected_bytes: u64 = sizes.iter().copied().fold(0u64, u64::saturating_add);

        let mut pages = 0usize;
        loop {
            let page = plan_fetch(&sizes, cursor, &limits);
            pages += 1;
            prop_assert!(pages <= sizes.len() + 1);
            prop_assert_eq!(page.start, cursor);
            prop_assert_eq!(page.end(), page.start.saturating_add(page.objects));
            prop_assert_eq!(page.is_capped(), page.capped_by.is_some());
            prop_assert_eq!(page.is_complete(), page.capped_by.is_none());
            prop_assert_eq!(page.is_empty(), page.objects == 0);
            prop_assert_eq!(page.capped_by.is_some(), page.resume_from.is_some());

            if cursor < expected_objects {
                prop_assert!(page.objects >= 1);
                prop_assert!(page.objects <= limits.max_objects_per_fetch);
                if page.objects > 1 {
                    prop_assert!(page.bytes <= limits.max_bytes_per_fetch);
                }
            } else {
                prop_assert!(page.is_empty());
                prop_assert!(page.is_complete());
            }

            total_objects = total_objects.saturating_add(page.objects);
            total_bytes = total_bytes.saturating_add(page.bytes);

            if let Some(next_cursor) = page.resume_from {
                prop_assert_eq!(next_cursor, page.end());
                let cap = page.capped_by.unwrap_or(FetchCap::Objects);
                prop_assert!(cap.name() == "objects" || cap.name() == "bytes");
                cursor = next_cursor;
            } else {
                break;
            }
        }

        prop_assert_eq!(total_objects, expected_objects);
        prop_assert_eq!(total_bytes, expected_bytes);
    }

    #[test]
    fn rate_limiter_enforces_rpm_window_reset_and_prune_equivalence(
        rpm in 1u32..=12,
        start_ms in 0u64..=10_000_000,
        intra_offset in 0u64..(RATE_WINDOW_MS - 1),
    ) {
        let limits = ShareServingLimits {
            max_objects_per_fetch: 10,
            max_bytes_per_fetch: 1024,
            max_requests_per_minute: rpm,
        };
        let mut limiter = RateLimiter::new();
        prop_assert_eq!(limiter.remaining_requests("s1", "r1", &limits, start_ms), rpm);

        for used in 0..rpm {
            let t = start_ms.saturating_add(intra_offset.min(used as u64));
            prop_assert_eq!(limiter.check("s1", "r1", &limits, t), Ok(()));
            prop_assert_eq!(
                limiter.remaining_requests("s1", "r1", &limits, t),
                rpm.saturating_sub(used + 1)
            );
        }

        let probe_ms = start_ms.saturating_add(intra_offset);
        let refusal = limiter.check("s1", "r1", &limits, probe_ms);
        match refusal {
            Err(refusal_val @ ServingRefusal::RateLimited { retry_after_ms }) => {
                prop_assert!(refusal_val.is_rate_limited());
                prop_assert_eq!(refusal_val.name(), "rate_limited");
                prop_assert_eq!(refusal_val.retry_after_ms(), Some(retry_after_ms));
                let expected_retry = start_ms
                    .saturating_add(RATE_WINDOW_MS)
                    .saturating_sub(probe_ms);
                prop_assert_eq!(retry_after_ms, expected_retry);
            }
            other => prop_assert!(false, "expected RateLimited, got {:?}", other),
        }

        let after_window = start_ms.saturating_add(RATE_WINDOW_MS);
        prop_assert_eq!(limiter.remaining_requests("s1", "r1", &limits, after_window), rpm);
        limiter.prune(after_window);
        prop_assert_eq!(limiter.tracked_windows(), 0);
        prop_assert_eq!(limiter.check("s1", "r1", &limits, after_window), Ok(()));
    }

    #[test]
    fn owner_aggregate_tracker_charges_atomically_and_balances_concurrency(
        limits in arb_owner_limits(),
        now_ms in 0u64..=10_000_000,
        charge_objs in 0u64..=80,
        charge_bytes in 0u64..=10_000,
    ) {
        let mut tracker = OwnerAggregateTracker::new(limits);
        prop_assert_eq!(tracker.limits(), &limits);
        prop_assert_eq!(
            tracker.remaining_budget("owner-a", now_ms),
            (limits.max_objects_per_window, limits.max_bytes_per_window)
        );

        let fits = charge_objs <= limits.max_objects_per_window
            && charge_bytes <= limits.max_bytes_per_window;
        let res = tracker.charge("owner-a", charge_objs, charge_bytes, now_ms);
        if fits {
            prop_assert_eq!(res, Ok(()));
            prop_assert_eq!(
                tracker.remaining_budget("owner-a", now_ms),
                (
                    limits.max_objects_per_window - charge_objs,
                    limits.max_bytes_per_window - charge_bytes,
                )
            );
        } else {
            prop_assert_eq!(res, Err(ServingRefusal::OwnerAggregateExceeded));
            prop_assert_eq!(
                tracker.remaining_budget("owner-a", now_ms),
                (limits.max_objects_per_window, limits.max_bytes_per_window)
            );
        }

        for slot in 0..limits.max_concurrent_fetches {
            prop_assert_eq!(tracker.begin_fetch("owner-a"), Ok(()));
            prop_assert_eq!(tracker.in_flight_count("owner-a"), slot + 1);
            prop_assert_eq!(
                tracker.remaining_concurrent_fetches("owner-a"),
                limits.max_concurrent_fetches - (slot + 1)
            );
        }
        prop_assert_eq!(
            tracker.begin_fetch("owner-a"),
            Err(ServingRefusal::OwnerConcurrencyExceeded)
        );

        for _ in 0..limits.max_concurrent_fetches {
            tracker.end_fetch("owner-a");
        }
        tracker.end_fetch("owner-a");
        prop_assert_eq!(tracker.in_flight_count("owner-a"), 0);
        prop_assert_eq!(
            tracker.remaining_concurrent_fetches("owner-a"),
            limits.max_concurrent_fetches
        );
    }

    #[test]
    fn serving_gate_aggregate_refusal_does_not_consume_rate_slot(
        obj_size in 100u64..=1000,
        now_ms in 0u64..=10_000_000,
    ) {
        let owner_limits = OwnerAggregateLimits {
            max_objects_per_window: 1,
            max_bytes_per_window: obj_size - 1,
            window_ms: 60_000,
            max_concurrent_fetches: 2,
        };
        let share_limits = ShareServingLimits {
            max_objects_per_fetch: 10,
            max_bytes_per_fetch: 4096,
            max_requests_per_minute: 1,
        };
        let mut gate = ServingGate::new(owner_limits);

        // First fetch is refused by owner aggregate byte ceiling.
        let refused = gate.serve_fetch(
            "owner-1",
            "share-1",
            "reader-1",
            &[obj_size],
            0,
            &share_limits,
            now_ms,
        );
        prop_assert_eq!(refused, Err(ServingRefusal::OwnerAggregateExceeded));

        // Same-window retry with a smaller object must still have its single rate slot.
        let admitted = gate.serve_fetch(
            "owner-1",
            "share-1",
            "reader-1",
            &[obj_size - 1],
            0,
            &share_limits,
            now_ms,
        );
        prop_assert!(admitted.is_ok());

        // Now the single rate slot is consumed.
        let limited = gate.serve_fetch(
            "owner-1",
            "share-1",
            "reader-1",
            &[],
            0,
            &share_limits,
            now_ms,
        );
        prop_assert!(matches!(limited, Err(ServingRefusal::RateLimited { .. })), "expected RateLimited refusal");
    }
}
