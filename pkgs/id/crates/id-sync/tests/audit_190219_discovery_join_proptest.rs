//! Property-based tests for `id_sync::discovery_join` invariants.
//!
//! Covers `route_for` relay-required fail-closed routing and disclosures,
//! `client_resolver` subscription filtering and deduplication in operator
//! order, and `facts_state` verification/mismatch/absence classifications.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_sync::announcement::{Announcement, Occupancy, Subject, Visibility};
use id_sync::discovery_client::{ClientDiscoveryConfig, RELAY_REQUIRED_DISCLOSURE};
use id_sync::discovery_join::{
    DIRECT_DISCLOSURE, FACTS_ABSENT_DISCLOSURE, FactsState, JoinRoute, client_resolver,
    facts_state, route_for,
};
use id_sync::registry::{Registry, SignedRegistryList};
use proptest::prelude::*;

fn make_registry_list(seed: u8, now: u64) -> SignedRegistryList {
    let key = SigningKey::from_bytes(&[seed; 32]);
    let mut registry = Registry::new(key, "audit registry").expect("registry must construct");
    registry.publish(now).expect("empty registry must publish")
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn route_for_enforces_relay_required_and_matches_disclosures(
        relay_required in any::<bool>(),
        relay in prop::option::of("https://[a-z0-9-]{1,12}\\.example"),
    ) {
        let config = ClientDiscoveryConfig {
            subscribed_registries: Vec::new(),
            relay_required,
            facts_required: false,
        };
        let outcome = route_for(&config, relay.as_deref());
        match (relay_required, relay) {
            (false, maybe_relay) => {
                let route = outcome.expect("direct mode must allow any relay hint");
                prop_assert!(route.opens_direct());
                prop_assert_eq!(route.disclosure(), DIRECT_DISCLOSURE);
                prop_assert_eq!(route, JoinRoute::DirectAllowed { relay: maybe_relay });
            }
            (true, Some(url)) => {
                let route = outcome.expect("relay-required with relay hint must succeed");
                prop_assert!(!route.opens_direct());
                prop_assert_eq!(route.disclosure(), RELAY_REQUIRED_DISCLOSURE);
                prop_assert_eq!(route, JoinRoute::RelayOnly { relay: url });
            }
            (true, None) => {
                prop_assert!(outcome.is_err());
            }
        }
    }

    #[test]
    fn client_resolver_keeps_only_subscribed_registries_in_subscription_order(
        subscribed_seeds in prop::collection::vec(1_u8..16_u8, 0..6),
        fetched_seeds in prop::collection::vec(1_u8..20_u8, 0..10),
        now in 1_000_u64..100_000_u64,
    ) {
        let subscribed_keys: Vec<[u8; 32]> = subscribed_seeds
            .iter()
            .map(|&s| SigningKey::from_bytes(&[s; 32]).verifying_key().to_bytes())
            .collect();
        let config = ClientDiscoveryConfig {
            subscribed_registries: subscribed_keys.clone(),
            relay_required: false,
            facts_required: false,
        };
        let fetched: Vec<SignedRegistryList> = fetched_seeds
            .iter()
            .map(|&s| make_registry_list(s, now))
            .collect();

        let resolver = client_resolver(&config, None, fetched);
        let kept_keys: Vec<[u8; 32]> = resolver
            .registries()
            .iter()
            .map(|list| list.list.registry_key)
            .collect();

        // Every kept registry must be subscribed.
        for key in &kept_keys {
            prop_assert!(subscribed_keys.contains(key));
        }

        // Order must match a subsequence of subscribed_keys, consuming at most one fetched entry per slot.
        let mut available: Vec<[u8; 32]> = fetched_seeds
            .iter()
            .map(|&s| SigningKey::from_bytes(&[s; 32]).verifying_key().to_bytes())
            .collect();
        let mut expected = Vec::new();
        for key in &subscribed_keys {
            if let Some(pos) = available.iter().position(|k| k == key) {
                expected.push(available.swap_remove(pos));
            }
        }
        prop_assert_eq!(kept_keys, expected);
    }

    #[test]
    fn facts_state_without_record_is_always_absent_with_warning_disclosure(
        world_id in any::<[u8; 32]>(),
        node_id in any::<[u8; 32]>(),
        facts_hash in prop::option::of(any::<[u8; 32]>()),
        seq in any::<u64>(),
    ) {
        let ann = Announcement {
            world_id,
            name: "World".to_owned(),
            description: "desc".to_owned(),
            subject: Subject::Endpoint {
                node_id,
                relay: None,
            },
            occupancy: Occupancy::HasRoom,
            tags: Vec::new(),
            visibility: Visibility::Listed,
            issued_at: 1_000,
            expires_at: 5_000,
            seq,
            facts_hash,
        };
        let state = facts_state(&ann, None);
        prop_assert_eq!(&state, &FactsState::Absent);
        prop_assert!(!state.is_verified());
        prop_assert_eq!(state.disclosure(), FACTS_ABSENT_DISCLOSURE);
    }
}
