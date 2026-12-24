//! Property-based tests for [`id_sync::discovery_join`] (#15646, #18843, #18908).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::future::Future;

use anyhow::Result;
use ed25519_dalek::SigningKey;
use id_caps::declaration::ProviderIdentity;
use id_caps::world_facts::{
    FACTS_HASH_ALGORITHM, PersistencePolicy, SignedWorldFacts, WORLD_FACTS_FORMAT_VERSION,
    WorldFacts,
};
use id_sync::announcement::{Announcement, Occupancy, SignedAnnouncement, Subject, Visibility};
use id_sync::bridge_http::{BridgeHttp, HttpRequest, HttpResponse};
use id_sync::discovery_client::{ClientDiscoveryConfig, RELAY_REQUIRED_DISCLOSURE};
use id_sync::discovery_join::{
    DIRECT_DISCLOSURE, FACTS_ABSENT_DISCLOSURE, FACTS_MISMATCH_DISCLOSURE,
    FACTS_VERIFIED_DISCLOSURE, FactsState, JoinRoute, facts_state, plan_join, route_for,
};
use id_sync::registry::{Registry, SignedRegistryList};
use proptest::prelude::*;

const NOW: u64 = 1_763_500_000;
const RELAY: &str = "https://relay.example";

struct EmptyRelays;

impl BridgeHttp for EmptyRelays {
    fn request(
        &mut self,
        _request: HttpRequest,
    ) -> impl Future<Output = Result<HttpResponse>> + Send {
        std::future::ready(Ok(HttpResponse {
            status: 404,
            headers: Vec::new(),
            body: Vec::new(),
        }))
    }
}

fn block_on<F: Future>(future: F) -> F::Output {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(future)
}

fn make_facts(op_seed: [u8; 32], world: &str, epoch: u64) -> SignedWorldFacts {
    let key = SigningKey::from_bytes(&op_seed);
    SignedWorldFacts::sign(
        WorldFacts {
            format_version: WORLD_FACTS_FORMAT_VERSION,
            hash_algorithm: FACTS_HASH_ALGORITHM.to_owned(),
            world: world.to_owned(),
            operator: ProviderIdentity::from_verifying_key(&key.verifying_key()),
            epoch,
            ruleset: "harbor-rules".to_owned(),
            exercised_capabilities: vec!["chat".to_owned()],
            persistence_policy: PersistencePolicy::LocalDurable,
            platform_digest: "00".repeat(32),
            issued_at: NOW - 60,
            expires_at: None,
        },
        &key,
    )
}

fn make_announcement(
    world_seed: [u8; 32],
    node_id: [u8; 32],
    seq: u64,
    visibility: Visibility,
    relay: Option<&str>,
    facts_hash: Option<[u8; 32]>,
) -> SignedAnnouncement {
    let key = SigningKey::from_bytes(&world_seed);
    let world_id = key.verifying_key().to_bytes();
    SignedAnnouncement::sign(
        &key,
        Announcement {
            world_id,
            name: "Harbor".to_owned(),
            description: "a quiet world".to_owned(),
            subject: Subject::Endpoint {
                node_id,
                relay: relay.map(str::to_owned),
            },
            occupancy: Occupancy::HasRoom,
            tags: Vec::new(),
            visibility,
            issued_at: NOW - 60,
            expires_at: NOW + 3_600,
            seq,
            facts_hash,
        },
    )
    .unwrap()
}

fn make_registry(reg_byte: u8, listed: Option<SignedAnnouncement>) -> SignedRegistryList {
    let mut registry =
        Registry::new(SigningKey::from_bytes(&[reg_byte; 32]), "test registry").unwrap();
    if let Some(announcement) = listed {
        registry.include(announcement, NOW - 30).unwrap();
    }
    registry.publish(NOW - 10).unwrap()
}

