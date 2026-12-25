//! Cross-module property-based tests for `discovery_client` and `discovery_join`
//! (Run 42, `20261224-002957`, Refs #4406).
//!
//! Covers:
//! - `ClientDiscoveryConfig` subscribe/unsubscribe idempotence, ordering, and defaults.
//! - Visibility publication matrices (`pkarr_publishable`, `registry_listable`) and
//!   `direct_connections_allowed` invariants.
//! - `discovery_join::route_for` relay-required fail-closed behavior and honest IP
//!   disclosure invariants (`RELAY_REQUIRED_DISCLOSURE` vs `DIRECT_DISCLOSURE`).
//! - `FactsState::is_verified` and disclosure text contracts.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_sync::announcement::Visibility;
use id_sync::discovery_client::{
    ClientDiscoveryConfig, RELAY_REQUIRED_DISCLOSURE, direct_connections_allowed,
    pkarr_publishable, registry_listable,
};
use id_sync::discovery_join::{
    DIRECT_DISCLOSURE, FACTS_ABSENT_DISCLOSURE, FactsState, JoinRoute, client_resolver, route_for,
};
use proptest::prelude::*;

fn arb_visibility() -> impl Strategy<Value = Option<Visibility>> {
    prop_oneof![
        Just(None),
        Just(Some(Visibility::Unlisted)),
        Just(Some(Visibility::Listed)),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn client_discovery_config_subscribe_idempotence_and_unsubscribe(
        keys in prop::collection::vec(any::<[u8; 32]>(), 0..=12),
        remove_idx in 0_usize..12_usize,
    ) {
        let mut cfg = ClientDiscoveryConfig::fresh_self_host();
        prop_assert!(cfg.subscribed_registries.is_empty());
        prop_assert!(!cfg.relay_required);
        prop_assert!(!cfg.facts_required);

        let mut expected_unique = Vec::new();
        for &k in &keys {
            cfg.subscribe(k);
            // Subscribing twice is a no-op.
            cfg.subscribe(k);
            if !expected_unique.contains(&k) {
                expected_unique.push(k);
            }
        }
        prop_assert_eq!(&cfg.subscribed_registries, &expected_unique);
        for &k in &expected_unique {
            prop_assert!(cfg.is_subscribed(&k));
        }

        if let Some(&target) = expected_unique.get(remove_idx % expected_unique.len().max(1)) {
            cfg.unsubscribe(&target);
            prop_assert!(!cfg.is_subscribed(&target));
            // Unsubscribing an absent key is a no-op.
            let before = cfg.subscribed_registries.clone();
            cfg.unsubscribe(&target);
            prop_assert_eq!(cfg.subscribed_registries, before);
        }
    }

    #[test]
    fn visibility_publication_rules_are_monotonic(vis in arb_visibility()) {
        // Any world listable in a registry must also be pkarr-publishable.
        if registry_listable(vis) {
            prop_assert!(pkarr_publishable(vis));
        }
        match vis {
            None => {
                prop_assert!(!pkarr_publishable(vis));
                prop_assert!(!registry_listable(vis));
            }
            Some(Visibility::Unlisted) => {
                prop_assert!(pkarr_publishable(vis));
                prop_assert!(!registry_listable(vis));
            }
            Some(Visibility::Listed) => {
                prop_assert!(pkarr_publishable(vis));
                prop_assert!(registry_listable(vis));
            }
        }
    }

    #[test]
    fn route_for_enforces_relay_required_and_honest_disclosures(
        relay_required in any::<bool>(),
        facts_required in any::<bool>(),
        relay in prop::option::of("https://relay-[a-z0-9]{1,12}\\.example\\.com"),
        curated_key in any::<[u8; 32]>(),
    ) {
        let mut cfg = ClientDiscoveryConfig::hosted_with_curated(curated_key);
        cfg.relay_required = relay_required;
        cfg.facts_required = facts_required;
        prop_assert_eq!(direct_connections_allowed(relay_required), !relay_required);

        let res = route_for(&cfg, relay.as_deref());
        match (relay_required, relay) {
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

        // Absent facts state is never verified and carries the explicit no-facts disclosure.
        let absent = FactsState::Absent;
        prop_assert!(!absent.is_verified());
        prop_assert_eq!(absent.disclosure(), FACTS_ABSENT_DISCLOSURE);

        // Building a client_resolver with empty fetched lists never panics.
        let _resolver = client_resolver(&cfg, None, Vec::new());
    }
}
