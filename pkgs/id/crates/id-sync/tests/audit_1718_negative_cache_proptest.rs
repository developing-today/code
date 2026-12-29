//! Property-based tests for `id_sync::negative_cache`.
//!
//! Covers `NegativeResolutionCache` insert/contains/TTL expiry boundaries,
//! zero-TTL non-retention and eviction, `prune_expired` and `clear`
//! accounting conservation, reinsert expiry updates, and `u64::MAX`
//! timestamp/TTL saturation safety.

use id_sync::negative_cache::{MAX_NEGATIVE_CACHE_BYTES, NegativeResolutionCache};
use proptest::prelude::*;

fn arb_key() -> impl Strategy<Value = [u8; 32]> {
    prop::array::uniform32(any::<u8>())
}

proptest! {
    #[test]
    fn insert_contains_and_ttl_expiry_boundary_invariants(
        key in arb_key(),
        now in 0u64..1_000_000_000u64,
        ttl in 1u64..100_000u64,
        step_before in 0u64..100_000u64,
        step_after in 0u64..100_000u64,
    ) {
        let mut cache = NegativeResolutionCache::new();
        prop_assert!(cache.is_empty());
        prop_assert_eq!(cache.entry_count(), 0);
        prop_assert_eq!(cache.payload_bytes(), 0);
        prop_assert_eq!(cache.budget_bytes(), MAX_NEGATIVE_CACHE_BYTES);
        prop_assert_eq!(cache.remaining_budget_bytes(), MAX_NEGATIVE_CACHE_BYTES);

        cache.insert(key, now, ttl);
        prop_assert!(!cache.is_empty());
        prop_assert_eq!(cache.entry_count(), 1);
        prop_assert!(cache.payload_bytes() > 0);
        prop_assert_eq!(
            cache.payload_bytes() + cache.remaining_budget_bytes(),
            cache.budget_bytes()
        );

        // Strictly before expiry, key is present.
        let expires_at = now.saturating_add(ttl);
        let probe_before = now.saturating_add(step_before % ttl);
        prop_assert!(probe_before < expires_at);
        prop_assert!(cache.contains(&key, probe_before));
        prop_assert_eq!(cache.entry_count(), 1);

        // At or after expiry, contains returns false and evicts the entry.
        let probe_after = expires_at.saturating_add(step_after);
        prop_assert!(!cache.contains(&key, probe_after));
        prop_assert!(cache.is_empty());
        prop_assert_eq!(cache.entry_count(), 0);
        prop_assert_eq!(cache.payload_bytes(), 0);
    }

    #[test]
    fn zero_ttl_never_retains_and_removes_existing_entry(
        key in arb_key(),
        now in 0u64..1_000_000u64,
        ttl in 1u64..10_000u64,
    ) {
        let mut cache = NegativeResolutionCache::new();

        // Inserting with ttl=0 into empty cache retains nothing.
        cache.insert(key, now, 0);
        prop_assert!(cache.is_empty());
        prop_assert!(!cache.contains(&key, now));

        // Inserting with positive ttl then overwriting with ttl=0 removes the entry.
        cache.insert(key, now, ttl);
        prop_assert_eq!(cache.entry_count(), 1);
        cache.insert(key, now, 0);
        prop_assert!(cache.is_empty());
        prop_assert_eq!(cache.entry_count(), 0);
        prop_assert!(!cache.contains(&key, now));
    }

    #[test]
    fn reinsert_updates_expiry_without_duplicating_entries(
        key in arb_key(),
        now in 0u64..1_000_000u64,
        ttl_first in 1u64..1_000u64,
        ttl_second in 1u64..1_000u64,
    ) {
        let mut cache = NegativeResolutionCache::new();
        cache.insert(key, now, ttl_first);
        let bytes_after_first = cache.payload_bytes();

        cache.insert(key, now, ttl_second);
        prop_assert_eq!(cache.entry_count(), 1);
        prop_assert_eq!(cache.payload_bytes(), bytes_after_first);

        let new_expiry = now.saturating_add(ttl_second);
        prop_assert!(cache.contains(&key, new_expiry - 1));
        prop_assert!(!cache.contains(&key, new_expiry));
    }

    #[test]
    fn prune_expired_and_clear_maintain_exact_accounting(
        items in prop::collection::vec((arb_key(), 1u64..5_000u64), 1..32),
        base_now in 0u64..1_000_000u64,
        prune_offset in 0u64..6_000u64,
    ) {
        let mut cache = NegativeResolutionCache::new();
        let mut latest_expiry = std::collections::HashMap::new();
        for (key, ttl) in items {
            cache.insert(key, base_now, ttl);
            latest_expiry.insert(key, base_now.saturating_add(ttl));
        }

        let before = cache.entry_count();
        prop_assert_eq!(before, latest_expiry.len());

        let prune_now = base_now.saturating_add(prune_offset);
        let expected_expired = latest_expiry
            .values()
            .filter(|&&exp| prune_now >= exp)
            .count();

        let removed = cache.prune_expired(prune_now);
        prop_assert_eq!(removed, expected_expired);
        prop_assert_eq!(cache.entry_count(), before - removed);
        prop_assert_eq!(
            cache.payload_bytes() + cache.remaining_budget_bytes(),
            cache.budget_bytes()
        );

        // Idempotent second prune removes nothing.
        prop_assert_eq!(cache.prune_expired(prune_now), 0);

        // All remaining entries are live at prune_now.
        for (key, exp) in &latest_expiry {
            if prune_now < *exp {
                prop_assert!(cache.contains(key, prune_now));
            } else {
                prop_assert!(!cache.contains(key, prune_now));
            }
        }

        // clear() resets all accounting to zero.
        cache.clear();
        prop_assert!(cache.is_empty());
        prop_assert_eq!(cache.entry_count(), 0);
        prop_assert_eq!(cache.payload_bytes(), 0);
        prop_assert_eq!(cache.remaining_budget_bytes(), cache.budget_bytes());
    }

    #[test]
    fn u64_max_timestamp_and_ttl_saturate_without_overflow(
        key in arb_key(),
        offset in 1u64..100u64,
        ttl in 1u64..=u64::MAX,
    ) {
        let mut cache = NegativeResolutionCache::new();
        let now = u64::MAX - offset;
        cache.insert(key, now, ttl);
        prop_assert_eq!(cache.entry_count(), 1);
        prop_assert!(cache.contains(&key, now));
        // At u64::MAX, expires_at <= u64::MAX so contains must report expired.
        prop_assert!(!cache.contains(&key, u64::MAX));
        prop_assert!(cache.is_empty());
    }
}
