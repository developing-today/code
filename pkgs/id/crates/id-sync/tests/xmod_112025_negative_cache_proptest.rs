//! Property-based audit tests for `id_sync::negative_cache` (#22006).
//!
//! Verifies reference-model equivalence of `NegativeResolutionCache` across
//! arbitrary traces of `insert`, `contains`, `prune_expired`, and `clear`,
//! zero-TTL removal, TTL overwrite (shortening and extending) without entry
//! duplication, exact half-open `[now, now + ttl)` expiry boundaries,
//! `u64::MAX` saturation, non-resurrection after expiry under backward clock
//! skew, and linear byte-budget accounting against `MAX_NEGATIVE_CACHE_BYTES`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeMap;

use id_sync::negative_cache::{MAX_NEGATIVE_CACHE_BYTES, NegativeResolutionCache};
use proptest::prelude::*;

#[derive(Debug, Clone)]
enum CacheOp {
    Insert { key_id: u8, now: u64, ttl: u64 },
    Contains { key_id: u8, now: u64 },
    Prune { now: u64 },
    Clear,
}

fn key_from_id(id: u8) -> [u8; 32] {
    [id; 32]
}

fn arb_op() -> impl Strategy<Value = CacheOp> {
    prop_oneof![
        4 => (0_u8..16_u8, 0_u64..=500_u64, 0_u64..=120_u64)
            .prop_map(|(key_id, now, ttl)| CacheOp::Insert { key_id, now, ttl }),
        4 => (0_u8..16_u8, 0_u64..=650_u64)
            .prop_map(|(key_id, now)| CacheOp::Contains { key_id, now }),
        2 => (0_u64..=650_u64).prop_map(|now| CacheOp::Prune { now }),
        1 => Just(CacheOp::Clear),
    ]
}

fn assert_budget_invariants(
    cache: &NegativeResolutionCache,
    expected_entries: usize,
) -> Result<(), TestCaseError> {
    prop_assert_eq!(cache.budget_bytes(), MAX_NEGATIVE_CACHE_BYTES);
    prop_assert_eq!(cache.entry_count(), expected_entries);
    prop_assert_eq!(cache.is_empty(), expected_entries == 0);
    prop_assert!(cache.payload_bytes() <= cache.budget_bytes());
    prop_assert_eq!(
        cache.remaining_budget_bytes(),
        cache.budget_bytes() - cache.payload_bytes()
    );
    if expected_entries == 0 {
        prop_assert_eq!(cache.payload_bytes(), 0);
    } else {
        prop_assert!(cache.payload_bytes() > 0);
        prop_assert_eq!(cache.payload_bytes() % expected_entries, 0);
    }
    Ok(())
}

