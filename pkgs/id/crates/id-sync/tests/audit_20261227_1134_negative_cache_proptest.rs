//! Property-based tests for `id_sync::negative_cache` (#4406, #25105).
//!
//! Covers `NegativeResolutionCache` TTL and saturation boundaries, zero-TTL
//! non-retention and eviction, idempotent re-insertion, `prune_expired`
//! accounting and idempotence, and `clear` budget restoration.

use id_sync::negative_cache::{MAX_NEGATIVE_CACHE_BYTES, NegativeResolutionCache};
use proptest::prelude::*;
use std::collections::HashMap;

proptest! {
    #[test]
    fn insert_live_and_expiry_boundary_invariants(
        key in any::<[u8; 32]>(),
        now in 0_u64..(u64::MAX - 10_000),
        ttl in 1_u64..=10_000,
    ) {
        let mut cache = NegativeResolutionCache::new();
        prop_assert!(cache.is_empty());
        prop_assert_eq!(cache.entry_count(), 0);
        prop_assert_eq!(cache.budget_bytes(), MAX_NEGATIVE_CACHE_BYTES);
        prop_assert_eq!(cache.remaining_budget_bytes(), MAX_NEGATIVE_CACHE_BYTES);

        cache.insert(key, now, ttl);
        prop_assert!(!cache.is_empty());
        prop_assert_eq!(cache.entry_count(), 1);
        prop_assert!(cache.payload_bytes() > 0);
        prop_assert_eq!(
            cache.payload_bytes().saturating_add(cache.remaining_budget_bytes()),
            cache.budget_bytes()
        );

        let expires_at = now.saturating_add(ttl);
        prop_assert!(cache.contains(&key, now));
        prop_assert!(cache.contains(&key, expires_at.saturating_sub(1)));
        prop_assert!(!cache.contains(&key, expires_at));

        // Lazy expiry on lookup removes the entry and restores full headroom.
        prop_assert!(cache.is_empty());
        prop_assert_eq!(cache.entry_count(), 0);
        prop_assert_eq!(cache.payload_bytes(), 0);
        prop_assert_eq!(cache.remaining_budget_bytes(), MAX_NEGATIVE_CACHE_BYTES);
    }

    #[test]
    fn saturating_expiry_at_u64_max_is_immediately_expired(
        key in any::<[u8; 32]>(),
        ttl in 1_u64..=u64::MAX,
    ) {
        let mut cache = NegativeResolutionCache::new();
        cache.insert(key, u64::MAX, ttl);
        prop_assert!(!cache.contains(&key, u64::MAX));
        prop_assert!(cache.is_empty());
    }

    #[test]
    fn zero_ttl_does_not_retain_and_evicts_existing_entry(
        key in any::<[u8; 32]>(),
        now in 0_u64..(u64::MAX - 1_000),
        ttl in 1_u64..=1_000,
    ) {
        let mut cache = NegativeResolutionCache::new();
        cache.insert(key, now, 0);
        prop_assert!(cache.is_empty());
        prop_assert!(!cache.contains(&key, now));

        cache.insert(key, now, ttl);
        prop_assert_eq!(cache.entry_count(), 1);
        prop_assert!(cache.contains(&key, now));

        cache.insert(key, now, 0);
        prop_assert!(cache.is_empty());
        prop_assert_eq!(cache.entry_count(), 0);
        prop_assert_eq!(cache.payload_bytes(), 0);
        prop_assert!(!cache.contains(&key, now));
    }

    #[test]
    fn reinsert_same_key_updates_expiry_without_growing_accounting(
        key in any::<[u8; 32]>(),
        now in 0_u64..(u64::MAX - 2_000),
        ttl1 in 1_u64..=500,
        ttl2 in 501_u64..=2_000,
    ) {
        let mut cache = NegativeResolutionCache::new();
        cache.insert(key, now, ttl1);
        let bytes_after_first = cache.payload_bytes();

        cache.insert(key, now, ttl2);
        prop_assert_eq!(cache.entry_count(), 1);
        prop_assert_eq!(cache.payload_bytes(), bytes_after_first);
        prop_assert!(cache.contains(&key, now.saturating_add(ttl1)));
        prop_assert!(!cache.contains(&key, now.saturating_add(ttl2)));
    }

    #[test]
    fn prune_expired_matches_model_and_clear_restores_empty_state(
        ops in prop::collection::vec((any::<[u8; 32]>(), 0_u64..=5_000, 1_u64..=5_000), 1..=32),
        probe_now in 0_u64..=10_000,
    ) {
        let mut cache = NegativeResolutionCache::new();
        let mut model: HashMap<[u8; 32], u64> = HashMap::new();

        for (key, insert_now, ttl) in ops {
            cache.insert(key, insert_now, ttl);
            model.insert(key, insert_now.saturating_add(ttl));
        }

        let expected_expired = model.values().filter(|&&exp| probe_now >= exp).count();
        let expected_live = model.len().saturating_sub(expected_expired);

        let pruned = cache.prune_expired(probe_now);
        prop_assert_eq!(pruned, expected_expired);
        prop_assert_eq!(cache.entry_count(), expected_live);
        prop_assert_eq!(
            cache.payload_bytes().saturating_add(cache.remaining_budget_bytes()),
            cache.budget_bytes()
        );

        // Pruning again at the same timestamp is idempotent.
        prop_assert_eq!(cache.prune_expired(probe_now), 0);

        for (key, exp) in &model {
            prop_assert_eq!(cache.contains(key, probe_now), probe_now < *exp);
        }

        cache.clear();
        prop_assert!(cache.is_empty());
        prop_assert_eq!(cache.entry_count(), 0);
        prop_assert_eq!(cache.payload_bytes(), 0);
        prop_assert_eq!(cache.remaining_budget_bytes(), MAX_NEGATIVE_CACHE_BYTES);
        for key in model.keys() {
            prop_assert!(!cache.contains(key, 0));
        }
    }
}
