//! Property-based tests for `id_sync::discovery_join` (Run 128 audit, Refs #15646, #18843, #4406).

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

fn make_facts(op_key: &SigningKey, epoch: u64, now: u64) -> SignedWorldFacts {
    SignedWorldFacts::sign(
        WorldFacts {
            format_version: WORLD_FACTS_FORMAT_VERSION,
            hash_algorithm: FACTS_HASH_ALGORITHM.to_owned(),
            world: "harbor-r128".to_owned(),
            operator: ProviderIdentity::from_verifying_key(&op_key.verifying_key()),
            epoch,
            ruleset: "harbor-rules".to_owned(),
            exercised_capabilities: vec!["chat.say".to_owned()],
            persistence_policy: PersistencePolicy::LocalDurable,
            platform_digest: "00".repeat(32),
            issued_at: now,
            expires_at: None,
        },
        op_key,
    )
}

fn make_announcement(
    world_key: &SigningKey,
    node_id: [u8; 32],
    facts_hash: Option<[u8; 32]>,
    now: u64,
) -> Announcement {
    Announcement {
        world_id: world_key.verifying_key().to_bytes(),
        name: "harbor-r128".to_owned(),
        description: "property-tested join path".to_owned(),
        subject: Subject::Endpoint {
            node_id,
            relay: None,
        },
        occupancy: Occupancy::HasRoom,
        tags: vec!["calm".to_owned()],
        visibility: Visibility::Listed,
        issued_at: now.saturating_sub(10),
        expires_at: now.saturating_add(3_600),
        seq: 1,
        facts_hash,
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(96))]

    #[test]
    fn route_for_relay_required_and_disclosure_invariants(
        relay_required in any::<bool>(),
        facts_required in any::<bool>(),
        relay in proptest::option::of("[a-z0-9.:/-]{1,40}"),
    ) {
        let config = ClientDiscoveryConfig {
            subscribed_registries: Vec::new(),
            relay_required,
            facts_required,
        };
        let res = route_for(&config, relay.as_deref());
        if !relay_required {
            let Ok(route) = res else {
                return Err(TestCaseError::fail("direct-allowed mode must always produce a route"));
            };
            prop_assert_eq!(route.clone(), JoinRoute::DirectAllowed { relay });
            prop_assert!(route.opens_direct());
            prop_assert_eq!(route.disclosure(), DIRECT_DISCLOSURE);
        } else {
            match relay {
                Some(expected_relay) => {
                    let Ok(route) = res else {
                        return Err(TestCaseError::fail("relay-required with relay must succeed"));
                    };
                    prop_assert_eq!(route.clone(), JoinRoute::RelayOnly { relay: expected_relay });
                    prop_assert!(!route.opens_direct());
                    prop_assert_eq!(route.disclosure(), RELAY_REQUIRED_DISCLOSURE);
                }
                None => {
                    prop_assert!(res.is_err());
                }
            }
        }
    }

    #[test]
    fn facts_state_verified_mismatched_and_absent_invariants(
        world_seed in any::<[u8; 32]>(),
        op_seed in any::<[u8; 32]>(),
        node_id in any::<[u8; 32]>(),
        epoch in any::<u64>(),
        flip_idx in 0usize..32usize,
        now in 1_000_000u64..2_000_000_000u64,
    ) {
        let world_key = SigningKey::from_bytes(&world_seed);
        let op_key = SigningKey::from_bytes(&op_seed);
        let record = make_facts(&op_key, epoch, now);
        let digest = record.facts.digest_bytes();

        let ann_bound = make_announcement(&world_key, node_id, Some(digest), now);
        let ann_unbound = make_announcement(&world_key, node_id, None, now);

        let absent_bound = facts_state(&ann_bound, None);
        prop_assert_eq!(absent_bound.clone(), FactsState::Absent);
        prop_assert!(!absent_bound.is_verified());
        prop_assert_eq!(absent_bound.disclosure(), FACTS_ABSENT_DISCLOSURE);

        let absent_unbound = facts_state(&ann_unbound, None);
        prop_assert_eq!(absent_unbound, FactsState::Absent);

        let verified = facts_state(&ann_bound, Some(&record));
        prop_assert_eq!(verified.clone(), FactsState::Verified(record.clone()));
        prop_assert!(verified.is_verified());
        prop_assert_eq!(verified.disclosure(), FACTS_VERIFIED_DISCLOSURE);

        let unsolicited = facts_state(&ann_unbound, Some(&record));
        prop_assert_eq!(unsolicited.clone(), FactsState::Mismatched(record.clone()));
        prop_assert!(!unsolicited.is_verified());
        prop_assert_eq!(unsolicited.disclosure(), FACTS_MISMATCH_DISCLOSURE);

        let mut bad_digest = digest;
        if let Some(byte) = bad_digest.get_mut(flip_idx) {
            *byte ^= 0x01;
        }
        let ann_wrong = make_announcement(&world_key, node_id, Some(bad_digest), now);
        let mismatched = facts_state(&ann_wrong, Some(&record));
        prop_assert_eq!(mismatched.clone(), FactsState::Mismatched(record));
        prop_assert!(!mismatched.is_verified());
        prop_assert_eq!(mismatched.disclosure(), FACTS_MISMATCH_DISCLOSURE);
    }

    #[test]
    fn client_discovery_config_subscription_idempotence_and_order(
        keys in proptest::collection::vec(any::<[u8; 32]>(), 0..16),
    ) {
        let mut cfg = ClientDiscoveryConfig::fresh_self_host();
        prop_assert!(cfg.is_invite_only());

        let mut expected_order = Vec::new();
        for key in &keys {
            if !expected_order.contains(key) {
                expected_order.push(*key);
            }
            cfg.subscribe(*key);
        }
        prop_assert_eq!(cfg.subscribed_registries.clone(), expected_order);
        prop_assert_eq!(cfg.is_invite_only(), keys.is_empty());
        for key in &keys {
            prop_assert!(cfg.is_subscribed(key));
        }

        let snapshot = cfg.subscribed_registries.clone();
        for key in &keys {
            cfg.subscribe(*key);
        }
        prop_assert_eq!(cfg.subscribed_registries.clone(), snapshot);

        for key in &keys {
            cfg.unsubscribe(key);
        }
        prop_assert!(cfg.is_invite_only());
        for key in &keys {
            prop_assert!(!cfg.is_subscribed(key));
        }
    }
}
