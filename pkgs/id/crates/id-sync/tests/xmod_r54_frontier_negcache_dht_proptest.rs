#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Cross-module property-based tests for `graph_frontier`, `negative_cache`, and `dht`
//! (Run 54, Refs #4406).

use std::collections::BTreeSet;

use id_core::waiting::WaitingLimits;
use id_events::event_store::EventStore;
use id_store::store_traits::SharedEventStore;
use id_sync::dht::DhtPolicy;
use id_sync::graph_frontier::GraphFrontier;
use id_sync::negative_cache::{MAX_NEGATIVE_CACHE_BYTES, NegativeResolutionCache};
use id_sync::relay_gate::MembershipFrontier;
use proptest::prelude::*;
use tempfile::tempdir;

fn digest_key(seed: u64) -> [u8; 32] {
    let mut out = [0u8; 32];
    out[..8].copy_from_slice(&seed.to_be_bytes());
    out[24..].copy_from_slice(&seed.to_le_bytes());
    out
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn prop_dht_policy_from_worlds_and_server_invariants(
        worlds in prop::collection::vec("[a-z0-9_-]{1,16}", 0..16),
        query in "[a-z0-9_-]{1,16}",
        server_enabled in any::<bool>(),
    ) {
        let server = DhtPolicy::from_server(server_enabled);
        prop_assert_eq!(server.is_on(), server_enabled);
        prop_assert_eq!(server.is_off(), !server_enabled);
        prop_assert_eq!(server.is_server_wide(), server_enabled);
        prop_assert_eq!(server.opted_in_count(), 0);
        prop_assert!(!server.has_opted_in_world(&query));
        prop_assert_eq!(server.opted_in().count(), 0);

        let expected: BTreeSet<String> = worlds.iter().cloned().collect();
        let policy = DhtPolicy::from_worlds(worlds);

        prop_assert_eq!(policy.is_off(), expected.is_empty());
        prop_assert_eq!(policy.is_on(), !expected.is_empty());
        prop_assert!(!policy.is_server_wide());
        prop_assert_eq!(policy.opted_in_count(), expected.len());
        prop_assert_eq!(policy.has_opted_in_world(&query), expected.contains(&query));

        let listed: Vec<String> = policy.opted_in().map(str::to_owned).collect();
        let expected_vec: Vec<String> = expected.into_iter().collect();
        prop_assert_eq!(listed, expected_vec);
    }

    #[test]
    fn prop_negative_cache_ttl_expiry_zero_ttl_and_budget_bounds(
        keys in prop::collection::vec(0u64..32, 1..24),
        base_now in 0u64..100_000,
        ttl in 1u64..10_000,
        before_offset in 0u64..10_000,
        after_offset in 0u64..10_000,
    ) {
        let mut cache = NegativeResolutionCache::new();
        prop_assert_eq!(cache.payload_bytes(), 0);

        let unique: BTreeSet<u64> = keys.iter().copied().collect();
        for k in &keys {
            cache.insert(digest_key(*k), base_now, ttl);
        }

        prop_assert!(cache.payload_bytes() <= MAX_NEGATIVE_CACHE_BYTES);
        prop_assert!(cache.payload_bytes() > 0);

        // Strictly before expiry, every inserted key is a hit.
        let probe_before = base_now.saturating_add(before_offset % ttl);
        for k in &unique {
            prop_assert!(cache.contains(&digest_key(*k), probe_before));
        }

        // At or past expiry, every inserted key misses and is evicted.
        let probe_after = base_now.saturating_add(ttl).saturating_add(after_offset);
        for k in &unique {
            prop_assert!(!cache.contains(&digest_key(*k), probe_after));
        }
        prop_assert_eq!(cache.payload_bytes(), 0);

        // Zero-TTL insert never retains entries and removes any live entry.
        let first = digest_key(keys[0]);
        cache.insert(first, base_now, ttl);
        prop_assert!(cache.contains(&first, base_now));
        cache.insert(first, base_now, 0);
        prop_assert!(!cache.contains(&first, base_now));
        prop_assert_eq!(cache.payload_bytes(), 0);
    }

    #[test]
    fn prop_negative_cache_saturating_ttl_overflow_never_panics(
        key_seed in any::<u64>(),
        now in (u64::MAX - 10_000)..=u64::MAX,
        ttl in 1u64..=u64::MAX,
    ) {
        let mut cache = NegativeResolutionCache::default();
        let k = digest_key(key_seed);
        cache.insert(k, now, ttl);
        // Saturating expiry at u64::MAX: probing at u64::MAX is >= expires_at, so it expires cleanly.
        if now == u64::MAX {
            prop_assert!(!cache.contains(&k, u64::MAX));
        } else {
            prop_assert!(cache.contains(&k, now));
            prop_assert!(!cache.contains(&k, u64::MAX));
        }
        prop_assert_eq!(cache.payload_bytes(), 0);
    }

    #[test]
    fn prop_graph_frontier_fail_closed_on_malformed_and_unknown_ids(
        origin in ".*",
        group in ".*",
    ) {
        let dir = tempdir().expect("tempdir");
        let store = EventStore::open(dir.path(), WaitingLimits::default(), 0).expect("open store");
        let frontier = GraphFrontier::new(SharedEventStore::new(store));

        // Empty store must fail closed for every origin/group pair, valid hex or malformed.
        prop_assert!(!frontier.is_authorized(&origin, &group));
        prop_assert_eq!(frontier.roster_cache_entries(), 0);
        prop_assert_eq!(frontier.roster_cache_payload_bytes(), 0);

        // Non-64-char-hex group IDs must yield None for roster_len.
        let trimmed = group.trim();
        let looks_like_hash = trimmed.len() == 64 && trimmed.bytes().all(|b| b.is_ascii_hexdigit());
        if !looks_like_hash {
            prop_assert_eq!(frontier.roster_len(&group), None);
        }
    }
}
