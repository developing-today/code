//! Property-based tests for `id_sync::discovery_join` (#15646, #6287, #18843, #18908, #4406).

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
        world_id: [7; 32],
        name: "Harbor".to_owned(),
        description: "a quiet world".to_owned(),
        subject: Subject::Endpoint {
            node_id: [8; 32],
            relay: Some("https://relay.example".to_owned()),
        },
        occupancy: Occupancy::HasRoom,
        tags: Vec::new(),
        visibility: Visibility::Listed,
        issued_at: 1_763_499_940,
        expires_at: 1_763_503_600,
        seq: 1,
        facts_hash,
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn proptest_route_for_relay_required_policy_and_disclosure(
        relay_required in any::<bool>(),
        relay_opt in proptest::option::of("https://relay-[a-z0-9]{1,12}\\.example"),
    ) {
        let config = ClientDiscoveryConfig {
            subscribed_registries: Vec::new(),
            relay_required,
            facts_required: false,
        };
        let result = route_for(&config, relay_opt.as_deref());
        if !relay_required {
            let Ok(route) = result else {
                prop_assert!(false, "direct-allowed config must always produce a route");
                return Ok(());
            };
            prop_assert_eq!(&route, &JoinRoute::DirectAllowed { relay: relay_opt });
            prop_assert!(route.opens_direct());
            prop_assert_eq!(route.disclosure(), DIRECT_DISCLOSURE);
        } else if let Some(relay_url) = relay_opt {
            let Ok(route) = result else {
                prop_assert!(false, "relay-required config with relay must succeed");
                return Ok(());
            };
            prop_assert_eq!(&route, &JoinRoute::RelayOnly { relay: relay_url });
            prop_assert!(!route.opens_direct());
            prop_assert_eq!(route.disclosure(), RELAY_REQUIRED_DISCLOSURE);
        } else {
            prop_assert!(result.is_err());
        }
    }

    #[test]
    fn proptest_facts_state_verified_mismatched_and_absent_invariants(
        operator_seed in any::<[u8; 32]>(),
        wrong_hash in any::<[u8; 32]>(),
        world_suffix in "[a-z0-9_-]{1,12}",
        epoch in 1u64..=10_000u64,
        issued_at in 1u64..=2_000_000_000u64,
    ) {
        let key = SigningKey::from_bytes(&operator_seed);
        let facts = WorldFacts {
            format_version: WORLD_FACTS_FORMAT_VERSION,
            hash_algorithm: FACTS_HASH_ALGORITHM.to_owned(),
            world: format!("world-{world_suffix}"),
            operator: ProviderIdentity::from_verifying_key(&key.verifying_key()),
            epoch,
            ruleset: "harbor-rules".to_owned(),
            exercised_capabilities: vec!["chat".to_owned()],
            persistence_policy: PersistencePolicy::LocalDurable,
            platform_digest: "00".repeat(32),
            issued_at,
            expires_at: None,
        };
        let signed = SignedWorldFacts::sign(facts, &key);
        let digest = signed.facts.digest_bytes();

        // Absent when no facts record is supplied.
        let ann_bound = make_announcement(Some(digest));
        let absent = facts_state(&ann_bound, None);
        prop_assert_eq!(&absent, &FactsState::Absent);
        prop_assert!(!absent.is_verified());
        prop_assert_eq!(absent.disclosure(), FACTS_ABSENT_DISCLOSURE);

        // Verified when bound hash matches and signature verifies.
        let verified = facts_state(&ann_bound, Some(&signed));
        prop_assert_eq!(&verified, &FactsState::Verified(signed.clone()));
        prop_assert!(verified.is_verified());
        prop_assert_eq!(verified.disclosure(), FACTS_VERIFIED_DISCLOSURE);

        // Mismatched when announcement binds no facts_hash.
        let ann_unbound = make_announcement(None);
        let unbound_res = facts_state(&ann_unbound, Some(&signed));
        prop_assert_eq!(&unbound_res, &FactsState::Mismatched(signed.clone()));
        prop_assert!(!unbound_res.is_verified());
        prop_assert_eq!(unbound_res.disclosure(), FACTS_MISMATCH_DISCLOSURE);

        // Mismatched when announcement binds a different hash.
        if wrong_hash != digest {
            let ann_wrong = make_announcement(Some(wrong_hash));
            let wrong_res = facts_state(&ann_wrong, Some(&signed));
            prop_assert_eq!(&wrong_res, &FactsState::Mismatched(signed));
            prop_assert!(!wrong_res.is_verified());
            prop_assert_eq!(wrong_res.disclosure(), FACTS_MISMATCH_DISCLOSURE);
        }
    }

    #[test]
    fn proptest_join_route_and_facts_disclosures_are_distinct_and_non_empty(
        relay in "https://[a-z0-9]{1,12}\\.example",
        opt_relay in proptest::option::of("https://[a-z0-9]{1,12}\\.example"),
    ) {
        let r_only = JoinRoute::RelayOnly { relay };
        let d_allowed = JoinRoute::DirectAllowed { relay: opt_relay };
        prop_assert_ne!(r_only.opens_direct(), d_allowed.opens_direct());
        prop_assert_ne!(r_only.disclosure(), d_allowed.disclosure());
        prop_assert!(!r_only.disclosure().is_empty());
        prop_assert!(!d_allowed.disclosure().is_empty());

        prop_assert_ne!(FACTS_VERIFIED_DISCLOSURE, FACTS_MISMATCH_DISCLOSURE);
        prop_assert_ne!(FACTS_VERIFIED_DISCLOSURE, FACTS_ABSENT_DISCLOSURE);
        prop_assert_ne!(FACTS_MISMATCH_DISCLOSURE, FACTS_ABSENT_DISCLOSURE);
        prop_assert!(!FACTS_VERIFIED_DISCLOSURE.is_empty());
        prop_assert!(!FACTS_MISMATCH_DISCLOSURE.is_empty());
        prop_assert!(!FACTS_ABSENT_DISCLOSURE.is_empty());
    }
}
