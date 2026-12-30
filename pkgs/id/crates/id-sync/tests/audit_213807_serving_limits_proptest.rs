#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Property-based tests for `id_sync::serving_limits` (#5800, #5802, #14780, #14781, #14784).
//!
//! Covers:
//! - `ShareServingLimits::effective` clamping against platform ceilings and zero-field validation
//! - `plan_fetch` exact snapshot partitioning, oversized single-object handling, and resume invariants
//! - `RateLimiter` fixed-window admission, refusal `retry_after_ms`, headroom, and `prune` equivalence
//! - `OwnerAggregateTracker` all-or-nothing budget charges and concurrency slot tracking
//! - `ServingGate` rate-slot preservation on aggregate refusals and wire JSON round-trips

use id_sync::serving_limits::{
    FetchCap, FetchPage, LimitsError, OwnerAggregateLimits, OwnerAggregateTracker, RATE_WINDOW_MS,
    RateLimiter, ServingGate, ServingRefusal, ShareServingLimits, plan_fetch,
};
use proptest::prelude::*;

fn arb_share_limits() -> impl Strategy<Value = ShareServingLimits> {
    (1_u64..=20, 1_u64..=500, 1_u32..=20).prop_map(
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
    fn effective_limits_always_clamp_to_platform_ceilings_and_validate(
        owner_obj in 0_u64..=50_000,
        owner_bytes in 0_u64..=200_000_000,
        owner_rpm in 0_u32..=500,
        ceil_obj in 1_u64..=50_000,
        ceil_bytes in 1_u64..=200_000_000,
        ceil_rpm in 1_u32..=500,
        use_owner in any::<bool>(),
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
        prop_assert_eq!(ceilings.validate(), Ok(()));

        if owner_obj == 0 {
            prop_assert_eq!(owner.validate(), Err(LimitsError::Zero("max_objects_per_fetch")));
        } else if owner_bytes == 0 {
            prop_assert_eq!(owner.validate(), Err(LimitsError::Zero("max_bytes_per_fetch")));
        } else if owner_rpm == 0 {
            prop_assert_eq!(owner.validate(), Err(LimitsError::Zero("max_requests_per_minute")));
        } else {
            prop_assert_eq!(owner.validate(), Ok(()));
        }

        let eff = ShareServingLimits::effective(use_owner.then_some(&owner), &ceilings);
        prop_assert!(eff.max_objects_per_fetch <= ceilings.max_objects_per_fetch);
        prop_assert!(eff.max_bytes_per_fetch <= ceilings.max_bytes_per_fetch);
        prop_assert!(eff.max_requests_per_minute <= ceilings.max_requests_per_minute);

        let json = serde_json::to_string(&eff).unwrap();
        let decoded: ShareServingLimits = serde_json::from_str(&json).unwrap();
        prop_assert_eq!(decoded, eff);
    }

    #[test]
    fn plan_fetch_partitions_snapshot_exactly_and_never_drops_objects(
        sizes in prop::collection::vec(0_u64..=600, 0..=32),
        limits in arb_share_limits(),
    ) {
        let total_objects = u64::try_from(sizes.len()).unwrap();
        let total_bytes: u64 = sizes.iter().copied().sum();

        let mut from = 0_u64;
        let mut served_objects = 0_u64;
        let mut served_bytes = 0_u64;
        let mut iterations = 0_usize;

        loop {
            iterations += 1;
            prop_assert!(iterations <= sizes.len() + 1);

            let page = plan_fetch(&sizes, from, &limits);
            prop_assert_eq!(page.start, from);
            prop_assert_eq!(page.is_capped(), page.capped_by.is_some());
            prop_assert_eq!(page.is_capped(), page.resume_from.is_some());
            prop_assert_eq!(page.is_complete(), !page.is_capped());
            prop_assert_eq!(page.is_empty(), page.objects == 0);
            prop_assert_eq!(page.end(), page.start + page.objects);

            if from < total_objects {
                prop_assert!(page.objects >= 1);
                prop_assert!(page.objects <= limits.max_objects_per_fetch);
                if page.objects > 1 {
                    prop_assert!(page.bytes <= limits.max_bytes_per_fetch);
                }
            } else {
                prop_assert!(page.is_empty());
                prop_assert!(page.is_complete());
            }

            let encoded = serde_json::to_string(&page).unwrap();
            let decoded: FetchPage = serde_json::from_str(&encoded).unwrap();
            prop_assert_eq!(decoded, page);

            if let Some(cap) = page.capped_by {
                let expected_name = match cap {
                    FetchCap::Objects => "objects",
                    FetchCap::Bytes => "bytes",
                };
                prop_assert_eq!(cap.name(), expected_name);
            }

            served_objects += page.objects;
            served_bytes += page.bytes;

            match page.resume_from {
                Some(next) => {
                    prop_assert_eq!(next, page.end());
                    prop_assert!(next > from);
                    from = next;
                }
                None => break,
            }
        }

        prop_assert_eq!(served_objects, total_objects);
        prop_assert_eq!(served_bytes, total_bytes);
    }

    #[test]
    fn rate_limiter_window_enforcement_retry_delay_and_prune_equivalence(
        max_rpm in 1_u32..=12,
        t0 in 0_u64..1_000_000,
        offset_in_window in 0_u64..RATE_WINDOW_MS,
    ) {
        let limits = ShareServingLimits {
            max_objects_per_fetch: 10,
            max_bytes_per_fetch: 1000,
            max_requests_per_minute: max_rpm,
        };
        let mut limiter = RateLimiter::new();
        prop_assert_eq!(limiter.tracked_windows(), 0);
        prop_assert_eq!(limiter.remaining_requests("share-1", "reader-1", &limits, t0), max_rpm);

        for i in 0..max_rpm {
            prop_assert_eq!(limiter.check("share-1", "reader-1", &limits, t0), Ok(()));
            prop_assert_eq!(
                limiter.remaining_requests("share-1", "reader-1", &limits, t0),
                max_rpm - (i + 1)
            );
        }
        prop_assert_eq!(limiter.tracked_windows(), 1);

        let check_at = t0 + offset_in_window;
        let refusal = limiter.check("share-1", "reader-1", &limits, check_at).unwrap_err();
        let expected_retry = (t0 + RATE_WINDOW_MS) - check_at;
        prop_assert_eq!(refusal, ServingRefusal::RateLimited { retry_after_ms: expected_retry });
        prop_assert!(refusal.is_rate_limited());
        prop_assert_eq!(refusal.retry_after_ms(), Some(expected_retry));
        prop_assert_eq!(refusal.name(), "rate_limited");

        let next_window = t0 + RATE_WINDOW_MS;
        prop_assert_eq!(
            limiter.remaining_requests("share-1", "reader-1", &limits, next_window),
            max_rpm
        );
        limiter.prune(next_window);
        prop_assert_eq!(limiter.tracked_windows(), 0);
        prop_assert_eq!(limiter.check("share-1", "reader-1", &limits, next_window), Ok(()));
    }

    #[test]
    fn owner_aggregate_tracker_all_or_nothing_charge_and_concurrency(
        max_obj in 1_u64..=100,
        max_bytes in 1_u64..=10_000,
        window_ms in 1_u64..=60_000,
        max_conc in 1_u32..=8,
        charge_obj in 0_u64..=150,
        charge_bytes in 0_u64..=15_000,
        now_ms in 0_u64..1_000_000,
    ) {
        let limits = OwnerAggregateLimits {
            max_objects_per_window: max_obj,
            max_bytes_per_window: max_bytes,
            window_ms,
            max_concurrent_fetches: max_conc,
        };
        prop_assert_eq!(limits.validate(), Ok(()));

        let mut tracker = OwnerAggregateTracker::new(limits);
        prop_assert_eq!(tracker.limits(), &limits);
        prop_assert_eq!(tracker.remaining_budget("owner-a", now_ms), (max_obj, max_bytes));

        let res = tracker.charge("owner-a", charge_obj, charge_bytes, now_ms);
        if charge_obj <= max_obj && charge_bytes <= max_bytes {
            prop_assert_eq!(res, Ok(()));
            prop_assert_eq!(
                tracker.remaining_budget("owner-a", now_ms),
                (max_obj - charge_obj, max_bytes - charge_bytes)
            );
        } else {
            prop_assert_eq!(res, Err(ServingRefusal::OwnerAggregateExceeded));
            prop_assert_eq!(tracker.remaining_budget("owner-a", now_ms), (max_obj, max_bytes));
        }

        for i in 0..max_conc {
            prop_assert_eq!(tracker.begin_fetch("owner-a"), Ok(()));
            prop_assert_eq!(tracker.in_flight_count("owner-a"), i + 1);
            prop_assert_eq!(tracker.remaining_concurrent_fetches("owner-a"), max_conc - (i + 1));
        }
        prop_assert_eq!(
            tracker.begin_fetch("owner-a"),
            Err(ServingRefusal::OwnerConcurrencyExceeded)
        );
        for _ in 0..=max_conc {
            tracker.end_fetch("owner-a");
        }
        prop_assert_eq!(tracker.in_flight_count("owner-a"), 0);
        prop_assert_eq!(tracker.remaining_concurrent_fetches("owner-a"), max_conc);
    }

    #[test]
    fn serving_gate_aggregate_refusal_does_not_consume_rate_slot(
        obj_size in 101_u64..=500,
        max_rpm in 1_u32..=10,
        now_ms in 0_u64..1_000_000,
    ) {
        let owner_limits = OwnerAggregateLimits {
            max_objects_per_window: 10,
            max_bytes_per_window: 100,
            window_ms: 60_000,
            max_concurrent_fetches: 2,
        };
        let share_limits = ShareServingLimits {
            max_objects_per_fetch: 5,
            max_bytes_per_fetch: 1_000,
            max_requests_per_minute: max_rpm,
        };
        let mut gate = ServingGate::new(owner_limits);

        let err = gate
            .serve_fetch("owner-1", "share-1", "reader-1", &[obj_size], 0, &share_limits, now_ms)
            .unwrap_err();
        prop_assert_eq!(err, ServingRefusal::OwnerAggregateExceeded);
        prop_assert!(!err.is_rate_limited());
        prop_assert_eq!(err.retry_after_ms(), None);
        prop_assert_eq!(err.name(), "owner_aggregate_exceeded");

        // Rate window must remain completely untouched after an aggregate refusal.
        prop_assert_eq!(
            gate.remaining_requests("share-1", "reader-1", &share_limits, now_ms),
            max_rpm
        );
        prop_assert_eq!(gate.tracked_rate_windows(), 0);
        prop_assert_eq!(gate.owner_remaining_budget("owner-1", now_ms), (10, 100));

        // JSON round-trip for ServingRefusal.
        let json = serde_json::to_string(&err).unwrap();
        let decoded: ServingRefusal = serde_json::from_str(&json).unwrap();
        prop_assert_eq!(decoded, err);
    }
}
