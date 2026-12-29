//! Cross-module property-based tests for `receive_budget`, `serving_limits`,
//! and `negative_cache` (Run 32, 20261223-121640).
//!
//! Covers:
//! - Exact snapshot partitioning by `plan_fetch` fed into `ReceiveBudget::accept_recorded`
//!   and `ReceiveHeadroomMetrics` conservation / zero-partial-charge on pause.
//! - `ServingGate::serve_fetch` refusal isolation (aggregate refusal consumes zero
//!   rate-limiter slots), window rollover at `RATE_WINDOW_MS`, and `prune` transparency.
//! - `ShareServingLimits::validate`, `OwnerAggregateLimits::validate`, and
//!   `begin_owner_fetch` / `end_owner_fetch` concurrency invariants.
//! - `NegativeResolutionCache` zero-TTL rejection, TTL expiration with saturating
//!   addition, and `MAX_NEGATIVE_CACHE_BYTES` budget invariants.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_sync::negative_cache::{MAX_NEGATIVE_CACHE_BYTES, NegativeResolutionCache};
use id_sync::receive_budget::{ReceiveBudget, ReceiveHeadroomMetrics, ReceivePause};
use id_sync::serving_limits::{
    LimitsError, OwnerAggregateLimits, RATE_WINDOW_MS, ServingGate, ServingRefusal,
    ShareServingLimits, plan_fetch,
};
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn prop_plan_fetch_partitions_snapshot_and_conserves_receive_budget(
        sizes in prop::collection::vec(1u64..4096, 0..64),
        max_objs in 1u64..16,
        max_bytes in 64u64..8192,
        rx_obj_cap in 0u64..64,
        rx_byte_cap in 0u64..16_384,
    ) {
        let ceiling = ShareServingLimits {
            max_objects_per_fetch: max_objs,
            max_bytes_per_fetch: max_bytes,
            max_requests_per_minute: 60,
        };
        let eff = ShareServingLimits::effective(None, &ceiling);
        prop_assert!(eff.validate().is_ok());
        prop_assert!(eff.max_objects_per_fetch <= ceiling.max_objects_per_fetch);
        prop_assert!(eff.max_bytes_per_fetch <= ceiling.max_bytes_per_fetch);

        let mut from = 0u64;
        let mut total_objs = 0u64;
        let mut total_bytes = 0u64;
        let mut budget = ReceiveBudget::new(rx_obj_cap, rx_byte_cap);
        let mut metrics = ReceiveHeadroomMetrics::new();
        let mut accepted_objs = 0u64;
        let mut accepted_bytes = 0u64;

        loop {
            let page = plan_fetch(&sizes, from, &eff);
            prop_assert_eq!(page.start, from);
            prop_assert_eq!(page.capped_by.is_some(), page.resume_from.is_some());

            total_objs = total_objs.saturating_add(page.objects);
            total_bytes = total_bytes.saturating_add(page.bytes);

            let before_o = budget.remaining_objects();
            let before_b = budget.remaining_bytes();
            match budget.accept_recorded(page.objects, page.bytes, &mut metrics) {
                Ok(()) => {
                    accepted_objs += page.objects;
                    accepted_bytes += page.bytes;
                    prop_assert_eq!(budget.remaining_objects(), before_o - page.objects);
                    prop_assert_eq!(budget.remaining_bytes(), before_b - page.bytes);
                }
                Err(pause) => {
                    // Atomic denial: zero partial charge.
                    prop_assert_eq!(budget.remaining_objects(), before_o);
                    prop_assert_eq!(budget.remaining_bytes(), before_b);
                    if page.objects > before_o {
                        prop_assert_eq!(pause, ReceivePause::ObjectLimit);
                    } else {
                        prop_assert_eq!(pause, ReceivePause::ByteLimit);
                    }
                }
            }

            if let Some(next) = page.resume_from {
                prop_assert!(next > from);
                from = next;
            } else {
                break;
            }
        }

        let expected_bytes: u64 = sizes.iter().copied().sum();
        prop_assert_eq!(total_objs, sizes.len() as u64);
        prop_assert_eq!(total_bytes, expected_bytes);
        prop_assert_eq!(accepted_objs + budget.remaining_objects(), rx_obj_cap);
        prop_assert_eq!(accepted_bytes + budget.remaining_bytes(), rx_byte_cap);
        prop_assert_eq!(
            metrics.total_pauses(),
            metrics.receive_pause_count(ReceivePause::ObjectLimit)
                + metrics.receive_pause_count(ReceivePause::ByteLimit)
        );
    }

    #[test]
    fn prop_serving_gate_aggregate_refusal_preserves_rate_slots_and_rollover(
        rpm in 1u32..8,
        agg_objs in 1u64..6,
        now_ms in 1_000u64..100_000u64,
    ) {
        let owner_limits = OwnerAggregateLimits {
            max_objects_per_window: agg_objs,
            max_bytes_per_window: 100_000,
            window_ms: RATE_WINDOW_MS,
            max_concurrent_fetches: 4,
        };
        let share_limits = ShareServingLimits {
            max_objects_per_fetch: 1,
            max_bytes_per_fetch: 10_000,
            max_requests_per_minute: rpm,
        };
        let mut gate = ServingGate::new(owner_limits);
        let one_obj = [128u64];

        // Trigger an immediate aggregate refusal using a larger object slice that exceeds agg_objs.
        let big_share = ShareServingLimits {
            max_objects_per_fetch: agg_objs + 1,
            max_bytes_per_fetch: 100_000,
            max_requests_per_minute: rpm,
        };
        let big_slice = vec![10u64; (agg_objs as usize) + 1];
        let refused = gate.serve_fetch("owner1", "share1", "reader1", &big_slice, 0, &big_share, now_ms);
        prop_assert_eq!(refused, Err(ServingRefusal::OwnerAggregateExceeded));

        // The refused fetch must NOT have consumed a rate-limit slot.
        let admissible = (rpm as u64).min(agg_objs);
        for _ in 0..admissible {
            let res = gate.serve_fetch("owner1", "share1", "reader1", &one_obj, 0, &share_limits, now_ms);
            prop_assert!(res.is_ok());
        }

        // Next request hits either RateLimited (if rpm <= agg_objs) or OwnerAggregateExceeded.
        let next = gate.serve_fetch("owner1", "share1", "reader1", &one_obj, 0, &share_limits, now_ms);
        if (rpm as u64) <= agg_objs {
            prop_assert!(matches!(next, Err(ServingRefusal::RateLimited { retry_after_ms }) if retry_after_ms == RATE_WINDOW_MS), "expected Err(RateLimited)");
        } else {
            prop_assert_eq!(next, Err(ServingRefusal::OwnerAggregateExceeded));
        }

        // Advancing by RATE_WINDOW_MS and pruning reopens both windows cleanly.
        let later = now_ms.saturating_add(RATE_WINDOW_MS);
        gate.prune(later);
        let reopened = gate.serve_fetch("owner1", "share1", "reader1", &one_obj, 0, &share_limits, later);
        prop_assert!(reopened.is_ok());
    }

    #[test]
    fn prop_limits_validation_and_owner_concurrency_bounds(
        max_conc in 1u32..16,
        extra_ends in 0u32..8,
    ) {
        let zero_share = ShareServingLimits {
            max_objects_per_fetch: 0,
            max_bytes_per_fetch: 1,
            max_requests_per_minute: 1,
        };
        prop_assert_eq!(zero_share.validate(), Err(LimitsError::Zero("max_objects_per_fetch")));

        let zero_owner = OwnerAggregateLimits {
            max_objects_per_window: 1,
            max_bytes_per_window: 1,
            window_ms: 0,
            max_concurrent_fetches: max_conc,
        };
        prop_assert_eq!(zero_owner.validate(), Err(LimitsError::Zero("window_ms")));

        let valid_owner = OwnerAggregateLimits {
            max_objects_per_window: 100,
            max_bytes_per_window: 100_000,
            window_ms: 10_000,
            max_concurrent_fetches: max_conc,
        };
        prop_assert!(valid_owner.validate().is_ok());

        let mut gate = ServingGate::new(valid_owner);
        for _ in 0..max_conc {
            prop_assert!(gate.begin_owner_fetch("owner-x").is_ok());
        }
        prop_assert_eq!(
            gate.begin_owner_fetch("owner-x"),
            Err(ServingRefusal::OwnerConcurrencyExceeded)
        );
        for _ in 0..(max_conc + extra_ends) {
            gate.end_owner_fetch("owner-x");
        }
        // After draining (plus extra no-op ends), full concurrency is available again.
        for _ in 0..max_conc {
            prop_assert!(gate.begin_owner_fetch("owner-x").is_ok());
        }
    }

    #[test]
    fn prop_negative_cache_ttl_zero_expiry_and_budget(
        key_bytes in any::<[u8; 32]>(),
        now in 0u64..100_000u64,
        ttl in 1u64..5_000u64,
        step in 0u64..10_000u64,
    ) {
        let mut cache = NegativeResolutionCache::new();
        prop_assert_eq!(cache.payload_bytes(), 0);
        prop_assert!(!cache.contains(&key_bytes, now));

        // Zero-TTL insert is never retained.
        cache.insert(key_bytes, now, 0);
        prop_assert!(!cache.contains(&key_bytes, now));
        prop_assert_eq!(cache.payload_bytes(), 0);

        // Positive-TTL insert is live strictly for query_t < now + ttl.
        cache.insert(key_bytes, now, ttl);
        prop_assert!(cache.payload_bytes() > 0);
        prop_assert!(cache.payload_bytes() <= MAX_NEGATIVE_CACHE_BYTES);

        let query_t = now.saturating_add(step);
        let expires_at = now.saturating_add(ttl);
        let expected_live = query_t < expires_at;
        prop_assert_eq!(cache.contains(&key_bytes, query_t), expected_live);
        if !expected_live {
            prop_assert_eq!(cache.payload_bytes(), 0);
        }

        // Re-insert and evict via zero-TTL overwrite.
        cache.insert(key_bytes, now, ttl);
        cache.insert(key_bytes, now, 0);
        prop_assert!(!cache.contains(&key_bytes, now));
        prop_assert_eq!(cache.payload_bytes(), 0);
    }
}
