//! Property-based tests for `id_sync::negative_cache` (Crate Audit 1A).
//!
//! Covers strict-before expiry boundaries, zero-TTL and `u64::MAX` saturation,
//! budget accounting invariants, `prune_expired` exactness, and `clear`.
//! Refs #22006, #4406.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_sync::negative_cache::{MAX_NEGATIVE_CACHE_BYTES, NegativeResolutionCache};
use proptest::prelude::*;

fn make_key(id: u64) -> [u8; 32] {
    let mut k = [0u8; 32];
    k[..8].copy_from_slice(&id.to_be_bytes());
    k
}

proptest! {
    #[test]
    fn expiry_is_strictly_before_deadline_and_saturates_at_max(
        key_id in any::<u64>(),
        now in 0u64..=(u64::MAX - 10_000),
        ttl in 1u64..=10_000,
    ) {
        let mut cache = NegativeResolutionCache::new();
        let k = make_key(key_id);
        prop_assert!(cache.is_empty());
        prop_assert!(!cache.contains(&k, now));

        cache.insert(k, now, ttl);
        prop_assert_eq!(cache.entry_count(), 1);
        prop_assert!(!cache.is_empty());
        prop_assert!(cache.contains(&k, now));
        prop_assert!(cache.contains(&k, now + ttl - 1));
        prop_assert!(!cache.contains(&k, now + ttl));
        prop_assert_eq!(cache.entry_count(), 0);
        prop_assert!(cache.is_empty());
    }

    #[test]
    fn zero_ttl_expires_immediately_and_max_now_does_not_overflow(
        key_id in any::<u64>(),
        now in any::<u64>(),
        ttl in any::<u64>(),
    ) {
        let mut zero_cache = NegativeResolutionCache::default();
        let k = make_key(key_id);
        zero_cache.insert(k, now, 0);
        prop_assert!(!zero_cache.contains(&k, now));

        let mut sat_cache = NegativeResolutionCache::new();
        sat_cache.insert(k, u64::MAX.saturating_sub(1), ttl);
        prop_assert_eq!(
            sat_cache.payload_bytes() + sat_cache.remaining_budget_bytes(),
            sat_cache.budget_bytes()
        );
    }

    #[test]
    fn budget_accounting_and_clear_invariants_hold(
        ids in prop::collection::hash_set(any::<u64>(), 0..=64),
        now in 1_000u64..=1_000_000,
        ttl in 10u64..=5_000,
    ) {
        let mut cache = NegativeResolutionCache::new();
        prop_assert_eq!(cache.budget_bytes(), MAX_NEGATIVE_CACHE_BYTES);

        for &id in &ids {
            cache.insert(make_key(id), now, ttl);
        }
        prop_assert_eq!(cache.entry_count(), ids.len());
        prop_assert_eq!(cache.is_empty(), ids.is_empty());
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

    #[test]
    fn prune_expired_removes_exact_expired_subset(
        entries in prop::collection::vec((0u64..=100, 1u64..=500), 1..=40),
        cutoff_delta in 0u64..=600,
    ) {
        let base_now = 10_000u64;
        let mut cache = NegativeResolutionCache::new();
        let mut expected_deadlines = std::collections::HashMap::new();

        for (id, ttl) in entries {
            cache.insert(make_key(id), base_now, ttl);
            expected_deadlines.insert(id, base_now + ttl);
        }

        let cutoff = base_now + cutoff_delta;
        let expected_expired = expected_deadlines
            .values()
            .filter(|&&exp| exp <= cutoff)
            .count();
        let expected_live = expected_deadlines.len() - expected_expired;

        let pruned = cache.prune_expired(cutoff);
        prop_assert_eq!(pruned, expected_expired);
        prop_assert_eq!(cache.entry_count(), expected_live);

        for (id, exp) in expected_deadlines {
            let k = make_key(id);
            if exp > cutoff {
                prop_assert!(cache.contains(&k, cutoff));
            } else {
                prop_assert!(!cache.contains(&k, cutoff));
            }
        }
    }
}
