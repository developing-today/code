//! Property-based tests for `id_sync::negative_cache`.
//!
//! Covers `NegativeResolutionCache` TTL boundaries, saturating expiry
//! arithmetic, zero-TTL removal, overwrite idempotence, byte-budget
//! accounting invariants, `prune_expired`, and `clear`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::HashSet;

use id_sync::negative_cache::{MAX_NEGATIVE_CACHE_BYTES, NegativeResolutionCache};
use proptest::prelude::*;

proptest! {
    #[test]
    fn negative_cache_ttl_boundaries_zero_ttl_and_saturation(
        key in prop::array::uniform32(any::<u8>()),
        now in 0u64..1_000_000u64,
        ttl in 1u64..1_000_000u64
    ) {
        let mut cache = NegativeResolutionCache::new();
        prop_assert_eq!(cache.budget_bytes(), MAX_NEGATIVE_CACHE_BYTES);
        prop_assert!(cache.is_empty());
        prop_assert_eq!(cache.entry_count(), 0);
        prop_assert_eq!(cache.payload_bytes(), 0);
        prop_assert_eq!(cache.remaining_budget_bytes(), MAX_NEGATIVE_CACHE_BYTES);

        cache.insert(key, now, ttl);
        let expires_at = now.saturating_add(ttl);
        prop_assert_eq!(cache.entry_count(), 1);
        prop_assert!(!cache.is_empty());
        prop_assert!(cache.contains(&key, now));
        prop_assert!(cache.contains(&key, expires_at - 1));
        prop_assert!(!cache.contains(&key, expires_at));
        prop_assert_eq!(cache.entry_count(), 0);

        // Zero TTL removes an existing entry and never inserts a new one.
        cache.insert(key, now, ttl);
        prop_assert_eq!(cache.entry_count(), 1);
        cache.insert(key, now, 0);
        prop_assert_eq!(cache.entry_count(), 0);
        prop_assert!(!cache.contains(&key, now));

        // Saturating expiry near u64::MAX must not wrap around.
        cache.insert(key, u64::MAX - 5, 100);
        prop_assert!(cache.contains(&key, u64::MAX - 1));
        prop_assert!(!cache.contains(&key, u64::MAX));
    }

    #[test]
    fn negative_cache_accounting_overwrites_prune_and_clear(
        keys in prop::collection::vec(prop::array::uniform32(any::<u8>()), 1..48),
        short_ttl in 1u64..=50u64,
        long_ttl in 100u64..=500u64,
        base_now in 0u64..10_000u64
    ) {
        let mut cache = NegativeResolutionCache::new();
        let mut unique = HashSet::new();

        for (idx, key) in keys.iter().enumerate() {
            let ttl = if idx % 2 == 0 { short_ttl } else { long_ttl };
            cache.insert(*key, base_now, ttl);
            unique.insert(*key);
            prop_assert_eq!(
                cache.payload_bytes() + cache.remaining_budget_bytes(),
                cache.budget_bytes()
            );
        }

        prop_assert_eq!(cache.entry_count(), unique.len());

        // Overwriting existing keys with long_ttl must not increase entry_count.
        for key in &unique {
            cache.insert(*key, base_now, long_ttl);
        }
        prop_assert_eq!(cache.entry_count(), unique.len());

        // Nothing expired yet at base_now + long_ttl - 1.
        prop_assert_eq!(cache.prune_expired(base_now + long_ttl - 1), 0);
        prop_assert_eq!(cache.entry_count(), unique.len());

        // All entries expire at base_now + long_ttl.
        let pruned = cache.prune_expired(base_now + long_ttl);
        prop_assert_eq!(pruned, unique.len());
        prop_assert!(cache.is_empty());
        prop_assert_eq!(cache.payload_bytes(), 0);
        prop_assert_eq!(cache.remaining_budget_bytes(), cache.budget_bytes());

        // Re-insert and verify clear().
        for key in &unique {
            cache.insert(*key, base_now, long_ttl);
        }
        prop_assert_eq!(cache.entry_count(), unique.len());
        cache.clear();
        prop_assert!(cache.is_empty());
        prop_assert_eq!(cache.entry_count(), 0);
        prop_assert_eq!(cache.payload_bytes(), 0);
    }
}
