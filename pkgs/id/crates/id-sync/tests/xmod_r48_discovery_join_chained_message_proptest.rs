#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Cross-module property-based tests for `discovery_join` and `chained_message` (Run 48).
//!
//! Covers default-feature invariants:
//! - `discovery_join::route_for`, `JoinRoute::{opens_direct, disclosure}`, and
//!   `facts_state` / `FactsState::{is_verified, disclosure}`
//! - `chained_message::ChainedEnvelope` signing, verification, tamper rejection, and
//!   deterministic `message_id`
//! - `chained_message::RelayedMessage` multi-hop linkage, `check_hop_chain`, `relay_refusal`
//!   (`AlreadyInChain`, `CapReached`), and `DedupeSet` capacity & eviction invariants

use ed25519_dalek::SigningKey;
use id_sync::announcement::{Announcement, Occupancy, Subject, Visibility};
use id_sync::chained_message::{
    ChainedContent, ChainedEnvelope, DedupeSet, RelayRefusal, RelayedMessage, chain_contains_relay,
    check_hop_chain, relay_refusal,
};
use id_sync::discovery_client::{ClientDiscoveryConfig, RELAY_REQUIRED_DISCLOSURE};
use id_sync::discovery_join::{
    DIRECT_DISCLOSURE, FACTS_ABSENT_DISCLOSURE, FactsState, JoinRoute, facts_state, route_for,
};
use proptest::prelude::*;

fn sample_announcement(world_id: [u8; 32], node_id: [u8; 32], facts_hash: Option<[u8; 32]>) -> Announcement {
    Announcement {
        world_id,
        name: "world".to_owned(),
        description: "desc".to_owned(),
        subject: Subject::Endpoint {
            node_id,
            relay: None,
        },
        occupancy: Occupancy::HasRoom,
        tags: Vec::new(),
        visibility: Visibility::Listed,
        issued_at: 100,
        expires_at: 200,
        seq: 1,
        facts_hash,
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn discovery_join_route_and_absent_facts_invariants(
        relay_required in any::<bool>(),
        relay_opt in prop::option::of("https://relay-[a-z0-9]{1,10}\\.example\\.com"),
        world_id in any::<[u8; 32]>(),
        node_id in any::<[u8; 32]>(),
        facts_hash in prop::option::of(any::<[u8; 32]>()),
    ) {
        let cfg = ClientDiscoveryConfig {
            subscribed_registries: Vec::new(),
            relay_required,
            facts_required: false,
        };

        let route_res = route_for(&cfg, relay_opt.as_deref());
        match (relay_required, relay_opt.as_deref()) {
            (false, _) => {
                let route = route_res.unwrap();
                prop_assert_eq!(route, JoinRoute::DirectAllowed { relay: relay_opt.clone() });
                prop_assert!(route.opens_direct());
                prop_assert_eq!(route.disclosure(), DIRECT_DISCLOSURE);
            }
            (true, Some(r)) => {
                let route = route_res.unwrap();
                prop_assert_eq!(route, JoinRoute::RelayOnly { relay: r.to_owned() });
                prop_assert!(!route.opens_direct());
                prop_assert_eq!(route.disclosure(), RELAY_REQUIRED_DISCLOSURE);
            }
            (true, None) => {
                prop_assert!(route_res.is_err());
            }
        }

        let ann = sample_announcement(world_id, node_id, facts_hash);
        let state = facts_state(&ann, None);
        prop_assert_eq!(state, FactsState::Absent);
        prop_assert!(!state.is_verified());
        prop_assert_eq!(state.disclosure(), FACTS_ABSENT_DISCLOSURE);
    }

    #[test]
    fn chained_envelope_signing_verification_and_hop_chain_invariants(
        origin_secret in any::<[u8; 32]>(),
        relay1_secret in any::<[u8; 32]>(),
        relay2_secret in any::<[u8; 32]>(),
        group in "[a-z0-9_-]{1,16}",
        seq in 1u64..=10_000u64,
        at in 1u64..=1_900_000_000u64,
        payload in prop::collection::vec(any::<u8>(), 0..=64),
    ) {
        let origin_key = SigningKey::from_bytes(&origin_secret);
        let relay1_key = SigningKey::from_bytes(&relay1_secret);
        let relay2_key = SigningKey::from_bytes(&relay2_secret);

        let env = ChainedEnvelope::signed(
            &origin_key,
            &group,
            seq,
            Vec::new(),
            "post",
            ChainedContent::Inline { bytes: payload },
            at,
        ).unwrap();
        prop_assert!(env.verify().is_ok());

        let id1 = env.message_id().unwrap();
        let id2 = env.message_id().unwrap();
        prop_assert_eq!(&id1, &id2);

        // Tampering with sequence invalidates signature.
        let mut tampered = env.clone();
        tampered.sequence = tampered.sequence.wrapping_add(1);
        prop_assert!(tampered.verify().is_err());

        // Appending hops preserves message_id and validates linkage.
        let mut msg = RelayedMessage::new(env);
        prop_assert_eq!(msg.message_id().unwrap(), id1);
        let hop1 = msg.append_hop(&relay1_key, at + 1).unwrap();
        prop_assert_eq!(msg.message_id().unwrap(), id1);
        prop_assert!(chain_contains_relay(&msg.hops, &hop1.relay));
        prop_assert_eq!(relay_refusal(&msg.hops, &hop1.relay, 4), Some(RelayRefusal::AlreadyInChain));
        prop_assert_eq!(relay_refusal(&msg.hops, "other-relay", 1), Some(RelayRefusal::CapReached));

        if relay1_key.verifying_key() != relay2_key.verifying_key() {
            let hop2 = msg.append_hop(&relay2_key, at + 2).unwrap();
            prop_assert_eq!(hop2.previous_hop.as_deref(), Some(hop1.relay.as_str()));
            prop_assert!(msg.check_hops().is_ok());
            prop_assert!(check_hop_chain(&id1, &msg.hops, 4).is_ok());
            prop_assert!(check_hop_chain(&id1, &msg.hops, 1).is_err());
        }
    }

    #[test]
    fn dedupe_set_enforces_capacity_and_eviction_counts(
        origin_secret in any::<[u8; 32]>(),
        cap in 1usize..=6usize,
        total in 1usize..=14usize,
    ) {
        let origin_key = SigningKey::from_bytes(&origin_secret);
        let mut set = DedupeSet::with_capacity(cap);
        prop_assert!(set.is_empty());
        prop_assert_eq!(set.capacity(), cap);

        for i in 0..total {
            let env = ChainedEnvelope::signed(
                &origin_key,
                "grp-dedupe",
                (i as u64) + 1,
                Vec::new(),
                "post",
                ChainedContent::Inline { bytes: vec![(i & 0xFF) as u8] },
                100 + i as u64,
            ).unwrap();
            let mid = env.message_id().unwrap();
            prop_assert!(set.observe(&env).unwrap());
            prop_assert!(set.contains(&mid));
            // Immediate repeat is a duplicate.
            prop_assert!(!set.observe(&env).unwrap());
            prop_assert!(set.len() <= cap);
        }

        prop_assert_eq!(set.len(), total.min(cap));
        prop_assert_eq!(set.evicted(), total.saturating_sub(cap) as u64);
    }
}
