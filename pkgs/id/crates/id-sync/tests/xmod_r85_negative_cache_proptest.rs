//! Property-based tests for `id_sync::negative_cache`:
//! public `NegativeResolutionCache` TTL boundaries, `u64::MAX` saturation,
//! zero-TTL eviction, eager `prune_expired` accounting and idempotency,
//! budget/headroom invariants, and `clear()` reset behavior.
//!
//! Refs #4406

use id_sync::negative_cache::{MAX_NEGATIVE_CACHE_BYTES, NegativeResolutionCache};
use proptest::prelude::*;

proptest! {
    #[test]
    fn insert_contains_ttl_boundary_and_lazy_expiry(
        key in any::<[u8; 32]>(),
        now in 0u64..(u64::MAX - 1_000_000u64),
        ttl in 1u64..1_000_000u64,
    ) {
        let mut cache = NegativeResolutionCache::new();
        prop_assert!(cache.is_empty());
        prop_assert_eq!(cache.entry_count(), 0);
        prop_assert_eq!(cache.budget_bytes(), MAX_NEGATIVE_CACHE_BYTES);
        prop_assert_eq!(cache.payload_bytes(), 0);
        prop_assert_eq!(cache.remaining_budget_bytes(), MAX_NEGATIVE_CACHE_BYTES);

        prop_assert!(!cache.contains(&key, now));
        cache.insert(key, now, ttl);
        prop_assert_eq!(cache.entry_count(), 1);
        prop_assert!(!cache.is_empty());
        prop_assert!(cache.payload_bytes() > 0);
        prop_assert_eq!(
            cache.payload_bytes().saturating_add(cache.remaining_budget_bytes()),
            cache.budget_bytes()
        );

        // Live strictly before now + ttl
        prop_assert!(cache.contains(&key, now));
        prop_assert!(cache.contains(&key, now + ttl - 1));

        // Expired at now + ttl and lazily removed
        prop_assert!(!cache.contains(&key, now + ttl));
        prop_assert_eq!(cache.entry_count(), 0);
        prop_assert!(cache.is_empty());
        prop_assert_eq!(cache.payload_bytes(), 0);
        prop_assert_eq!(cache.remaining_budget_bytes(), MAX_NEGATIVE_CACHE_BYTES);
    }

    #[test]
    fn zero_ttl_evicts_existing_and_never_retains(
        key in any::<[u8; 32]>(),
        now in 0u64..1_000_000u64,
        ttl in 1u64..10_000u64,
    ) {
        let mut cache = NegativeResolutionCache::default();
        cache.insert(key, now, 0);
        prop_assert!(cache.is_empty());
        prop_assert!(!cache.contains(&key, now));

        cache.insert(key, now, ttl);
        prop_assert_eq!(cache.entry_count(), 1);
        cache.insert(key, now, 0);
        prop_assert!(cache.is_empty());
        prop_assert!(!cache.contains(&key, now));
    }

    #[test]
    fn saturating_expiry_at_u64_max_is_panic_free(
        key in any::<[u8; 32]>(),
        offset in 1u64..1_000u64,
        ttl in 1_000u64..100_000u64,
    ) {
        let mut cache = NegativeResolutionCache::new();
        let near_max = u64::MAX - offset;
        cache.insert(key, near_max, ttl);
        // Saturated expires_at == u64::MAX: live at u64::MAX - 1, expired at u64::MAX
        prop_assert!(cache.contains(&key, u64::MAX - 1));
        prop_assert!(!cache.contains(&key, u64::MAX));
        prop_assert!(cache.is_empty());
    }

    #[test]
    fn prune_expired_accounting_idempotency_and_clear(
        entries in prop::collection::vec((any::<u8>(), 1u64..1_000u64), 1..32),
        prune_at in 0u64..1_200u64,
    ) {
        let mut cache = NegativeResolutionCache::new();
        let mut expected_expiry = std::collections::BTreeMap::<u8, u64>::new();
        for (id, ttl) in entries {
            let mut key = [0u8; 32];
            key[0] = id;
            cache.insert(key, 100, ttl);
            expected_expiry.insert(id, 100u64.saturating_add(ttl));
        }

        let expected_before = expected_expiry.len();
        prop_assert_eq!(cache.entry_count(), expected_before);

        let expected_expired = expected_expiry.values().filter(|&&exp| prune_at >= exp).count();
        let removed = cache.prune_expired(prune_at);
        prop_assert_eq!(removed, expected_expired);
        prop_assert_eq!(cache.entry_count(), expected_before - expected_expired);
        prop_assert_eq!(
            cache.payload_bytes().saturating_add(cache.remaining_budget_bytes()),
            cache.budget_bytes()
        );

        // Second prune at the same instant is a no-op
        prop_assert_eq!(cache.prune_expired(prune_at), 0);

        // Surviving keys are still present at prune_at; expired keys are gone
        for (id, exp) in &expected_expiry {
            let mut key = [0u8; 32];
            key[0] = *id;
            prop_assert_eq!(cache.contains(&key, prune_at), prune_at < *exp);
        }

        // Clear resets count and restores full budget
        cache.clear();
        prop_assert!(cache.is_empty());
        prop_assert_eq!(cache.entry_count(), 0);
        prop_assert_eq!(cache.payload_bytes(), 0);
        prop_assert_eq!(cache.remaining_budget_bytes(), cache.budget_bytes());
    }
}
