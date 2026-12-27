//! Integration property-based tests for [`id_sync::negative_cache`].
//!
//! Audited slice: `pkgs/id/crates/id-sync/src/negative_cache.rs` (Run 82, `#51`).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::HashMap;

use id_sync::negative_cache::{MAX_NEGATIVE_CACHE_BYTES, NegativeResolutionCache};
use proptest::prelude::*;

fn digest_key(tag: u8) -> [u8; 32] {
    let mut key = [0_u8; 32];
    for (idx, slot) in key.iter_mut().enumerate() {
        *slot = tag.wrapping_add(u8::try_from(idx).unwrap_or(0));
    }
    key
}

#[derive(Clone, Copy, Debug)]
enum CacheOp {
    Insert { tag: u8, now: u64, ttl: u64 },
    Contains { tag: u8, now: u64 },
    Prune { now: u64 },
    Clear,
}

fn cache_op_strategy() -> impl Strategy<Value = CacheOp> {
    prop_oneof![
        (0_u8..24, 0_u64..1_000, 0_u64..200).prop_map(|(tag, now, ttl)| CacheOp::Insert {
            tag,
            now,
            ttl,
        }),
        (0_u8..24, 0_u64..1_200).prop_map(|(tag, now)| CacheOp::Contains { tag, now }),
        (0_u64..1_200).prop_map(|now| CacheOp::Prune { now }),
        Just(CacheOp::Clear),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 128, ..ProptestConfig::default() })]

    /// Entries are live strictly before `now.saturating_add(ttl)` and expire
    /// at or after `expires_at`; inserting with `ttl == 0` evicts any prior
    /// entry for that key.
    #[test]
    fn ttl_boundary_and_zero_ttl_eviction(
        key in any::<[u8; 32]>(),
        now in 0_u64..(u64::MAX - 10_000),
        ttl in 1_u64..10_000,
    ) {
        let mut cache = NegativeResolutionCache::new();
        cache.insert(key, now, ttl);

        prop_assert!(!cache.is_empty());
        prop_assert_eq!(cache.entry_count(), 1);
        prop_assert!(cache.contains(&key, now));
        prop_assert!(cache.contains(&key, now + ttl - 1));

        // Zero-TTL insert immediately removes the entry.
        cache.insert(key, now, 0);
        prop_assert!(cache.is_empty());
        prop_assert_eq!(cache.entry_count(), 0);
        prop_assert!(!cache.contains(&key, now));

        // Re-insert and verify exact expiry at `now + ttl`.
        cache.insert(key, now, ttl);
        prop_assert!(!cache.contains(&key, now + ttl));
        prop_assert!(cache.is_empty());
        prop_assert_eq!(cache.entry_count(), 0);
    }

    /// Arbitrary sequences of insert, contains, prune_expired, and clear
    /// preserve byte-budget conservation and match a reference expiry map.
    #[test]
    fn budget_and_expiry_invariants_match_reference_model(
        ops in prop::collection::vec(cache_op_strategy(), 0..=64),
    ) {
        let mut cache = NegativeResolutionCache::default();
        let mut model: HashMap<[u8; 32], u64> = HashMap::new();

        for op in ops {
            match op {
                CacheOp::Insert { tag, now, ttl } => {
                    let key = digest_key(tag);
                    cache.insert(key, now, ttl);
                    if ttl == 0 {
                        model.remove(&key);
                    } else {
                        model.insert(key, now.saturating_add(ttl));
                    }
                }
                CacheOp::Contains { tag, now } => {
                    let key = digest_key(tag);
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
                CacheOp::Prune { now } => {
                    let removed = cache.prune_expired(now);
                    let before = model.len();
                    model.retain(|_, exp| now < *exp);
                    prop_assert_eq!(removed, before - model.len());
                }
                CacheOp::Clear => {
                    cache.clear();
                    model.clear();
                }
            }

            prop_assert_eq!(cache.budget_bytes(), MAX_NEGATIVE_CACHE_BYTES);
            prop_assert_eq!(cache.entry_count(), model.len());
            prop_assert_eq!(cache.is_empty(), model.is_empty());
            prop_assert!(cache.payload_bytes() <= cache.budget_bytes());
            prop_assert_eq!(
                cache.payload_bytes() + cache.remaining_budget_bytes(),
                cache.budget_bytes()
            );
            prop_assert_eq!(cache.is_empty(), cache.payload_bytes() == 0);
        }
    }

    /// `clear()` always restores full budget headroom and drops all keys.
    #[test]
    fn clear_restores_full_budget_and_drops_all_keys(
        tags in prop::collection::vec(0_u8..32, 1..=24),
        now in 0_u64..10_000,
    ) {
        let mut cache = NegativeResolutionCache::new();
        for tag in &tags {
            cache.insert(digest_key(*tag), now, 600);
        }
        prop_assert!(!cache.is_empty());
        prop_assert!(cache.remaining_budget_bytes() < MAX_NEGATIVE_CACHE_BYTES);

        cache.clear();
        prop_assert!(cache.is_empty());
        prop_assert_eq!(cache.entry_count(), 0);
        prop_assert_eq!(cache.payload_bytes(), 0);
        prop_assert_eq!(cache.remaining_budget_bytes(), MAX_NEGATIVE_CACHE_BYTES);
        for tag in &tags {
            prop_assert!(!cache.contains(&digest_key(*tag), now));
        }
    }
}
