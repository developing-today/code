//! Property-based tests for `id_sync::negative_cache`.
//!
//! Covers `NegativeResolutionCache` invariants: TTL-bounded retention and
//! lazy expiration on lookup, zero-TTL eviction, overwrite accounting
//! stability, reference-model equivalence and idempotence of `prune_expired`,
//! additive byte-budget accounting, `clear()` reset, and `u64::MAX`
//! saturation boundaries.

use std::collections::BTreeMap;

use id_sync::negative_cache::{MAX_NEGATIVE_CACHE_BYTES, NegativeResolutionCache};
use proptest::prelude::*;

fn make_key(tag: u8) -> [u8; 32] {
    let mut key = [0_u8; 32];
    key[0] = tag;
    key[31] = tag.wrapping_mul(31).wrapping_add(7);
    key
}

proptest! {
    #[test]
    fn insert_and_contains_respect_ttl_and_lazy_expiry(
        key in any::<[u8; 32]>(),
        now in 0_u64..=1_000_000,
        ttl_seconds in 1_u64..=100_000,
        elapsed in 0_u64..=200_000,
    ) {
        let mut cache = NegativeResolutionCache::new();
        cache.insert(key, now, ttl_seconds);

        prop_assert_eq!(cache.entry_count(), 1);
        prop_assert!(!cache.is_empty());
        prop_assert!(cache.payload_bytes() > 0);
        prop_assert_eq!(
            cache.payload_bytes().saturating_add(cache.remaining_budget_bytes()),
            cache.budget_bytes()
        );

        let query_now = now.saturating_add(elapsed);
        let expires_at = now.saturating_add(ttl_seconds);
        let expected_live = query_now < expires_at;

        prop_assert_eq!(cache.contains(&key, query_now), expected_live);
        if expected_live {
            prop_assert_eq!(cache.entry_count(), 1);
        } else {
            prop_assert_eq!(cache.entry_count(), 0);
            prop_assert!(cache.is_empty());
            prop_assert_eq!(cache.payload_bytes(), 0);
        }
    }

    #[test]
    fn zero_ttl_removes_existing_entry_and_never_retains(
        key in any::<[u8; 32]>(),
        now in 0_u64..=1_000_000,
        initial_ttl in 1_u64..=10_000,
    ) {
        let mut cache = NegativeResolutionCache::new();
        cache.insert(key, now, 0);
        prop_assert!(cache.is_empty());
        prop_assert_eq!(cache.entry_count(), 0);
        prop_assert!(!cache.contains(&key, now));

        cache.insert(key, now, initial_ttl);
        prop_assert_eq!(cache.entry_count(), 1);

        cache.insert(key, now, 0);
        prop_assert!(cache.is_empty());
        prop_assert_eq!(cache.entry_count(), 0);
        prop_assert_eq!(cache.payload_bytes(), 0);
        prop_assert!(!cache.contains(&key, now));
    }

    #[test]
    fn overwrite_updates_expiry_without_growing_entry_count_or_payload(
        key in any::<[u8; 32]>(),
        t1 in 0_u64..=500_000,
        ttl1 in 1_u64..=50_000,
        t2 in 0_u64..=500_000,
        ttl2 in 1_u64..=50_000,
        query_now in 0_u64..=600_000,
    ) {
        let mut cache = NegativeResolutionCache::new();
        cache.insert(key, t1, ttl1);
        let payload_after_first = cache.payload_bytes();

        cache.insert(key, t2, ttl2);
        prop_assert_eq!(cache.entry_count(), 1);
        prop_assert_eq!(cache.payload_bytes(), payload_after_first);

        let expected_live = query_now < t2.saturating_add(ttl2);
        prop_assert_eq!(cache.contains(&key, query_now), expected_live);
    }

    #[test]
    fn prune_expired_matches_reference_model_and_is_idempotent(
        ops in prop::collection::vec((0_u8..32, 0_u64..=10_000, 0_u64..=5_000), 1..=40),
        prune_now in 0_u64..=20_000,
    ) {
        let mut cache = NegativeResolutionCache::new();
        let mut model: BTreeMap<[u8; 32], u64> = BTreeMap::new();

        for (tag, now, ttl) in ops {
            let key = make_key(tag);
            cache.insert(key, now, ttl);
            if ttl == 0 {
                model.remove(&key);
            } else {
                model.insert(key, now.saturating_add(ttl));
            }
        }

        prop_assert_eq!(cache.entry_count(), model.len());

        let expected_removed = model
            .values()
            .filter(|&&expires_at| prune_now >= expires_at)
            .count();
        model.retain(|_, &mut expires_at| prune_now < expires_at);

        let removed = cache.prune_expired(prune_now);
        prop_assert_eq!(removed, expected_removed);
        prop_assert_eq!(cache.entry_count(), model.len());
        prop_assert_eq!(cache.is_empty(), model.is_empty());
        prop_assert_eq!(
            cache.payload_bytes().saturating_add(cache.remaining_budget_bytes()),
            cache.budget_bytes()
        );

        // Second prune at the same timestamp is a no-op.
        prop_assert_eq!(cache.prune_expired(prune_now), 0);

        for key in model.keys() {
            prop_assert!(cache.contains(key, prune_now));
        }
    }

    #[test]
    fn clear_resets_all_accounting_and_removes_all_keys(
        tags in prop::collection::btree_set(0_u8..64, 1..=24),
        now in 0_u64..=100_000,
        ttl in 1_u64..=10_000,
    ) {
        let mut cache = NegativeResolutionCache::new();
        for &tag in &tags {
            cache.insert(make_key(tag), now, ttl);
        }
        prop_assert_eq!(cache.entry_count(), tags.len());

        cache.clear();
        prop_assert!(cache.is_empty());
        prop_assert_eq!(cache.entry_count(), 0);
        prop_assert_eq!(cache.payload_bytes(), 0);
        prop_assert_eq!(cache.remaining_budget_bytes(), MAX_NEGATIVE_CACHE_BYTES);

        for &tag in &tags {
            prop_assert!(!cache.contains(&make_key(tag), now));
        }
    }

    #[test]
    fn distinct_keys_do_not_interfere_and_budget_accounting_is_additive(
        tags in prop::collection::btree_set(0_u8..64, 1..=32),
        now in 0_u64..=100_000,
        ttl in 10_u64..=10_000,
    ) {
        let mut cache = NegativeResolutionCache::new();
        let mut unit_bytes = 0_usize;

        for (idx, &tag) in tags.iter().enumerate() {
            cache.insert(make_key(tag), now, ttl);
            if idx == 0 {
                unit_bytes = cache.payload_bytes();
                prop_assert!(unit_bytes > 0);
            }
            prop_assert_eq!(cache.entry_count(), idx + 1);
            prop_assert_eq!(cache.payload_bytes(), (idx + 1).saturating_mul(unit_bytes));
            prop_assert_eq!(
                cache.remaining_budget_bytes(),
                cache.budget_bytes().saturating_sub(cache.payload_bytes())
            );
        }

        for &tag in &tags {
            prop_assert!(cache.contains(&make_key(tag), now));
        }
    }
}

#[test]
fn u64_max_expiry_saturation_and_default_invariants() {
    let mut cache = NegativeResolutionCache::default();
    assert_eq!(cache.budget_bytes(), MAX_NEGATIVE_CACHE_BYTES);
    assert!(cache.is_empty());
    assert_eq!(cache.entry_count(), 0);
    assert_eq!(cache.payload_bytes(), 0);
    assert_eq!(cache.remaining_budget_bytes(), MAX_NEGATIVE_CACHE_BYTES);
    assert!(!format!("{cache:?}").is_empty());

    let key = make_key(42);
    cache.insert(key, u64::MAX, 10);
    assert_eq!(cache.entry_count(), 1);
    assert!(cache.contains(&key, u64::MAX - 1));
    assert!(!cache.contains(&key, u64::MAX));
    assert!(cache.is_empty());
}
