//! Property-based integration tests for [`id_sync::negative_cache`] (#22006).
//!
//! Run 91 audit (`seed 78e4a285a3e520db`, `base_sha b9ce4729d8783cc1bb806329f7558b2f11be7751`).
//! Verifies byte-budget conservation, saturating expiry boundaries, `prune_expired`
//! equivalence and idempotence, re-insertion accounting, and `clear` reset invariants
//! through the public API of `NegativeResolutionCache`.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;

use id_sync::negative_cache::{MAX_NEGATIVE_CACHE_BYTES, NegativeResolutionCache};
use proptest::prelude::*;

fn digest_for(id: u8) -> [u8; 32] {
    let mut key = [0_u8; 32];
    key[0] = id;
    key[31] = id.wrapping_mul(37);
    key
}

#[derive(Debug, Clone)]
enum Op {
    Insert { id: u8, now: u64, ttl: u64 },
    Contains { id: u8, now: u64 },
    Prune { now: u64 },
    Clear,
}

fn op_strategy() -> impl Strategy<Value = Op> {
    prop_oneof![
        (0_u8..16, 0_u64..100, 0_u64..40).prop_map(|(id, now, ttl)| Op::Insert { id, now, ttl }),
        (0_u8..16, 0_u64..140).prop_map(|(id, now)| Op::Contains { id, now }),
        (0_u64..140).prop_map(|now| Op::Prune { now }),
        Just(Op::Clear),
    ]
}

fn assert_accounting_invariants(cache: &NegativeResolutionCache) {
    assert_eq!(cache.budget_bytes(), MAX_NEGATIVE_CACHE_BYTES);
    assert!(cache.payload_bytes() <= cache.budget_bytes());
    assert_eq!(
        cache
            .payload_bytes()
            .saturating_add(cache.remaining_budget_bytes()),
        cache.budget_bytes()
    );
    assert_eq!(cache.is_empty(), cache.entry_count() == 0);
    assert_eq!(cache.entry_count() == 0, cache.payload_bytes() == 0);
}

