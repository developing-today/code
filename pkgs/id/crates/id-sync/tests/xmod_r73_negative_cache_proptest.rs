//! Property-based audit suite for `id_sync::negative_cache` (Run 73, Refs #4406).

use std::collections::HashMap;

use id_sync::negative_cache::{MAX_NEGATIVE_CACHE_BYTES, NegativeResolutionCache};
use proptest::prelude::*;

fn digest_for(id: u16) -> [u8; 32] {
    let mut key = [0_u8; 32];
    key[..2].copy_from_slice(&id.to_be_bytes());
    key
}

proptest! {
    /// Expiry is strict (`now < now.saturating_add(ttl)`), zero TTL never retains a key,
    /// and timestamps near `u64::MAX` saturate without overflow or panic.
    #[test]
    fn expiry_boundary_and_u64_max_saturation_invariants(
        key in any::<[u8; 32]>(),
        now in 0_u64..=10_000_000_u64,
        ttl in 1_u64..=86_400_u64,
        tail_offset in 1_u64..=1_000_u64,
    ) {
        let mut cache = NegativeResolutionCache::new();
        prop_assert!(cache.is_empty());
        prop_assert_eq!(cache.budget_bytes(), MAX_NEGATIVE_CACHE_BYTES);
        prop_assert_eq!(cache.remaining_budget_bytes(), MAX_NEGATIVE_CACHE_BYTES);

        // Strictly before expiry -> hit; at expiry -> miss and evicted.
        cache.insert(key, now, ttl);
        let expires_at = now.saturating_add(ttl);
        prop_assert_eq!(cache.entry_count(), 1);
        prop_assert!(cache.contains(&key, expires_at - 1));
        prop_assert!(!cache.contains(&key, expires_at));
        prop_assert!(cache.is_empty());
        prop_assert_eq!(cache.payload_bytes(), 0);

        // Near u64::MAX saturation: expires_at saturates to u64::MAX.
        let near_max = u64::MAX - tail_offset;
        cache.insert(key, near_max, tail_offset.saturating_add(500));
        prop_assert!(cache.contains(&key, u64::MAX - 1));
        prop_assert!(!cache.contains(&key, u64::MAX));
        prop_assert!(cache.is_empty());
    }

    /// Arbitrary sequences of `insert`, `contains`, `prune_expired`, and `clear` preserve
    /// exact byte accounting (`payload_bytes + remaining_budget_bytes == budget_bytes`)
    /// and match an independent expiry oracle.
    #[test]
    fn prune_expired_and_clear_maintain_exact_accounting(
        ops in prop::collection::vec(
            (0_u8..4_u8, 0_u16..32_u16, 0_u64..200_u64, 0_u64..80_u64),
            0..200
        )
    ) {
        let mut cache = NegativeResolutionCache::default();
        let mut oracle: HashMap<[u8; 32], u64> = HashMap::new();

        for (kind, id, now, ttl) in ops {
            let key = digest_for(id);
            match kind {
                0 => {
                    // Insert
                    cache.insert(key, now, ttl);
                    if ttl == 0 {
                        oracle.remove(&key);
                    } else {
                        oracle.insert(key, now.saturating_add(ttl));
                    }
                }
                1 => {
                    // Contains
                    let expected = match oracle.get(&key).copied() {
                        Some(exp) if now < exp => true,
                        Some(_) => {
                            oracle.remove(&key);
                            false
                        }
                        None => false,
                    };
                    prop_assert_eq!(cache.contains(&key, now), expected);
                }
                2 => {
                    // Prune expired
                    let before = oracle.len();
                    oracle.retain(|_, exp| now < *exp);
                    let expected_removed = before - oracle.len();
                    prop_assert_eq!(cache.prune_expired(now), expected_removed);
                }
                _ => {
                    // Clear
                    cache.clear();
                    oracle.clear();
                }
            }

            prop_assert_eq!(cache.entry_count(), oracle.len());
            prop_assert_eq!(cache.is_empty(), oracle.is_empty());
            prop_assert!(cache.payload_bytes() <= cache.budget_bytes());
            prop_assert_eq!(
                cache.payload_bytes().saturating_add(cache.remaining_budget_bytes()),
                cache.budget_bytes()
            );
        }
    }

    /// Re-inserting an existing key updates its TTL without increasing `entry_count()`,
    /// and inserting with `ttl == 0` immediately removes an existing live entry.
    #[test]
    fn reinsert_updates_ttl_and_zero_ttl_evicts_existing_key(
        key in any::<[u8; 32]>(),
        now in 100_u64..=10_000_u64,
        ttl_first in 10_u64..=100_u64,
        ttl_second in 101_u64..=500_u64,
    ) {
        let mut cache = NegativeResolutionCache::new();
        cache.insert(key, now, ttl_first);
        let bytes_after_first = cache.payload_bytes();
        prop_assert_eq!(cache.entry_count(), 1);
        prop_assert!(bytes_after_first > 0);

        // Re-inserting with longer TTL keeps count == 1 and payload unchanged.
        cache.insert(key, now, ttl_second);
        prop_assert_eq!(cache.entry_count(), 1);
        prop_assert_eq!(cache.payload_bytes(), bytes_after_first);
        prop_assert!(cache.contains(&key, now + ttl_first));
        prop_assert!(cache.contains(&key, now + ttl_second - 1));

        // Zero TTL removes the existing key immediately.
        cache.insert(key, now, 0);
        prop_assert!(cache.is_empty());
        prop_assert_eq!(cache.payload_bytes(), 0);
        prop_assert!(!cache.contains(&key, now));
    }
}
