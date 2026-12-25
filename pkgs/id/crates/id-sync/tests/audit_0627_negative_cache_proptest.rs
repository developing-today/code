//! Property-based audit suite for `id_sync::negative_cache` (#4406, #25105).
//!
//! Covers:
//! - Exact TTL expiry boundaries and `u64::MAX` saturating arithmetic.
//! - Zero-TTL eviction of existing live entries and non-retention of new keys.
//! - Re-insertion / overwrite expiry updates without double-counting budget.
//! - `prune_expired` exact partitioning and idempotence, plus `clear` reset.
//! - Random operation-sequence equivalence against a reference `HashMap` model.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::HashMap;

use id_sync::negative_cache::{MAX_NEGATIVE_CACHE_BYTES, NegativeResolutionCache};
use proptest::prelude::*;

#[derive(Debug, Clone)]
enum CacheOp {
    Insert { key_idx: u8, dt: u64, ttl: u64 },
    Contains { key_idx: u8, dt: u64 },
    Prune { dt: u64 },
    Clear,
}

fn arb_op() -> impl Strategy<Value = CacheOp> {
    prop_oneof![
        (0_u8..12_u8, 0_u64..15_u64, 0_u64..40_u64)
            .prop_map(|(key_idx, dt, ttl)| CacheOp::Insert { key_idx, dt, ttl }),
        (0_u8..12_u8, 0_u64..15_u64).prop_map(|(key_idx, dt)| CacheOp::Contains { key_idx, dt }),
        (0_u64..20_u64).prop_map(|dt| CacheOp::Prune { dt }),
        Just(CacheOp::Clear),
    ]
}

