//! Property-based tests for `id_sync::chained_message` and `id_sync::graph_frontier`.
//!
//! Covers `ChainedEnvelope` signing/verification/JSON round-trip and tamper detection,
//! hop-invariance of `RelayedMessage::message_id`, loop and cap enforcement in
//! `relay_refusal` and `check_hop_chain`, `DedupeSet` capacity/eviction semantics,
//! and fail-closed authorization/roster queries on `GraphFrontier`.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use ed25519_dalek::SigningKey;
use id_core::waiting::WaitingLimits;
use id_events::event_store::EventStore;
use id_store::store_traits::SharedEventStore;
use id_sync::chained_message::{
    ChainedContent, ChainedEnvelope, DedupeSet, MAX_HOPS, RelayRefusal, RelayedMessage,
    chain_contains_relay, check_hop_chain, relay_refusal,
};
use id_sync::graph_frontier::GraphFrontier;
use id_sync::relay_gate::MembershipFrontier;
use proptest::prelude::*;

fn signing_key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

proptest! {
    #[test]
    fn chained_envelope_signed_verifies_roundtrips_and_rejects_tampering(
        seed in any::<u8>(),
        group in "[a-z0-9_-]{1,32}",
        sequence in any::<u64>(),
        class in "[a-z0-9._-]{1,32}",
        bytes in prop::collection::vec(any::<u8>(), 0..128),
        at in any::<u64>()
    ) {
        let key = signing_key(seed);
        let env = ChainedEnvelope::signed(
            &key,
            &group,
            sequence,
            Vec::new(),
            &class,
            ChainedContent::Inline { bytes },
            at,
        )
        .expect("valid envelope signs");

        prop_assert!(env.validate().is_ok());
        prop_assert!(env.verify().is_ok());
        let id1 = env.message_id().expect("message_id computes");
        prop_assert_eq!(id1.len(), 64);

        let json = serde_json::to_string(&env).expect("envelope serializes");
        let back: ChainedEnvelope = serde_json::from_str(&json).expect("envelope deserializes");
        prop_assert_eq!(&back, &env);
        prop_assert_eq!(back.message_id().expect("roundtrip id"), id1);
        prop_assert!(back.verify().is_ok());

        // Tampering sequence or timestamp breaks verification.
        let mut tampered_seq = env.clone();
        tampered_seq.sequence = tampered_seq.sequence.wrapping_add(1);
        prop_assert!(tampered_seq.verify().is_err());

        let mut tampered_at = env;
        tampered_at.at = tampered_at.at.wrapping_add(1);
        prop_assert!(tampered_at.verify().is_err());
    }

    #[test]
    fn relayed_message_hops_preserve_message_id_and_enforce_loop_and_cap(
        origin_seed in 1u8..50,
        hop_count in 1usize..6,
        base_at in 1u64..10_000
    ) {
        let origin_key = signing_key(origin_seed);
        let env = ChainedEnvelope::signed(
            &origin_key,
            "grp-alpha",
            1,
            Vec::new(),
            "chat.text",
            ChainedContent::Inline { bytes: b"hello".to_vec() },
            base_at,
        )
        .expect("envelope signs");

        let expected_id = env.message_id().expect("origin id");
        let mut relayed = RelayedMessage::new(env);
        prop_assert_eq!(relayed.message_id().expect("initial id"), expected_id.clone());
        prop_assert!(relayed.verify_envelope().is_ok());
        prop_assert!(relayed.check_hops().is_ok());

        for idx in 0..hop_count {
            let relay_key = signing_key(100u8.wrapping_add(idx as u8));
            let hop = relayed
                .append_hop(&relay_key, base_at + (idx as u64) + 1)
                .expect("distinct relay hop appends");
            prop_assert!(chain_contains_relay(&relayed.hops, &hop.relay));
            // Hops never enter the envelope or message_id.
            prop_assert_eq!(relayed.message_id().expect("hopped id"), expected_id.clone());
        }

        prop_assert!(check_hop_chain(&expected_id, &relayed.hops, hop_count).is_ok());
        prop_assert!(check_hop_chain(&expected_id, &relayed.hops, hop_count - 1).is_err());

        // AlreadyInChain takes precedence over CapReached when relay is already present.
        let first_relay = relayed.hops[0].relay.clone();
        prop_assert_eq!(
            relay_refusal(&relayed.hops, &first_relay, hop_count),
            Some(RelayRefusal::AlreadyInChain)
        );
        prop_assert_eq!(
            relay_refusal(&relayed.hops, "unseen-relay-id", hop_count),
            Some(RelayRefusal::CapReached)
        );
        prop_assert_eq!(
            relay_refusal(&relayed.hops, "unseen-relay-id", hop_count + 1),
            None
        );

        // Appending an already-present relay fails closed.
        let dup_key = signing_key(100);
        prop_assert!(relayed.append_hop(&dup_key, base_at + 999).is_err());
        prop_assert!(MAX_HOPS >= hop_count);
    }

    #[test]
    fn dedupe_set_bounds_capacity_tracks_evictions_and_handles_zero_cap(
        cap in 0usize..8,
        msg_count in 1usize..16
    ) {
        let key = signing_key(77);
        let mut set = DedupeSet::with_capacity(cap);
        prop_assert_eq!(set.capacity(), cap);
        prop_assert!(set.is_empty());

        for seq in 0..msg_count {
            let env = ChainedEnvelope::signed(
                &key,
                "grp-dedupe",
                seq as u64,
                Vec::new(),
                "chat.msg",
                ChainedContent::Inline { bytes: vec![seq as u8] },
                1000 + seq as u64,
            )
            .expect("envelope signs");
            let id = env.message_id().expect("id");

            let first = set.observe(&env).expect("first observe");
            prop_assert!(first);

            if cap == 0 {
                // Zero-capacity set disables dedupe: re-observing still returns true.
                prop_assert!(!set.contains(&id));
                prop_assert_eq!(set.len(), 0);
                prop_assert!(set.observe(&env).expect("zero-cap re-observe"));
            } else {
                prop_assert!(set.contains(&id));
                prop_assert!(!set.observe(&env).expect("duplicate suppressed"));
                prop_assert!(set.len() <= cap);
            }
        }

        if cap == 0 {
            prop_assert_eq!(set.evicted(), 0);
        } else {
            let expected_evicted = msg_count.saturating_sub(cap) as u64;
            prop_assert_eq!(set.evicted(), expected_evicted);
            prop_assert_eq!(set.len(), msg_count.min(cap));
        }
    }

    #[test]
    fn graph_frontier_fails_closed_on_malformed_or_unknown_identifiers(
        bad_origin in "[g-z!@# ]{1,32}",
        bad_group in "[g-z!@# ]{1,32}",
        valid_hex_origin in "[0-9a-f]{64}",
        valid_hex_group in "[0-9a-f]{64}"
    ) {
        let dir = tempfile::tempdir().expect("tempdir");
        let store = EventStore::open(dir.path(), WaitingLimits::default(), 0)
            .expect("empty event store opens");
        let frontier = GraphFrontier::new(SharedEventStore::new(store));

        prop_assert_eq!(frontier.roster_cache_entries(), 0);
        prop_assert_eq!(frontier.roster_cache_payload_bytes(), 0);
        prop_assert_eq!(frontier.roster_len(&bad_group), None);
        prop_assert!(!frontier.is_authorized(&bad_origin, &bad_group));
        prop_assert!(!frontier.is_authorized(&valid_hex_origin, &bad_group));
        prop_assert!(!frontier.is_authorized(&bad_origin, &valid_hex_group));
        prop_assert!(!frontier.is_authorized(&valid_hex_origin, &valid_hex_group));
    }
}