proptest! {
    #[test]
    fn route_for_enforces_relay_required_and_disclosures(
        relay_required in any::<bool>(),
        facts_required in any::<bool>(),
        relay in prop::option::of("[a-z0-9.:/-]{1,48}"),
    ) {
        let config = ClientDiscoveryConfig {
            subscribed_registries: Vec::new(),
            relay_required,
            facts_required,
        };
        let result = route_for(&config, relay.as_deref());
        if !relay_required {
            let route = result.expect("direct connections allowed should always produce a route");
            prop_assert!(route.opens_direct());
            prop_assert_eq!(route.disclosure(), DIRECT_DISCLOSURE);
            prop_assert_eq!(route, JoinRoute::DirectAllowed { relay });
        } else if let Some(expected_relay) = relay {
            let route = result.expect("relay-required with relay should succeed");
            prop_assert!(!route.opens_direct());
            prop_assert_eq!(route.disclosure(), RELAY_REQUIRED_DISCLOSURE);
            prop_assert_eq!(route, JoinRoute::RelayOnly { relay: expected_relay });
        } else {
            prop_assert!(
                result.is_err(),
                "relay-required without relay must fail closed"
            );
        }
    }

    #[test]
    fn facts_state_verifies_bound_digest_and_rejects_mismatch_or_tamper(
        world_seed in any::<[u8; 32]>(),
        op_seed in any::<[u8; 32]>(),
        world_name in "[a-z0-9_-]{1,24}",
        epoch in any::<u64>(),
        wrong_hash in any::<[u8; 32]>(),
    ) {
        let record = make_facts(op_seed, &world_name, epoch);
        let digest = record.facts.digest_bytes();

        // Bound announcement with matching signed record -> Verified.
        let bound_ann = make_announcement(
            world_seed,
            [8; 32],
            1,
            Visibility::Unlisted,
            Some(RELAY),
            Some(digest),
        )
        .announcement;

        let verified = facts_state(&bound_ann, Some(&record));
        prop_assert!(verified.is_verified());
        prop_assert_eq!(verified.disclosure(), FACTS_VERIFIED_DISCLOSURE);
        prop_assert_eq!(verified, FactsState::Verified(record.clone()));

        // Absent record -> Absent even when announcement binds a hash.
        let absent = facts_state(&bound_ann, None);
        prop_assert!(!absent.is_verified());
        prop_assert_eq!(absent.disclosure(), FACTS_ABSENT_DISCLOSURE);
        prop_assert_eq!(absent, FactsState::Absent);

        // Announcement with no bound hash -> Mismatched whenever a record is supplied.
        let unbound_ann = Announcement {
            facts_hash: None,
            ..bound_ann.clone()
        };
        let unbound = facts_state(&unbound_ann, Some(&record));
        prop_assert!(!unbound.is_verified());
        prop_assert_eq!(unbound.disclosure(), FACTS_MISMATCH_DISCLOSURE);
        prop_assert_eq!(unbound, FactsState::Mismatched(record.clone()));

        // Wrong bound digest -> Mismatched.
        if wrong_hash != digest {
            let wrong_ann = Announcement {
                facts_hash: Some(wrong_hash),
                ..bound_ann.clone()
            };
            let mismatched = facts_state(&wrong_ann, Some(&record));
            prop_assert!(!mismatched.is_verified());
            prop_assert_eq!(mismatched.disclosure(), FACTS_MISMATCH_DISCLOSURE);
            prop_assert_eq!(mismatched, FactsState::Mismatched(record.clone()));
        }

        // Tampered record whose digest matches the announcement hash still fails signature verification.
        let mut tampered = record;
        tampered.facts.epoch = tampered.facts.epoch.wrapping_add(1);
        let tampered_ann = Announcement {
            facts_hash: Some(tampered.facts.digest_bytes()),
            ..bound_ann
        };
        let tampered_state = facts_state(&tampered_ann, Some(&tampered));
        prop_assert!(!tampered_state.is_verified());
        prop_assert_eq!(tampered_state.disclosure(), FACTS_MISMATCH_DISCLOSURE);
        prop_assert_eq!(tampered_state, FactsState::Mismatched(tampered));
    }

    #[test]
    fn plan_join_enforces_facts_required_and_relay_required(
        world_seed in any::<[u8; 32]>(),
        op_seed in any::<[u8; 32]>(),
        node_id in any::<[u8; 32]>(),
        relay_required in any::<bool>(),
        facts_required in any::<bool>(),
        has_relay in any::<bool>(),
        has_valid_facts in any::<bool>(),
    ) {
        let key = SigningKey::from_bytes(&world_seed);
        let world_id = key.verifying_key().to_bytes();
        let record = make_facts(op_seed, "harbor", 1);
        let relay = has_relay.then_some(RELAY);
        let (facts_hash, supplied_facts) = if has_valid_facts {
            (Some(record.facts.digest_bytes()), Some(record))
        } else {
            (None, None)
        };
        let invite = make_announcement(
            world_seed,
            node_id,
            1,
            Visibility::Unlisted,
            relay,
            facts_hash,
        );
        let config = ClientDiscoveryConfig {
            subscribed_registries: Vec::new(),
            relay_required,
            facts_required,
        };

        let result = block_on(plan_join(
            &config,
            None,
            Vec::new(),
            &mut EmptyRelays,
            &world_id,
            Some(invite),
            supplied_facts,
            NOW,
        ));

        let should_fail = (relay_required && !has_relay) || (facts_required && !has_valid_facts);
        if should_fail {
            prop_assert!(result.is_err());
        } else {
            let plan = result.expect("valid join configuration must succeed");
            prop_assert_eq!(plan.node_id, node_id);
            prop_assert_eq!(plan.route.opens_direct(), !relay_required);
            prop_assert_eq!(plan.facts.is_verified(), has_valid_facts);
        }
    }

    #[test]
    fn client_resolver_drops_unsubscribed_and_duplicate_registries(
        world_seed in any::<[u8; 32]>(),
        sub_byte in 1u8..=4u8,
        unsub_byte in 5u8..=8u8,
        sub_seq in 1u64..100u64,
        unsub_seq in 101u64..200u64,
    ) {
        let key = SigningKey::from_bytes(&world_seed);
        let world_id = key.verifying_key().to_bytes();
        let sub_ann = make_announcement(
            world_seed,
            [1; 32],
            sub_seq,
            Visibility::Listed,
            Some(RELAY),
            None,
        );
        let unsub_ann = make_announcement(
            world_seed,
            [2; 32],
            unsub_seq,
            Visibility::Listed,
            Some(RELAY),
            None,
        );
        let sub_list = make_registry(sub_byte, Some(sub_ann));
        let sub_dup = make_registry(sub_byte, None);
        let unsub_list = make_registry(unsub_byte, Some(unsub_ann));

        let mut config = ClientDiscoveryConfig::fresh_self_host();
        config.subscribe(sub_list.list.registry_key);

        // Even though unsub_list has a fresher sequence number, it must be ignored.
        // Duplicate fetched list for the same subscribed registry is also dropped.
        let plan = block_on(plan_join(
            &config,
            None,
            vec![unsub_list, sub_list, sub_dup],
            &mut EmptyRelays,
            &world_id,
            None,
            None,
            NOW,
        ))
        .expect("subscribed registry must resolve the listed world");

        prop_assert_eq!(plan.node_id, [1; 32]);
        prop_assert_eq!(plan.resolution.announcement.announcement.seq, sub_seq);
    }
}
