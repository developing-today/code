//! Property-based tests for `id_sync::discovery_join` (#4406, #15646, #18843).
//!
//! Covers `route_for` relay-required fail-closed enforcement and UI disclosures,
//! `facts_state` absent-record warning invariants regardless of bound `facts_hash`,
//! and `ClientDiscoveryConfig` subscription and direct-connection invariants.

use id_sync::announcement::{Announcement, Occupancy, Subject, Visibility};
use id_sync::discovery_client::{ClientDiscoveryConfig, RELAY_REQUIRED_DISCLOSURE};
use id_sync::discovery_join::{
    DIRECT_DISCLOSURE, FACTS_ABSENT_DISCLOSURE, FactsState, JoinRoute, facts_state, route_for,
};
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn route_for_enforces_relay_required_and_disclosures(
        relay_required in any::<bool>(),
        facts_required in any::<bool>(),
        relay in prop::option::of("https://relay-[a-z0-9]{1,12}\\.example"),
    ) {
        let config = ClientDiscoveryConfig::fresh_self_host()
            .with_relay_required(relay_required)
            .with_facts_required(facts_required);
        prop_assert_eq!(config.allows_direct_connections(), !relay_required);

        let result = route_for(&config, relay.as_deref());
        match (relay_required, relay) {
            (false, r) => {
                let Ok(route) = result else {
                    prop_assert!(false, "direct-allowed config must always yield a route");
                    return Ok(());
                };
                prop_assert_eq!(&route, &JoinRoute::DirectAllowed { relay: r });
                prop_assert!(route.opens_direct());
                prop_assert_eq!(route.disclosure(), DIRECT_DISCLOSURE);
            }
            (true, Some(r)) => {
                let Ok(route) = result else {
                    prop_assert!(false, "relay-required config with a relay must succeed");
                    return Ok(());
                };
                prop_assert_eq!(&route, &JoinRoute::RelayOnly { relay: r });
                prop_assert!(!route.opens_direct());
                prop_assert_eq!(route.disclosure(), RELAY_REQUIRED_DISCLOSURE);
            }
            (true, None) => {
                prop_assert!(result.is_err());
            }
        }
    }

    #[test]
    fn facts_state_returns_absent_with_warning_when_no_record_supplied(
        world_id in any::<[u8; 32]>(),
        node_id in any::<[u8; 32]>(),
        facts_hash in prop::option::of(any::<[u8; 32]>()),
        issued_at in 1u64..=2_000_000_000u64,
        ttl in 1u64..=604_800u64,
        seq in any::<u64>(),
    ) {
        let announcement = Announcement {
            world_id,
            name: "world".to_owned(),
            description: "desc".to_owned(),
            subject: Subject::Endpoint {
                node_id,
                relay: None,
            },
            occupancy: Occupancy::HasRoom,
            tags: Vec::new(),
            visibility: Visibility::Listed,
            issued_at,
            expires_at: issued_at.saturating_add(ttl),
            seq,
            facts_hash,
        };

        let state = facts_state(&announcement, None);
        prop_assert_eq!(state.clone(), FactsState::Absent);
        prop_assert!(!state.is_verified());
        prop_assert_eq!(state.disclosure(), FACTS_ABSENT_DISCLOSURE);
    }

    #[test]
    fn client_discovery_config_subscription_dedup_and_removal_invariants(
        keys in prop::collection::vec(any::<[u8; 32]>(), 0..=12),
        remove_idx in any::<usize>(),
    ) {
        let mut config = ClientDiscoveryConfig::fresh_self_host();
        prop_assert!(config.is_invite_only());
        prop_assert_eq!(config.subscription_count(), 0);

        let mut expected_order: Vec<[u8; 32]> = Vec::new();
        for key in &keys {
            config.subscribe(*key);
            if !expected_order.contains(key) {
                expected_order.push(*key);
            }
            prop_assert!(config.is_subscribed(key));
        }

        // Duplicate subscriptions are ignored and order is preserved.
        prop_assert_eq!(&config.subscribed_registries, &expected_order);
        prop_assert_eq!(config.subscription_count(), expected_order.len());
        prop_assert_eq!(config.is_invite_only(), expected_order.is_empty());

        if !expected_order.is_empty() {
            let target = expected_order[remove_idx % expected_order.len()];
            config.unsubscribe(&target);
            prop_assert!(!config.is_subscribed(&target));
            prop_assert_eq!(config.subscription_count(), expected_order.len().saturating_sub(1));
        }
    }
}
