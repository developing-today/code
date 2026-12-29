//! Property-based tests for `id_sync::discovery_join`:
//! `route_for` relay-required vs direct-allowed enforcement and disclosures,
//! `facts_state` verified/mismatched/absent state machine and hash binding,
//! and `ClientDiscoveryConfig` subscription invariants.

use ed25519_dalek::SigningKey;
use id_caps::declaration::ProviderIdentity;
use id_caps::world_facts::{
    FACTS_HASH_ALGORITHM, PersistencePolicy, SignedWorldFacts, WORLD_FACTS_FORMAT_VERSION,
    WorldFacts,
};
use id_sync::announcement::{Announcement, Occupancy, Subject, Visibility};
use id_sync::discovery_client::{ClientDiscoveryConfig, RELAY_REQUIRED_DISCLOSURE};
use id_sync::discovery_join::{
    DIRECT_DISCLOSURE, FACTS_ABSENT_DISCLOSURE, FACTS_MISMATCH_DISCLOSURE,
    FACTS_VERIFIED_DISCLOSURE, FactsState, JoinRoute, facts_state, route_for,
};
use proptest::prelude::*;

fn make_announcement(facts_hash: Option<[u8; 32]>) -> Announcement {
    Announcement {
        world_id: [1u8; 32],
        name: "join-world".to_owned(),
        description: "discovery join test".to_owned(),
        subject: Subject::Endpoint {
            node_id: [2u8; 32],
            relay: Some("https://relay.example".to_owned()),
        },
        occupancy: Occupancy::HasRoom,
        tags: vec!["join".to_owned()],
        visibility: Visibility::Listed,
        issued_at: 1_700_000_000,
        expires_at: 1_700_003_600,
        seq: 1,
        facts_hash,
    }
}

fn make_facts(operator_seed: [u8; 32], world: String, epoch: u64) -> SignedWorldFacts {
    let operator = SigningKey::from_bytes(&operator_seed);
    SignedWorldFacts::sign(
        WorldFacts {
            format_version: WORLD_FACTS_FORMAT_VERSION,
            hash_algorithm: FACTS_HASH_ALGORITHM.to_owned(),
            world,
            operator: ProviderIdentity::from_verifying_key(&operator.verifying_key()),
            epoch,
            ruleset: "default-rules".to_owned(),
            exercised_capabilities: vec!["chat.say".to_owned()],
            persistence_policy: PersistencePolicy::LocalDurable,
            platform_digest: "00".repeat(32),
            issued_at: 1_700_000_000,
            expires_at: None,
        },
        &operator,
    )
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn route_for_enforces_relay_required_and_honest_disclosures(
        relay_hint in prop::option::of("https://[a-z]{3,10}\\.example"),
        relay_required in any::<bool>(),
        facts_required in any::<bool>(),
    ) {
        let cfg = ClientDiscoveryConfig {
            subscribed_registries: Vec::new(),
            relay_required,
            facts_required,
        };
        let res = route_for(&cfg, relay_hint.as_deref());
        match (relay_required, relay_hint) {
            (true, None) => {
                prop_assert!(res.is_err(), "relay-required without relay hint must fail closed");
            }
            (true, Some(url)) => {
                let route = match res {
                    Ok(r) => r,
                    Err(err) => return Err(TestCaseError::fail(format!("route_for failed: {err:#}"))),
                };
                prop_assert_eq!(&route, &JoinRoute::RelayOnly { relay: url });
                prop_assert!(!route.opens_direct());
                prop_assert_eq!(route.disclosure(), RELAY_REQUIRED_DISCLOSURE);
            }
            (false, hint) => {
                let route = match res {
                    Ok(r) => r,
                    Err(err) => return Err(TestCaseError::fail(format!("route_for failed: {err:#}"))),
                };
                prop_assert_eq!(&route, &JoinRoute::DirectAllowed { relay: hint });
                prop_assert!(route.opens_direct());
                prop_assert_eq!(route.disclosure(), DIRECT_DISCLOSURE);
            }
        }
    }

    #[test]
    fn facts_state_distinguishes_verified_mismatched_and_absent(
        operator_seed in any::<[u8; 32]>(),
        wrong_hash in any::<[u8; 32]>(),
        world_name in "[a-z][a-z0-9-]{1,16}",
        epoch in 1u64..10_000,
    ) {
        let record = make_facts(operator_seed, world_name, epoch);
        let digest = record.facts.digest_bytes();
        prop_assume!(wrong_hash != digest);

        // Absent when no facts supplied, regardless of whether announcement binds a hash.
        let ann_bound = make_announcement(Some(digest));
        let absent_bound = facts_state(&ann_bound, None);
        prop_assert_eq!(absent_bound.clone(), FactsState::Absent);
        prop_assert!(!absent_bound.is_verified());
        prop_assert_eq!(absent_bound.disclosure(), FACTS_ABSENT_DISCLOSURE);

        let ann_unbound = make_announcement(None);
        let absent_unbound = facts_state(&ann_unbound, None);
        prop_assert_eq!(absent_unbound, FactsState::Absent);

        // Verified when digest matches and operator signature verifies.
        let verified = facts_state(&ann_bound, Some(&record));
        prop_assert!(verified.is_verified());
        prop_assert_eq!(verified.disclosure(), FACTS_VERIFIED_DISCLOSURE);

        // Mismatched when announcement binds no hash or a different hash.
        let mismatch_unbound = facts_state(&ann_unbound, Some(&record));
        prop_assert!(!mismatch_unbound.is_verified());
        prop_assert!(matches!(mismatch_unbound, FactsState::Mismatched(_)));
        prop_assert_eq!(mismatch_unbound.disclosure(), FACTS_MISMATCH_DISCLOSURE);

        let ann_wrong = make_announcement(Some(wrong_hash));
        let mismatch_wrong = facts_state(&ann_wrong, Some(&record));
        prop_assert!(matches!(mismatch_wrong, FactsState::Mismatched(_)));

        // Mismatched when operator signature is corrupted even if hash matches.
        let mut tampered = record;
        tampered.signature[0] ^= 0xFF;
        let mismatch_sig = facts_state(&ann_bound, Some(&tampered));
        prop_assert!(matches!(mismatch_sig, FactsState::Mismatched(_)));
    }

    #[test]
    fn client_discovery_config_subscribe_deduplicates_and_preserves_order(
        keys in prop::collection::vec(any::<[u8; 32]>(), 0..10),
    ) {
        let mut cfg = ClientDiscoveryConfig::fresh_self_host();
        prop_assert!(cfg.subscribed_registries.is_empty());

        let mut expected = Vec::new();
        for k in &keys {
            cfg.subscribe(*k);
            if !expected.contains(k) {
                expected.push(*k);
            }
        }
        prop_assert_eq!(&cfg.subscribed_registries, &expected);

        if let Some(first) = expected.first().copied() {
            cfg.unsubscribe(&first);
            prop_assert!(!cfg.subscribed_registries.contains(&first));
        }
    }
}
