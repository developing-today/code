//! Property-based tests for `id_sync::serving_limits` (Refs #5802, Refs #5800, Refs #14780).
//!
//! Verifies `ShareServingLimits::effective` ceiling clamping and validation,
//! exact lossless snapshot partitioning in `plan_fetch` (including atomic
//! oversized-object handling), `RateLimiter` window caps and non-extending
//! refusals, and `ServingGate` refusal isolation and concurrency accounting.

use id_sync::serving_limits::{
    OwnerAggregateLimits, RATE_WINDOW_MS, RateLimiter, ServingGate, ServingRefusal,
    ShareServingLimits, plan_fetch,
};
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn share_limits_effective_clamps_to_platform_ceilings_and_validates(
        o_objs in 1u64..100_000,
        o_bytes in 1u64..10_000_000,
        o_rpm in 1u32..1_000,
        p_objs in 1u64..100_000,
        p_bytes in 1u64..10_000_000,
        p_rpm in 1u32..1_000,
    ) {
        prop_assert!(ShareServingLimits::v1_defaults().validate().is_ok());

        let owner = ShareServingLimits {
            max_objects_per_fetch: o_objs,
            max_bytes_per_fetch: o_bytes,
            max_requests_per_minute: o_rpm,
        };
        let platform = ShareServingLimits {
            max_objects_per_fetch: p_objs,
            max_bytes_per_fetch: p_bytes,
            max_requests_per_minute: p_rpm,
        };

        prop_assert!(owner.validate().is_ok());
        prop_assert!(platform.validate().is_ok());

        let eff = ShareServingLimits::effective(Some(&owner), &platform);
        prop_assert_eq!(eff.max_objects_per_fetch, o_objs.min(p_objs));
        prop_assert_eq!(eff.max_bytes_per_fetch, o_bytes.min(p_bytes));
        prop_assert_eq!(eff.max_requests_per_minute, o_rpm.min(p_rpm));
        let defaults = ShareServingLimits::v1_defaults();
        let expected_none = ShareServingLimits {
            max_objects_per_fetch: defaults.max_objects_per_fetch.min(p_objs),
            max_bytes_per_fetch: defaults.max_bytes_per_fetch.min(p_bytes),
            max_requests_per_minute: defaults.max_requests_per_minute.min(p_rpm),
        };
        prop_assert_eq!(ShareServingLimits::effective(None, &platform), expected_none);

        let zero_objs = ShareServingLimits {
            max_objects_per_fetch: 0,
            ..platform
        };
        prop_assert!(zero_objs.validate().is_err());
    }

    #[test]
    fn plan_fetch_partitions_snapshot_exactly_without_silent_truncation(
        sizes in proptest::collection::vec(0u64..2_000, 1..=32),
        max_objects in 1u64..=8,
        max_bytes in 1u64..=1_000,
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
            prop_assert!(steps <= sizes.len() + 1);
            let page = plan_fetch(&sizes, cursor, &limits);
            prop_assert_eq!(page.start, cursor);
            prop_assert!(!page.is_empty());
            prop_assert!(page.objects <= max_objects);

            // Atomic oversized object must be served alone rather than split or dropped.
            let first_size = sizes[cursor as usize];
            if first_size > max_bytes {
                prop_assert_eq!(page.objects, 1);
                prop_assert_eq!(page.bytes, first_size);
            } else {
                prop_assert!(page.bytes <= max_bytes);
            }

            total_objects += page.objects;
            total_bytes += page.bytes;

            if page.end() < sizes.len() as u64 {
                prop_assert!(page.is_capped());
                prop_assert!(!page.is_complete());
                prop_assert_eq!(page.resume_from, Some(page.end()));
                cursor = page.end();
            } else {
                prop_assert!(page.is_complete());
                prop_assert!(!page.is_capped());
                prop_assert_eq!(page.resume_from, None);
                break;
            }
        }

        prop_assert_eq!(total_objects, sizes.len() as u64);
        prop_assert_eq!(total_bytes, sizes.iter().sum::<u64>());
    }

    #[test]
    fn rate_limiter_enforces_exact_cap_and_resets_after_window(
        max_rpm in 1u32..=6,
        base_ms in 1_000u64..1_000_000,
        offset_ms in 0u64..59_999,
    ) {
        let limits = ShareServingLimits {
            max_objects_per_fetch: 100,
            max_bytes_per_fetch: 100_000,
            max_requests_per_minute: max_rpm,
        };
        let mut limiter = RateLimiter::new();

        for i in 0..max_rpm {
            prop_assert_eq!(
                limiter.remaining_requests("share-a", "reader-1", &limits, base_ms),
                max_rpm - i
            );
            prop_assert!(limiter.check("share-a", "reader-1", &limits, base_ms).is_ok());
        }
        prop_assert_eq!(
            limiter.remaining_requests("share-a", "reader-1", &limits, base_ms + offset_ms),
            0
        );

        let refused = limiter.check("share-a", "reader-1", &limits, base_ms + offset_ms);
        match refused {
            Err(err) => {
                prop_assert!(err.is_rate_limited());
                prop_assert_eq!(err.retry_after_ms(), Some(RATE_WINDOW_MS - offset_ms));
            }
            Ok(()) => {
                return Err(TestCaseError::fail("expected rate limit refusal"));
            }
        }

        // After window expires, requests are admitted again and prune clears stale entries.
        let after = base_ms + RATE_WINDOW_MS;
        prop_assert_eq!(
            limiter.remaining_requests("share-a", "reader-1", &limits, after),
            max_rpm
        );
        limiter.prune(after);
        prop_assert_eq!(limiter.tracked_windows(), 0);
        prop_assert!(limiter.check("share-a", "reader-1", &limits, after).is_ok());
    }

    #[test]
    fn serving_gate_preserves_rate_budget_on_owner_refusal_and_bounds_concurrency(
        max_conc in 1u32..=4,
        obj_size in 10u64..500,
        now_ms in 1_000u64..50_000,
    ) {
        let owner_limits = OwnerAggregateLimits {
            max_objects_per_window: 1,
            max_bytes_per_window: obj_size,
            window_ms: 60_000,
            max_concurrent_fetches: max_conc,
        };
        let share_limits = ShareServingLimits {
            max_objects_per_fetch: 5,
            max_bytes_per_fetch: obj_size * 10,
            max_requests_per_minute: 3,
        };

        let mut gate = ServingGate::new(owner_limits);

        // First fetch consumes the entire owner aggregate budget.
        let sizes = [obj_size];
        let page = gate
            .serve_fetch("owner-1", "share-1", "reader-1", &sizes, 0, &share_limits, now_ms)
            .map_err(|err| TestCaseError::fail(format!("first serve_fetch failed: {err:?}")))?;
        prop_assert_eq!(page.objects, 1);
        prop_assert_eq!(
            gate.remaining_requests("share-1", "reader-1", &share_limits, now_ms),
            2
        );

        // Second fetch is refused by owner aggregate; reader rate budget must remain untouched.
        let second = gate.serve_fetch("owner-1", "share-1", "reader-1", &sizes, 0, &share_limits, now_ms);
        prop_assert_eq!(second, Err(ServingRefusal::OwnerAggregateExceeded));
        prop_assert_eq!(
            gate.remaining_requests("share-1", "reader-1", &share_limits, now_ms),
            2
        );

        // Concurrency ceiling enforcement and release.
        for _ in 0..max_conc {
            prop_assert!(gate.begin_owner_fetch("owner-1").is_ok());
        }
        prop_assert_eq!(gate.owner_in_flight_count("owner-1"), max_conc);
        prop_assert_eq!(
            gate.begin_owner_fetch("owner-1"),
            Err(ServingRefusal::OwnerConcurrencyExceeded)
        );
        gate.end_owner_fetch("owner-1");
        prop_assert_eq!(gate.owner_in_flight_count("owner-1"), max_conc - 1);
    }
}
