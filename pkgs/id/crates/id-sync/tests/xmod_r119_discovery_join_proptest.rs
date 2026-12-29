//! Property-based tests for `id_sync::discovery_join` (Run 119 audit).
//!
//! Covers route policy enforcement (`route_for`), pre-join facts hash and
//! signature verification (`facts_state`), registry subscription filtering
//! (`client_resolver`), and end-to-end join policy gates (`plan_join`).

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
    ) -> impl Future<Output = Result<HttpResponse>> + Send {
        std::future::ready(Ok(HttpResponse {
            status: 404,
            headers: Vec::new(),
            body: Vec::new(),
        }))
    }
}

fn build_facts_record(operator_seed: [u8; 32], world: &str, epoch: u64) -> SignedWorldFacts {
    let key = SigningKey::from_bytes(&operator_seed);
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
            issued_at: NOW.saturating_sub(60),
            expires_at: None,
        },
        &key,
    )
}

fn build_announcement(
    world_seed: [u8; 32],
    subject: Subject,
    visibility: Visibility,
    seq: u64,
    facts_hash: Option<[u8; 32]>,
) -> Result<SignedAnnouncement> {
    let key = SigningKey::from_bytes(&world_seed);
    let world_id = key.verifying_key().to_bytes();
    SignedAnnouncement::sign(
        &key,
        Announcement {
            world_id,
            name: "AuditWorld".to_owned(),
            description: "property test world".to_owned(),
            subject,
            occupancy: Occupancy::HasRoom,
            tags: Vec::new(),
            visibility,
            issued_at: NOW.saturating_sub(60),
            expires_at: NOW.saturating_add(3_600),
            seq,
            facts_hash,
        },
    )
}

