//! Cross-module property-based tests spanning `registry`, `discovery_resolver`,
//! `discovery_join`, and `registry_signals`.
//!
//! Verifies end-to-end invariants across signed registry lists, multi-layer
//! arbitration, curator/history/continuity signal extraction, pre-join facts
//! verification, and relay-required vs direct route disclosures.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_caps::declaration::ProviderIdentity;
use id_caps::world_facts::{
    FACTS_HASH_ALGORITHM, PersistencePolicy, SignedWorldFacts,
    WORLD_FACTS_FORMAT_VERSION, WorldFacts,
};
use id_sync::announcement::{Announcement, Occupancy, SignedAnnouncement, Subject, Visibility};
use id_sync::discovery_client::ClientDiscoveryConfig;
use id_sync::discovery_join::{
    DIRECT_DISCLOSURE, FACTS_ABSENT_DISCLOSURE, FACTS_MISMATCH_DISCLOSURE,
    FACTS_VERIFIED_DISCLOSURE, FactsState, JoinRoute, facts_state, route_for,
};
use id_sync::discovery_resolver::{Layer, Offer, Outcome, arbitrate, registry_offer};
use id_sync::registry::Registry;
use id_sync::registry_signals::{HistoryState, SignalLists};
use proptest::prelude::*;

const BASE_NOW: u64 = 1_763_500_000;

fn make_facts(operator_seed: [u8; 32], world_name: &str, epoch: u64) -> SignedWorldFacts {
    let operator = SigningKey::from_bytes(&operator_seed);
    SignedWorldFacts::sign(
        WorldFacts {
            format_version: WORLD_FACTS_FORMAT_VERSION,
            hash_algorithm: FACTS_HASH_ALGORITHM.to_owned(),
            world: world_name.to_owned(),
            operator: ProviderIdentity::from_verifying_key(&operator.verifying_key()),
            epoch,
            ruleset: "default-rules".to_owned(),
            exercised_capabilities: vec!["chat.say".to_owned()],
            persistence_policy: PersistencePolicy::LocalDurable,
            platform_digest: "00".repeat(32),
            issued_at: BASE_NOW,
            expires_at: None,
        },
        &operator,
    )
}

fn make_announcement(
    world_key: &SigningKey,
    node_seed: [u8; 32],
    name: String,
    seq: u64,
    facts_hash: Option<[u8; 32]>,
) -> SignedAnnouncement {
    let node_key = SigningKey::from_bytes(&node_seed);
    let ann = Announcement {
        world_id: world_key.verifying_key().to_bytes(),
        name,
        description: "cross-module test world".to_owned(),
        subject: Subject::Endpoint {
            node_id: node_key.verifying_key().to_bytes(),
            relay: Some("https://relay.example.com".to_owned()),
        },
        occupancy: Occupancy::HasRoom,
        tags: vec!["test".to_owned()],
        visibility: Visibility::Listed,
        issued_at: BASE_NOW,
        expires_at: BASE_NOW + 3_600,
        seq,
        facts_hash,
    };
    SignedAnnouncement::sign(world_key, ann).expect("valid test announcement must sign")
}

