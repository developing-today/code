//! Property-based tests for `id_sync::negative_cache`.
//!
//! Covers zero-TTL removal, strict `< expires_at` lookup boundaries,
//! byte-budget accounting conservation, `prune_expired` idempotence, and
//! `clear` reset invariants.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeMap;

use id_sync::negative_cache::{MAX_NEGATIVE_CACHE_BYTES, NegativeResolutionCache};
use proptest::prelude::*;

#[test]
fn new_cache_starts_empty_with_full_default_budget() {
    let cache = NegativeResolutionCache::new();
    assert!(cache.is_empty());
    assert_eq!(cache.entry_count(), 0);
    assert_eq!(cache.payload_bytes(), 0);
    assert_eq!(cache.budget_bytes(), MAX_NEGATIVE_CACHE_BYTES);
    assert_eq!(cache.remaining_budget_bytes(), MAX_NEGATIVE_CACHE_BYTES);
}

proptest! {
    #[test]
    fn expiry_boundary_and_zero_ttl_removal_hold(
        key in any::<[u8; 32]>(),
        now in 0u64..u64::MAX / 2,
        ttl in 1u64..10_000,
    ) {
        let mut cache = NegativeResolutionCache::new();
        cache.insert(key, now, ttl);
        prop_assert!(!cache.is_empty());
        prop_assert_eq!(cache.entry_count(), 1);
        prop_assert!(cache.contains(&key, now));
        prop_assert!(cache.contains(&key, now + ttl - 1));
        prop_assert!(!cache.contains(&key, now + ttl));
        prop_assert!(cache.is_empty());

        // Re-insert then overwrite with zero TTL: entry must be dropped.
        cache.insert(key, now, ttl);
        prop_assert_eq!(cache.entry_count(), 1);
        cache.insert(key, now, 0);
        prop_assert!(cache.is_empty());
        prop_assert!(!cache.contains(&key, now));
    }

    #[test]
    fn budget_accounting_prune_expired_and_clear_match_reference_model(
        ops in prop::collection::vec((0u8..16, 0u64..500, 0u64..200), 1..48),
        prune_at in 0u64..800,
    ) {
        let mut cache = NegativeResolutionCache::new();
        let mut model: BTreeMap<[u8; 32], u64> = BTreeMap::new();

        for (tag, now, ttl) in ops {
            let mut key = [0u8; 32];
            key[0] = tag;
            cache.insert(key, now, ttl);
            if ttl == 0 {
                model.remove(&key);
            } else {
                model.insert(key, now.saturating_add(ttl));
            }
            prop_assert_eq!(cache.entry_count(), model.len());
            prop_assert_eq!(cache.is_empty(), model.is_empty());
            prop_assert!(cache.payload_bytes() <= cache.budget_bytes());
            prop_assert_eq!(
                cache.payload_bytes() + cache.remaining_budget_bytes(),
                cache.budget_bytes()
            );
        }

        let expected_expired = model.values().filter(|&&exp| prune_at >= exp).count();
        let removed = cache.prune_expired(prune_at);
        prop_assert_eq!(removed, expected_expired);
        // Pruning again at the same timestamp is idempotent.
        prop_assert_eq!(cache.prune_expired(prune_at), 0);

        model.retain(|_, exp| prune_at < *exp);
        prop_assert_eq!(cache.entry_count(), model.len());
        for (key, _) in &model {
            prop_assert!(cache.contains(key, prune_at));
        }

        cache.clear();
        prop_assert!(cache.is_empty());
        prop_assert_eq!(cache.entry_count(), 0);
        prop_assert_eq!(cache.payload_bytes(), 0);
        prop_assert_eq!(cache.remaining_budget_bytes(), cache.budget_bytes());
    }
}
