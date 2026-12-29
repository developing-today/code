//! Property-based audit tests for `id_sync::discovery_join` (#15646, #6287, #18843).
//!
//! Covers:
//! 1. `route_for` relay-required enforcement and UI disclosure invariants.
//! 2. `client_resolver` subscription-order filtering and deduplication.
//! 3. `facts_state` classification across absent, verified, wrong-hash, and forged-signature records.
//! 4. `plan_join` enforcement of `facts_required` and rejection of `Subject::Program` announcements.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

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
    FACTS_VERIFIED_DISCLOSURE, FactsState, JoinRoute, client_resolver, facts_state, plan_join,
    route_for,
};
use id_sync::discovery_resolver::Layer;
use id_sync::registry::{Registry, SignedRegistryList};
use proptest::prelude::*;

const NOW: u64 = 1_763_500_000;

struct EmptyRelays;

impl BridgeHttp for EmptyRelays {
    fn request(
        &mut self,
        _request: HttpRequest,
    ) -> impl std::future::Future<Output = anyhow::Result<HttpResponse>> + Send {
        std::future::ready(Ok(HttpResponse {
            status: 404,
            headers: Vec::new(),
            body: Vec::new(),
        }))
    }
}

fn block_on<F: std::future::Future>(future: F) -> F::Output {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(future)
}

fn make_announcement(
    seed: u8,
    subject: Subject,
    visibility: Visibility,
    facts_hash: Option<[u8; 32]>,
) -> SignedAnnouncement {
    let key = SigningKey::from_bytes(&[seed; 32]);
    SignedAnnouncement::sign(
        &key,
        Announcement {
            world_id: key.verifying_key().to_bytes(),
            name: "AuditWorld".to_owned(),
            description: "property test world".to_owned(),
            subject,
            occupancy: Occupancy::HasRoom,
            tags: Vec::new(),
            visibility,
            issued_at: NOW - 60,
            expires_at: NOW + 3_600,
            seq: 1,
            facts_hash,
        },
    )
    .unwrap()
}

fn make_registry(seed: u8) -> SignedRegistryList {
    let mut registry =
        Registry::new(SigningKey::from_bytes(&[seed; 32]), "audit registry").unwrap();
    registry.publish(NOW - 10).unwrap()
}

fn make_facts(world: &str, epoch: u64, op_seed: u8) -> SignedWorldFacts {
    let key = SigningKey::from_bytes(&[op_seed; 32]);
    SignedWorldFacts::sign(
        WorldFacts {
            format_version: WORLD_FACTS_FORMAT_VERSION,
            hash_algorithm: FACTS_HASH_ALGORITHM.to_owned(),
            world: world.to_owned(),
            operator: ProviderIdentity::from_verifying_key(&key.verifying_key()),
            epoch,
            ruleset: "audit-rules".to_owned(),
            exercised_capabilities: vec!["chat".to_owned()],
            persistence_policy: PersistencePolicy::LocalDurable,
            platform_digest: "00".repeat(32),
            issued_at: NOW - 60,
            expires_at: None,
        },
        &key,
    )
}

