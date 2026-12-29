//! Property-based audit tests for `id_sync::negative_cache` (Refs #22006).

use std::collections::HashMap;

use id_sync::negative_cache::{MAX_NEGATIVE_CACHE_BYTES, NegativeResolutionCache};
use proptest::prelude::*;

fn make_key(id: u64) -> [u8; 32] {
    let mut key = [0u8; 32];
    key[..8].copy_from_slice(&id.to_be_bytes());
    key
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(96))]

    #[test]
    fn prop_insert_and_strict_expiry_boundary(
        key_id in any::<u64>(),
        now in 0u64..(u64::MAX - 10_000),
        ttl in 1u64..10_000,
    ) {
        let mut cache = NegativeResolutionCache::new();
        let key = make_key(key_id);
        let expires_at = now.saturating_add(ttl);

        cache.insert(key, now, ttl);
        prop_assert_eq!(cache.entry_count(), 1);
        prop_assert!(!cache.is_empty());
        prop_assert!(cache.contains(&key, now));
        prop_assert!(cache.contains(&key, expires_at - 1));

        // Exact expiry timestamp is a miss and lazily evicts the entry.
        prop_assert!(!cache.contains(&key, expires_at));
        prop_assert_eq!(cache.entry_count(), 0);
        prop_assert!(cache.is_empty());
        prop_assert_eq!(cache.payload_bytes(), 0);
        prop_assert_eq!(cache.remaining_budget_bytes(), MAX_NEGATIVE_CACHE_BYTES);
    }

    #[test]
    fn prop_zero_ttl_never_retains_and_evicts_existing(
        key_id in any::<u64>(),
        now in 0u64..(u64::MAX - 1_000),
        ttl in 1u64..1_000,
    ) {
        let mut cache = NegativeResolutionCache::new();
        let key = make_key(key_id);

        cache.insert(key, now, 0);
        prop_assert!(cache.is_empty());
        prop_assert_eq!(cache.entry_count(), 0);
        prop_assert!(!cache.contains(&key, now));

        cache.insert(key, now, ttl);
        prop_assert_eq!(cache.entry_count(), 1);
        prop_assert!(cache.contains(&key, now));

        cache.insert(key, now, 0);
        prop_assert!(cache.is_empty());
        prop_assert_eq!(cache.entry_count(), 0);
        prop_assert_eq!(cache.payload_bytes(), 0);
        prop_assert!(!cache.contains(&key, now));
    }

    #[test]
    fn prop_budget_accounting_invariant_across_operations(
        ops in prop::collection::vec((0u8..4, 0u64..24, 0u64..500, 0u64..100), 1..60),
    ) {
        let mut cache = NegativeResolutionCache::new();
        let mut model: HashMap<[u8; 32], u64> = HashMap::new();

        for (op, key_id, now, ttl) in ops {
            let key = make_key(key_id);
            match op {
                0 => {
                    cache.insert(key, now, ttl);
                    if ttl == 0 {
                        model.remove(&key);
                    } else {
                        model.insert(key, now.saturating_add(ttl));
                    }
                }
                1 => {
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
                2 => {
                    let removed = cache.prune_expired(now);
                    let before = model.len();
                    model.retain(|_, exp| now < *exp);
                    prop_assert_eq!(removed, before.saturating_sub(model.len()));
                }
                _ => {
                    cache.clear();
                    model.clear();
                }
            }

            prop_assert_eq!(cache.budget_bytes(), MAX_NEGATIVE_CACHE_BYTES);
            prop_assert_eq!(cache.entry_count(), model.len());
            prop_assert_eq!(cache.is_empty(), model.is_empty());
            prop_assert!(cache.payload_bytes() <= cache.budget_bytes());
            prop_assert_eq!(
                cache.payload_bytes().saturating_add(cache.remaining_budget_bytes()),
                cache.budget_bytes()
            );
        }
    }

    #[test]
    fn prop_reinsert_updates_ttl_without_duplicating_count(
        key_id in any::<u64>(),
        now in 0u64..100_000,
        ttl_first in 1u64..5_000,
        ttl_second in 1u64..5_000,
    ) {
        let mut cache = NegativeResolutionCache::new();
        let key = make_key(key_id);

        cache.insert(key, now, ttl_first);
        let bytes_after_first = cache.payload_bytes();
        prop_assert_eq!(cache.entry_count(), 1);
        prop_assert!(bytes_after_first > 0);

        cache.insert(key, now, ttl_second);
        prop_assert_eq!(cache.entry_count(), 1);
        prop_assert_eq!(cache.payload_bytes(), bytes_after_first);

        let second_expiry = now.saturating_add(ttl_second);
        prop_assert!(cache.contains(&key, second_expiry - 1));
        prop_assert!(!cache.contains(&key, second_expiry));
        prop_assert!(cache.is_empty());
    }

    #[test]
    fn prop_prune_expired_matches_exact_count_and_preserves_live(
        expired_count in 0usize..20,
        live_count in 0usize..20,
        base_now in 0u64..10_000,
    ) {
        let mut cache = NegativeResolutionCache::new();
        let cutoff = base_now.saturating_add(100);

        for i in 0..expired_count {
            let Ok(id) = u64::try_from(i) else {
                return Err(TestCaseError::fail("id exceeds u64"));
            };
            cache.insert(make_key(id), base_now, 50);
        }
        for i in 0..live_count {
            let Ok(id) = u64::try_from(1_000usize.saturating_add(i)) else {
                return Err(TestCaseError::fail("id exceeds u64"));
            };
            cache.insert(make_key(id), base_now, 200);
        }

        let removed = cache.prune_expired(cutoff);
        prop_assert_eq!(removed, expired_count);
        prop_assert_eq!(cache.entry_count(), live_count);

        for i in 0..live_count {
            let Ok(id) = u64::try_from(1_000usize.saturating_add(i)) else {
                return Err(TestCaseError::fail("id exceeds u64"));
            };
            prop_assert!(cache.contains(&make_key(id), cutoff));
        }
    }

    #[test]
    fn prop_u64_max_timestamp_saturation_and_clear_idempotence(
        key_id in any::<u64>(),
        delta in 1u64..10_000,
        ttl in 1u64..100_000,
    ) {
        let mut cache = NegativeResolutionCache::new();
        let key = make_key(key_id);
        let now = u64::MAX - delta;

        cache.insert(key, now, ttl);
        prop_assert_eq!(cache.entry_count(), 1);
        prop_assert!(cache.contains(&key, now));

        cache.clear();
        prop_assert!(cache.is_empty());
        prop_assert_eq!(cache.payload_bytes(), 0);
        cache.clear();
        prop_assert!(cache.is_empty());
        prop_assert_eq!(cache.prune_expired(u64::MAX), 0);
    }
}

#[test]
fn boundary_default_matches_new_and_constants() {
    let via_new = NegativeResolutionCache::new();
    let via_default = NegativeResolutionCache::default();

    assert_eq!(via_new.budget_bytes(), MAX_NEGATIVE_CACHE_BYTES);
    assert_eq!(via_default.budget_bytes(), MAX_NEGATIVE_CACHE_BYTES);
    assert_eq!(via_new.remaining_budget_bytes(), MAX_NEGATIVE_CACHE_BYTES);
    assert_eq!(
        via_default.remaining_budget_bytes(),
        MAX_NEGATIVE_CACHE_BYTES
    );
    assert_eq!(via_new.payload_bytes(), 0);
    assert_eq!(via_default.payload_bytes(), 0);
    assert!(via_new.is_empty());
    assert!(via_default.is_empty());
}