proptest! {
    #[test]
    fn prop_budget_and_accounting_conservation(
        ops in prop::collection::vec(op_strategy(), 0..120)
    ) {
        let mut cache = NegativeResolutionCache::new();
        assert_accounting_invariants(&cache);

        for op in ops {
            match op {
                Op::Insert { id, now, ttl } => cache.insert(digest_for(id), now, ttl),
                Op::Contains { id, now } => {
                    let _ = cache.contains(&digest_for(id), now);
                }
                Op::Prune { now } => {
                    let before = cache.entry_count();
                    let removed = cache.prune_expired(now);
                    prop_assert_eq!(before.saturating_sub(cache.entry_count()), removed);
                }
                Op::Clear => {
                    cache.clear();
                    prop_assert!(cache.is_empty());
                    prop_assert_eq!(cache.remaining_budget_bytes(), MAX_NEGATIVE_CACHE_BYTES);
                }
            }
            assert_accounting_invariants(&cache);
        }
    }

    #[test]
    fn prop_expiry_boundary_and_saturating_ttl(
        id in any::<u8>(),
        now in any::<u64>(),
        ttl in 1_u64..=10_000,
    ) {
        let mut cache = NegativeResolutionCache::new();
        let key = digest_for(id);
        let expires_at = now.saturating_add(ttl);

        cache.insert(key, now, ttl);
        prop_assert_eq!(cache.entry_count(), 1);

        if now < expires_at {
            prop_assert!(cache.contains(&key, now));
            prop_assert!(cache.contains(&key, expires_at - 1));
            prop_assert_eq!(cache.entry_count(), 1);
        }

        // At or beyond expires_at, the entry must be treated as expired and evicted.
        prop_assert!(!cache.contains(&key, expires_at));
        prop_assert!(cache.is_empty());
        prop_assert_eq!(cache.payload_bytes(), 0);
    }

    #[test]
    fn prop_prune_expired_matches_reference_model(
        ops in prop::collection::vec(op_strategy(), 0..100)
    ) {
        let mut cache = NegativeResolutionCache::default();
        let mut model: BTreeMap<[u8; 32], u64> = BTreeMap::new();

        for op in ops {
            match op {
                Op::Insert { id, now, ttl } => {
                    let key = digest_for(id);
                    cache.insert(key, now, ttl);
                    if ttl == 0 {
                        model.remove(&key);
                    } else {
                        model.insert(key, now.saturating_add(ttl));
                    }
                }
                Op::Contains { id, now } => {
                    let key = digest_for(id);
                    let got = cache.contains(&key, now);
                    let expected = match model.get(&key).copied() {
                        Some(exp) if now < exp => true,
                        Some(_) => {
                            model.remove(&key);
                            false
                        }
                        None => false,
                    };
                    prop_assert_eq!(got, expected);
                }
                Op::Prune { now } => {
                    let removed = cache.prune_expired(now);
                    let before = model.len();
                    model.retain(|_, exp| now < *exp);
                    prop_assert_eq!(removed, before.saturating_sub(model.len()));
                }
                Op::Clear => {
                    cache.clear();
                    model.clear();
                }
            }
            prop_assert_eq!(cache.entry_count(), model.len());
            assert_accounting_invariants(&cache);
        }
    }

    #[test]
    fn prop_prune_expired_is_idempotent_at_same_timestamp(
        entries in prop::collection::vec((0_u8..32, 0_u64..100, 1_u64..50), 0..40),
        prune_at in 0_u64..160,
    ) {
        let mut cache = NegativeResolutionCache::new();
        for (id, now, ttl) in entries {
            cache.insert(digest_for(id), now, ttl);
        }

        let _ = cache.prune_expired(prune_at);
        let after_first = cache.entry_count();
        let bytes_first = cache.payload_bytes();

        prop_assert_eq!(cache.prune_expired(prune_at), 0);
        prop_assert_eq!(cache.entry_count(), after_first);
        prop_assert_eq!(cache.payload_bytes(), bytes_first);
    }

    #[test]
    fn prop_reinsert_updates_expiry_without_duplicating_accounting(
        id in any::<u8>(),
        updates in prop::collection::vec((0_u64..1_000, 0_u64..500), 1..25),
    ) {
        let mut cache = NegativeResolutionCache::new();
        let key = digest_for(id);
        let mut expected_expiry: Option<u64> = None;

        for (now, ttl) in updates {
            cache.insert(key, now, ttl);
            if ttl == 0 {
                expected_expiry = None;
                prop_assert!(cache.is_empty());
            } else {
                expected_expiry = Some(now.saturating_add(ttl));
                prop_assert_eq!(cache.entry_count(), 1);
            }
            assert_accounting_invariants(&cache);
        }

        if let Some(exp) = expected_expiry {
            if exp > 0 {
                prop_assert!(cache.contains(&key, exp - 1));
            }
            prop_assert!(!cache.contains(&key, exp));
        } else {
            prop_assert!(!cache.contains(&key, 0));
        }
    }

    #[test]
    fn prop_clear_resets_all_metrics_and_allows_reuse(
        batch1 in prop::collection::vec((0_u8..20, 0_u64..50, 1_u64..50), 1..30),
        batch2 in prop::collection::vec((0_u8..20, 100_u64..150, 1_u64..50), 1..20),
    ) {
        let mut cache = NegativeResolutionCache::new();
        for (id, now, ttl) in batch1 {
            cache.insert(digest_for(id), now, ttl);
        }
        cache.clear();
        prop_assert!(cache.is_empty());
        prop_assert_eq!(cache.entry_count(), 0);
        prop_assert_eq!(cache.payload_bytes(), 0);
        prop_assert_eq!(cache.remaining_budget_bytes(), MAX_NEGATIVE_CACHE_BYTES);

        let mut fresh = NegativeResolutionCache::new();
        for (id, now, ttl) in &batch2 {
            cache.insert(digest_for(*id), *now, *ttl);
            fresh.insert(digest_for(*id), *now, *ttl);
        }
        prop_assert_eq!(cache.entry_count(), fresh.entry_count());
        prop_assert_eq!(cache.payload_bytes(), fresh.payload_bytes());
        for id in 0_u8..20 {
            let key = digest_for(id);
            prop_assert_eq!(cache.contains(&key, 120), fresh.contains(&key, 120));
        }
    }
}