proptest! {
    #[test]
    fn route_for_enforces_relay_required_and_disclosures(
        relay_required in any::<bool>(),
        relay in proptest::option::of("[a-z0-9:/.-]{1,40}"),
    ) {
        let mut config = ClientDiscoveryConfig::fresh_self_host();
        config.relay_required = relay_required;

        let res = route_for(&config, relay.as_deref());
        if !relay_required {
            let route = res.unwrap();
            prop_assert_eq!(route.clone(), JoinRoute::DirectAllowed { relay });
            prop_assert!(route.opens_direct());
            prop_assert_eq!(route.disclosure(), DIRECT_DISCLOSURE);
        } else if let Some(expected_relay) = relay {
            let route = res.unwrap();
            prop_assert_eq!(
                route.clone(),
                JoinRoute::RelayOnly { relay: expected_relay }
            );
            prop_assert!(!route.opens_direct());
            prop_assert_eq!(route.disclosure(), RELAY_REQUIRED_DISCLOSURE);
        } else {
            let err = res.unwrap_err();
            prop_assert!(err.to_string().contains("relay-required"));
        }
    }

    #[test]
    fn client_resolver_filters_to_subscribed_order_and_deduplicates(
        sub_seeds in prop::collection::vec(1u8..=100u8, 1..=5),
        extra_seeds in prop::collection::vec(101u8..=200u8, 0..=3),
    ) {
        let mut unique_subs = Vec::new();
        for s in sub_seeds {
            if !unique_subs.contains(&s) {
                unique_subs.push(s);
            }
        }

        let mut config = ClientDiscoveryConfig::fresh_self_host();
        let mut expected_keys = Vec::new();
        let mut fetched = Vec::new();

        for &s in &extra_seeds {
            fetched.push(make_registry(s));
        }

        // Subscribe in order, but push fetched lists in reverse order with duplicates.
        for &s in &unique_subs {
            let list = make_registry(s);
            config.subscribe(list.list.registry_key);
            expected_keys.push(list.list.registry_key);
        }
        for &s in unique_subs.iter().rev() {
            let list = make_registry(s);
            fetched.push(list.clone());
            fetched.push(list);
        }

        let resolver = client_resolver(&config, None, fetched);
        let actual_keys: Vec<[u8; 32]> = resolver
            .registries()
            .iter()
            .map(|r| r.list.registry_key)
            .collect();
        prop_assert_eq!(actual_keys, expected_keys);
    }

    #[test]
    fn facts_state_classifies_absent_verified_and_mismatched(
        world_name in "[A-Za-z0-9_-]{1,24}",
        epoch in 1u64..=10_000u64,
        op_seed in 1u8..=250u8,
        flip_idx in 0usize..32usize,
    ) {
        let record = make_facts(&world_name, epoch, op_seed);
        let digest = record.facts.digest_bytes();

        let ann_bound = make_announcement(
            7,
            Subject::Endpoint {
                node_id: [8; 32],
                relay: Some("https://relay.example".to_owned()),
            },
            Visibility::Unlisted,
            Some(digest),
        )
        .announcement;

        // Absent always yields Absent + no-facts disclosure.
        let absent = facts_state(&ann_bound, None);
        prop_assert_eq!(absent.clone(), FactsState::Absent);
        prop_assert!(!absent.is_verified());
        prop_assert_eq!(absent.disclosure(), FACTS_ABSENT_DISCLOSURE);

        // Matching digest + valid signature yields Verified.
        let verified = facts_state(&ann_bound, Some(&record));
        prop_assert_eq!(verified.clone(), FactsState::Verified(record.clone()));
        prop_assert!(verified.is_verified());
        prop_assert_eq!(verified.disclosure(), FACTS_VERIFIED_DISCLOSURE);

        // Announcement binding no hash yields Mismatched when a record is supplied.
        let mut ann_unbound = ann_bound.clone();
        ann_unbound.facts_hash = None;
        let unbound = facts_state(&ann_unbound, Some(&record));
        prop_assert_eq!(unbound.clone(), FactsState::Mismatched(record.clone()));
        prop_assert!(!unbound.is_verified());
        prop_assert_eq!(unbound.disclosure(), FACTS_MISMATCH_DISCLOSURE);

        // Single-bit digest mismatch yields Mismatched.
        let mut bad_digest = digest;
        bad_digest[flip_idx] ^= 0x01;
        let mut ann_wrong_hash = ann_bound.clone();
        ann_wrong_hash.facts_hash = Some(bad_digest);
        let wrong_hash = facts_state(&ann_wrong_hash, Some(&record));
        prop_assert_eq!(wrong_hash, FactsState::Mismatched(record.clone()));

        // Corrupted operator signature yields Mismatched even when digest matches.
        let mut forged = record;
        forged.signature[0] ^= 0x01;
        let bad_sig = facts_state(&ann_bound, Some(&forged));
        prop_assert_eq!(bad_sig, FactsState::Mismatched(forged));
    }

    #[test]
    fn plan_join_respects_facts_required_and_rejects_program_subjects(
        world_seed in 1u8..=250u8,
        relay_required in any::<bool>(),
        facts_required in any::<bool>(),
    ) {
        let mut config = ClientDiscoveryConfig::fresh_self_host();
        config.relay_required = relay_required;
        config.facts_required = facts_required;

        // Program announcements are never joinable as worlds.
        let program = make_announcement(
            world_seed,
            Subject::Program {
                content_hash: [world_seed; 32],
            },
            Visibility::Unlisted,
            None,
        );
        let world_id = program.announcement.world_id;
        let prog_err = block_on(plan_join(
            &config,
            None,
            Vec::new(),
            &mut EmptyRelays,
            &world_id,
            Some(program),
            None,
            NOW,
        ))
        .unwrap_err();
        prop_assert!(prog_err.to_string().contains("program"));

        // Endpoint with relay + bound facts hash.
        let record = make_facts("Harbor", 1, world_seed.wrapping_add(1).max(1));
        let invite = make_announcement(
            world_seed,
            Subject::Endpoint {
                node_id: [9; 32],
                relay: Some("https://relay.example".to_owned()),
            },
            Visibility::Unlisted,
            Some(record.facts.digest_bytes()),
        );

        let without_facts = block_on(plan_join(
            &config,
            None,
            Vec::new(),
            &mut EmptyRelays,
            &world_id,
            Some(invite.clone()),
            None,
            NOW,
        ));
        if facts_required {
            prop_assert!(without_facts.unwrap_err().to_string().contains("facts-required"));
        } else {
            let plan = without_facts.unwrap();
            prop_assert_eq!(plan.resolution.layer, Layer::Invite);
            prop_assert_eq!(plan.facts, FactsState::Absent);
        }

        let with_facts = block_on(plan_join(
            &config,
            None,
            Vec::new(),
            &mut EmptyRelays,
            &world_id,
            Some(invite),
            Some(record.clone()),
            NOW,
        ))
        .unwrap();
        prop_assert_eq!(with_facts.resolution.layer, Layer::Invite);
        prop_assert_eq!(with_facts.node_id, [9; 32]);
        prop_assert_eq!(with_facts.facts, FactsState::Verified(record));
        prop_assert_eq!(with_facts.route.opens_direct(), !relay_required);
    }
}
