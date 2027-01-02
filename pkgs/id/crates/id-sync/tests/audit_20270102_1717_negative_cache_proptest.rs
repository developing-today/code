//! Property-based tests for `id_sync::negative_cache::NegativeResolutionCache`.
//!
//! Covers TTL expiry boundaries, zero-TTL eviction/non-retention, saturating
//! expiry near `u64::MAX`, budget conservation, `prune_expired`, and `clear`.

use std::collections::HashMap;

use id_sync::negative_cache::{MAX_NEGATIVE_CACHE_BYTES, NegativeResolutionCache};
use proptest::prelude::*;

#[test]
fn new_cache_starts_empty_with_full_budget() {
    let cache = NegativeResolutionCache::new();
    assert!(cache.is_empty());
    assert_eq!(cache.entry_count(), 0);
    assert_eq!(cache.payload_bytes(), 0);
    assert_eq!(cache.budget_bytes(), MAX_NEGATIVE_CACHE_BYTES);
    assert_eq!(cache.remaining_budget_bytes(), MAX_NEGATIVE_CACHE_BYTES);
}

proptest! {
    #[test]
    fn insert_contains_ttl_boundary_and_budget_conservation(
        key in any::<[u8; 32]>(),
        now in 0u64..1_000_000_000,
        ttl in 1u64..100_000,
        offset in 0u64..200_000,
    ) {
        let mut cache = NegativeResolutionCache::new();
        cache.insert(key, now, ttl);

        prop_assert!(!cache.is_empty());
        prop_assert_eq!(cache.entry_count(), 1);
        prop_assert!(cache.payload_bytes() > 0);
        prop_assert_eq!(
            cache.payload_bytes() + cache.remaining_budget_bytes(),
            cache.budget_bytes()
        );

        let query_time = now.saturating_add(offset);
        let expected_present = offset < ttl;
        prop_assert_eq!(cache.contains(&key, query_time), expected_present);

        if !expected_present {
            prop_assert!(cache.is_empty());
            prop_assert_eq!(cache.entry_count(), 0);
            prop_assert_eq!(cache.payload_bytes(), 0);
            prop_assert_eq!(cache.remaining_budget_bytes(), cache.budget_bytes());
        }
    }

    #[test]
    fn zero_ttl_evicts_existing_and_never_retains(
        key in any::<[u8; 32]>(),
        now in 0u64..1_000_000,
        ttl in 1u64..10_000,
    ) {
        let mut cache = NegativeResolutionCache::new();
        cache.insert(key, now, ttl);
        prop_assert!(cache.contains(&key, now));

        cache.insert(key, now, 0);
        prop_assert!(!cache.contains(&key, now));
        prop_assert!(cache.is_empty());
        prop_assert_eq!(cache.entry_count(), 0);
        prop_assert_eq!(cache.payload_bytes(), 0);
        prop_assert_eq!(cache.remaining_budget_bytes(), cache.budget_bytes());
    }

    #[test]
    fn saturating_expiry_near_u64_max(
        key in any::<[u8; 32]>(),
        delta in 1u64..1_000,
        ttl in 1_000u64..10_000,
    ) {
        let mut cache = NegativeResolutionCache::new();
        let now = u64::MAX - delta;
        cache.insert(key, now, ttl);

        prop_assert!(cache.contains(&key, u64::MAX - 1));
        prop_assert!(!cache.contains(&key, u64::MAX));
        prop_assert!(cache.is_empty());
    }

    #[test]
    fn prune_expired_matches_exact_count_and_clear_resets(
        entries in prop::collection::vec((any::<[u8; 32]>(), 1u64..500), 1..32),
        prune_at in 0u64..600,
    ) {
        let mut cache = NegativeResolutionCache::new();
        let mut latest_expiry: HashMap<[u8; 32], u64> = HashMap::new();

        for (key, ttl) in entries {
            cache.insert(key, 0, ttl);
            latest_expiry.insert(key, ttl);
        }

        let expected_expired = latest_expiry
            .values()
            .filter(|&&expires_at| prune_at >= expires_at)
            .count();
        let expected_live = latest_expiry.len() - expected_expired;

        let removed = cache.prune_expired(prune_at);
        prop_assert_eq!(removed, expected_expired);
        prop_assert_eq!(cache.entry_count(), expected_live);
        prop_assert_eq!(
            cache.payload_bytes() + cache.remaining_budget_bytes(),
            cache.budget_bytes()
        );

        cache.clear();
        prop_assert!(cache.is_empty());
        prop_assert_eq!(cache.entry_count(), 0);
        prop_assert_eq!(cache.payload_bytes(), 0);
        prop_assert_eq!(cache.remaining_budget_bytes(), cache.budget_bytes());
    }
}
