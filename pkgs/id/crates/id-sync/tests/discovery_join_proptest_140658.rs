//! Property-based tests for `id_sync::discovery_join` (`Refs #4406`).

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
use id_sync::registry::{Registry, SignedRegistryList};
use proptest::prelude::*;

const NOW: u64 = 1_763_500_000;

struct UnusedHttp;

impl BridgeHttp for UnusedHttp {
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

fn make_facts(seed: u8, world_name: &str) -> SignedWorldFacts {
    let key = SigningKey::from_bytes(&[seed; 32]);
    SignedWorldFacts::sign(
        WorldFacts {
            format_version: WORLD_FACTS_FORMAT_VERSION,
            hash_algorithm: FACTS_HASH_ALGORITHM.to_owned(),
            world: world_name.to_owned(),
            operator: ProviderIdentity::from_verifying_key(&key.verifying_key()),
            epoch: 1,
            ruleset: "rules-v1".to_owned(),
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
    seed: u8,
    subject: Subject,
    facts_hash: Option<[u8; 32]>,
) -> Option<SignedAnnouncement> {
    let key = SigningKey::from_bytes(&[seed; 32]);
    SignedAnnouncement::sign(
        &key,
        Announcement {
            world_id: key.verifying_key().to_bytes(),
            name: "Harbor".to_owned(),
            description: "quiet world".to_owned(),
            subject,
            occupancy: Occupancy::HasRoom,
            tags: Vec::new(),
            visibility: Visibility::Unlisted,
            issued_at: NOW - 60,
            expires_at: NOW + 3_600,
            seq: 1,
            facts_hash,
        },
    )
    .ok()
}

fn make_registry_list(seed: u8) -> Option<SignedRegistryList> {
    let mut reg = Registry::new(SigningKey::from_bytes(&[seed; 32]), "open policy").ok()?;
    reg.publish(NOW - 10).ok()
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 64, ..ProptestConfig::default() })]

    #[test]
    fn route_for_enforces_relay_policy_and_disclosures(
        relay_required in any::<bool>(),
        relay in prop::option::of(r"https://relay-[a-z0-9]{1,12}\.example"),
    ) {
        let mut config = ClientDiscoveryConfig::fresh_self_host();
        config.relay_required = relay_required;

        let result = route_for(&config, relay.as_deref());
        match (relay_required, relay) {
            (false, r) => {
                prop_assert!(result.is_ok());
                if let Ok(route) = result {
                    prop_assert_eq!(&route, &JoinRoute::DirectAllowed { relay: r });
                    prop_assert!(route.opens_direct());
                    prop_assert_eq!(route.disclosure(), DIRECT_DISCLOSURE);
                }
            }
            (true, Some(r)) => {
                prop_assert!(result.is_ok());
                if let Ok(route) = result {
                    prop_assert_eq!(&route, &JoinRoute::RelayOnly { relay: r });
                    prop_assert!(!route.opens_direct());
                    prop_assert_eq!(route.disclosure(), RELAY_REQUIRED_DISCLOSURE);
                }
            }
            (true, None) => {
                prop_assert!(result.is_err());
                if let Err(err) = result {
                    prop_assert!(err.to_string().contains("relay-required"));
                }
            }
        }
    }

    #[test]
    fn client_resolver_keeps_only_subscribed_registries_in_subscription_order(
        subscribed_seeds in prop::collection::vec(1_u8..=12_u8, 0..=8),
        fetched_seeds in prop::collection::vec(1_u8..=16_u8, 0..=16),
    ) {
        let mut config = ClientDiscoveryConfig::fresh_self_host();
        for &seed in &subscribed_seeds {
            let key = SigningKey::from_bytes(&[seed; 32]).verifying_key().to_bytes();
            config.subscribe(key);
        }

        let mut fetched = Vec::with_capacity(fetched_seeds.len());
        for &seed in &fetched_seeds {
            let Some(list) = make_registry_list(seed) else {
                prop_assert!(false, "failed to publish registry list");
                return Ok(());
            };
            fetched.push(list);
        }

        let resolver = client_resolver(&config, None, fetched.clone());
        let kept_keys: Vec<[u8; 32]> = resolver
            .registries()
            .iter()
            .map(|l| l.list.registry_key)
            .collect();

        // Expected: subscribed_registries filtered to keys present in fetched, preserving order & uniqueness.
        let expected_keys: Vec<[u8; 32]> = config
            .subscribed_registries
            .iter()
            .copied()
            .filter(|k| fetched.iter().any(|l| l.list.registry_key == *k))
            .collect();

        prop_assert_eq!(kept_keys, expected_keys);
    }

