#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeMap;

use id_sync::negative_cache::{MAX_NEGATIVE_CACHE_BYTES, NegativeResolutionCache};
use proptest::prelude::*;

fn digest_key(tag: u8) -> [u8; 32] {
    let mut key = [0_u8; 32];
    key[0] = tag;
    key[31] = tag.wrapping_mul(31).wrapping_add(7);
    key
}

#[derive(Clone, Debug)]
enum CacheOp {
    Insert { key_tag: u8, now: u64, ttl: u64 },
    Contains { key_tag: u8, now: u64 },
    Prune { now: u64 },
    Clear,
}

fn cache_op_strategy() -> impl Strategy<Value = CacheOp> {
    prop_oneof![
        (0_u8..24, 0_u64..100, 0_u64..50).prop_map(|(key_tag, now, ttl)| CacheOp::Insert {
            key_tag,
            now,
            ttl,
        }),
        (0_u8..24, 0_u64..100).prop_map(|(key_tag, now)| CacheOp::Contains { key_tag, now }),
        (0_u64..100).prop_map(|now| CacheOp::Prune { now }),
        Just(CacheOp::Clear),
    ]
}

proptest! {
    /// Model check across `insert`, `contains`, `prune_expired`, and `clear`
    /// under the default 16 MiB budget (well below eviction capacity), verifying
    /// exact parity with a reference `BTreeMap` and strict accounting invariants.
    #[test]
    fn prop_negative_cache_matches_reference_model(
        ops in prop::collection::vec(cache_op_strategy(), 1..200)
    ) {
        let mut cache = NegativeResolutionCache::new();
        let mut model: BTreeMap<[u8; 32], u64> = BTreeMap::new();

        prop_assert!(cache.is_empty());
        prop_assert_eq!(cache.budget_bytes(), MAX_NEGATIVE_CACHE_BYTES);
        prop_assert_eq!(cache.remaining_budget_bytes(), MAX_NEGATIVE_CACHE_BYTES);

        for op in ops {
            match op {
                CacheOp::Insert { key_tag, now, ttl } => {
                    let key = digest_key(key_tag);
                    cache.insert(key, now, ttl);
                    if ttl == 0 {
                        model.remove(&key);
                    } else {
                        model.insert(key, now.saturating_add(ttl));
                    }
                }
                CacheOp::Contains { key_tag, now } => {
                    let key = digest_key(key_tag);
                    let expected = match model.get(&key).copied() {
                        Some(expires_at) if now < expires_at => true,
                        Some(_) => {
                            model.remove(&key);
                            false
                        }
                        None => false,
                    };
                    prop_assert_eq!(cache.contains(&key, now), expected);
                }
                CacheOp::Prune { now } => {
                    let before = model.len();
                    model.retain(|_, expires_at| now < *expires_at);
                    let expected_removed = before - model.len();
                    prop_assert_eq!(cache.prune_expired(now), expected_removed);
                }
                CacheOp::Clear => {
                    cache.clear();
                    model.clear();
                }
            }

            prop_assert_eq!(cache.entry_count(), model.len());
            prop_assert_eq!(cache.is_empty(), model.is_empty());
            prop_assert_eq!(cache.budget_bytes(), MAX_NEGATIVE_CACHE_BYTES);
            prop_assert!(cache.payload_bytes() <= cache.budget_bytes());
            prop_assert_eq!(
                cache.payload_bytes().saturating_add(cache.remaining_budget_bytes()),
                cache.budget_bytes()
            );
            if model.is_empty() {
                prop_assert_eq!(cache.payload_bytes(), 0);
            } else {
                prop_assert!(cache.payload_bytes() > 0);
                prop_assert_eq!(cache.payload_bytes() % model.len(), 0);
            }
        }
    }

    /// Half-open expiry boundary `[now, now.saturating_add(ttl))` and saturation
    /// near `u64::MAX` must never wrap around or retain zero-TTL misses.
    #[test]
    fn prop_half_open_expiry_and_u64_max_saturation(
        key in any::<[u8; 32]>(),
        now in (u64::MAX - 32)..=u64::MAX,
        ttl in 1_u64..64,
    ) {
        let mut cache = NegativeResolutionCache::default();
        cache.insert(key, now, ttl);
        let expires_at = now.saturating_add(ttl);

        if now < expires_at {
            prop_assert!(cache.contains(&key, now));
            prop_assert!(cache.contains(&key, expires_at - 1));
        }
        prop_assert!(!cache.contains(&key, expires_at));
        prop_assert!(cache.is_empty());
        prop_assert_eq!(cache.payload_bytes(), 0);
    }

    /// Re-inserting an existing key with `ttl == 0` immediately evicts it and
    /// restores full byte headroom.
    #[test]
    fn prop_zero_ttl_insert_evicts_existing_entry(
        key in any::<[u8; 32]>(),
        now in 0_u64..1_000_000,
        ttl in 1_u64..10_000,
    ) {
        let mut cache = NegativeResolutionCache::new();
        cache.insert(key, now, ttl);
        prop_assert_eq!(cache.entry_count(), 1);
        let used = cache.payload_bytes();
        prop_assert!(used > 0);

        cache.insert(key, now, 0);
        prop_assert!(cache.is_empty());
        prop_assert_eq!(cache.entry_count(), 0);
        prop_assert_eq!(cache.payload_bytes(), 0);
        prop_assert_eq!(cache.remaining_budget_bytes(), MAX_NEGATIVE_CACHE_BYTES);
        prop_assert!(!cache.contains(&key, now));
    }

    /// Calling `prune_expired` twice at the same timestamp is idempotent.
    #[test]
    fn prop_prune_expired_is_idempotent(
        entries in prop::collection::vec((0_u8..32, 0_u64..500, 1_u64..100), 0..40),
        prune_now in 0_u64..650,
    ) {
        let mut cache = NegativeResolutionCache::new();
        for (tag, now, ttl) in entries {
            cache.insert(digest_key(tag), now, ttl);
        }

        let _first_removed = cache.prune_expired(prune_now);
        let count_after_first = cache.entry_count();
        let bytes_after_first = cache.payload_bytes();

        prop_assert_eq!(cache.prune_expired(prune_now), 0);
        prop_assert_eq!(cache.entry_count(), count_after_first);
        prop_assert_eq!(cache.payload_bytes(), bytes_after_first);
    }
}
