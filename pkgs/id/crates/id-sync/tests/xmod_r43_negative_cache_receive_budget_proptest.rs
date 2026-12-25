//! Cross-module property-based tests for `negative_cache` and `receive_budget`
//! (Run 43, `20261224-010829`, Refs #4406).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::HashSet;

use id_caps::revocation_freshness::FreshnessRefusal;
use id_sync::negative_cache::{MAX_NEGATIVE_CACHE_BYTES, NegativeResolutionCache};
use id_sync::receive_budget::{ReceiveBudget, ReceiveHeadroomMetrics, ReceivePause};
use proptest::prelude::*;

fn arb_digest() -> impl Strategy<Value = [u8; 32]> {
    prop::array::uniform32(any::<u8>())
}

fn arb_freshness_refusal() -> impl Strategy<Value = FreshnessRefusal> {
    prop_oneof![
        Just(FreshnessRefusal::NeverConfirmed),
        (1_u64..10_000, 1_u64..10_000).prop_map(|(age_secs, max_age_secs)| {
            FreshnessRefusal::Stale {
                age_secs,
                max_age_secs,
            }
        }),
        (1_u64..10_000, 0_u64..10_000).prop_map(|(confirmed_at, now)| {
            FreshnessRefusal::ConfirmedInFuture { confirmed_at, now }
        }),
        Just(FreshnessRefusal::Behind {
            missing: Vec::new(),
            lagging: Vec::new(),
        }),
        Just(FreshnessRefusal::Diverged { inputs: Vec::new() }),
    ]
}

