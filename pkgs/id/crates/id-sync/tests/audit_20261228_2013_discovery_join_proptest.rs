#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Property-based and boundary tests for [`id_sync::discovery_join`]
//! (join route policy, pre-join facts state verification, and async `plan_join`).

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
    FACTS_VERIFIED_DISCLOSURE, FactsState, JoinRoute, facts_state, plan_join, route_for,
};
use id_sync::discovery_resolver::Layer;
use id_sync::registry::Registry;
use proptest::prelude::*;

const NOW: u64 = 1_763_500_000;
const RELAY_URL: &str = "https://relay.example";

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

fn make_facts(operator: &SigningKey, epoch: u64) -> SignedWorldFacts {
    SignedWorldFacts::sign(
        WorldFacts {
            format_version: WORLD_FACTS_FORMAT_VERSION,
            hash_algorithm: FACTS_HASH_ALGORITHM.to_owned(),
            world: "harbor".to_owned(),
            operator: ProviderIdentity::from_verifying_key(&operator.verifying_key()),
            epoch,
            ruleset: "harbor-rules".to_owned(),
            exercised_capabilities: vec!["chat".to_owned()],
            persistence_policy: PersistencePolicy::LocalDurable,
            platform_digest: "00".repeat(32),
            issued_at: NOW - 60,
            expires_at: None,
        },
        operator,
    )
}

