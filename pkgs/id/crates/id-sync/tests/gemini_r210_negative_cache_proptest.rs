//! Property-based tests for `id_sync::negative_cache` (Refs #22006).
//!
//! Covers public API invariants of `NegativeResolutionCache`: default/new
//! budget accounting, zero-TTL removal semantics, strict `< expires_at` expiry
//! boundaries with saturating TTL addition, `prune_expired` exact removal
//! counts, `clear` reset invariants, and budget conservation across arbitrary
//! insert/contains/prune/clear operation streams.

use id_sync::negative_cache::{MAX_NEGATIVE_CACHE_BYTES, NegativeResolutionCache};
use proptest::prelude::*;

fn make_key(tag: u8) -> [u8; 32] {
    let mut k = [0u8; 32];
    k[0] = tag;
    k[31] = tag.wrapping_mul(31);
    k
}

proptest! {
    #[test]
    fn new_and_default_start_empty_with_full_16mib_budget(
        probe in any::<[u8; 32]>(),
        now in any::<u64>(),
    ) {
        let mut c1 = NegativeResolutionCache::new();
        let mut c2 = NegativeResolutionCache::default();

        for cache in [&mut c1, &mut c2] {
            prop_assert!(cache.is_empty());
            prop_assert_eq!(cache.entry_count(), 0);
            prop_assert_eq!(cache.payload_bytes(), 0);
            prop_assert_eq!(cache.budget_bytes(), MAX_NEGATIVE_CACHE_BYTES);
            prop_assert_eq!(cache.remaining_budget_bytes(), MAX_NEGATIVE_CACHE_BYTES);
            prop_assert!(!cache.contains(&probe, now));
            prop_assert_eq!(cache.prune_expired(now), 0);
        }
    }

    #[test]
    fn strict_expiry_boundary_and_saturating_ttl_semantics(
        key in any::<[u8; 32]>(),
        now in 0u64..1_000_000,
        ttl in 1u64..100_000,
    ) {
        let mut cache = NegativeResolutionCache::new();
        cache.insert(key, now, ttl);

        prop_assert!(!cache.is_empty());
        prop_assert_eq!(cache.entry_count(), 1);
        prop_assert!(cache.payload_bytes() > 0);
        prop_assert_eq!(
            cache.payload_bytes() + cache.remaining_budget_bytes(),
            cache.budget_bytes()
        );

        let expires_at = now.saturating_add(ttl);
        prop_assert!(cache.contains(&key, now));
        prop_assert!(cache.contains(&key, expires_at - 1));
        prop_assert!(!cache.contains(&key, expires_at));
        prop_assert!(cache.is_empty());
        prop_assert_eq!(cache.entry_count(), 0);
        prop_assert_eq!(cache.payload_bytes(), 0);
    }

    #[test]
    fn saturating_ttl_near_u64_max_never_wraps_to_expired(
        key in any::<[u8; 32]>(),
        offset in 0u64..1_000,
        ttl in 1u64..10_000,
    ) {
        let now = u64::MAX.saturating_sub(offset);
        let mut cache = NegativeResolutionCache::new();
        cache.insert(key, now, ttl);

        // Production computes `expires_at = now.saturating_add(ttl)`
        // (negative_cache.rs insert) and `contains` is live iff
        // `now < expires_at`. Saturation to u64::MAX only happens when
        // ttl > offset; a short ttl near u64::MAX still expires at
        // now + ttl, well before u64::MAX - 1. Either way the expiry
        // never wraps below `now`.
        let expires_at = now.saturating_add(ttl);
        prop_assert!(expires_at >= now);
        if now < expires_at {
            prop_assert!(cache.contains(&key, now));
            prop_assert!(cache.contains(&key, expires_at - 1));
        }
        prop_assert!(!cache.contains(&key, expires_at));
    }

    #[test]
    fn zero_ttl_insert_evicts_existing_key_and_retains_nothing(
        key in any::<[u8; 32]>(),
        now in 0u64..100_000,
        ttl in 1u64..10_000,
    ) {
        let mut cache = NegativeResolutionCache::new();
        cache.insert(key, now, ttl);
        prop_assert_eq!(cache.entry_count(), 1);

        cache.insert(key, now, 0);
        prop_assert!(cache.is_empty());
        prop_assert_eq!(cache.entry_count(), 0);
        prop_assert!(!cache.contains(&key, now));
    }

    #[test]
    fn prune_expired_removes_exact_expired_subset_and_clear_resets_all(
        items in proptest::collection::vec((0u8..32, 0u64..100, 1u64..100), 1..=32),
        prune_at in 0u64..250,
    ) {
        let mut cache = NegativeResolutionCache::new();
        let mut model = std::collections::HashMap::<[u8; 32], u64>::new();

        for (tag, now, ttl) in items {
            let k = make_key(tag);
            cache.insert(k, now, ttl);
            model.insert(k, now.saturating_add(ttl));
        }

        let expected_before = model.len();
        prop_assert_eq!(cache.entry_count(), expected_before);

        let expected_expired = model.values().filter(|&&exp| prune_at >= exp).count();
        let removed = cache.prune_expired(prune_at);
        prop_assert_eq!(removed, expected_expired);
        prop_assert_eq!(cache.entry_count(), expected_before - expected_expired);

        // Second prune at same timestamp removes 0 entries.
        prop_assert_eq!(cache.prune_expired(prune_at), 0);

        for (k, exp) in &model {
            prop_assert_eq!(cache.contains(k, prune_at), prune_at < *exp);
        }

        cache.clear();
        prop_assert!(cache.is_empty());
        prop_assert_eq!(cache.entry_count(), 0);
        prop_assert_eq!(cache.payload_bytes(), 0);
        prop_assert_eq!(cache.remaining_budget_bytes(), cache.budget_bytes());
    }

    #[test]
    fn arbitrary_operation_stream_preserves_budget_and_model_consistency(
        ops in proptest::collection::vec((0u8..4, 0u8..16, 0u64..60, 0u64..30), 0..=120),
    ) {
        let mut cache = NegativeResolutionCache::new();
        let mut model = std::collections::HashMap::<[u8; 32], u64>::new();

        for (op_kind, tag, now, ttl) in ops {
            let k = make_key(tag);
            match op_kind {
                0 => {
                    cache.insert(k, now, ttl);
                    if ttl == 0 {
                        model.remove(&k);
                    } else {
                        model.insert(k, now.saturating_add(ttl));
                    }
                }
                1 => {
                    let expected = match model.get(&k).copied() {
                        Some(exp) if now < exp => true,
                        Some(_) => {
                            model.remove(&k);
                            false
                        }
                        None => false,
                    };
                    prop_assert_eq!(cache.contains(&k, now), expected);
                }
                2 => {
                    let before = model.len();
                    model.retain(|_, exp| now < *exp);
                    let expected_removed = before - model.len();
                    prop_assert_eq!(cache.prune_expired(now), expected_removed);
                }
                _ => {
                    cache.clear();
                    model.clear();
                }
            }

            prop_assert_eq!(cache.entry_count(), model.len());
            prop_assert_eq!(cache.is_empty(), model.is_empty());
            prop_assert!(cache.payload_bytes() <= cache.budget_bytes());
            prop_assert_eq!(
                cache.payload_bytes() + cache.remaining_budget_bytes(),
                cache.budget_bytes()
            );
        }
    }
}