fn build_registry_list(reg_seed: [u8; 32]) -> Result<SignedRegistryList> {
    let mut reg = Registry::new(SigningKey::from_bytes(&reg_seed), "audit-registry")?;
    reg.publish(NOW.saturating_sub(10))
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    /// `route_for` permits direct routes iff `relay_required` is false, refuses
    /// relay-required joins when no relay is published, and returns exact
    /// disclosure strings for every route variant.
    #[test]
    fn route_for_enforces_relay_required_and_disclosures(
        relay_required in any::<bool>(),
        relay in prop::option::of("https://[a-z0-9]{1,12}\\.relay\\.example"),
    ) {
        let mut config = ClientDiscoveryConfig::fresh_self_host();
        config.relay_required = relay_required;

        let outcome = route_for(&config, relay.as_deref());
        match (relay_required, relay) {
            (false, r) => {
                let Ok(route) = outcome else {
                    prop_assert!(false, "direct-allowed config must always yield a route");
                    return Ok(());
                };
                prop_assert_eq!(&route, &JoinRoute::DirectAllowed { relay: r });
                prop_assert!(route.opens_direct());
                prop_assert_eq!(route.disclosure(), DIRECT_DISCLOSURE);
            }
            (true, Some(r)) => {
                let Ok(route) = outcome else {
                    prop_assert!(false, "relay-required with published relay must succeed");
                    return Ok(());
                };
                prop_assert_eq!(&route, &JoinRoute::RelayOnly { relay: r });
                prop_assert!(!route.opens_direct());
                prop_assert_eq!(route.disclosure(), RELAY_REQUIRED_DISCLOSURE);
            }
            (true, None) => {
                prop_assert!(outcome.is_err());
            }
        }
    }

    /// `facts_state` returns `Absent` when no record is supplied, `Verified`
    /// only when both `facts_hash` matches and the operator signature verifies,
    /// and `Mismatched` on hash mismatch, unbound hash, or signature tampering.
    #[test]
    fn facts_state_verifies_hash_and_signature_binding(
        world_seed in any::<[u8; 32]>(),
        operator_seed in any::<[u8; 32]>(),
        world_name in "[a-zA-Z0-9_-]{1,24}",
        epoch in 1u64..=10_000,
        flip_idx in 0usize..64,
        flip_mask in 1u8..=u8::MAX,
        hash_flip_idx in 0usize..32,
    ) {
        let record = build_facts_record(operator_seed, &world_name, epoch);
        let digest = record.facts.digest_bytes();

        let Ok(bound) = build_announcement(
            world_seed,
            Subject::Endpoint {
                node_id: [1u8; 32],
                relay: Some("https://relay.example".to_owned()),
            },
            Visibility::Unlisted,
            1,
            Some(digest),
        ) else {
            prop_assert!(false, "valid announcement must sign");
            return Ok(());
        };

        // Absent record always yields FactsState::Absent.
        let absent = facts_state(&bound.announcement, None);
        prop_assert_eq!(&absent, &FactsState::Absent);
        prop_assert!(!absent.is_verified());
        prop_assert_eq!(absent.disclosure(), FACTS_ABSENT_DISCLOSURE);

        // Exact matching record verifies.
        let verified = facts_state(&bound.announcement, Some(&record));
        prop_assert_eq!(&verified, &FactsState::Verified(record.clone()));
        prop_assert!(verified.is_verified());
        prop_assert_eq!(verified.disclosure(), FACTS_VERIFIED_DISCLOSURE);

        // Tampered signature must yield Mismatched even when digest matches.
        let mut forged = record.clone();
        forged.signature[flip_idx] ^= flip_mask;
        let forged_state = facts_state(&bound.announcement, Some(&forged));
        prop_assert_eq!(&forged_state, &FactsState::Mismatched(forged));
        prop_assert!(!forged_state.is_verified());
        prop_assert_eq!(forged_state.disclosure(), FACTS_MISMATCH_DISCLOSURE);

        // Wrong bound hash must yield Mismatched.
        let mut wrong_hash = digest;
        wrong_hash[hash_flip_idx] ^= flip_mask;
        let mut wrong_ann = bound.announcement.clone();
        wrong_ann.facts_hash = Some(wrong_hash);
        let wrong_state = facts_state(&wrong_ann, Some(&record));
        prop_assert_eq!(&wrong_state, &FactsState::Mismatched(record.clone()));
        prop_assert!(!wrong_state.is_verified());

        // Unbound announcement (facts_hash = None) with supplied record yields Mismatched.
        wrong_ann.facts_hash = None;
        let unbound_state = facts_state(&wrong_ann, Some(&record));
        prop_assert_eq!(&unbound_state, &FactsState::Mismatched(record));
    }

    /// `client_resolver` retains only subscribed registries in subscription
    /// order without duplicates, and `plan_join` enforces `Subject::Program`,
    /// `relay_required`, and `facts_required` policy gates.
    #[test]
    fn client_resolver_filters_and_plan_join_enforces_policy_gates(
        world_seed in any::<[u8; 32]>(),
        operator_seed in any::<[u8; 32]>(),
        node_id in any::<[u8; 32]>(),
        reg_a_byte in 1u8..=80,
        reg_b_byte in 81u8..=160,
        reg_c_byte in 161u8..=250,
    ) {
        let Ok(list_a) = build_registry_list([reg_a_byte; 32]) else {
            prop_assert!(false, "registry A must publish");
            return Ok(());
        };
        let Ok(list_b) = build_registry_list([reg_b_byte; 32]) else {
            prop_assert!(false, "registry B must publish");
            return Ok(());
        };
        let Ok(list_c) = build_registry_list([reg_c_byte; 32]) else {
            prop_assert!(false, "registry C must publish");
            return Ok(());
        };

        // Subscribe to [C, A]; ignore B and drop duplicate A.
        let mut cfg = ClientDiscoveryConfig::fresh_self_host();
        cfg.subscribe(list_c.list.registry_key);
        cfg.subscribe(list_a.list.registry_key);
        let resolver = client_resolver(
            &cfg,
            None,
            vec![list_a.clone(), list_b, list_c.clone(), list_a.clone()],
        );
        prop_assert_eq!(resolver.registries(), &[list_c, list_a]);

        let Ok(rt) = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
        else {
            prop_assert!(false, "tokio runtime must build");
            return Ok(());
        };

        let record = build_facts_record(operator_seed, "AuditWorld", 7);
        let digest = record.facts.digest_bytes();
        let Ok(invite_ok) = build_announcement(
            world_seed,
            Subject::Endpoint {
                node_id,
                relay: Some("https://relay.example".to_owned()),
            },
            Visibility::Unlisted,
            2,
            Some(digest),
        ) else {
            prop_assert!(false, "endpoint announcement must sign");
            return Ok(());
        };
        let world_id = invite_ok.announcement.world_id;

        let Ok(program_ann) = build_announcement(
            world_seed,
            Subject::Program {
                content_hash: node_id,
            },
            Visibility::Unlisted,
            3,
            Some(digest),
        ) else {
            prop_assert!(false, "program announcement must sign");
            return Ok(());
        };

        // Program announcements are refused.
        let prog_res = rt.block_on(plan_join(
            &ClientDiscoveryConfig::fresh_self_host(),
            None,
            Vec::new(),
            &mut EmptyRelays,
            &world_id,
            Some(program_ann),
            Some(record.clone()),
            NOW,
        ));
        prop_assert!(prog_res.is_err());

        // Strict config (relay_required + facts_required): absent facts refused,
        // verified facts + relay succeeds.
        let strict = ClientDiscoveryConfig::fresh_self_host()
            .with_relay_required(true)
            .with_facts_required(true);

        let absent_res = rt.block_on(plan_join(
            &strict,
            None,
            Vec::new(),
            &mut EmptyRelays,
            &world_id,
            Some(invite_ok.clone()),
            None,
            NOW,
        ));
        prop_assert!(absent_res.is_err());

        let joined = rt.block_on(plan_join(
            &strict,
            None,
            Vec::new(),
            &mut EmptyRelays,
            &world_id,
            Some(invite_ok),
            Some(record.clone()),
            NOW,
        ));
        let Ok(plan) = joined else {
            prop_assert!(false, "strict join with relay and verified facts must succeed");
            return Ok(());
        };
        prop_assert_eq!(plan.resolution.layer, Layer::Invite);
        prop_assert_eq!(plan.node_id, node_id);
        prop_assert!(!plan.route.opens_direct());
        prop_assert_eq!(plan.facts, FactsState::Verified(record));
    }
}
