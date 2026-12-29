//! Property-based tests for `id_sync::negative_cache` (Crate Audit 1A, Run 20261227-170956).
//!
//! Covers zero-TTL immediate eviction, exact expiry boundaries, saturating
//! timestamp arithmetic near `u64::MAX`, byte-budget accounting invariants,
//! and bulk `prune_expired` consistency.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::HashMap;

use id_sync::negative_cache::{MAX_NEGATIVE_CACHE_BYTES, NegativeResolutionCache};
use proptest::prelude::*;

proptest! {
    #[test]
    fn zero_ttl_never_retains_and_removes_existing_entry(
        key in any::<[u8; 32]>(),
        now in 0u64..=1_000_000,
        ttl in 1u64..=3_600,
    ) {
        let mut cache = NegativeResolutionCache::new();
        cache.insert(key, now, ttl);
        prop_assert!(cache.contains(&key, now));
        prop_assert_eq!(cache.entry_count(), 1);

        cache.insert(key, now, 0);
        prop_assert!(!cache.contains(&key, now));
        prop_assert_eq!(cache.entry_count(), 0);
        prop_assert!(cache.is_empty());
        prop_assert_eq!(cache.payload_bytes(), 0);
    }

    #[test]
    fn expiry_boundary_and_u64_max_saturation_are_panic_free(
        key in any::<[u8; 32]>(),
        now in 0u64..=10_000_000,
        ttl in 1u64..=10_000,
        near_max_offset in 0u64..=64,
        large_ttl in 1u64..=1_000,
    ) {
        let mut cache = NegativeResolutionCache::new();
        cache.insert(key, now, ttl);

        let before_expiry = now.saturating_add(ttl - 1);
        prop_assert!(cache.contains(&key, before_expiry));

        let at_expiry = now.saturating_add(ttl);
        prop_assert!(!cache.contains(&key, at_expiry));
        prop_assert_eq!(cache.entry_count(), 0);

        // Near u64::MAX must saturate cleanly without overflow panic.
        let near_max_now = u64::MAX.saturating_sub(near_max_offset);
        cache.insert(key, near_max_now, large_ttl);
        if near_max_now < u64::MAX {
            prop_assert!(cache.contains(&key, near_max_now));
        } else {
            prop_assert!(!cache.contains(&key, u64::MAX));
        }
    }

    #[test]
    fn budget_accounting_invariant_holds_across_operations(
        ops in prop::collection::vec((any::<[u8; 32]>(), 0u64..=5_000, 0u64..=600), 0..=40),
        prune_at in 0u64..=6_000,
    ) {
        let mut cache = NegativeResolutionCache::new();
        prop_assert_eq!(cache.budget_bytes(), MAX_NEGATIVE_CACHE_BYTES);

        for (key, now, ttl) in ops {
            cache.insert(key, now, ttl);
            prop_assert_eq!(
                cache.payload_bytes().saturating_add(cache.remaining_budget_bytes()),
                cache.budget_bytes()
            );
            prop_assert!(cache.payload_bytes() <= cache.budget_bytes());
            prop_assert_eq!(cache.is_empty(), cache.entry_count() == 0);
        }

        let _pruned = cache.prune_expired(prune_at);
        prop_assert_eq!(
            cache.payload_bytes().saturating_add(cache.remaining_budget_bytes()),
            cache.budget_bytes()
        );
        prop_assert_eq!(cache.is_empty(), cache.entry_count() == 0);

        cache.clear();
        prop_assert!(cache.is_empty());
        prop_assert_eq!(cache.entry_count(), 0);
        prop_assert_eq!(cache.payload_bytes(), 0);
        prop_assert_eq!(cache.remaining_budget_bytes(), cache.budget_bytes());
    }

    #[test]
    fn prune_expired_matches_exact_expired_count_and_preserves_live_keys(
        entries in prop::collection::vec((0u8..=31, 1u64..=500), 1..=32),
        base_now in 0u64..=100_000,
        advance in 0u64..=600,
    ) {
        let mut cache = NegativeResolutionCache::new();
        let mut expected_expiry: HashMap<[u8; 32], u64> = HashMap::new();

        for (id, ttl) in entries {
            let mut key = [0u8; 32];
            key[0] = id;
            cache.insert(key, base_now, ttl);
            expected_expiry.insert(key, base_now.saturating_add(ttl));
        }

        let check_now = base_now.saturating_add(advance);
        let expected_expired = expected_expiry.values().filter(|&&exp| check_now >= exp).count();
        let expected_live = expected_expiry.len() - expected_expired;

        let pruned = cache.prune_expired(check_now);
        prop_assert_eq!(pruned, expected_expired);
        prop_assert_eq!(cache.entry_count(), expected_live);

        for (key, exp) in expected_expiry {
            let is_live = check_now < exp;
            prop_assert_eq!(cache.contains(&key, check_now), is_live);
        }
    }
}
