//! Property-based tests for `id_sync::negative_cache`.
//!
//! Covers strict TTL expiry boundaries, saturating expiry arithmetic near
//! `u64::MAX`, zero-TTL non-retention and eviction, re-insertion budget
//! conservation, and differential model equivalence against a reference map.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::HashMap;

use id_sync::negative_cache::{MAX_NEGATIVE_CACHE_BYTES, NegativeResolutionCache};
use proptest::prelude::*;

fn digest_for_id(id: u8) -> [u8; 32] {
    let mut key = [0u8; 32];
    key[0] = id;
    key
}

#[test]
fn constants_and_empty_cache_invariants() {
    assert_eq!(MAX_NEGATIVE_CACHE_BYTES, 16 * 1024 * 1024);
    let cache = NegativeResolutionCache::default();
    assert_eq!(cache.payload_bytes(), 0);
}

proptest! {
    #[test]
    fn strict_ttl_boundary_and_saturating_expiry(
        key in any::<[u8; 32]>(),
        now in 0u64..=(u64::MAX - 10_000),
        ttl in 1u64..=10_000u64,
        offset in 0u64..=10_000u64,
    ) {
        let mut cache = NegativeResolutionCache::new();
        prop_assert!(!cache.contains(&key, now));

        cache.insert(key, now, ttl);
        let one_entry_bytes = cache.payload_bytes();
        prop_assert!(one_entry_bytes > 0);
        prop_assert!(one_entry_bytes <= MAX_NEGATIVE_CACHE_BYTES);

        let check_at = now.saturating_add(offset);
        let expires_at = now.saturating_add(ttl);
        let live = cache.contains(&key, check_at);
        prop_assert_eq!(live, check_at < expires_at);

        if check_at >= expires_at {
            // Expired lookup removes the entry and reclaims its budget.
            prop_assert_eq!(cache.payload_bytes(), 0);
        } else {
            prop_assert_eq!(cache.payload_bytes(), one_entry_bytes);
        }
    }

    #[test]
    fn saturating_expiry_near_u64_max_never_wraps(
        key in any::<[u8; 32]>(),
        gap in 0u64..=64u64,
        ttl in 1u64..=1_000u64,
    ) {
        let now = u64::MAX - gap;
        let mut cache = NegativeResolutionCache::new();
        cache.insert(key, now, ttl);
        // saturating_add caps expires_at at u64::MAX, so u64::MAX - 1 is live
        // whenever now < u64::MAX, and u64::MAX is always expired.
        if now < u64::MAX {
            prop_assert!(cache.contains(&key, u64::MAX - 1));
        }
        prop_assert!(!cache.contains(&key, u64::MAX));
        prop_assert_eq!(cache.payload_bytes(), 0);
    }

    #[test]
    fn zero_ttl_never_retains_and_evicts_existing_key(
        key in any::<[u8; 32]>(),
        now in 0u64..=1_000_000u64,
        ttl in 1u64..=10_000u64,
    ) {
        let mut cache = NegativeResolutionCache::new();

        // Inserting with TTL 0 on empty cache retains nothing.
        cache.insert(key, now, 0);
        prop_assert_eq!(cache.payload_bytes(), 0);
        prop_assert!(!cache.contains(&key, now));

        // Inserting a live entry then overwriting with TTL 0 evicts it.
        cache.insert(key, now, ttl);
        prop_assert!(cache.contains(&key, now));
        cache.insert(key, now, 0);
        prop_assert_eq!(cache.payload_bytes(), 0);
        prop_assert!(!cache.contains(&key, now));
    }

    #[test]
    fn reinsert_does_not_double_count_payload_bytes(
        key in any::<[u8; 32]>(),
        updates in prop::collection::vec((0u64..=10_000u64, 1u64..=5_000u64), 1..=20),
    ) {
        let mut cache = NegativeResolutionCache::new();
        let mut expected_bytes = None;
        for (now, ttl) in updates {
            cache.insert(key, now, ttl);
            let bytes = cache.payload_bytes();
            match expected_bytes {
                None => {
                    prop_assert!(bytes > 0);
                    expected_bytes = Some(bytes);
                }
                Some(prev) => prop_assert_eq!(bytes, prev),
            }
        }
    }

    #[test]
    fn operation_sequence_matches_reference_model(
        ops in prop::collection::vec((0u8..16u8, any::<bool>(), 0u64..100u64, 0u64..50u64), 0..200),
    ) {
        let mut cache = NegativeResolutionCache::new();
        let mut model: HashMap<[u8; 32], u64> = HashMap::new();

        for (id, is_insert, now, ttl) in ops {
            let key = digest_for_id(id);
            if is_insert {
                cache.insert(key, now, ttl);
                if ttl == 0 {
                    model.remove(&key);
                } else {
                    model.insert(key, now.saturating_add(ttl));
                }
            } else {
                let actual = cache.contains(&key, now);
                let expected = match model.get(&key).copied() {
                    Some(exp) if now < exp => true,
                    Some(_) => {
                        model.remove(&key);
                        false
                    }
                    None => false,
                };
                prop_assert_eq!(actual, expected);
            }
            prop_assert!(cache.payload_bytes() <= MAX_NEGATIVE_CACHE_BYTES);
            if model.is_empty() {
                prop_assert_eq!(cache.payload_bytes(), 0);
            } else {
                prop_assert!(cache.payload_bytes() > 0);
            }
        }
    }
}
