//! Property-based tests for `id_sync::serving_limits`.
//!
//! Covers effective-limit clamping and validation, lossless `plan_fetch`
//! pagination including atomic oversized objects, `RateLimiter` window
//! non-extension on refused retries and pruning invariance,
//! `OwnerAggregateTracker` all-or-nothing charging and concurrency balance,
//! and `ServingGate` cross-layer atomicity.
//!
//! Refs #4406, #5802, #14841.

use id_sync::serving_limits::{
    OwnerAggregateLimits, OwnerAggregateTracker, RATE_WINDOW_MS, RateLimiter, ServingGate,
    ServingRefusal, ShareServingLimits, plan_fetch,
};
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// `ShareServingLimits::effective` never exceeds platform ceilings and
    /// `validate()` accepts iff every field is nonzero.
    #[test]
    fn prop_effective_limits_clamped_by_platform_ceilings_and_validation(
        owner_objs in 0u64..=5_000,
        owner_bytes in 0u64..=50_000,
        owner_rpm in 0u32..=200,
        ceil_objs in 1u64..=5_000,
        ceil_bytes in 1u64..=50_000,
        ceil_rpm in 1u32..=200,
    ) {
        let ceilings = ShareServingLimits {
            max_objects_per_fetch: ceil_objs,
            max_bytes_per_fetch: ceil_bytes,
            max_requests_per_minute: ceil_rpm,
        };
        prop_assert!(ceilings.validate().is_ok());
        let defaults = ShareServingLimits::v1_defaults();
        let expected = ShareServingLimits {
            max_objects_per_fetch: defaults.max_objects_per_fetch.min(ceilings.max_objects_per_fetch),
            max_bytes_per_fetch: defaults.max_bytes_per_fetch.min(ceilings.max_bytes_per_fetch),
            max_requests_per_minute: defaults.max_requests_per_minute.min(ceilings.max_requests_per_minute),
        };
        prop_assert_eq!(ShareServingLimits::effective(None, &ceilings), expected);

        let tuned = ShareServingLimits {
            max_objects_per_fetch: owner_objs,
            max_bytes_per_fetch: owner_bytes,
            max_requests_per_minute: owner_rpm,
        };
        let tuned_all_nonzero = owner_objs > 0 && owner_bytes > 0 && owner_rpm > 0;
        prop_assert_eq!(tuned.validate().is_ok(), tuned_all_nonzero);

        let eff = ShareServingLimits::effective(Some(&tuned), &ceilings);
        prop_assert!(eff.max_objects_per_fetch <= ceilings.max_objects_per_fetch);
        prop_assert!(eff.max_bytes_per_fetch <= ceilings.max_bytes_per_fetch);
        prop_assert!(eff.max_requests_per_minute <= ceilings.max_requests_per_minute);
    }

    /// Iterating `plan_fetch` via `resume_from` partitions `object_sizes` with
    /// zero gaps or overlaps, preserves exact byte sum, and guarantees atomic
    /// single-object progress when an object exceeds `max_bytes_per_fetch`.
    #[test]
    fn prop_plan_fetch_lossless_partition_and_atomic_oversized_progress(
        sizes in prop::collection::vec(0u64..=2_000, 0..48),
        max_objects in 1u64..=12,
        max_bytes in 1u64..=1_500,
    ) {
        let limits = ShareServingLimits {
            max_objects_per_fetch: max_objects,
            max_bytes_per_fetch: max_bytes,
            max_requests_per_minute: 60,
        };
        let total_objects = sizes.len() as u64;
        let expected_bytes: u64 = sizes.iter().copied().sum();

        let mut cursor = 0u64;
        let mut seen_objects = 0u64;
        let mut seen_bytes = 0u64;
        let mut steps = 0usize;
        let max_steps = sizes.len().saturating_add(1);

        loop {
            steps += 1;
            prop_assert!(steps <= max_steps, "plan_fetch failed to terminate");

            let page = plan_fetch(&sizes, cursor, &limits);
            prop_assert_eq!(page.start, cursor);
            prop_assert_eq!(page.end(), page.start.saturating_add(page.objects));
            prop_assert!(page.objects <= limits.max_objects_per_fetch);

            if page.objects > 1 {
                prop_assert!(page.bytes <= limits.max_bytes_per_fetch);
            }

            let slice_start = page.start as usize;
            let slice_end = page.end() as usize;
            let slice_sum: u64 = sizes[slice_start..slice_end].iter().copied().sum();
            prop_assert_eq!(page.bytes, slice_sum);

            seen_objects = seen_objects.saturating_add(page.objects);
            seen_bytes = seen_bytes.saturating_add(page.bytes);

            if let Some(next) = page.resume_from {
                prop_assert!(page.is_capped());
                prop_assert!(!page.is_complete());
                prop_assert!(next > cursor);
                prop_assert_eq!(next, page.end());
                cursor = next;
            } else {
                prop_assert!(!page.is_capped());
                prop_assert!(page.is_complete());
                prop_assert_eq!(page.end(), total_objects);
                break;
            }
        }

        prop_assert_eq!(seen_objects, total_objects);
        prop_assert_eq!(seen_bytes, expected_bytes);
    }

    /// `RateLimiter` admits up to `max_requests_per_minute` requests per window,
    /// refuses retries without extending the window, and drops expired windows on `prune`.
    #[test]
    fn prop_rate_limiter_refused_retries_do_not_extend_window_and_prune_invariant(
        rpm in 1u32..=10,
        t0 in 0u64..=100_000,
        retry_offset in 1u64..RATE_WINDOW_MS,
    ) {
        let limits = ShareServingLimits {
            max_objects_per_fetch: 100,
            max_bytes_per_fetch: 10_000,
            max_requests_per_minute: rpm,
        };
        let mut limiter = RateLimiter::new();

        for i in 0..rpm {
            prop_assert_eq!(
                limiter.remaining_requests("share-a", "reader-1", &limits, t0),
                rpm - i
            );
            prop_assert_eq!(limiter.check("share-a", "reader-1", &limits, t0), Ok(()));
        }
        prop_assert_eq!(
            limiter.remaining_requests("share-a", "reader-1", &limits, t0),
            0
        );

        // Retry within the active window must be refused with exact retry_after_ms.
        let retry_now = t0.saturating_add(retry_offset);
        let expected_retry = t0
            .saturating_add(RATE_WINDOW_MS)
            .saturating_sub(retry_now);
        let refused = limiter.check("share-a", "reader-1", &limits, retry_now);
        prop_assert_eq!(
            refused,
            Err(ServingRefusal::RateLimited {
                retry_after_ms: expected_retry,
            })
        );
        if let Err(r) = refused {
            prop_assert!(r.is_rate_limited());
            prop_assert_eq!(r.retry_after_ms(), Some(expected_retry));
            prop_assert_eq!(r.name(), "rate_limited");
        }

        // Window opens at t0 + RATE_WINDOW_MS (refused retry did not extend it).
        let after_window = t0.saturating_add(RATE_WINDOW_MS);
        limiter.prune(after_window);
        prop_assert_eq!(limiter.tracked_windows(), 0);
        prop_assert_eq!(
            limiter.remaining_requests("share-a", "reader-1", &limits, after_window),
            rpm
        );
        prop_assert_eq!(
            limiter.check("share-a", "reader-1", &limits, after_window),
            Ok(())
        );
    }

    /// `OwnerAggregateTracker` enforces all-or-nothing charging and exact
    /// concurrency accounting with saturating `end_fetch`.
    #[test]
    fn prop_owner_aggregate_all_or_nothing_charge_and_concurrency_balance(
        max_objs in 5u64..=100,
        max_bytes in 50u64..=5_000,
        max_conc in 1u32..=8,
        window_ms in 1_000u64..=60_000,
        first_objs in 1u64..=5,
        first_bytes in 1u64..=50,
        t0 in 0u64..=10_000,
    ) {
        let limits = OwnerAggregateLimits {
            max_objects_per_window: max_objs,
            max_bytes_per_window: max_bytes,
            window_ms,
            max_concurrent_fetches: max_conc,
        };
        prop_assert!(limits.validate().is_ok());

        let mut tracker = OwnerAggregateTracker::new(limits);
        prop_assert_eq!(tracker.charge("owner-1", first_objs, first_bytes, t0), Ok(()));
        let before = tracker.remaining_budget("owner-1", t0);
        prop_assert_eq!(before, (max_objs - first_objs, max_bytes - first_bytes));

        // Over-ceiling charge must fail atomically without modifying remaining budget.
        let over_objs = before.0.saturating_add(1);
        prop_assert_eq!(
            tracker.charge("owner-1", over_objs, 0, t0),
            Err(ServingRefusal::OwnerAggregateExceeded)
        );
        prop_assert_eq!(tracker.remaining_budget("owner-1", t0), before);

        // Concurrency ceiling admission and symmetric release.
        for i in 0..max_conc {
            prop_assert_eq!(tracker.in_flight_count("owner-1"), i);
            prop_assert_eq!(tracker.remaining_concurrent_fetches("owner-1"), max_conc - i);
            prop_assert_eq!(tracker.begin_fetch("owner-1"), Ok(()));
        }
        prop_assert_eq!(
            tracker.begin_fetch("owner-1"),
            Err(ServingRefusal::OwnerConcurrencyExceeded)
        );

        for _ in 0..max_conc {
            tracker.end_fetch("owner-1");
        }
        // Extra end_fetch is a saturating no-op.
        tracker.end_fetch("owner-1");
        prop_assert_eq!(tracker.in_flight_count("owner-1"), 0);
        prop_assert_eq!(tracker.remaining_concurrent_fetches("owner-1"), max_conc);
    }

    /// Through `ServingGate::serve_fetch`, an `OwnerAggregateExceeded` refusal
    /// leaves the reader's rate-limiter headroom completely untouched.
    #[test]
    fn prop_serving_gate_aggregate_refusal_leaves_rate_window_untouched(
        rpm in 2u32..=12,
        obj_size in 10u64..=500,
        t0 in 0u64..=50_000,
    ) {
        let share_limits = ShareServingLimits {
            max_objects_per_fetch: 10,
            max_bytes_per_fetch: 10_000,
            max_requests_per_minute: rpm,
        };
        let owner_limits = OwnerAggregateLimits {
            max_objects_per_window: 1,
            max_bytes_per_window: obj_size,
            window_ms: 60_000,
            max_concurrent_fetches: 4,
        };
        let mut gate = ServingGate::new(owner_limits);
        let sizes = [obj_size];

        // First fetch succeeds and consumes the entire owner aggregate budget + 1 rate slot.
        let first = gate.serve_fetch("owner-a", "share-1", "reader-1", &sizes, 0, &share_limits, t0);
        prop_assert!(first.is_ok());
        prop_assert_eq!(
            gate.remaining_requests("share-1", "reader-1", &share_limits, t0),
            rpm - 1
        );
        prop_assert_eq!(gate.owner_remaining_budget("owner-a", t0), (0, 0));

        // Second fetch is refused by owner aggregate; reader's rate headroom must NOT decrease.
        let second = gate.serve_fetch("owner-a", "share-1", "reader-1", &sizes, 0, &share_limits, t0);
        prop_assert_eq!(second, Err(ServingRefusal::OwnerAggregateExceeded));
        prop_assert_eq!(
            gate.remaining_requests("share-1", "reader-1", &share_limits, t0),
            rpm - 1
        );
    }
}
