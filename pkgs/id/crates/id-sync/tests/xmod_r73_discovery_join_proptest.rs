//! Property-based audit suite for `id_sync::discovery_join` (Run 73, Refs #4406).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;
use std::future::Future;

use anyhow::Result;
use ed25519_dalek::SigningKey;
use id_caps::declaration::ProviderIdentity;
use id_caps::world_facts::{
    FACTS_HASH_ALGORITHM, PersistencePolicy, SignedWorldFacts, WORLD_FACTS_FORMAT_VERSION,
    WorldFacts,
};
use id_sync::announcement::{Announcement, Occupancy, SignedAnnouncement, Subject, Visibility};
use id_sync::announcement_relay::RelaySinks;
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

struct EmptyRelays;

impl BridgeHttp for EmptyRelays {
    async fn request(&mut self, _request: HttpRequest) -> Result<HttpResponse> {
        Ok(HttpResponse {
            status: 404,
            headers: Vec::new(),
            body: Vec::new(),
        })
    }
}

fn block_on<F: Future>(future: F) -> F::Output {
    tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap()
        .block_on(future)
}

fn make_facts(operator_seed: [u8; 32], epoch: u64) -> SignedWorldFacts {
    let key = SigningKey::from_bytes(&operator_seed);
    SignedWorldFacts::sign(
        WorldFacts {
            format_version: WORLD_FACTS_FORMAT_VERSION,
            hash_algorithm: FACTS_HASH_ALGORITHM.to_owned(),
            world: "harbor".to_owned(),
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
    subject: Subject,
    visibility: Visibility,
    facts_hash: Option<[u8; 32]>,
    seq: u64,
) -> SignedAnnouncement {
    let key = SigningKey::from_bytes(&world_seed);
    SignedAnnouncement::sign(
        &key,
        Announcement {
            world_id: key.verifying_key().to_bytes(),
            name: "Harbor".to_owned(),
            description: "quiet world".to_owned(),
            subject,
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

fn make_registry(byte: u8) -> SignedRegistryList {
    let mut reg = Registry::new(SigningKey::from_bytes(&[byte; 32]), "curated").unwrap();
    reg.publish(NOW - 10).unwrap()
}

proptest! {
    /// `route_for` enforces `relay_required` strictly, never falling back to direct
    /// when no relay hint is published, and returns exact disclosure strings.
    #[test]
    fn route_for_and_disclosures_enforced_for_all_relay_configs(
        relay_required in any::<bool>(),
        relay_hint in prop::option::of("https://[a-z][a-z0-9-]{1,10}\\.example"),
    ) {
        let mut config = ClientDiscoveryConfig::fresh_self_host();
        config.relay_required = relay_required;

        let res = route_for(&config, relay_hint.as_deref());
        match (relay_required, relay_hint) {
            (true, None) => {
                prop_assert!(res.is_err());
            }
            (true, Some(url)) => {
                let route = res.unwrap();
                prop_assert_eq!(route.clone(), JoinRoute::RelayOnly { relay: url });
                prop_assert!(!route.opens_direct());
                prop_assert_eq!(route.disclosure(), RELAY_REQUIRED_DISCLOSURE);
            }
            (false, maybe_url) => {
                let route = res.unwrap();
                prop_assert_eq!(route.clone(), JoinRoute::DirectAllowed { relay: maybe_url });
                prop_assert!(route.opens_direct());
                prop_assert_eq!(route.disclosure(), DIRECT_DISCLOSURE);
            }
        }
    }

    /// `facts_state` returns `Absent` when no record is supplied, `Verified` only when
    /// both `facts_hash` and operator signature match, and `Mismatched` otherwise.
    #[test]
    fn facts_state_verifies_exact_digest_and_rejects_tampering_or_missing(
        world_seed in any::<[u8; 32]>(),
        op_seed in any::<[u8; 32]>(),
        other_op_seed in any::<[u8; 32]>(),
        node_id in any::<[u8; 32]>(),
        epoch in 1_u64..=10_000_u64,
    ) {
        prop_assume!(op_seed != other_op_seed);
        let record = make_facts(op_seed, epoch);
        let digest = record.facts.digest_bytes();

        let ann_bound = make_announcement(
            world_seed,
            Subject::Endpoint { node_id, relay: None },
            Visibility::Unlisted,
            Some(digest),
            1,
        );
        let ann_unbound = make_announcement(
            world_seed,
            Subject::Endpoint { node_id, relay: None },
            Visibility::Unlisted,
            None,
            2,
        );

        // Absent
        let absent = facts_state(&ann_bound.announcement, None);
        prop_assert_eq!(absent.clone(), FactsState::Absent);
        prop_assert!(!absent.is_verified());
        prop_assert_eq!(absent.disclosure(), FACTS_ABSENT_DISCLOSURE);

        // Verified
        let verified = facts_state(&ann_bound.announcement, Some(&record));
        prop_assert_eq!(verified.clone(), FactsState::Verified(record.clone()));
        prop_assert!(verified.is_verified());
        prop_assert_eq!(verified.disclosure(), FACTS_VERIFIED_DISCLOSURE);

        // Mismatched: unbound announcement + supplied record
        let unbound_mis = facts_state(&ann_unbound.announcement, Some(&record));
        prop_assert_eq!(unbound_mis.clone(), FactsState::Mismatched(record.clone()));
        prop_assert!(!unbound_mis.is_verified());
        prop_assert_eq!(unbound_mis.disclosure(), FACTS_MISMATCH_DISCLOSURE);

        // Mismatched: wrong epoch digest
        let wrong_epoch = make_facts(op_seed, epoch.saturating_add(1));
        let digest_mis = facts_state(&ann_bound.announcement, Some(&wrong_epoch));
        prop_assert_eq!(digest_mis.clone(), FactsState::Mismatched(wrong_epoch));
        prop_assert!(!digest_mis.is_verified());

        // Mismatched: matching digest but forged signature
        let mut forged = record.clone();
        forged.signature = SignedWorldFacts::sign(
            record.facts.clone(),
            &SigningKey::from_bytes(&other_op_seed),
        )
        .signature;
        let sig_mis = facts_state(&ann_bound.announcement, Some(&forged));
        prop_assert_eq!(sig_mis.clone(), FactsState::Mismatched(forged));
        prop_assert!(!sig_mis.is_verified());
    }

    /// `client_resolver` keeps only subscribed registries, deduplicating repeated lists
    /// and preserving the client's subscription order.
    #[test]
    fn client_resolver_filters_and_deduplicates_in_subscription_order(
        sub_bytes in prop::collection::vec(1_u8..=20_u8, 0..=6),
        extra_bytes in prop::collection::vec(21_u8..=40_u8, 0..=4),
    ) {
        let mut unique_subs = Vec::new();
        let mut seen = BTreeSet::new();
        for b in sub_bytes {
            if seen.insert(b) {
                unique_subs.push(b);
            }
        }

        let mut config = ClientDiscoveryConfig::fresh_self_host();
        let mut expected_keys = Vec::new();
        let mut fetched = Vec::new();

        for &b in &extra_bytes {
            fetched.push(make_registry(b));
        }
        // Push subscribed registries in reverse order and duplicated.
        for &b in unique_subs.iter().rev() {
            let list = make_registry(b);
            fetched.push(list.clone());
            fetched.push(list);
        }
        for &b in &unique_subs {
            let key = SigningKey::from_bytes(&[b; 32]).verifying_key().to_bytes();
            config.subscribe(key);
            expected_keys.push(key);
        }

        let resolver = client_resolver(&config, None, fetched);
        let actual_keys: Vec<[u8; 32]> = resolver
            .registries()
            .iter()
            .map(|r| r.list.registry_key)
            .collect();
        prop_assert_eq!(actual_keys, expected_keys);
    }

    /// `plan_join` refuses program announcements, enforces `relay_required` and
    /// `facts_required`, and succeeds with exact `node_id`, `route`, and `facts` when valid.
    #[test]
    fn plan_join_enforces_relay_required_facts_required_and_program_refusal(
        world_seed in any::<[u8; 32]>(),
        op_seed in any::<[u8; 32]>(),
        node_id in any::<[u8; 32]>(),
        content_hash in any::<[u8; 32]>(),
        relay_required in any::<bool>(),
        facts_required in any::<bool>(),
        has_relay in any::<bool>(),
        supply_valid_facts in any::<bool>(),
    ) {
        let world_id = SigningKey::from_bytes(&world_seed).verifying_key().to_bytes();
        let mut config = ClientDiscoveryConfig::fresh_self_host();
        config.relay_required = relay_required;
        config.facts_required = facts_required;

        // Program announcements are always refused.
        let program_ann = make_announcement(
            world_seed,
            Subject::Program { content_hash },
            Visibility::Unlisted,
            None,
            1,
        );
        let prog_res = block_on(plan_join(
            &config,
            Some(RelaySinks::new(["https://pkarr.example"]).unwrap()),
            Vec::new(),
            &mut EmptyRelays,
            &world_id,
            Some(program_ann),
            None,
            NOW,
        ));
        prop_assert!(prog_res.is_err());

        // World endpoint join plan matrix.
        let record = make_facts(op_seed, 1);
        let relay = if has_relay {
            Some("https://relay.example".to_owned())
        } else {
            None
        };
        let invite = make_announcement(
            world_seed,
            Subject::Endpoint {
                node_id,
                relay: relay.clone(),
            },
            Visibility::Unlisted,
            Some(record.facts.digest_bytes()),
            2,
        );
        let supplied = if supply_valid_facts {
            Some(record.clone())
        } else {
            None
        };

        let res = block_on(plan_join(
            &config,
            Some(RelaySinks::new(["https://pkarr.example"]).unwrap()),
            Vec::new(),
            &mut EmptyRelays,
            &world_id,
            Some(invite),
            supplied,
            NOW,
        ));

        let should_succeed = (!relay_required || has_relay) && (!facts_required || supply_valid_facts);
        prop_assert_eq!(res.is_ok(), should_succeed);
        if let Ok(plan) = res {
            prop_assert_eq!(plan.node_id, node_id);
            prop_assert_eq!(plan.facts.is_verified(), supply_valid_facts);
            prop_assert_eq!(plan.route.opens_direct(), !relay_required);
        }
    }
}
