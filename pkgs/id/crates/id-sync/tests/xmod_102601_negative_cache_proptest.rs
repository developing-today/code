//! Property-based tests for `id_sync::negative_cache` public accounting,
//! expiry-boundary, pruning, and digest-isolation invariants (run 20261226-102601, Refs #22006).
//!
//! Exercises the public API of [`NegativeResolutionCache`] across arbitrary
//! operation sequences, covering:
//! - Conservation law: `payload_bytes() + remaining_budget_bytes() == budget_bytes()`
//! - Linear per-entry accounting consistency and `is_empty()` / `entry_count()` parity
//! - Zero-TTL insertion acting as deletion without retaining entries
//! - Strict expiry boundary (`now < expires_at`) and `u64::MAX` saturating-TTL edge case
//! - Reference-model equivalence and idempotence of `prune_expired(now)`
//! - Re-insert expiry overwrite without double-charging `payload_bytes()`
//! - Full state reset via `clear()` and clean subsequent reuse
//! - BLAKE3 normalized-request digest key isolation

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::HashMap;

use id_sync::negative_cache::{MAX_NEGATIVE_CACHE_BYTES, NegativeResolutionCache};
use proptest::prelude::*;

#[derive(Clone, Debug)]
enum Op {
    Insert { key_id: u8, now: u64, ttl: u64 },
    Contains { key_id: u8, now: u64 },
    Prune { now: u64 },
    Clear,
}

fn digest_for_id(id: u8) -> [u8; 32] {
    let mut key = [0_u8; 32];
    key[0] = id;
    key[31] = id.wrapping_mul(31);
    key
}

