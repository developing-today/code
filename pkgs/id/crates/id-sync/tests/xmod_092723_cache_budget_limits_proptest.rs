//! Property-based tests for `negative_cache`, `receive_budget`, and `serving_limits`.
//!
//! Run ID: `20261223-092723` (Rank 2 slice `negative_cache_receive_budget_serving_limits`).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_sync::negative_cache::{MAX_NEGATIVE_CACHE_BYTES, NegativeResolutionCache};
use id_sync::receive_budget::{ReceiveBudget, ReceiveHeadroomMetrics, ReceivePause};
use id_sync::serving_limits::{
    LimitsError, OwnerAggregateLimits, RATE_WINDOW_MS, RateLimiter, ServingGate, ServingRefusal,
    ShareServingLimits, plan_fetch,
};
use proptest::prelude::*;

proptest! {
    #[test]
    fn negative_cache_ttl_expiry_and_zero_ttl_semantics(
        key in any::<[u8; 32]>(),
        now in 0u64..=(u64::MAX / 2),
        ttl in 1u64..=86_400u64,
        step_before in 0u64..=86_400u64,
        step_after in 0u64..=86_400u64,
    ) {
        let mut cache = NegativeResolutionCache::new();
        prop_assert!(!cache.contains(&key, now));
        prop_assert_eq!(cache.payload_bytes(), 0);

        cache.insert(key, now, ttl);
        prop_assert!(cache.payload_bytes() > 0);
        prop_assert!(cache.payload_bytes() <= MAX_NEGATIVE_CACHE_BYTES);

        let t_live = now.saturating_add(step_before % ttl);
        prop_assert!(cache.contains(&key, t_live));

        let t_expired = now.saturating_add(ttl).saturating_add(step_after);
        prop_assert!(!cache.contains(&key, t_expired));
        prop_assert_eq!(cache.payload_bytes(), 0);

        // Zero TTL removes any existing entry and retains nothing.
        cache.insert(key, now, ttl);
        prop_assert!(cache.contains(&key, now));
        cache.insert(key, now, 0);
        prop_assert!(!cache.contains(&key, now));
        prop_assert_eq!(cache.payload_bytes(), 0);
    }

    #[test]
    fn receive_budget_atomic_charging_and_precedence(
        max_objects in 0u64..=1_000u64,
        max_bytes in 0u64..=100_000u64,
        units in prop::collection::vec((0u64..=300u64, 0u64..=30_000u64), 1..=20),
    ) {
        let mut budget = ReceiveBudget::new(max_objects, max_bytes);
        let mut metrics = ReceiveHeadroomMetrics::new();
        let mut expected_obj = max_objects;
        let mut expected_bytes = max_bytes;
        let mut expected_obj_pauses = 0u64;
        let mut expected_byte_pauses = 0u64;

        for (objs, bytes) in units {
            let before = budget;
            let res = budget.accept_recorded(objs, bytes, &mut metrics);
            if objs > expected_obj {
                prop_assert_eq!(res, Err(ReceivePause::ObjectLimit));
                prop_assert_eq!(budget, before);
                expected_obj_pauses += 1;
            } else if bytes > expected_bytes {
                prop_assert_eq!(res, Err(ReceivePause::ByteLimit));
                prop_assert_eq!(budget, before);
                expected_byte_pauses += 1;
            } else {
                prop_assert_eq!(res, Ok(()));
                expected_obj -= objs;
                expected_bytes -= bytes;
                prop_assert_eq!(budget.remaining_objects(), expected_obj);
                prop_assert_eq!(budget.remaining_bytes(), expected_bytes);
            }
            prop_assert_eq!(budget.is_exhausted(), expected_obj == 0 || expected_bytes == 0);
        }

        prop_assert_eq!(metrics.receive_pause_count(ReceivePause::ObjectLimit), expected_obj_pauses);
        prop_assert_eq!(metrics.receive_pause_count(ReceivePause::ByteLimit), expected_byte_pauses);
        prop_assert_eq!(metrics.total_pauses(), expected_obj_pauses + expected_byte_pauses);
    }

    #[test]
    fn serving_limits_effective_clamps_to_platform_ceilings_and_validates_zeros(
        owner_obj in 1u64..=50_000u64,
        owner_bytes in 1u64..=500_000_000u64,
        owner_rpm in 1u32..=500u32,
        ceil_obj in 1u64..=50_000u64,
        ceil_bytes in 1u64..=500_000_000u64,
        ceil_rpm in 1u32..=500u32,
    ) {
        let owner = ShareServingLimits {
            max_objects_per_fetch: owner_obj,
            max_bytes_per_fetch: owner_bytes,
            max_requests_per_minute: owner_rpm,
        };
        let ceilings = ShareServingLimits {
            max_objects_per_fetch: ceil_obj,
            max_bytes_per_fetch: ceil_bytes,
            max_requests_per_minute: ceil_rpm,
        };

        prop_assert_eq!(owner.validate(), Ok(()));
        prop_assert_eq!(ceilings.validate(), Ok(()));

        let eff = ShareServingLimits::effective(Some(&owner), &ceilings);
        prop_assert!(eff.max_objects_per_fetch <= ceil_obj);
        prop_assert!(eff.max_bytes_per_fetch <= ceil_bytes);
        prop_assert!(eff.max_requests_per_minute <= ceil_rpm);
        prop_assert_eq!(eff.max_objects_per_fetch, owner_obj.min(ceil_obj));
        prop_assert_eq!(eff.max_bytes_per_fetch, owner_bytes.min(ceil_bytes));
        prop_assert_eq!(eff.max_requests_per_minute, owner_rpm.min(ceil_rpm));

        let zero_obj = ShareServingLimits { max_objects_per_fetch: 0, ..owner };
        prop_assert_eq!(zero_obj.validate(), Err(LimitsError::Zero("max_objects_per_fetch")));
        let zero_bytes = ShareServingLimits { max_bytes_per_fetch: 0, ..owner };
        prop_assert_eq!(zero_bytes.validate(), Err(LimitsError::Zero("max_bytes_per_fetch")));
        let zero_rpm = ShareServingLimits { max_requests_per_minute: 0, ..owner };
        prop_assert_eq!(zero_rpm.validate(), Err(LimitsError::Zero("max_requests_per_minute")));
    }

    #[test]
    fn plan_fetch_partitions_snapshot_exactly_without_dropping_or_duplicating(
        sizes in prop::collection::vec(1u64..=10_000u64, 0..=40),
        max_objects in 1u64..=10u64,
        max_bytes in 1u64..=25_000u64,
    ) {
        let limits = ShareServingLimits {
            max_objects_per_fetch: max_objects,
            max_bytes_per_fetch: max_bytes,
            max_requests_per_minute: 60,
        };

        let mut from = 0u64;
        let mut total_objects = 0u64;
        let mut total_bytes = 0u64;
        let expected_objects = u64::try_from(sizes.len()).unwrap();
        let expected_bytes: u64 = sizes.iter().copied().sum();

        loop {
            let page = plan_fetch(&sizes, from, &limits);
            prop_assert_eq!(page.start, from);
            prop_assert_eq!(page.capped_by.is_some(), page.resume_from.is_some());

            total_objects += page.objects;
            total_bytes += page.bytes;

            if expected_objects > from {
                // Always makes progress by at least one atomic object.
                prop_assert!(page.objects >= 1);
            }

            match page.resume_from {
                Some(next) => {
                    prop_assert_eq!(next, from + page.objects);
                    prop_assert!(next < expected_objects);
                    from = next;
                }
                None => {
                    prop_assert_eq!(from + page.objects, expected_objects);
                    break;
                }
            }
        }

        prop_assert_eq!(total_objects, expected_objects);
        prop_assert_eq!(total_bytes, expected_bytes);
    }

    #[test]
    fn rate_limiter_and_serving_gate_respect_window_reset_and_refusal_atomicity(
        rpm in 1u32..=8u32,
        start_ms in 0u64..=1_000_000u64,
    ) {
        let share_limits = ShareServingLimits {
            max_objects_per_fetch: 10,
            max_bytes_per_fetch: 1_000,
            max_requests_per_minute: rpm,
        };
        let mut limiter = RateLimiter::new();
        for _ in 0..rpm {
            prop_assert_eq!(limiter.check("share-a", "reader-1", &share_limits, start_ms), Ok(()));
        }
        let refused = limiter.check("share-a", "reader-1", &share_limits, start_ms + 1);
        prop_assert!(matches!(
            refused,
            Err(ServingRefusal::RateLimited { retry_after_ms }) if retry_after_ms == RATE_WINDOW_MS - 1
        ), "expected Err(RateLimited)");
        // Window resets cleanly once RATE_WINDOW_MS elapses.
        prop_assert_eq!(
            limiter.check("share-a", "reader-1", &share_limits, start_ms + RATE_WINDOW_MS),
            Ok(())
        );

        // ServingGate aggregate refusal must not consume the reader's rate slot.
        let owner_limits = OwnerAggregateLimits {
            max_objects_per_window: 1,
            max_bytes_per_window: 50,
            window_ms: RATE_WINDOW_MS,
            max_concurrent_fetches: 1,
        };
        prop_assert_eq!(owner_limits.validate(), Ok(()));
        let mut gate = ServingGate::new(owner_limits);
        let single_rpm = ShareServingLimits {
            max_objects_per_fetch: 10,
            max_bytes_per_fetch: 1_000,
            max_requests_per_minute: 1,
        };
        let agg_err = gate.serve_fetch(
            "owner-1",
            "share-a",
            "reader-1",
            &[100],
            0,
            &single_rpm,
            start_ms,
        );
        prop_assert_eq!(agg_err, Err(ServingRefusal::OwnerAggregateExceeded));

        // The single rate slot is still available for a smaller fetch that fits the owner budget.
        let ok_page = gate.serve_fetch(
            "owner-1",
            "share-a",
            "reader-1",
            &[25],
            0,
            &single_rpm,
            start_ms,
        );
        prop_assert!(ok_page.is_ok());
    }
}