    #[test]
    fn facts_state_classifies_absent_verified_and_mismatched_records(
        world_seed in 1_u8..=20_u8,
        op_seed in 21_u8..=40_u8,
        world_name in "[a-zA-Z0-9_-]{1,16}",
        bind_matching_hash in any::<bool>(),
        tamper_sig in any::<bool>(),
        supply_record in any::<bool>(),
    ) {
        let mut record = make_facts(op_seed, &world_name);
        let bound_hash = if bind_matching_hash {
            Some(record.facts.digest_bytes())
        } else {
            Some([0xAB; 32])
        };
        if tamper_sig {
            record.signature[0] ^= 0xFF;
        }

        let Some(ann) = make_announcement(
            world_seed,
            Subject::Endpoint {
                node_id: [8; 32],
                relay: Some("https://relay.example".to_owned()),
            },
            bound_hash,
        ) else {
            prop_assert!(false, "failed to sign announcement");
            return Ok(());
        };

        let supplied = supply_record.then_some(&record);
        let state = facts_state(&ann.announcement, supplied);

        if !supply_record {
            prop_assert_eq!(state.clone(), FactsState::Absent);
            prop_assert!(!state.is_verified());
            prop_assert_eq!(state.disclosure(), FACTS_ABSENT_DISCLOSURE);
        } else if bind_matching_hash && !tamper_sig {
            prop_assert_eq!(&state, &FactsState::Verified(record));
            prop_assert!(state.is_verified());
            prop_assert_eq!(state.disclosure(), FACTS_VERIFIED_DISCLOSURE);
        } else {
            prop_assert_eq!(&state, &FactsState::Mismatched(record));
            prop_assert!(!state.is_verified());
            prop_assert_eq!(state.disclosure(), FACTS_MISMATCH_DISCLOSURE);
        }
    }

    #[test]
    fn plan_join_fails_closed_on_program_and_unverified_facts_required(
        world_seed in 1_u8..=20_u8,
        op_seed in 21_u8..=40_u8,
        facts_required in any::<bool>(),
        provide_valid_facts in any::<bool>(),
        is_program in any::<bool>(),
    ) {
        let rt = tokio::runtime::Builder::new_current_thread().build();
        prop_assert!(rt.is_ok());
        let Ok(rt) = rt else {
            return Ok(());
        };

        let record = make_facts(op_seed, "Harbor");
        let facts_hash = Some(record.facts.digest_bytes());
        let subject = if is_program {
            Subject::Program {
                content_hash: [5; 32],
            }
        } else {
            Subject::Endpoint {
                node_id: [9; 32],
                relay: Some("https://relay.example".to_owned()),
            }
        };
        let Some(invite) = make_announcement(world_seed, subject, facts_hash) else {
            prop_assert!(false, "failed to sign invite");
            return Ok(());
        };

        let world_id = invite.announcement.world_id;
        let mut config = ClientDiscoveryConfig::fresh_self_host();
        config.facts_required = facts_required;
        let supplied_facts = provide_valid_facts.then_some(record);

        let result = rt.block_on(plan_join(
            &config,
            None,
            Vec::new(),
            &mut UnusedHttp,
            &world_id,
            Some(invite),
            supplied_facts,
            NOW,
        ));

        if is_program || (facts_required && !provide_valid_facts) {
            prop_assert!(result.is_err());
        } else {
            prop_assert!(result.is_ok());
            if let Ok(plan) = result {
                prop_assert_eq!(plan.node_id, [9; 32]);
                prop_assert_eq!(plan.facts.is_verified(), provide_valid_facts);
            }
        }
    }
}
