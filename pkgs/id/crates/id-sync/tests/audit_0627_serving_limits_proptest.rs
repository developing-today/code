//! Property-based audit tests for `id_sync::serving_limits` covering exact
//! snapshot partitioning in `plan_fetch`, `ShareServingLimits::effective`
//! clamping and validation, `RateLimiter` fixed-window admission/reset,
//! `OwnerAggregateTracker` atomic budget and concurrency bounds, and
//! `ServingGate` refusal isolation (Refs #4406, Refs #25105).

use id_sync::serving_limits::{
    LimitsError, OwnerAggregateLimits, OwnerAggregateTracker, RATE_WINDOW_MS, RateLimiter,
    ServingGate, ServingRefusal, ShareServingLimits, plan_fetch,
};
use proptest::prelude::*;

fn valid_share_limits_strategy() -> impl Strategy<Value = ShareServingLimits> {
    (1u64..=32, 1u64..=4096, 1u32..=16).prop_map(
        |(max_objects_per_fetch, max_bytes_per_fetch, max_requests_per_minute)| {
            ShareServingLimits {
                max_objects_per_fetch,
                max_bytes_per_fetch,
                max_requests_per_minute,
            }
        },
    )
}

proptest! {
    #[test]
    fn plan_fetch_partitions_snapshot_exactly_without_dropping_objects(
        object_sizes in prop::collection::vec(0u64..=2048, 0..48),
        limits in valid_share_limits_strategy(),
    ) {
        let total_objects = u64::try_from(object_sizes.len()).unwrap_or(u64::MAX);
        let total_bytes: u64 = object_sizes
            .iter()
            .copied()
            .fold(0u64, u64::saturating_add);

        let mut cursor: u64 = 0;
        let mut seen_objects: u64 = 0;
        let mut seen_bytes: u64 = 0;
        let mut iterations: usize = 0;
        let max_iterations = object_sizes.len().saturating_add(2);

        loop {
            iterations += 1;
            prop_assert!(iterations <= max_iterations);

            let page = plan_fetch(&object_sizes, cursor, &limits);
            prop_assert_eq!(page.start, cursor);
            prop_assert_eq!(page.end(), page.start.saturating_add(page.objects));
            prop_assert_eq!(page.is_capped(), page.capped_by.is_some());
            prop_assert_eq!(page.capped_by.is_some(), page.resume_from.is_some());
            prop_assert_eq!(page.is_complete(), !page.is_capped());
            prop_assert_eq!(page.is_empty(), page.objects == 0);

            if cursor < total_objects {
                // Every non-empty remaining cut must make forward progress of at least 1 object
                // (an object larger than `max_bytes_per_fetch` is served alone, never dropped).
                prop_assert!(page.objects >= 1);
                prop_assert!(page.objects <= limits.max_objects_per_fetch);
            } else {
                prop_assert_eq!(page.objects, 0);
                prop_assert_eq!(page.bytes, 0);
                prop_assert!(page.is_complete());
            }

            seen_objects = seen_objects.saturating_add(page.objects);
            seen_bytes = seen_bytes.saturating_add(page.bytes);

            match page.resume_from {
                Some(next) => {
                    prop_assert_eq!(next, page.end());
                    prop_assert!(next > cursor);
                    cursor = next;
                }
                None => break,
            }
        }

        prop_assert_eq!(seen_objects, total_objects);
        prop_assert_eq!(seen_bytes, total_bytes);
    }

    #[test]
    fn effective_clamps_owner_limits_to_platform_ceilings_and_validates_zeros(
        owner in valid_share_limits_strategy(),
        platform in valid_share_limits_strategy(),
    ) {
        prop_assert_eq!(owner.validate(), Ok(()));
        prop_assert_eq!(platform.validate(), Ok(()));

        let eff_none = ShareServingLimits::effective(None, &platform);
        prop_assert_eq!(eff_none, platform);

        let eff = ShareServingLimits::effective(Some(&owner), &platform);
        prop_assert_eq!(
            eff.max_objects_per_fetch,
            owner.max_objects_per_fetch.min(platform.max_objects_per_fetch)
        );
        prop_assert_eq!(
            eff.max_bytes_per_fetch,
            owner.max_bytes_per_fetch.min(platform.max_bytes_per_fetch)
        );
        prop_assert_eq!(
            eff.max_requests_per_minute,
            owner.max_requests_per_minute.min(platform.max_requests_per_minute)
        );

        let zero_obj = ShareServingLimits {
            max_objects_per_fetch: 0,
            ..owner
        };
        prop_assert_eq!(
            zero_obj.validate(),
            Err(LimitsError::Zero("max_objects_per_fetch"))
        );

        let zero_bytes = ShareServingLimits {
            max_bytes_per_fetch: 0,
            ..owner
        };
        prop_assert_eq!(
            zero_bytes.validate(),
            Err(LimitsError::Zero("max_bytes_per_fetch"))
        );

        let zero_rpm = ShareServingLimits {
            max_requests_per_minute: 0,
            ..owner
        };
        prop_assert_eq!(
            zero_rpm.validate(),
            Err(LimitsError::Zero("max_requests_per_minute"))
        );
    }

    #[test]
    fn rate_limiter_enforces_exact_quota_and_resets_after_window(
        max_rpm in 1u32..=12,
        start_ms in 0u64..1_000_000,
        offset_ms in 0u64..(RATE_WINDOW_MS - 1),
    ) {
        let limits = ShareServingLimits {
            max_objects_per_fetch: 10,
            max_bytes_per_fetch: 1024,
            max_requests_per_minute: max_rpm,
        };
        let mut limiter = RateLimiter::new();
        let now_within = start_ms.saturating_add(offset_ms);

        for i in 0..max_rpm {
            prop_assert_eq!(limiter.check("share-a", "reader-1", &limits, start_ms), Ok(()));
            prop_assert_eq!(
                limiter.remaining_requests("share-a", "reader-1", &limits, start_ms),
                max_rpm - i - 1
            );
        }

        // Next request within the same window is refused without extending the window.
        let refusal = limiter.check("share-a", "reader-1", &limits, now_within);
        match refusal {
            Err(ServingRefusal::RateLimited { retry_after_ms }) => {
                prop_assert!(retry_after_ms > 0);
                prop_assert!(retry_after_ms <= RATE_WINDOW_MS);
            }
            other => {
                return Err(TestCaseError::fail(format!(
                    "expected RateLimited refusal, got {other:?}"
                )));
            }
        }

        // After RATE_WINDOW_MS elapses from window start, quota resets cleanly.
        let after_window = start_ms.saturating_add(RATE_WINDOW_MS);
        prop_assert_eq!(
            limiter.remaining_requests("share-a", "reader-1", &limits, after_window),
            max_rpm
        );
        prop_assert_eq!(
            limiter.check("share-a", "reader-1", &limits, after_window),
            Ok(())
        );
    }

    #[test]
    fn owner_aggregate_tracker_enforces_atomic_charge_and_concurrency(
        max_obj in 1u64..=100,
        max_bytes in 1u64..=10_000,
        window_ms in 100u64..=60_000,
        max_conc in 1u32..=8,
        req_obj in 0u64..=150,
        req_bytes in 0u64..=15_000,
        now_ms in 0u64..100_000,
    ) {
        let limits = OwnerAggregateLimits {
            max_objects_per_window: max_obj,
            max_bytes_per_window: max_bytes,
            window_ms,
            max_concurrent_fetches: max_conc,
        };
        prop_assert_eq!(limits.validate(), Ok(()));

        let mut tracker = OwnerAggregateTracker::new(limits);
        let before_budget = tracker.remaining_budget("owner-1", now_ms);
        prop_assert_eq!(before_budget, (max_obj, max_bytes));

        let charge_res = tracker.charge("owner-1", req_obj, req_bytes, now_ms);
        if req_obj > max_obj || req_bytes > max_bytes {
            prop_assert_eq!(charge_res, Err(ServingRefusal::OwnerAggregateExceeded));
            prop_assert_eq!(tracker.remaining_budget("owner-1", now_ms), before_budget);
        } else {
            prop_assert_eq!(charge_res, Ok(()));
            prop_assert_eq!(
                tracker.remaining_budget("owner-1", now_ms),
                (max_obj - req_obj, max_bytes - req_bytes)
            );
        }

        // Concurrency cap is exact and reversible via end_fetch.
        for i in 0..max_conc {
            prop_assert_eq!(tracker.begin_fetch("owner-1"), Ok(()));
            prop_assert_eq!(tracker.in_flight_count("owner-1"), i + 1);
            prop_assert_eq!(
                tracker.remaining_concurrent_fetches("owner-1"),
                max_conc - i - 1
            );
        }
        prop_assert_eq!(
            tracker.begin_fetch("owner-1"),
            Err(ServingRefusal::OwnerConcurrencyExceeded)
        );
        tracker.end_fetch("owner-1");
        prop_assert_eq!(tracker.in_flight_count("owner-1"), max_conc - 1);
        prop_assert_eq!(tracker.begin_fetch("owner-1"), Ok(()));
    }

    #[test]
    fn serving_gate_aggregate_refusal_leaves_reader_rate_window_untouched(
        max_rpm in 1u32..=10,
        obj_size in 50u64..=500,
        now_ms in 0u64..100_000,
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
            max_concurrent_fetches: 4,
        };
        let mut gate = ServingGate::new(owner_limits);
        let sizes = [obj_size];

        let res = gate.serve_fetch(
            "owner-x",
            "share-x",
            "reader-x",
            &sizes,
            0,
            &share_limits,
            now_ms,
        );
        prop_assert_eq!(res, Err(ServingRefusal::OwnerAggregateExceeded));
        // Refused fetch must not consume any rate-limit slot for the reader.
        prop_assert_eq!(
            gate.remaining_requests("share-x", "reader-x", &share_limits, now_ms),
            max_rpm
        );
    }
}
