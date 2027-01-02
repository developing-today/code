#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Property-based tests for `id_sync::negative_cache`.
//!
//! Verifies zero-TTL non-retention and eviction, expiry boundary and
//! saturating-addition overflow safety, idempotent re-insertion accounting,
//! and bounded `payload_bytes()` growth across distinct keys.

use std::collections::HashSet;

use id_sync::negative_cache::{MAX_NEGATIVE_CACHE_BYTES, NegativeResolutionCache};
use proptest::prelude::*;

proptest! {
    #[test]
    fn zero_ttl_never_retains_and_evicts_existing_entry(
        key in any::<[u8; 32]>(),
        now in 0_u64..=1_000_000_000,
        initial_ttl in 1_u64..=10_000,
    ) {
        let mut cache = NegativeResolutionCache::new();
        prop_assert_eq!(cache.payload_bytes(), 0);

        // Inserting with ttl == 0 on an empty cache retains nothing.
        cache.insert(key, now, 0);
        prop_assert!(!cache.contains(&key, now));
        prop_assert_eq!(cache.payload_bytes(), 0);

        // Inserting with positive TTL then overwriting with ttl == 0 removes the entry.
        cache.insert(key, now, initial_ttl);
        prop_assert!(cache.contains(&key, now));
        prop_assert!(cache.payload_bytes() > 0);

        cache.insert(key, now, 0);
        prop_assert!(!cache.contains(&key, now));
        prop_assert_eq!(cache.payload_bytes(), 0);
    }

    #[test]
    fn expiry_boundary_and_saturating_overflow_safety(
        key in any::<[u8; 32]>(),
        now in 0_u64..=u64::MAX - 1,
        ttl in 1_u64..=100_000,
    ) {
        let mut cache = NegativeResolutionCache::new();
        cache.insert(key, now, ttl);
        let expires_at = now.saturating_add(ttl);

        // Strictly before expiry: live.
        if now < expires_at {
            prop_assert!(cache.contains(&key, now));
            prop_assert!(cache.contains(&key, expires_at - 1));
            prop_assert!(cache.payload_bytes() > 0);
        }

        // At or after expiry: evicted and returns false.
        prop_assert!(!cache.contains(&key, expires_at));
        prop_assert_eq!(cache.payload_bytes(), 0);
        prop_assert!(!cache.contains(&key, expires_at.saturating_add(1)));
    }

    #[test]
    fn reinsert_is_idempotent_on_payload_bytes_and_updates_expiry(
        key in any::<[u8; 32]>(),
        now in 0_u64..=1_000_000,
        ttl1 in 1_u64..=500,
        ttl2 in 501_u64..=5_000,
    ) {
        let mut cache = NegativeResolutionCache::new();
        cache.insert(key, now, ttl1);
        let bytes_after_first = cache.payload_bytes();
        prop_assert!(bytes_after_first > 0);

        cache.insert(key, now, ttl2);
        prop_assert_eq!(cache.payload_bytes(), bytes_after_first);

        // Still live after ttl1 because expiry was extended to now + ttl2.
        prop_assert!(cache.contains(&key, now + ttl1));
        prop_assert!(!cache.contains(&key, now + ttl2));
        prop_assert_eq!(cache.payload_bytes(), 0);
    }

    #[test]
    fn distinct_keys_accounted_monotonically_within_budget(
        keys in prop::collection::vec(any::<[u8; 32]>(), 1..=64),
        absent in any::<[u8; 32]>(),
        now in 0_u64..=1_000_000,
        ttl in 10_u64..=10_000,
    ) {
        let mut cache = NegativeResolutionCache::new();
        let mut unique = HashSet::new();
        let mut per_entry: Option<usize> = None;

        for key in &keys {
            cache.insert(*key, now, ttl);
            unique.insert(*key);
            if per_entry.is_none() {
                per_entry = Some(cache.payload_bytes());
            }
            let unit = per_entry.unwrap();
            prop_assert!(unit > 0);
            prop_assert_eq!(cache.payload_bytes(), unique.len() * unit);
            prop_assert!(cache.payload_bytes() <= MAX_NEGATIVE_CACHE_BYTES);
        }

        for key in &unique {
            prop_assert!(cache.contains(key, now + ttl - 1));
        }
        if !unique.contains(&absent) {
            prop_assert!(!cache.contains(&absent, now));
        }

        // Querying all unique keys at expiry drains the cache completely.
        for key in &unique {
            prop_assert!(!cache.contains(key, now + ttl));
        }
        prop_assert_eq!(cache.payload_bytes(), 0);
    }
}

// ---- Divergent union (r47): `id-sync-audit-20261223-042034-negative-cache-proptest-v1` ----
// Main's version above is retained verbatim; the patch-only tests below
// are union-merged from the Drive patch post-image (divergent-r47-under80.json
// merge-candidate). Reference-model differential test plus constants/TTL boundaries added; helper renamed div_*.

use std::collections::HashMap;

fn div_digest_for_id(id: u8) -> [u8; 32] {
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
        // expires_at = now.saturating_add(ttl) caps at u64::MAX (never wraps
        // to a small value), so u64::MAX - 1 is live iff it is before
        // expires_at, and u64::MAX is always expired (negative_cache.rs
        // insert/contains: live iff now < expires_at).
        let expires_at = now.saturating_add(ttl);
        prop_assert_eq!(cache.contains(&key, u64::MAX - 1), u64::MAX - 1 < expires_at);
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
            let key = div_digest_for_id(id);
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