proptest! {
    #[test]
    fn registry_inclusion_arbitration_and_signals_agree(
        world_seed in any::<[u8; 32]>(),
        node_seed in any::<[u8; 32]>(),
        reg_seed_a in any::<[u8; 32]>(),
        reg_seed_b in any::<[u8; 32]>(),
        op_seed in any::<[u8; 32]>(),
        seq_low in 1u64..1_000u64,
        seq_delta in 1u64..1_000u64,
        world_name in "[a-z][a-z0-9-]{0,20}",
    ) {
        prop_assume!(reg_seed_a != reg_seed_b);
        let world_key = SigningKey::from_bytes(&world_seed);
        let world_id = world_key.verifying_key().to_bytes();
        let facts = make_facts(op_seed, &world_name, 1);

        let older = make_announcement(
            &world_key,
            node_seed,
            world_name.clone(),
            seq_low,
            Some(facts.facts.digest_bytes()),
        );
        let newer = make_announcement(
            &world_key,
            node_seed,
            world_name,
            seq_low + seq_delta,
            Some(facts.facts.digest_bytes()),
        );

        let mut reg_a = Registry::new(SigningKey::from_bytes(&reg_seed_a), "policy-a").unwrap();
        let mut reg_b = Registry::new(SigningKey::from_bytes(&reg_seed_b), "policy-b").unwrap();
        reg_a.include(older, BASE_NOW + 10).unwrap();
        reg_b.include(newer.clone(), BASE_NOW + 10).unwrap();

        let list_a = reg_a.publish(BASE_NOW + 20).unwrap();
        let list_b = reg_b.publish(BASE_NOW + 20).unwrap();

        let offers = vec![
            (Layer::Registry(list_a.list.registry_key), registry_offer(&list_a, &world_id)),
            (Layer::Registry(list_b.list.registry_key), registry_offer(&list_b, &world_id)),
        ];
        let resolution = arbitrate(&world_id, offers, BASE_NOW + 30).unwrap();
        prop_assert_eq!(&resolution.announcement, &newer);
        prop_assert_eq!(resolution.layer, Layer::Registry(list_b.list.registry_key));
        prop_assert!(resolution.considered.iter().any(|(_, o)| matches!(o, Outcome::Chosen)));
        prop_assert!(resolution.considered.iter().any(|(_, o)| matches!(o, Outcome::Superseded { seq } if *seq == seq_low)), "expected the asserted condition to hold");

        // SignalLists must see both curators for the world.
        let lists = [list_a, list_b];
        let signal_lists = SignalLists::verified(&lists).unwrap();
        let curators = signal_lists.curators(&world_id, BASE_NOW + 30);
        prop_assert_eq!(curators.len(), 2);

        // Pre-join facts verification against the arbitrated announcement.
        let verified = facts_state(&resolution.announcement.announcement, Some(&facts));
        prop_assert!(verified.is_verified());
        prop_assert_eq!(verified.disclosure(), FACTS_VERIFIED_DISCLOSURE);

        let absent = facts_state(&resolution.announcement.announcement, None);
        prop_assert!(!absent.is_verified());
        prop_assert_eq!(&absent, &FactsState::Absent);
        prop_assert_eq!(absent.disclosure(), FACTS_ABSENT_DISCLOSURE);
    }

    #[test]
    fn delisted_world_is_refused_in_arbitration_and_recorded_in_history(
        world_seed in any::<[u8; 32]>(),
        node_seed in any::<[u8; 32]>(),
        reg_seed in any::<[u8; 32]>(),
        reason in "[a-z ]{1,32}",
    ) {
        let world_key = SigningKey::from_bytes(&world_seed);
        let world_id = world_key.verifying_key().to_bytes();
        let ann = make_announcement(&world_key, node_seed, "sunset".to_owned(), 1, None);

        let mut reg = Registry::new(SigningKey::from_bytes(&reg_seed), "strict").unwrap();
        reg.include(ann, BASE_NOW + 5).unwrap();
        let first_list = reg.publish(BASE_NOW + 10).unwrap();

        reg.delist(world_id, &reason, BASE_NOW + 15).unwrap();
        let second_list = reg.publish(BASE_NOW + 20).unwrap();

        let offer = registry_offer(&second_list, &world_id);
        prop_assert_eq!(offer.clone(), Offer::Delisted(reason.clone()));
        prop_assert!(arbitrate(&world_id, vec![(Layer::Registry(second_list.list.registry_key), offer)], BASE_NOW + 25).is_err());

        let lists = [first_list, second_list];
        let signals = SignalLists::verified(&lists).unwrap();
        let history = signals.history(&world_id);
        prop_assert_eq!(history.len(), 1);
        prop_assert!(matches!(history[0].current(), Some(HistoryState::Delisted { .. })), "expected Some");
    }

    #[test]
    fn facts_mismatch_and_route_for_disclosures_are_fail_closed(
        world_seed in any::<[u8; 32]>(),
        node_seed in any::<[u8; 32]>(),
        op_seed in any::<[u8; 32]>(),
        relay_host in "[a-z0-9]{1,12}",
        relay_required in any::<bool>(),
    ) {
        let world_key = SigningKey::from_bytes(&world_seed);
        let facts_a = make_facts(op_seed, "world-a", 1);
        let facts_b = make_facts(op_seed, "world-b", 2);
        prop_assume!(facts_a.facts.digest_bytes() != facts_b.facts.digest_bytes());

        let ann = make_announcement(
            &world_key,
            node_seed,
            "world-a".to_owned(),
            1,
            Some(facts_a.facts.digest_bytes()),
        );
        let mismatch = facts_state(&ann.announcement, Some(&facts_b));
        prop_assert!(!mismatch.is_verified());
        prop_assert!(matches!(mismatch, FactsState::Mismatched(_)), "expected FactsState::Mismatched");
        prop_assert_eq!(mismatch.disclosure(), FACTS_MISMATCH_DISCLOSURE);

        let relay_url = format!("https://{relay_host}.example.com");
        let mut cfg = ClientDiscoveryConfig::fresh_self_host();
        cfg.relay_required = relay_required;

        let with_relay = route_for(&cfg, Some(&relay_url)).unwrap();
        if relay_required {
            prop_assert!(!with_relay.opens_direct());
            prop_assert_eq!(with_relay, JoinRoute::RelayOnly { relay: relay_url });
            prop_assert!(route_for(&cfg, None).is_err());
        } else {
            prop_assert!(with_relay.opens_direct());
            prop_assert_eq!(with_relay.disclosure(), DIRECT_DISCLOSURE);
            let no_relay = route_for(&cfg, None).unwrap();
            prop_assert!(no_relay.opens_direct());
        }
    }
}
