//! Property-based tests for `id_sync::negative_cache` (Crate Audit 1A, Run 0222).
//!
//! Covers `NegativeResolutionCache` TTL expiry, zero-TTL non-retention and
//! removal, budget accounting (`payload_bytes + remaining_budget_bytes == budget_bytes`),
//! duplicate-key replacement without count inflation, `prune_expired` idempotence,
//! and `clear` reset invariants.

use id_sync::negative_cache::{MAX_NEGATIVE_CACHE_BYTES, NegativeResolutionCache};
use proptest::prelude::*;

fn key_from_u64(v: u64) -> [u8; 32] {
    let mut k = [0_u8; 32];
    k[..8].copy_from_slice(&v.to_be_bytes());
    k
}

proptest! {
    #[test]
    fn insert_and_expiry_respect_ttl_and_zero_ttl_removes_existing(
        raw_key in any::<u64>(),
        now in 0_u64..1_000_000_u64,
        ttl in 1_u64..100_000_u64,
    ) {
        let mut cache = NegativeResolutionCache::new();
        let key = key_from_u64(raw_key);

        cache.insert(key, now, ttl);
        prop_assert_eq!(cache.entry_count(), 1);
        prop_assert!(!cache.is_empty());
        prop_assert!(cache.contains(&key, now));
        prop_assert!(cache.contains(&key, now + ttl - 1));
        prop_assert_eq!(
            cache.payload_bytes().saturating_add(cache.remaining_budget_bytes()),
            cache.budget_bytes()
        );

        // Zero-TTL insert removes an existing live entry instead of retaining it.
        cache.insert(key, now, 0);
        prop_assert_eq!(cache.entry_count(), 0);
        prop_assert!(cache.is_empty());
        prop_assert!(!cache.contains(&key, now));

        // Re-insert and verify exact boundary expiry at now + ttl.
        cache.insert(key, now, ttl);
        prop_assert!(!cache.contains(&key, now + ttl));
        prop_assert_eq!(cache.entry_count(), 0);
    }

    #[test]
    fn budget_accounting_and_prune_idempotence_hold_under_mixed_ops(
        ops in proptest::collection::vec(
            (0_u64..32_u64, 0_u64..1000_u64, 0_u64..500_u64),
            1..64,
        ),
        prune_at in 0_u64..2000_u64,
    ) {
        let mut cache = NegativeResolutionCache::default();
        prop_assert_eq!(cache.budget_bytes(), MAX_NEGATIVE_CACHE_BYTES);

        for (raw_key, now, ttl) in ops {
            let key = key_from_u64(raw_key);
            cache.insert(key, now, ttl);
            prop_assert!(cache.payload_bytes() <= cache.budget_bytes());
            prop_assert_eq!(
                cache.payload_bytes().saturating_add(cache.remaining_budget_bytes()),
                cache.budget_bytes()
            );
            prop_assert_eq!(cache.is_empty(), cache.entry_count() == 0);
        }

        let before = cache.entry_count();
        let removed = cache.prune_expired(prune_at);
        prop_assert_eq!(before.saturating_sub(removed), cache.entry_count());
        // Second prune at the same timestamp must remove zero additional entries.
        prop_assert_eq!(cache.prune_expired(prune_at), 0);

        cache.clear();
        prop_assert!(cache.is_empty());
        prop_assert_eq!(cache.entry_count(), 0);
        prop_assert_eq!(cache.payload_bytes(), 0);
        prop_assert_eq!(cache.remaining_budget_bytes(), cache.budget_bytes());
    }

    #[test]
    fn saturating_ttl_addition_never_wraps_at_u64_max(
        raw_key in any::<u64>(),
        ttl in 1_u64..=10_000_u64,
    ) {
        let mut cache = NegativeResolutionCache::new();
        let key = key_from_u64(raw_key);
        let near_max = u64::MAX - 5;

        cache.insert(key, near_max, ttl);
        prop_assert!(cache.contains(&key, near_max));
        prop_assert!(!cache.contains(&key, u64::MAX));
    }
}