proptest! {
    /// Over arbitrary sequences of `insert`, `contains`, `prune_expired`, and
    /// `clear`, `NegativeResolutionCache` matches an exact `BTreeMap` reference
    /// model of `(key -> expires_at)` and maintains strict budget accounting.
    #[test]
    fn trace_matches_reference_model_and_budget_invariants(
        ops in prop::collection::vec(arb_op(), 1..=80),
    ) {
        let mut cache = NegativeResolutionCache::new();
        let mut model: BTreeMap<[u8; 32], u64> = BTreeMap::new();

        for op in ops {
            match op {
                CacheOp::Insert { key_id, now, ttl } => {
                    let key = key_from_id(key_id);
                    cache.insert(key, now, ttl);
                    if ttl == 0 {
                        model.remove(&key);
                    } else {
                        model.insert(key, now.saturating_add(ttl));
                    }
                }
                CacheOp::Contains { key_id, now } => {
                    let key = key_from_id(key_id);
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
                CacheOp::Prune { now } => {
                    let before = model.len();
                    model.retain(|_, exp| now < *exp);
                    let expected_removed = before - model.len();
                    let actual_removed = cache.prune_expired(now);
                    prop_assert_eq!(actual_removed, expected_removed);
                    // Immediate second prune at same timestamp is idempotent
                    prop_assert_eq!(cache.prune_expired(now), 0);
                }
                CacheOp::Clear => {
                    cache.clear();
                    model.clear();
                }
            }
            assert_budget_invariants(&cache, model.len())?;
        }
    }

    /// Exact half-open expiry boundary `[now, now + ttl)`: live at
    /// `expires_at - 1`, expired and eagerly evicted at `expires_at`, and
    /// never resurrected if `now` subsequently moves backward.
    #[test]
    fn exact_expiry_boundary_and_no_resurrection_under_clock_skew(
        key in any::<[u8; 32]>(),
        now in 0_u64..=(u64::MAX / 2),
        ttl in 1_u64..=(u64::MAX / 4),
    ) {
        let mut cache = NegativeResolutionCache::default();
        let expires_at = now.saturating_add(ttl);
        cache.insert(key, now, ttl);

        // Live at insert time and at expires_at - 1
        prop_assert!(cache.contains(&key, now));
        prop_assert!(cache.contains(&key, expires_at - 1));
        prop_assert_eq!(cache.entry_count(), 1);

        // Expired at exact expires_at and eagerly evicted
        prop_assert!(!cache.contains(&key, expires_at));
        prop_assert!(cache.is_empty());

        // Moving clock backward does not resurrect the evicted entry
        prop_assert!(!cache.contains(&key, now));
        prop_assert!(!cache.contains(&key, expires_at - 1));
    }

    /// Overwriting an existing key replaces its expiry (both shortening and
    /// extending) without changing `entry_count()`, and inserting with `ttl == 0`
    /// deletes the existing entry.
    #[test]
    fn overwrite_updates_ttl_without_duplication_and_zero_ttl_removes(
        key in any::<[u8; 32]>(),
        t1 in 0_u64..=10_000_u64,
        ttl1 in 1_u64..=5_000_u64,
        t2 in 0_u64..=10_000_u64,
        ttl2 in 1_u64..=5_000_u64,
    ) {
        let mut cache = NegativeResolutionCache::new();
        cache.insert(key, t1, ttl1);
        prop_assert_eq!(cache.entry_count(), 1);
        let bytes_one = cache.payload_bytes();

        // Overwrite with new (t2, ttl2)
        cache.insert(key, t2, ttl2);
        prop_assert_eq!(cache.entry_count(), 1);
        prop_assert_eq!(cache.payload_bytes(), bytes_one);

        let exp2 = t2.saturating_add(ttl2);
        prop_assert!(cache.contains(&key, exp2 - 1));

        // Zero TTL removes the live entry
        cache.insert(key, t2, 0);
        prop_assert!(cache.is_empty());
        prop_assert!(!cache.contains(&key, exp2 - 1));
    }

    /// `prune_expired(t)` removes exactly the subset of keys whose `expires_at <= t`
    /// while leaving all keys with `expires_at > t` queryable.
    #[test]
    fn prune_expired_partitions_live_and_expired_keys(
        specs in prop::collection::vec((0_u8..32_u8, 1_u64..=200_u64), 1..=24),
        prune_at in 0_u64..=220_u64,
    ) {
        let mut cache = NegativeResolutionCache::new();
        let mut expected: BTreeMap<[u8; 32], u64> = BTreeMap::new();
        for (id, ttl) in specs {
            let key = key_from_id(id);
            cache.insert(key, 0, ttl);
            expected.insert(key, ttl);
        }

        let before = expected.len();
        expected.retain(|_, exp| prune_at < *exp);
        let removed = cache.prune_expired(prune_at);
        prop_assert_eq!(removed, before - expected.len());
        prop_assert_eq!(cache.entry_count(), expected.len());

        for (&key, &exp) in &expected {
            prop_assert!(cache.contains(&key, prune_at));
            prop_assert!(prune_at < exp);
        }
    }
}

#[test]
fn u64_max_ttl_saturation_and_default_budget() {
    let mut cache = NegativeResolutionCache::default();
    assert_eq!(cache.budget_bytes(), MAX_NEGATIVE_CACHE_BYTES);
    assert_eq!(cache.remaining_budget_bytes(), MAX_NEGATIVE_CACHE_BYTES);
    assert!(cache.is_empty());

    let key = [0xAB; 32];
    cache.insert(key, 100, u64::MAX);
    assert_eq!(cache.entry_count(), 1);
    assert!(cache.contains(&key, u64::MAX - 1));
    assert_eq!(cache.prune_expired(u64::MAX - 1), 0);
    assert!(!cache.contains(&key, u64::MAX));
    assert!(cache.is_empty());
}
