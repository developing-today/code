#![allow(clippy::unwrap_used, clippy::expect_used)]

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
    FACTS_VERIFIED_DISCLOSURE, FactsState, JoinRoute, client_resolver, facts_state, route_for,
};
use id_sync::registry::Registry;
use proptest::prelude::*;

fn make_announcement(world_id: [u8; 32], facts_hash: Option<[u8; 32]>) -> Announcement {
    Announcement {
        world_id,
        name: "Harbor".to_owned(),
        description: "proptest world".to_owned(),
        subject: Subject::Endpoint {
            node_id: [9; 32],
            relay: Some("https://relay.example.net/".to_owned()),
        },
        occupancy: Occupancy::HasRoom,
        tags: Vec::new(),
        visibility: Visibility::Listed,
        issued_at: 1_763_500_000,
        expires_at: 1_763_503_600,
        seq: 1,
        facts_hash,
    }
}

fn make_facts(key: &SigningKey, world: String, epoch: u64, ruleset: String) -> SignedWorldFacts {
    SignedWorldFacts::sign(
        WorldFacts {
            format_version: WORLD_FACTS_FORMAT_VERSION,
            hash_algorithm: FACTS_HASH_ALGORITHM.to_owned(),
            world,
            operator: ProviderIdentity::from_verifying_key(&key.verifying_key()),
            epoch,
            ruleset,
            exercised_capabilities: vec!["chat".to_owned()],
            persistence_policy: PersistencePolicy::LocalDurable,
            platform_digest: "00".repeat(32),
            issued_at: 1_763_500_000,
            expires_at: None,
        },
        key,
    )
}

proptest! {
    #[test]
    fn route_for_enforces_relay_required_and_disclosure_contract(
        relay_required in any::<bool>(),
        relay in prop::option::of("[a-z]{1,8}".prop_map(|s| format!("https://{s}.relay.example.net/"))),
    ) {
        let mut config = ClientDiscoveryConfig::fresh_self_host();
        config.relay_required = relay_required;

        let res = route_for(&config, relay.as_deref());
        match (relay_required, relay) {
            (false, r) => {
                let route = res.unwrap();
                prop_assert_eq!(&route, &JoinRoute::DirectAllowed { relay: r });
                prop_assert!(route.opens_direct());
                prop_assert_eq!(route.disclosure(), DIRECT_DISCLOSURE);
            }
            (true, Some(r)) => {
                let route = res.unwrap();
                prop_assert_eq!(&route, &JoinRoute::RelayOnly { relay: r });
                prop_assert!(!route.opens_direct());
                prop_assert_eq!(route.disclosure(), RELAY_REQUIRED_DISCLOSURE);
            }
            (true, None) => {
                prop_assert!(res.is_err());
            }
        }
    }

    #[test]
    fn facts_state_verifies_only_matching_hash_and_valid_signature(
        op_seed in any::<[u8; 32]>(),
        world_id in any::<[u8; 32]>(),
        world_name in "[a-zA-Z0-9_-]{1,24}",
        ruleset in "[a-z0-9_-]{1,24}",
        epoch in any::<u64>(),
        other_hash in any::<[u8; 32]>(),
        sig_idx in 0_usize..64,
        bit_mask in 1_u8..=u8::MAX,
    ) {
        let key = SigningKey::from_bytes(&op_seed);
        let record = make_facts(&key, world_name, epoch, ruleset);
        let digest = record.facts.digest_bytes();

        // Absent always yields FactsState::Absent.
        let ann_bound = make_announcement(world_id, Some(digest));
        let absent = facts_state(&ann_bound, None);
        prop_assert_eq!(&absent, &FactsState::Absent);
        prop_assert!(!absent.is_verified());
        prop_assert_eq!(absent.disclosure(), FACTS_ABSENT_DISCLOSURE);

        // Matching hash + valid signature yields Verified.
        let verified = facts_state(&ann_bound, Some(&record));
        prop_assert_eq!(&verified, &FactsState::Verified(record.clone()));
        prop_assert!(verified.is_verified());
        prop_assert_eq!(verified.disclosure(), FACTS_VERIFIED_DISCLOSURE);

        // Unbound announcement + supplied record yields Mismatched.
        let ann_unbound = make_announcement(world_id, None);
        let unbound_state = facts_state(&ann_unbound, Some(&record));
        prop_assert_eq!(&unbound_state, &FactsState::Mismatched(record.clone()));
        prop_assert!(!unbound_state.is_verified());
        prop_assert_eq!(unbound_state.disclosure(), FACTS_MISMATCH_DISCLOSURE);

        // Wrong bound hash yields Mismatched.
        if other_hash != digest {
            let ann_wrong = make_announcement(world_id, Some(other_hash));
            let wrong_state = facts_state(&ann_wrong, Some(&record));
            prop_assert_eq!(&wrong_state, &FactsState::Mismatched(record.clone()));
            prop_assert!(!wrong_state.is_verified());
        }

        // Tampered signature yields Mismatched even when hash matches.
        let mut forged = record;
        forged.signature[sig_idx] ^= bit_mask;
        let forged_state = facts_state(&ann_bound, Some(&forged));
        prop_assert_eq!(&forged_state, &FactsState::Mismatched(forged));
        prop_assert!(!forged_state.is_verified());
        prop_assert_eq!(forged_state.disclosure(), FACTS_MISMATCH_DISCLOSURE);
    }

    #[test]
    fn client_resolver_filters_and_orders_registries_by_subscription(
        sub_indices in prop::collection::vec(0_usize..5, 0..=6),
        fetch_indices in prop::collection::vec(0_usize..5, 0..=8),
    ) {
        let lists: Vec<_> = (0_u8..5)
            .map(|i| {
                let mut reg = Registry::new(
                    SigningKey::from_bytes(&[i + 1; 32]),
                    format!("reg-{i}"),
                )
                .unwrap();
                reg.publish(1_763_500_000).unwrap()
            })
            .collect();

        let mut config = ClientDiscoveryConfig::fresh_self_host();
        for &idx in &sub_indices {
            config.subscribe(lists[idx].list.registry_key);
        }

        let fetched: Vec<_> = fetch_indices.iter().map(|&idx| lists[idx].clone()).collect();
        let resolver = client_resolver(&config, None, fetched.clone());
        let chosen = resolver.registries();

        // Expected: subscribed keys in subscription order, keeping at most one fetched list per key.
        let mut expected_keys = Vec::new();
        for key in &config.subscribed_registries {
            if fetched.iter().any(|l| l.list.registry_key == *key) {
                expected_keys.push(*key);
            }
        }
        let actual_keys: Vec<[u8; 32]> = chosen.iter().map(|l| l.list.registry_key).collect();
        prop_assert_eq!(actual_keys, expected_keys);
    }
}