proptest! {
    #[test]
    fn negative_cache_zero_ttl_never_retains_and_evicts_prior_entry(
        key in arb_digest(),
        now in 0_u64..1_000_000,
        ttl in 1_u64..10_000,
    ) {
        let mut cache = NegativeResolutionCache::new();
        prop_assert_eq!(cache.payload_bytes(), 0);

        cache.insert(key, now, 0);
        prop_assert!(!cache.contains(&key, now));
        prop_assert_eq!(cache.payload_bytes(), 0);

        cache.insert(key, now, ttl);
        prop_assert!(cache.contains(&key, now));
        prop_assert!(cache.payload_bytes() > 0);

        // Inserting the same key with zero TTL evicts the existing entry.
        cache.insert(key, now, 0);
        prop_assert!(!cache.contains(&key, now));
        prop_assert_eq!(cache.payload_bytes(), 0);
    }

    #[test]
    fn negative_cache_expiry_boundary_and_saturating_addition(
        key in arb_digest(),
        now in 0_u64..1_000_000,
        ttl in 1_u64..50_000,
        offset_before in 0_u64..50_000,
        offset_after in 0_u64..50_000,
    ) {
        let mut cache = NegativeResolutionCache::new();
        cache.insert(key, now, ttl);

        let expires_at = now.saturating_add(ttl);
        let live_t = now.saturating_add(offset_before % ttl);
        prop_assert!(live_t < expires_at);
        prop_assert!(cache.contains(&key, live_t));

        let expired_t = expires_at.saturating_add(offset_after);
        prop_assert!(!cache.contains(&key, expired_t));
        // Expired lookup removes the entry so payload bytes return to zero.
        prop_assert_eq!(cache.payload_bytes(), 0);
    }

    #[test]
    fn negative_cache_saturating_max_timestamp_does_not_wrap(
        key in arb_digest(),
        delta in 1_u64..10_000,
        ttl in 1_u64..10_000,
    ) {
        let now = u64::MAX - delta;
        let mut cache = NegativeResolutionCache::new();
        cache.insert(key, now, ttl);
        // Expiry is `now + ttl` saturating at u64::MAX (production
        // `negative_cache.rs` insert); the entry is live at u64::MAX - 1
        // exactly when that saturating expiry is later than u64::MAX - 1.
        let expires_at = now.saturating_add(ttl);
        prop_assert_eq!(cache.contains(&key, u64::MAX - 1), u64::MAX - 1 < expires_at);
        prop_assert!(!cache.contains(&key, u64::MAX));
    }

    #[test]
    fn negative_cache_unique_keys_payload_accounting_and_reinsert_idempotence(
        keys in prop::collection::vec(arb_digest(), 1..48),
        now in 0_u64..100_000,
        ttl in 10_u64..1_000,
    ) {
        let mut cache = NegativeResolutionCache::new();
        let mut unique = HashSet::new();
        for key in &keys {
            cache.insert(*key, now, ttl);
            unique.insert(*key);
            prop_assert!(cache.payload_bytes() <= MAX_NEGATIVE_CACHE_BYTES);
        }
        let bytes_after_first = cache.payload_bytes();
        prop_assert!(bytes_after_first > 0);
        prop_assert_eq!(bytes_after_first % unique.len(), 0);

        // Re-inserting every key must not double-charge payload bytes.
        for key in &keys {
            cache.insert(*key, now, ttl);
        }
        prop_assert_eq!(cache.payload_bytes(), bytes_after_first);
    }

    #[test]
    fn receive_budget_atomic_accept_and_object_before_byte_precedence(
        max_objects in 0_u64..500,
        max_bytes in 0_u64..50_000,
        charges in prop::collection::vec((0_u64..100, 0_u64..10_000), 1..32),
    ) {
        let mut budget = ReceiveBudget::new(max_objects, max_bytes);
        let mut expected_obj = max_objects;
        let mut expected_bytes = max_bytes;

        for (obj, bytes) in charges {
            let before = budget;
            let res = budget.accept(obj, bytes);
            if obj > expected_obj {
                // Object limit is checked strictly before byte limit.
                prop_assert_eq!(res, Err(ReceivePause::ObjectLimit));
                prop_assert_eq!(budget, before);
            } else if bytes > expected_bytes {
                prop_assert_eq!(res, Err(ReceivePause::ByteLimit));
                prop_assert_eq!(budget, before);
            } else {
                prop_assert_eq!(res, Ok(()));
                expected_obj -= obj;
                expected_bytes -= bytes;
                prop_assert_eq!(budget.remaining_objects(), expected_obj);
                prop_assert_eq!(budget.remaining_bytes(), expected_bytes);
            }
            prop_assert_eq!(
                budget.is_exhausted(),
                expected_obj == 0 || expected_bytes == 0
            );
        }
        // Zero-cost unit always succeeds even when exhausted.
        prop_assert_eq!(budget.accept(0, 0), Ok(()));
    }

    #[test]
    fn receive_budget_accept_recorded_and_headroom_metrics_conservation(
        max_objects in 0_u64..100,
        max_bytes in 0_u64..10_000,
        charges in prop::collection::vec((0_u64..50, 0_u64..5_000), 1..32),
        refusals in prop::collection::vec(arb_freshness_refusal(), 0..24),
    ) {
        let mut budget = ReceiveBudget::new(max_objects, max_bytes);
        let mut metrics = ReceiveHeadroomMetrics::new();
        let mut obj_pauses = 0_u64;
        let mut byte_pauses = 0_u64;

        for (obj, bytes) in charges {
            match budget.accept_recorded(obj, bytes, &mut metrics) {
                Ok(()) => {}
                Err(ReceivePause::ObjectLimit) => {
                    obj_pauses += 1;
                    prop_assert_eq!(ReceivePause::ObjectLimit.code(), "object_limit");
                }
                Err(ReceivePause::ByteLimit) => {
                    byte_pauses += 1;
                    prop_assert_eq!(ReceivePause::ByteLimit.code(), "byte_limit");
                }
            }
        }

        let mut refusal_total = 0_u64;
        for refusal in &refusals {
            metrics.record_freshness_refusal(refusal);
            refusal_total += 1;
            prop_assert!(!refusal.code().is_empty());
        }

        let snap = metrics.snapshot();
        prop_assert_eq!(snap.receive_pause_count(ReceivePause::ObjectLimit), obj_pauses);
        prop_assert_eq!(snap.receive_pause_count(ReceivePause::ByteLimit), byte_pauses);
        prop_assert_eq!(snap.total_pauses(), obj_pauses + byte_pauses);
        prop_assert_eq!(snap.total_freshness_refusals(), refusal_total);
    }
}
