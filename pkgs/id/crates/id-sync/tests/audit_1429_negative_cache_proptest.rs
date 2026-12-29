//! Property-based tests for `id_sync::negative_cache` bounded LRU and expiry invariants.
//!
//! Covers `NegativeResolutionCache::{insert, contains, prune_expired, clear}`,
//! exact expiry boundaries, zero-TTL removal, budget accounting invariants, and
//! `u64::MAX` saturation safety (`Refs #4406`, `Refs #25105`).

use std::collections::BTreeMap;

use id_sync::negative_cache::{MAX_NEGATIVE_CACHE_BYTES, NegativeResolutionCache};
use proptest::prelude::*;

proptest! {
    #[test]
    fn proptest_insert_contains_exact_expiry_boundary(
        key in any::<[u8; 32]>(),
        now in 0u64..(u64::MAX - 100_000),
        ttl in 1u64..100_000u64,
        inside_offset in 0u64..100_000u64,
    ) {
        let mut cache = NegativeResolutionCache::new();
        prop_assert!(cache.is_empty());
        prop_assert_eq!(cache.entry_count(), 0);
        prop_assert_eq!(cache.budget_bytes(), MAX_NEGATIVE_CACHE_BYTES);
        prop_assert_eq!(cache.remaining_budget_bytes(), MAX_NEGATIVE_CACHE_BYTES);

        cache.insert(key, now, ttl);
        prop_assert!(!cache.is_empty());
        prop_assert_eq!(cache.entry_count(), 1);
        prop_assert_eq!(
            cache.payload_bytes().saturating_add(cache.remaining_budget_bytes()),
            cache.budget_bytes()
        );

        let inside_t = now.saturating_add(inside_offset % ttl);
        prop_assert!(cache.contains(&key, inside_t));
        prop_assert_eq!(cache.entry_count(), 1);

        let expiry = now.saturating_add(ttl);
        prop_assert!(!cache.contains(&key, expiry));
        prop_assert!(cache.is_empty());
        prop_assert_eq!(cache.entry_count(), 0);
    }

    #[test]
    fn proptest_zero_ttl_removes_existing_and_retains_nothing(
        key in any::<[u8; 32]>(),
        now in 0u64..1_000_000u64,
        ttl in 1u64..10_000u64,
    ) {
        let mut cache = NegativeResolutionCache::new();
        cache.insert(key, now, 0);
        prop_assert!(cache.is_empty());
        prop_assert!(!cache.contains(&key, now));

        cache.insert(key, now, ttl);
        prop_assert!(cache.contains(&key, now));
        cache.insert(key, now, 0);
        prop_assert!(cache.is_empty());
        prop_assert_eq!(cache.payload_bytes(), 0);
        prop_assert!(!cache.contains(&key, now));
    }

    #[test]
    fn proptest_prune_expired_and_clear_accounting(
        items in prop::collection::vec((any::<[u8; 32]>(), 0u64..1_000u64, 1u64..500u64), 0..40),
        cutoff in 0u64..1_600u64,
    ) {
        let mut cache = NegativeResolutionCache::new();
        let mut expected_expiry: BTreeMap<[u8; 32], u64> = BTreeMap::new();

        for (key, inserted_at, ttl) in items {
            cache.insert(key, inserted_at, ttl);
            expected_expiry.insert(key, inserted_at.saturating_add(ttl));
        }

        prop_assert_eq!(cache.entry_count(), expected_expiry.len());
        prop_assert_eq!(
            cache.payload_bytes().saturating_add(cache.remaining_budget_bytes()),
            MAX_NEGATIVE_CACHE_BYTES
        );

        let expected_expired = expected_expiry
            .values()
            .filter(|&&exp| exp <= cutoff)
            .count();
        let expected_live = expected_expiry.len().saturating_sub(expected_expired);

        let removed = cache.prune_expired(cutoff);
        prop_assert_eq!(removed, expected_expired);
        prop_assert_eq!(cache.entry_count(), expected_live);
        prop_assert_eq!(cache.prune_expired(cutoff), 0);

        for (key, exp) in &expected_expiry {
            prop_assert_eq!(cache.contains(key, cutoff), *exp > cutoff);
        }

        cache.clear();
        prop_assert!(cache.is_empty());
        prop_assert_eq!(cache.entry_count(), 0);
        prop_assert_eq!(cache.payload_bytes(), 0);
        prop_assert_eq!(cache.remaining_budget_bytes(), MAX_NEGATIVE_CACHE_BYTES);
    }

    #[test]
    fn proptest_saturating_expiry_near_u64_max(
        key in any::<[u8; 32]>(),
        delta in 1u64..1_000u64,
        ttl in 1_000u64..10_000u64,
    ) {
        let mut cache = NegativeResolutionCache::new();
        let now = u64::MAX - delta;
        cache.insert(key, now, ttl);
        prop_assert!(cache.contains(&key, u64::MAX - 1));
        prop_assert!(!cache.contains(&key, u64::MAX));
        prop_assert!(cache.is_empty());
    }
}
