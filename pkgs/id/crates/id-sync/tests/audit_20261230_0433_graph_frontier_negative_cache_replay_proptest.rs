//! Property-based integration tests for `graph_frontier`, `negative_cache`,
//! and `replay` in `id-sync`.
//!
//! Covers fail-closed `GraphFrontier` identifier parsing and empty-store
//! authorization, `NegativeResolutionCache` TTL/expiry/LRU/budget/prune/clear
//! invariants (including `u64::MAX` saturating expiry), and `replay` `Replica`
//! concurrency slot clamping, writer authorization, `Progress` saturating
//! accounting, and `check_id` canonical hex validation.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_core::waiting::WaitingLimits;
use id_events::event_store::EventStore;
use id_store::store_traits::SharedEventStore;
use id_sync::graph_frontier::GraphFrontier;
use id_sync::negative_cache::{MAX_NEGATIVE_CACHE_BYTES, NegativeResolutionCache};
use id_sync::relay_gate::MembershipFrontier as _;
use id_sync::replay::{DEFAULT_MAX_CONCURRENT_SLOTS, Progress, Replica, check_id};
use iroh::EndpointId;
use proptest::prelude::*;
use std::fmt::Write as _;
use tempfile::tempdir;

fn hex_encode(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        let _ = write!(&mut out, "{byte:02x}");
    }
    out
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn graph_frontier_fails_closed_on_malformed_and_unknown_identifiers(
        origin_bytes in any::<[u8; 32]>(),
        group_bytes in any::<[u8; 32]>(),
        bad_text in "[g-z!@# ]{1,40}",
    ) {
        let dir = tempdir().unwrap();
        let store = EventStore::open(dir.path(), WaitingLimits::default(), 0).unwrap();
        let frontier = GraphFrontier::new(SharedEventStore::new(store));

        let origin_hex = hex_encode(&origin_bytes);
        let group_hex = hex_encode(&group_bytes);

        // Malformed group or origin fails closed.
        prop_assert!(!frontier.is_authorized(&bad_text, &group_hex));
        prop_assert!(!frontier.is_authorized(&origin_hex, &bad_text));
        prop_assert_eq!(frontier.roster_len(&bad_text), None);

        // Unknown valid group on an empty store authorizes nobody.
        prop_assert!(!frontier.is_authorized(&origin_hex, &group_hex));
        prop_assert_eq!(frontier.roster_len(&group_hex), Some(0));
        prop_assert!(frontier.roster_cache_entries() <= 2);
        prop_assert!(frontier.roster_cache_payload_bytes() < 1024 * 1024);
    }

    #[test]
    fn negative_cache_ttl_expiry_saturating_bounds_prune_and_clear(
        keys in prop::collection::vec(any::<[u8; 32]>(), 1..=24),
        base_now in 0_u64..1_000_000_u64,
        ttl in 1_u64..10_000_u64,
    ) {
        let mut cache = NegativeResolutionCache::new();
        prop_assert!(cache.is_empty());
        prop_assert_eq!(cache.entry_count(), 0);
        prop_assert_eq!(cache.payload_bytes(), 0);
        prop_assert_eq!(cache.budget_bytes(), MAX_NEGATIVE_CACHE_BYTES);
        prop_assert_eq!(cache.remaining_budget_bytes(), MAX_NEGATIVE_CACHE_BYTES);

        // Zero-TTL insert is never retained.
        cache.insert(keys[0], base_now, 0);
        prop_assert!(!cache.contains(&keys[0], base_now));
        prop_assert!(cache.is_empty());

        // Insert distinct keys with positive TTL.
        for &k in &keys {
            cache.insert(k, base_now, ttl);
        }
        let expected_unique = {
            let mut set = std::collections::HashSet::new();
            for &k in &keys {
                set.insert(k);
            }
            set.len()
        };
        prop_assert_eq!(cache.entry_count(), expected_unique);
        prop_assert_eq!(
            cache.payload_bytes() + cache.remaining_budget_bytes(),
            cache.budget_bytes()
        );
        prop_assert!(cache.payload_bytes() <= cache.budget_bytes());

        // Live just before expiry, absent at exact expiry.
        let just_before = base_now.saturating_add(ttl).saturating_sub(1);
        for &k in &keys {
            prop_assert!(cache.contains(&k, just_before));
        }

        let at_expiry = base_now.saturating_add(ttl);
        let pruned = cache.prune_expired(at_expiry);
        prop_assert_eq!(pruned, expected_unique);
        prop_assert!(cache.is_empty());
        prop_assert_eq!(cache.payload_bytes(), 0);

        // Saturating addition near u64::MAX does not overflow or panic.
        cache.insert(keys[0], u64::MAX - 10, 100);
        prop_assert!(cache.contains(&keys[0], u64::MAX - 1));
        prop_assert!(!cache.contains(&keys[0], u64::MAX));
        prop_assert!(cache.is_empty());

        // Clear drops all entries cleanly.
        for &k in &keys {
            cache.insert(k, base_now, ttl);
        }
        cache.clear();
        prop_assert!(cache.is_empty());
        prop_assert_eq!(cache.entry_count(), 0);
        prop_assert_eq!(cache.payload_bytes(), 0);
    }

    #[test]
    fn negative_cache_zero_ttl_evicts_existing_entry(
        key in any::<[u8; 32]>(),
        now in 0_u64..100_000_u64,
        ttl in 1_u64..10_000_u64,
    ) {
        let mut cache = NegativeResolutionCache::default();
        cache.insert(key, now, ttl);
        prop_assert!(cache.contains(&key, now));
        prop_assert_eq!(cache.entry_count(), 1);

        // Re-inserting with TTL 0 removes the live entry.
        cache.insert(key, now, 0);
        prop_assert!(!cache.contains(&key, now));
        prop_assert_eq!(cache.entry_count(), 0);
    }

    #[test]
    fn replay_replica_slot_clamping_and_writer_authorization(
        writer_seed in any::<[u8; 32]>(),
        other_seed in any::<[u8; 32]>(),
        requested_slots in 0_usize..=32_usize,
    ) {
        prop_assume!(writer_seed != other_seed);
        let writer_key = SigningKey::from_bytes(&writer_seed);
        let other_key = SigningKey::from_bytes(&other_seed);
        let writer = EndpointId::from_bytes(&writer_key.verifying_key().to_bytes()).unwrap();
        let other = EndpointId::from_bytes(&other_key.verifying_key().to_bytes()).unwrap();

        let dir_default = tempdir().unwrap();
        let default_replica = Replica::open(dir_default.path(), &[], &[writer]).unwrap();
        prop_assert_eq!(default_replica.available_slots(), DEFAULT_MAX_CONCURRENT_SLOTS);
        prop_assert_eq!(default_replica.writer_count(), 1);
        prop_assert!(default_replica.is_writer(&writer));
        prop_assert!(!default_replica.is_writer(&other));

        let dir_custom = tempdir().unwrap();
        let custom_replica =
            Replica::open_with_slots(dir_custom.path(), &[], &[writer], requested_slots).unwrap();
        prop_assert_eq!(custom_replica.available_slots(), requested_slots.max(1));
        prop_assert_eq!(custom_replica.writer_count(), 1);
        prop_assert!(custom_replica.is_writer(&writer));
        prop_assert!(!custom_replica.is_writer(&other));
    }

    #[test]
    fn replay_progress_and_check_id_invariants(
        copied in any::<usize>(),
        quarantined in any::<usize>(),
        id_bytes in any::<[u8; 32]>(),
        short_hex in "[0-9a-f]{0,63}",
    ) {
        let done = Progress {
            next: None,
            copied,
            quarantined,
        };
        prop_assert!(done.is_complete());
        prop_assert_eq!(done.pinned(), copied.saturating_sub(quarantined));

        let valid_id = hex_encode(&id_bytes);
        let more = Progress {
            next: Some(valid_id.clone()),
            copied,
            quarantined,
        };
        prop_assert!(!more.is_complete());
        prop_assert_eq!(more.pinned(), copied.saturating_sub(quarantined));

        // Canonical 64-char lower-case hex passes check_id; short or uppercase fails.
        prop_assert!(check_id(&valid_id).is_ok());
        prop_assert!(check_id(&short_hex).is_err());
        if valid_id.bytes().any(|b| b.is_ascii_lowercase()) {
            prop_assert!(check_id(&valid_id.to_ascii_uppercase()).is_err());
        }
    }
}