fn make_announcement(
    world_key: &SigningKey,
    subject: Subject,
    visibility: Visibility,
    seq: u64,
    facts_hash: Option<[u8; 32]>,
) -> SignedAnnouncement {
    SignedAnnouncement::sign(
        world_key,
        Announcement {
            world_id: world_key.verifying_key().to_bytes(),
            name: "Harbor".to_owned(),
            description: "a quiet world".to_owned(),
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

proptest! {
    #[test]
    fn prop_route_for_enforces_relay_required_and_disclosures(
        relay_required in any::<bool>(),
        relay in proptest::option::of(r"https://[a-z]{3,10}\.example"),
    ) {
        let mut config = ClientDiscoveryConfig::fresh_self_host();
        config.relay_required = relay_required;

        let res = route_for(&config, relay.as_deref());
        match (relay_required, relay) {
            (false, relay_opt) => {
                let route = res.unwrap();
                // By reference: `route` is used below (opens_direct) and
                // prop_assert_eq! would move it (E0382).
                prop_assert_eq!(&route, &JoinRoute::DirectAllowed { relay: relay_opt });
                prop_assert!(route.opens_direct());
                prop_assert_eq!(route.disclosure(), DIRECT_DISCLOSURE);
            }
            (true, Some(relay_url)) => {
                let route = res.unwrap();
                prop_assert_eq!(&route, &JoinRoute::RelayOnly { relay: relay_url });
                prop_assert!(!route.opens_direct());
                prop_assert_eq!(route.disclosure(), RELAY_REQUIRED_DISCLOSURE);
            }
            (true, None) => {
                prop_assert!(res.is_err());
            }
        }
    }

    #[test]
    fn prop_facts_state_classifies_verified_mismatched_and_absent(
        world_seed in any::<[u8; 32]>(),
        op_seed in any::<[u8; 32]>(),
        node_id in any::<[u8; 32]>(),
        epoch in any::<u64>(),
    ) {
        let world_key = SigningKey::from_bytes(&world_seed);
        let op_key = SigningKey::from_bytes(&op_seed);
        let mut bad_op_seed = op_seed;
        bad_op_seed[0] ^= 0xFF;
        let bad_op_key = SigningKey::from_bytes(&bad_op_seed);

        let record = make_facts(&op_key, epoch);
        let other = make_facts(&op_key, epoch.wrapping_add(1));

        let bound = make_announcement(
            &world_key,
            Subject::Endpoint {
                node_id,
                relay: Some(RELAY_URL.to_owned()),
            },
            Visibility::Listed,
            1,
            Some(record.facts.digest_bytes()),
        );
        let unbound = make_announcement(
            &world_key,
            Subject::Endpoint {
                node_id,
                relay: Some(RELAY_URL.to_owned()),
            },
            Visibility::Listed,
            2,
            None,
        );

        let verified = facts_state(&bound.announcement, Some(&record));
        prop_assert_eq!(&verified, &FactsState::Verified(record.clone()));
        prop_assert!(verified.is_verified());
        prop_assert_eq!(verified.disclosure(), FACTS_VERIFIED_DISCLOSURE);

        let absent_bound = facts_state(&bound.announcement, None);
        prop_assert_eq!(&absent_bound, &FactsState::Absent);
        prop_assert!(!absent_bound.is_verified());
        prop_assert_eq!(absent_bound.disclosure(), FACTS_ABSENT_DISCLOSURE);

        let absent_unbound = facts_state(&unbound.announcement, None);
        prop_assert_eq!(absent_unbound, FactsState::Absent);

        let mismatch_digest = facts_state(&bound.announcement, Some(&other));
        prop_assert_eq!(&mismatch_digest, &FactsState::Mismatched(other));
        prop_assert!(!mismatch_digest.is_verified());
        prop_assert_eq!(mismatch_digest.disclosure(), FACTS_MISMATCH_DISCLOSURE);

        let mismatch_unbound = facts_state(&unbound.announcement, Some(&record));
        prop_assert_eq!(mismatch_unbound, FactsState::Mismatched(record.clone()));

        let mut forged = record.clone();
        forged.signature = SignedWorldFacts::sign(record.facts, &bad_op_key).signature;
        let mismatch_sig = facts_state(&bound.announcement, Some(&forged));
        prop_assert_eq!(mismatch_sig, FactsState::Mismatched(forged));
    }

    #[test]
    fn prop_plan_join_enforces_subscription_and_facts_required_policy(
        world_seed in any::<[u8; 32]>(),
        reg_seed in any::<[u8; 32]>(),
        op_seed in any::<[u8; 32]>(),
        node_id in any::<[u8; 32]>(),
        facts_required in any::<bool>(),
        supply_facts in any::<bool>(),
    ) {
        let world_key = SigningKey::from_bytes(&world_seed);
        let world_id = world_key.verifying_key().to_bytes();
        let op_key = SigningKey::from_bytes(&op_seed);
        let record = make_facts(&op_key, 1);

        let ann = make_announcement(
            &world_key,
            Subject::Endpoint {
                node_id,
                relay: Some(RELAY_URL.to_owned()),
            },
            Visibility::Listed,
            1,
            Some(record.facts.digest_bytes()),
        );
        let mut reg = Registry::new(SigningKey::from_bytes(&reg_seed), "audit-reg").unwrap();
        reg.include(ann, NOW - 30).unwrap();
        let list = reg.publish(NOW - 10).unwrap();

        let mut config = ClientDiscoveryConfig::fresh_self_host();
        config.subscribe(list.list.registry_key);
        config.facts_required = facts_required;
        let sinks = RelaySinks::new(["https://pkarr.example"]).unwrap();

        let supplied = if supply_facts { Some(record) } else { None };
        let res = block_on(plan_join(
            &config,
            Some(sinks),
            vec![list.clone()],
            &mut EmptyRelays,
            &world_id,
            None,
            supplied,
            NOW,
        ));

        if facts_required && !supply_facts {
            prop_assert!(res.is_err());
        } else {
            let plan = res.unwrap();
            prop_assert_eq!(plan.node_id, node_id);
            prop_assert_eq!(plan.resolution.layer, Layer::Registry(list.list.registry_key));
            prop_assert_eq!(plan.facts.is_verified(), supply_facts);
        }
    }
}

#[test]
fn plan_join_refuses_program_announcement() {
    let world_key = SigningKey::from_bytes(&[9u8; 32]);
    let world_id = world_key.verifying_key().to_bytes();
    let app_ann = make_announcement(
        &world_key,
        Subject::Program {
            content_hash: [4u8; 32],
        },
        Visibility::Listed,
        1,
        None,
    );
    let config = ClientDiscoveryConfig::fresh_self_host();
    let err = block_on(plan_join(
        &config,
        None,
        Vec::new(),
        &mut EmptyRelays,
        &world_id,
        Some(app_ann),
        None,
        NOW,
    ))
    .unwrap_err();
    assert!(err.to_string().contains("program"), "{err}");
}
