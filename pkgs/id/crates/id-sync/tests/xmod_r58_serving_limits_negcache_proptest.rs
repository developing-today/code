//! Cross-module property-based tests for `id-sync` `serving_limits` and
//! `negative_cache` (Run 58, `Refs #4406`).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_sync::negative_cache::{MAX_NEGATIVE_CACHE_BYTES, NegativeResolutionCache};
use id_sync::serving_limits::{
    FetchCap, LimitsError, OwnerAggregateLimits, OwnerAggregateTracker, RATE_WINDOW_MS,
    RateLimiter, ServingGate, ServingRefusal, ShareServingLimits, plan_fetch,
};
use proptest::prelude::*;

proptest! {
    #[test]
    fn share_limits_effective_clamps_to_platform_ceilings(
        o_obj in 1_u64..100_000,
        o_bytes in 1_u64..10_000_000,
        o_rpm in 1_u32..1_000,
        p_obj in 1_u64..100_000,
        p_bytes in 1_u64..10_000_000,
        p_rpm in 1_u32..1_000,
    ) {
        let owner = ShareServingLimits {
            max_objects_per_fetch: o_obj,
            max_bytes_per_fetch: o_bytes,
            max_requests_per_minute: o_rpm,
        };
        let platform = ShareServingLimits {
            max_objects_per_fetch: p_obj,
            max_bytes_per_fetch: p_bytes,
            max_requests_per_minute: p_rpm,
        };
        prop_assert_eq!(owner.validate(), Ok(()));
        prop_assert_eq!(platform.validate(), Ok(()));

        let eff = ShareServingLimits::effective(Some(&owner), &platform);
        prop_assert!(eff.max_objects_per_fetch <= platform.max_objects_per_fetch);
        prop_assert!(eff.max_bytes_per_fetch <= platform.max_bytes_per_fetch);
        prop_assert!(eff.max_requests_per_minute <= platform.max_requests_per_minute);
        prop_assert_eq!(eff.max_objects_per_fetch, o_obj.min(p_obj));
        prop_assert_eq!(eff.max_bytes_per_fetch, o_bytes.min(p_bytes));
        prop_assert_eq!(eff.max_requests_per_minute, o_rpm.min(p_rpm));

        // Zero limits fail validation.
        let zero_obj = ShareServingLimits { max_objects_per_fetch: 0, ..owner };
        prop_assert!(matches!(zero_obj.validate(), Err(LimitsError::Zero(_))));
    }

    #[test]
    fn plan_fetch_paginates_all_objects_within_caps(
        sizes in proptest::collection::vec(1_u64..512, 0..64),
        max_objects in 1_u64..16,
        max_bytes in 512_u64..4096,
    ) {
        let limits = ShareServingLimits {
            max_objects_per_fetch: max_objects,
            max_bytes_per_fetch: max_bytes,
            max_requests_per_minute: 60,
        };
        let mut cursor = 0_u64;
        let mut total_objects = 0_u64;
        let mut total_bytes = 0_u64;
        let expected_bytes: u64 = sizes.iter().copied().sum();

        for _ in 0..=(sizes.len() + 1) {
            let page = plan_fetch(&sizes, cursor, &limits);
            prop_assert_eq!(page.start, cursor);
            prop_assert!(page.objects <= max_objects);
            if page.objects > 1 {
                prop_assert!(page.bytes <= max_bytes);
            }
            prop_assert_eq!(page.end(), page.start + page.objects);
            prop_assert_eq!(page.is_capped(), !page.is_complete());
            total_objects += page.objects;
            total_bytes += page.bytes;
            if let Some(next) = page.resume_from {
                prop_assert!(page.capped_by.is_some());
                prop_assert!(matches!(page.capped_by.unwrap(), FetchCap::Objects | FetchCap::Bytes));
                prop_assert!(next > cursor);
                cursor = next;
            } else {
                prop_assert!(page.is_complete());
                break;
            }
        }
        prop_assert_eq!(total_objects, u64::try_from(sizes.len()).unwrap());
        prop_assert_eq!(total_bytes, expected_bytes);
    }

    #[test]
    fn rate_limiter_and_serving_gate_enforce_caps_and_window_reset(
        max_rpm in 1_u32..8,
        max_conc in 1_u32..5,
        t0 in 1_000_u64..1_000_000,
    ) {
        let share_limits = ShareServingLimits {
            max_objects_per_fetch: 10,
            max_bytes_per_fetch: 10_000,
            max_requests_per_minute: max_rpm,
        };
        let mut rl = RateLimiter::new();
        for _ in 0..max_rpm {
            prop_assert_eq!(rl.check("share-1", "reader-1", &share_limits, t0), Ok(()));
        }
        let refused = rl.check("share-1", "reader-1", &share_limits, t0 + 1).unwrap_err();
        prop_assert!(refused.is_rate_limited());
        prop_assert!(refused.retry_after_ms().is_some());

        // Window resets at t0 + RATE_WINDOW_MS.
        prop_assert_eq!(rl.check("share-1", "reader-1", &share_limits, t0 + RATE_WINDOW_MS), Ok(()));

        // Concurrency and aggregate limits on ServingGate.
        let owner_limits = OwnerAggregateLimits {
            max_objects_per_window: 5,
            max_bytes_per_window: 500,
            window_ms: 60_000,
            max_concurrent_fetches: max_conc,
        };
        prop_assert_eq!(owner_limits.validate(), Ok(()));
        let mut tracker = OwnerAggregateTracker::new(owner_limits);
        for _ in 0..max_conc {
            prop_assert_eq!(tracker.begin_fetch("owner-a"), Ok(()));
        }
        prop_assert_eq!(
            tracker.begin_fetch("owner-a"),
            Err(ServingRefusal::OwnerConcurrencyExceeded)
        );
        tracker.end_fetch("owner-a");
        prop_assert_eq!(tracker.begin_fetch("owner-a"), Ok(()));

        // Aggregate charge refuses when exceeding budget without mutating spent balance.
        prop_assert_eq!(tracker.charge("owner-a", 3, 300, t0), Ok(()));
        prop_assert_eq!(
            tracker.charge("owner-a", 3, 300, t0),
            Err(ServingRefusal::OwnerAggregateExceeded)
        );
        prop_assert_eq!(tracker.charge("owner-a", 2, 200, t0), Ok(()));

        // ServingGate enforces both layers cleanly.
        let mut gate = ServingGate::new(owner_limits);
        let page = gate
            .serve_fetch("owner-b", "s1", "r1", &[100, 100], 0, &share_limits, t0)
            .unwrap();
        prop_assert_eq!(page.objects, 2);
        prop_assert_eq!(page.bytes, 200);
    }

    #[test]
    fn negative_cache_ttl_budget_and_prune_invariants(
        keys in proptest::collection::vec(any::<[u8; 32]>(), 1..32),
        t0 in 1_000_u64..100_000,
        ttl in 1_u64..1_000,
    ) {
        let mut cache = NegativeResolutionCache::new();
        prop_assert!(cache.is_empty());
        prop_assert_eq!(cache.budget_bytes(), MAX_NEGATIVE_CACHE_BYTES);

        for k in &keys {
            cache.insert(*k, t0, ttl);
        }
        prop_assert!(cache.payload_bytes() <= cache.budget_bytes());
        prop_assert_eq!(
            cache.remaining_budget_bytes(),
            cache.budget_bytes().saturating_sub(cache.payload_bytes())
        );

        // Before expiry, inserted keys hit.
        for k in &keys {
            prop_assert!(cache.contains(k, t0 + ttl - 1));
        }

        // At/after expiry, pruning removes all expired entries.
        let before = cache.entry_count();
        let pruned = cache.prune_expired(t0 + ttl);
        prop_assert_eq!(pruned, before);
        prop_assert!(cache.is_empty());
        prop_assert_eq!(cache.payload_bytes(), 0);
    }
}