const fn key_from_idx(idx: u8) -> [u8; 32] {
    [idx; 32]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn ttl_boundary_and_u64_max_saturation(
        key in any::<[u8; 32]>(),
        now in 0_u64..=(u64::MAX - 10_000),
        ttl in 1_u64..=10_000_u64,
        tail_offset in 1_u64..=50_u64,
        huge_ttl in 100_u64..=10_000_u64,
    ) {
        let mut cache = NegativeResolutionCache::new();
        prop_assert!(cache.is_empty());
        prop_assert_eq!(cache.entry_count(), 0);
        prop_assert_eq!(cache.payload_bytes(), 0);
        prop_assert_eq!(cache.budget_bytes(), MAX_NEGATIVE_CACHE_BYTES);
        prop_assert_eq!(cache.remaining_budget_bytes(), MAX_NEGATIVE_CACHE_BYTES);

        // Insert live entry; must hit at `now` and `now + ttl - 1`.
        cache.insert(key, now, ttl);
        prop_assert!(!cache.is_empty());
        prop_assert_eq!(cache.entry_count(), 1);
        prop_assert!(cache.payload_bytes() > 0);
        prop_assert_eq!(
            cache.payload_bytes() + cache.remaining_budget_bytes(),
            cache.budget_bytes()
        );
        prop_assert!(cache.contains(&key, now));
        prop_assert!(cache.contains(&key, now + ttl - 1));

        // Exactly at `now + ttl`, entry expires and is evicted on lookup.
        prop_assert!(!cache.contains(&key, now + ttl));
        prop_assert!(cache.is_empty());
        prop_assert_eq!(cache.entry_count(), 0);
        prop_assert_eq!(cache.payload_bytes(), 0);
        prop_assert_eq!(cache.remaining_budget_bytes(), cache.budget_bytes());

        // Saturating expiry at `u64::MAX`: stays live at `u64::MAX - 1`, expires at `u64::MAX`.
        let near_max = u64::MAX - tail_offset;
        cache.insert(key, near_max, huge_ttl);
        prop_assert!(cache.contains(&key, u64::MAX - 1));
        prop_assert!(!cache.contains(&key, u64::MAX));
        prop_assert!(cache.is_empty());
    }

    #[test]
    fn zero_ttl_evicts_existing_and_overwrite_preserves_budget(
        key in any::<[u8; 32]>(),
        other_key in any::<[u8; 32]>(),
        now in 0_u64..=(u64::MAX / 2),
        ttl1 in 10_u64..=500_u64,
        ttl2 in 1_u64..=500_u64,
    ) {
        prop_assume!(key != other_key);

        let mut cache = NegativeResolutionCache::default();
        // Zero-TTL on absent key is a no-op.
        cache.insert(key, now, 0);
        prop_assert!(cache.is_empty());
        prop_assert_eq!(cache.payload_bytes(), 0);

        // Insert two distinct keys.
        cache.insert(key, now, ttl1);
        let one_entry_bytes = cache.payload_bytes();
        prop_assert!(one_entry_bytes > 0);

        cache.insert(other_key, now, ttl1);
        prop_assert_eq!(cache.entry_count(), 2);
        prop_assert_eq!(cache.payload_bytes(), one_entry_bytes * 2);

        // Re-inserting `key` updates its expiry without changing entry count or payload bytes.
        cache.insert(key, now, ttl2);
        prop_assert_eq!(cache.entry_count(), 2);
        prop_assert_eq!(cache.payload_bytes(), one_entry_bytes * 2);
        prop_assert!(cache.contains(&key, now + ttl2 - 1));
        prop_assert!(!cache.contains(&key, now + ttl2));
        prop_assert_eq!(cache.entry_count(), 1);
        prop_assert_eq!(cache.payload_bytes(), one_entry_bytes);

        // Zero-TTL on a live key actively evicts it.
        cache.insert(other_key, now, 0);
        prop_assert!(cache.is_empty());
        prop_assert_eq!(cache.payload_bytes(), 0);
        prop_assert!(!cache.contains(&other_key, now));
    }

    #[test]
    fn prune_expired_partitions_and_is_idempotent(
        entries in prop::collection::vec((0_u8..32_u8, 1_u64..=200_u64), 1..=24),
        base_now in 0_u64..=10_000_u64,
        prune_offset in 0_u64..=250_u64,
    ) {
        let mut cache = NegativeResolutionCache::new();
        let mut expected: HashMap<[u8; 32], u64> = HashMap::new();

        for (idx, ttl) in entries {
            let key = key_from_idx(idx);
            cache.insert(key, base_now, ttl);
            expected.insert(key, base_now.saturating_add(ttl));
        }

        let prune_at = base_now.saturating_add(prune_offset);
        let expected_expired = expected.values().filter(|&&exp| prune_at >= exp).count();
        expected.retain(|_, exp| prune_at < *exp);

        let removed_first = cache.prune_expired(prune_at);
        prop_assert_eq!(removed_first, expected_expired);
        prop_assert_eq!(cache.entry_count(), expected.len());
        prop_assert_eq!(cache.is_empty(), expected.is_empty());

        // Immediate second prune at the same timestamp must remove zero entries.
        prop_assert_eq!(cache.prune_expired(prune_at), 0);

        // Every surviving key hits; every non-surviving key misses.
        for idx in 0_u8..32_u8 {
            let key = key_from_idx(idx);
            prop_assert_eq!(cache.contains(&key, prune_at), expected.contains_key(&key));
        }

        // Clear drops everything and restores full remaining budget.
        cache.clear();
        prop_assert!(cache.is_empty());
        prop_assert_eq!(cache.entry_count(), 0);
        prop_assert_eq!(cache.payload_bytes(), 0);
        prop_assert_eq!(cache.remaining_budget_bytes(), cache.budget_bytes());
    }

    #[test]
    fn random_sequence_matches_reference_model(
        ops in prop::collection::vec(arb_op(), 1..=60),
        start_now in 0_u64..=1_000_u64,
    ) {
        let mut cache = NegativeResolutionCache::new();
        let mut model: HashMap<[u8; 32], u64> = HashMap::new();
        let mut now = start_now;

        for op in ops {
            match op {
                CacheOp::Insert { key_idx, dt, ttl } => {
                    now = now.saturating_add(dt);
                    let key = key_from_idx(key_idx);
                    cache.insert(key, now, ttl);
                    if ttl == 0 {
                        model.remove(&key);
                    } else {
                        model.insert(key, now.saturating_add(ttl));
                    }
                }
                CacheOp::Contains { key_idx, dt } => {
                    now = now.saturating_add(dt);
                    let key = key_from_idx(key_idx);
                    let expected_hit = match model.get(&key).copied() {
                        Some(exp) if now < exp => true,
                        Some(_) => {
                            model.remove(&key);
                            false
                        }
                        None => false,
                    };
                    prop_assert_eq!(cache.contains(&key, now), expected_hit);
                }
                CacheOp::Prune { dt } => {
                    now = now.saturating_add(dt);
                    let before = model.len();
                    model.retain(|_, exp| now < *exp);
                    let expected_removed = before - model.len();
                    prop_assert_eq!(cache.prune_expired(now), expected_removed);
                }
                CacheOp::Clear => {
                    cache.clear();
                    model.clear();
                }
            }

            prop_assert_eq!(cache.entry_count(), model.len());
            prop_assert_eq!(cache.is_empty(), model.is_empty());
            prop_assert!(cache.payload_bytes() <= cache.budget_bytes());
            prop_assert_eq!(
                cache.payload_bytes() + cache.remaining_budget_bytes(),
                cache.budget_bytes()
            );
        }
    }
}
