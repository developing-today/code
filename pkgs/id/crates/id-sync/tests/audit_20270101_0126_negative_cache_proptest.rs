#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

//! Property-based tests for [`id_sync::negative_cache`].

use id_sync::negative_cache::{MAX_NEGATIVE_CACHE_BYTES, NegativeResolutionCache};
use proptest::prelude::*;
use std::collections::HashMap;

const ACCOUNTED_BYTES_PER_ENTRY: usize = 160;

#[derive(Debug, Clone)]
enum CacheOp {
    Insert { key_idx: u8, dt: u64, ttl: u64 },
    Contains { key_idx: u8, dt: u64 },
    Prune { dt: u64 },
    Clear,
}

fn cache_op_strategy() -> impl Strategy<Value = CacheOp> {
    prop_oneof![
        (0u8..16, 0u64..20, 0u64..50).prop_map(|(key_idx, dt, ttl)| CacheOp::Insert {
            key_idx,
            dt,
            ttl,
        }),
        (0u8..16, 0u64..20).prop_map(|(key_idx, dt)| CacheOp::Contains { key_idx, dt }),
        (0u64..20).prop_map(|dt| CacheOp::Prune { dt }),
        Just(CacheOp::Clear),
    ]
}

const fn key_for(idx: u8) -> [u8; 32] {
    let mut key = [0u8; 32];
    key[0] = idx;
    key[31] = idx.wrapping_mul(37);
    key
}

proptest! {
    #[test]
    fn insert_ttl_boundary_is_strict_less_than(
        key in any::<[u8; 32]>(),
        now in 0u64..=(u64::MAX / 2),
        ttl in 1u64..=100_000,
    ) {
        let mut cache = NegativeResolutionCache::new();
        cache.insert(key, now, ttl);
        prop_assert_eq!(cache.entry_count(), 1);
        prop_assert_eq!(cache.payload_bytes(), ACCOUNTED_BYTES_PER_ENTRY);
        prop_assert_eq!(
            cache.remaining_budget_bytes(),
            MAX_NEGATIVE_CACHE_BYTES - ACCOUNTED_BYTES_PER_ENTRY
        );
        prop_assert!(cache.contains(&key, now));
        prop_assert!(cache.contains(&key, now + ttl - 1));
        prop_assert!(!cache.contains(&key, now + ttl));
        prop_assert!(cache.is_empty());
        prop_assert_eq!(cache.payload_bytes(), 0);
    }

    #[test]
    fn zero_ttl_removes_existing_and_inserts_nothing(
        key in any::<[u8; 32]>(),
        now in 0u64..=1_000_000,
        initial_ttl in 1u64..=10_000,
    ) {
        let mut cache = NegativeResolutionCache::new();
        cache.insert(key, now, 0);
        prop_assert!(cache.is_empty());
        prop_assert!(!cache.contains(&key, now));

        cache.insert(key, now, initial_ttl);
        prop_assert_eq!(cache.entry_count(), 1);
        cache.insert(key, now, 0);
        prop_assert!(cache.is_empty());
        prop_assert_eq!(cache.payload_bytes(), 0);
        prop_assert!(!cache.contains(&key, now));
    }

    #[test]
    fn budget_accounting_and_model_equivalence(
        ops in prop::collection::vec(cache_op_strategy(), 1..=64),
    ) {
        let mut cache = NegativeResolutionCache::new();
        let mut model: HashMap<[u8; 32], u64> = HashMap::new();
        let mut now: u64 = 100;

        for op in ops {
            match op {
                CacheOp::Insert { key_idx, dt, ttl } => {
                    now = now.saturating_add(dt);
                    let key = key_for(key_idx);
                    cache.insert(key, now, ttl);
                    // Production expiry is lazy: `insert` removes only the
                    // same key (zero-TTL) or replaces it; expired entries
                    // for other keys stay retained (and counted) until a
                    // `contains` on that key or `prune_expired`. The model
                    // must not sweep on insert.
                    if ttl == 0 {
                        model.remove(&key);
                    } else {
                        model.insert(key, now.saturating_add(ttl));
                    }
                }
                CacheOp::Contains { key_idx, dt } => {
                    now = now.saturating_add(dt);
                    let key = key_for(key_idx);
                    let got = cache.contains(&key, now);
                    let expected = match model.get(&key).copied() {
                        Some(exp) if now < exp => true,
                        Some(_) => {
                            model.remove(&key);
                            false
                        }
                        None => false,
                    };
                    prop_assert_eq!(got, expected);
                }
                CacheOp::Prune { dt } => {
                    now = now.saturating_add(dt);
                    let got_removed = cache.prune_expired(now);
                    let before = model.len();
                    model.retain(|_, exp| now < *exp);
                    let expected_removed = before - model.len();
                    prop_assert_eq!(got_removed, expected_removed);
                }
                CacheOp::Clear => {
                    cache.clear();
                    model.clear();
                }
            }

            prop_assert_eq!(cache.budget_bytes(), MAX_NEGATIVE_CACHE_BYTES);
            prop_assert!(cache.payload_bytes() <= cache.budget_bytes());
            prop_assert_eq!(
                cache.remaining_budget_bytes(),
                cache.budget_bytes() - cache.payload_bytes()
            );
            prop_assert_eq!(cache.entry_count(), model.len());
            prop_assert_eq!(cache.is_empty(), model.is_empty());
            prop_assert_eq!(
                cache.payload_bytes(),
                cache.entry_count() * ACCOUNTED_BYTES_PER_ENTRY
            );
        }
    }

    #[test]
    fn saturating_ttl_overflow_never_wraps(
        key in any::<[u8; 32]>(),
        now in (u64::MAX - 1000)..=u64::MAX,
        ttl in 1u64..=u64::MAX,
    ) {
        let mut cache = NegativeResolutionCache::new();
        cache.insert(key, now, ttl);
        if now < u64::MAX {
            prop_assert!(cache.contains(&key, now));
        }
        // At u64::MAX, `now < expires_at` is strictly false even when saturated to u64::MAX.
        prop_assert!(!cache.contains(&key, u64::MAX));
    }
}

#[test]
fn default_and_clear_reset_state() {
    let mut cache = NegativeResolutionCache::default();
    assert!(cache.is_empty());
    assert_eq!(cache.entry_count(), 0);
    assert_eq!(cache.payload_bytes(), 0);
    assert_eq!(cache.budget_bytes(), MAX_NEGATIVE_CACHE_BYTES);
    assert_eq!(cache.remaining_budget_bytes(), MAX_NEGATIVE_CACHE_BYTES);

    cache.insert(key_for(1), 10, 60);
    cache.insert(key_for(2), 10, 60);
    assert_eq!(cache.entry_count(), 2);
    assert_eq!(cache.payload_bytes(), 2 * ACCOUNTED_BYTES_PER_ENTRY);

    cache.clear();
    assert!(cache.is_empty());
    assert_eq!(cache.entry_count(), 0);
    assert_eq!(cache.payload_bytes(), 0);
    assert_eq!(cache.remaining_budget_bytes(), MAX_NEGATIVE_CACHE_BYTES);
}