fn op_strategy() -> impl Strategy<Value = Op> {
    prop_oneof![
        (0_u8..16_u8, 0_u64..100_u64, 0_u64..40_u64).prop_map(|(key_id, now, ttl)| Op::Insert {
            key_id,
            now,
            ttl,
        }),
        (0_u8..16_u8, 0_u64..120_u64).prop_map(|(key_id, now)| Op::Contains { key_id, now }),
        (0_u64..120_u64).prop_map(|now| Op::Prune { now }),
        Just(Op::Clear),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn prop_budget_conservation_and_accounting_invariants(
        ops in prop::collection::vec(op_strategy(), 1..120),
    ) {
        let mut cache = NegativeResolutionCache::default();
        let mut per_entry_bytes: Option<usize> = None;

        for op in ops {
            match op {
                Op::Insert { key_id, now, ttl } => {
                    cache.insert(digest_for_id(key_id), now, ttl);
                }
                Op::Contains { key_id, now } => {
                    let _ = cache.contains(&digest_for_id(key_id), now);
                }
                Op::Prune { now } => {
                    let before = cache.entry_count();
                    let removed = cache.prune_expired(now);
                    prop_assert_eq!(cache.entry_count(), before.saturating_sub(removed));
                }
                Op::Clear => {
                    cache.clear();
                }
            }

            prop_assert_eq!(cache.budget_bytes(), MAX_NEGATIVE_CACHE_BYTES);
            prop_assert_eq!(cache.is_empty(), cache.entry_count() == 0);
            prop_assert!(cache.payload_bytes() <= cache.budget_bytes());
            prop_assert_eq!(
                cache.payload_bytes().saturating_add(cache.remaining_budget_bytes()),
                cache.budget_bytes()
            );

            if cache.entry_count() == 0 {
                prop_assert_eq!(cache.payload_bytes(), 0);
            } else {
                prop_assert_eq!(cache.payload_bytes() % cache.entry_count(), 0);
                let unit = cache.payload_bytes() / cache.entry_count();
                prop_assert!(unit > 0);
                if let Some(expected) = per_entry_bytes {
                    prop_assert_eq!(unit, expected);
                } else {
                    per_entry_bytes = Some(unit);
                }
            }
        }
    }

    #[test]
    fn prop_zero_ttl_insert_acts_as_delete_and_never_retains(
        key_id in any::<u8>(),
        now in 0_u64..10_000_u64,
        initial_ttl in 1_u64..5_000_u64,
        delete_now in 0_u64..10_000_u64,
    ) {
        let mut cache = NegativeResolutionCache::new();
        let key = digest_for_id(key_id);

        cache.insert(key, now, 0);
        prop_assert!(cache.is_empty());
        prop_assert!(!cache.contains(&key, now));

        cache.insert(key, now, initial_ttl);
        prop_assert_eq!(cache.entry_count(), 1);
        let bytes_when_live = cache.payload_bytes();
        prop_assert!(bytes_when_live > 0);

        cache.insert(key, delete_now, 0);
        prop_assert!(cache.is_empty());
        prop_assert_eq!(cache.entry_count(), 0);
        prop_assert_eq!(cache.payload_bytes(), 0);
        prop_assert_eq!(cache.remaining_budget_bytes(), MAX_NEGATIVE_CACHE_BYTES);
        prop_assert!(!cache.contains(&key, now));
        prop_assert!(!cache.contains(&key, delete_now));
    }

    #[test]
    fn prop_expiry_boundary_strict_inequality_and_u64_max_saturation(
        key_id in any::<u8>(),
        now in 0_u64..(u64::MAX - 10_000),
        ttl in 1_u64..10_000_u64,
    ) {
        let mut cache = NegativeResolutionCache::new();
        let key = digest_for_id(key_id);
        let expires_at = now.saturating_add(ttl);

        cache.insert(key, now, ttl);
        prop_assert!(cache.contains(&key, now));
        prop_assert!(cache.contains(&key, expires_at - 1));
        prop_assert_eq!(cache.entry_count(), 1);

        prop_assert!(!cache.contains(&key, expires_at));
        prop_assert_eq!(cache.entry_count(), 0);

        // Documented saturation boundary: inserting at `now = u64::MAX` saturates
        // `expires_at` to `u64::MAX`, so querying at `u64::MAX` hits `now >= expires_at`.
        cache.insert(key, u64::MAX, ttl);
        prop_assert_eq!(cache.entry_count(), 1);
        prop_assert!(!cache.contains(&key, u64::MAX));
        prop_assert_eq!(cache.entry_count(), 0);
    }

    #[test]
    fn prop_prune_expired_matches_reference_model_and_is_idempotent(
        entries in prop::collection::vec((0_u8..32_u8, 0_u64..500_u64, 0_u64..500_u64), 0..64),
        cutoff in 0_u64..1_100_u64,
    ) {
        let mut cache = NegativeResolutionCache::new();
        let mut expected: HashMap<[u8; 32], u64> = HashMap::new();

        for (id, now, ttl) in entries {
            let key = digest_for_id(id);
            cache.insert(key, now, ttl);
            if ttl == 0 {
                expected.remove(&key);
            } else {
                expected.insert(key, now.saturating_add(ttl));
            }
        }

        prop_assert_eq!(cache.entry_count(), expected.len());

        let expected_expired = expected
            .values()
            .filter(|&&expires_at| cutoff >= expires_at)
            .count();
        let removed_first = cache.prune_expired(cutoff);
        prop_assert_eq!(removed_first, expected_expired);
        prop_assert_eq!(cache.prune_expired(cutoff), 0);

        expected.retain(|_, &mut expires_at| cutoff < expires_at);
        prop_assert_eq!(cache.entry_count(), expected.len());

        for id in 0_u8..32_u8 {
            let key = digest_for_id(id);
            let should_exist = expected.contains_key(&key);
            prop_assert_eq!(cache.contains(&key, cutoff), should_exist);
        }
    }

    #[test]
    fn prop_reinsert_overwrites_expiry_without_duplicating_accounting(
        key_id in any::<u8>(),
        now1 in 0_u64..1_000_u64,
        ttl1 in 1_u64..1_000_u64,
        now2 in 0_u64..1_000_u64,
        ttl2 in 1_u64..1_000_u64,
    ) {
        let mut cache = NegativeResolutionCache::new();
        let key = digest_for_id(key_id);

        cache.insert(key, now1, ttl1);
        let bytes_after_first = cache.payload_bytes();
        prop_assert_eq!(cache.entry_count(), 1);

        cache.insert(key, now2, ttl2);
        prop_assert_eq!(cache.entry_count(), 1);
        prop_assert_eq!(cache.payload_bytes(), bytes_after_first);

        let effective_expiry = now2.saturating_add(ttl2);
        prop_assert!(cache.contains(&key, effective_expiry - 1));
        prop_assert!(!cache.contains(&key, effective_expiry));
        prop_assert!(cache.is_empty());
    }

    #[test]
    fn prop_clear_resets_all_metrics_and_allows_clean_reuse(
        ids in prop::collection::vec(0_u8..64_u8, 1..40),
        now in 0_u64..5_000_u64,
        ttl in 1_u64..5_000_u64,
    ) {
        let mut cache = NegativeResolutionCache::new();
        for &id in &ids {
            cache.insert(digest_for_id(id), now, ttl);
        }
        prop_assert!(!cache.is_empty());

        cache.clear();
        prop_assert!(cache.is_empty());
        prop_assert_eq!(cache.entry_count(), 0);
        prop_assert_eq!(cache.payload_bytes(), 0);
        prop_assert_eq!(cache.remaining_budget_bytes(), MAX_NEGATIVE_CACHE_BYTES);
        prop_assert_eq!(cache.prune_expired(u64::MAX), 0);

        for &id in &ids {
            prop_assert!(!cache.contains(&digest_for_id(id), now));
        }

        let reuse_key = digest_for_id(ids[0]);
        cache.insert(reuse_key, now, ttl);
        prop_assert_eq!(cache.entry_count(), 1);
        prop_assert!(cache.contains(&reuse_key, now));
    }

    #[test]
    fn prop_blake3_digest_key_isolation_prevents_collision_leakage(
        req_a in "[a-z0-9._:/-]{1,48}",
        req_b in "[a-z0-9._:/-]{1,48}",
        now in 0_u64..10_000_u64,
        ttl_a in 1_u64..500_u64,
        ttl_b in 501_u64..2_000_u64,
    ) {
        prop_assume!(req_a != req_b);
        let key_a: [u8; 32] = blake3::hash(req_a.as_bytes()).into();
        let key_b: [u8; 32] = blake3::hash(req_b.as_bytes()).into();

        let mut cache = NegativeResolutionCache::new();
        cache.insert(key_a, now, ttl_a);
        prop_assert!(cache.contains(&key_a, now));
        prop_assert!(!cache.contains(&key_b, now));

        cache.insert(key_b, now, ttl_b);
        prop_assert_eq!(cache.entry_count(), 2);

        // Expiring key_a via prune_expired must leave key_b intact.
        let pruned = cache.prune_expired(now.saturating_add(ttl_a));
        prop_assert_eq!(pruned, 1);
        prop_assert!(!cache.contains(&key_a, now.saturating_add(ttl_a)));
        prop_assert!(cache.contains(&key_b, now.saturating_add(ttl_a)));
    }
}
