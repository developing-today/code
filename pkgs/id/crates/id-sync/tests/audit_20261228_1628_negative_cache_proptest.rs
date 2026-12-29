//! Property-based audit suite for `id_sync::negative_cache` (Run 1628).
//!
//! Covers `NegativeResolutionCache` initial budget contracts, zero-TTL eviction/non-retention,
//! strict expiry boundary semantics (`now < expires_at`) including `u64::MAX` saturation,
//! `prune_expired()` exact removal counts, `clear()` restoration, and byte-budget accounting
//! invariants across arbitrary operation sequences.

use id_sync::negative_cache::{MAX_NEGATIVE_CACHE_BYTES, NegativeResolutionCache};
use proptest::prelude::*;

fn make_key(id: u8) -> [u8; 32] {
    let mut k = [0_u8; 32];
    k[0] = id;
    k[31] = id.wrapping_mul(37);
    k
}

proptest! {
    #[test]
    fn negative_cache_zero_ttl_never_retains_and_evicts_existing_entry(
        key in any::<[u8; 32]>(),
        now in 0_u64..1_000_000_u64,
        initial_ttl in 1_u64..10_000_u64,
    ) {
        let mut cache = NegativeResolutionCache::new();
        cache.insert(key, now, 0);
        prop_assert!(cache.is_empty());
        prop_assert_eq!(cache.entry_count(), 0);
        prop_assert_eq!(cache.payload_bytes(), 0);
        prop_assert!(!cache.contains(&key, now));

        cache.insert(key, now, initial_ttl);
        prop_assert!(cache.contains(&key, now));
        prop_assert_eq!(cache.entry_count(), 1);

        // Re-inserting with TTL 0 evicts the live entry.
        cache.insert(key, now, 0);
        prop_assert!(!cache.contains(&key, now));
        prop_assert!(cache.is_empty());
        prop_assert_eq!(cache.remaining_budget_bytes(), cache.budget_bytes());
    }

    #[test]
    fn negative_cache_expiry_boundary_is_strict_and_saturating(
        key in any::<[u8; 32]>(),
        now in 0_u64..1_000_000_u64,
        ttl in 1_u64..10_000_u64,
    ) {
        let mut cache = NegativeResolutionCache::new();
        cache.insert(key, now, ttl);
        let expires_at = now.saturating_add(ttl);

        // Live strictly before expiry.
        prop_assert!(cache.contains(&key, now));
        prop_assert!(cache.contains(&key, expires_at - 1));
        prop_assert_eq!(cache.entry_count(), 1);

        // Expired at exact expiry timestamp and evicted lazily.
        prop_assert!(!cache.contains(&key, expires_at));
        prop_assert!(cache.is_empty());
        prop_assert_eq!(cache.entry_count(), 0);
    }

    #[test]
    fn negative_cache_prune_expired_matches_exact_expiry_count_and_preserves_live(
        entries in prop::collection::vec((0_u8..32_u8, 0_u64..500_u64, 1_u64..500_u64), 1..40),
        prune_now in 0_u64..1_000_u64,
    ) {
        let mut cache = NegativeResolutionCache::new();
        let mut latest_expiry = std::collections::HashMap::<[u8; 32], u64>::new();

        for (id, now, ttl) in entries {
            let k = make_key(id);
            cache.insert(k, now, ttl);
            latest_expiry.insert(k, now.saturating_add(ttl));
        }

        let expected_expired = latest_expiry.values().filter(|&&exp| prune_now >= exp).count();
        let expected_live = latest_expiry.len() - expected_expired;

        let removed = cache.prune_expired(prune_now);
        prop_assert_eq!(removed, expected_expired);
        prop_assert_eq!(cache.entry_count(), expected_live);
        prop_assert_eq!(cache.is_empty(), expected_live == 0);
        prop_assert_eq!(
            cache.payload_bytes().saturating_add(cache.remaining_budget_bytes()),
            cache.budget_bytes()
        );

        // Second prune at the same timestamp removes nothing.
        prop_assert_eq!(cache.prune_expired(prune_now), 0);

        for (k, exp) in latest_expiry {
            prop_assert_eq!(cache.contains(&k, prune_now), prune_now < exp);
        }
    }

    #[test]
    fn negative_cache_accounting_invariants_hold_across_mixed_operations(
        ops in prop::collection::vec((0_u8..4_u8, 0_u8..16_u8, 0_u64..200_u64, 0_u64..100_u64), 0..150),
    ) {
        let mut cache = NegativeResolutionCache::default();
        prop_assert_eq!(cache.budget_bytes(), MAX_NEGATIVE_CACHE_BYTES);

        for (kind, id, now, ttl) in ops {
            let k = make_key(id);
            match kind {
                0 => cache.insert(k, now, ttl),
                1 => {
                    let _ = cache.contains(&k, now);
                }
                2 => {
                    let _ = cache.prune_expired(now);
                }
                _ => cache.clear(),
            }
            prop_assert!(cache.payload_bytes() <= cache.budget_bytes());
            prop_assert_eq!(
                cache.payload_bytes().saturating_add(cache.remaining_budget_bytes()),
                cache.budget_bytes()
            );
            prop_assert_eq!(cache.is_empty(), cache.entry_count() == 0);
        }
    }
}

#[test]
fn negative_cache_saturates_expiry_at_u64_max_and_clear_restores_budget() {
    let mut cache = NegativeResolutionCache::new();
    let k = make_key(7);
    cache.insert(k, u64::MAX - 5, 100);
    assert!(cache.contains(&k, u64::MAX - 1));
    assert!(!cache.contains(&k, u64::MAX));
    assert!(cache.is_empty());

    cache.insert(make_key(1), 10, 50);
    cache.insert(make_key(2), 10, 50);
    assert_eq!(cache.entry_count(), 2);
    cache.clear();
    assert!(cache.is_empty());
    assert_eq!(cache.payload_bytes(), 0);
    assert_eq!(cache.remaining_budget_bytes(), MAX_NEGATIVE_CACHE_BYTES);
}
