//! Property-based integration tests for `id_sync::discovery_client` (Refs #10709).

use std::collections::BTreeSet;

use id_sync::announcement::Visibility;
use id_sync::discovery_client::{
    ClientDiscoveryConfig, RELAY_REQUIRED_DISCLOSURE, direct_connections_allowed,
    pkarr_publishable, registry_listable,
};
use proptest::prelude::*;

fn key_strategy() -> impl Strategy<Value = [u8; 32]> {
    (0_u8..16).prop_map(|b| [b; 32])
}

fn visibility_strategy() -> impl Strategy<Value = Option<Visibility>> {
    prop_oneof![
        Just(None),
        Just(Some(Visibility::Unlisted)),
        Just(Some(Visibility::Listed)),
    ]
}

proptest! {
    #[test]
    fn self_host_and_hosted_defaults_match_contract(curated in any::<[u8; 32]>()) {
        let self_host = ClientDiscoveryConfig::fresh_self_host();
        prop_assert_eq!(&self_host, &ClientDiscoveryConfig::default());
        prop_assert!(self_host.is_invite_only());
        prop_assert_eq!(self_host.subscription_count(), 0);
        prop_assert!(!self_host.is_subscribed(&curated));
        prop_assert!(self_host.allows_direct_connections());
        prop_assert_eq!(self_host.relay_disclosure(), None);
        prop_assert!(!self_host.facts_required);

        let hosted = ClientDiscoveryConfig::hosted_with_curated(curated);
        prop_assert!(!hosted.is_invite_only());
        prop_assert_eq!(hosted.subscription_count(), 1);
        prop_assert!(hosted.is_subscribed(&curated));
        prop_assert!(hosted.allows_direct_connections());
        prop_assert_eq!(hosted.relay_disclosure(), None);
        prop_assert!(!hosted.facts_required);
    }

    #[test]
    fn subscribe_deduplicates_and_preserves_first_insertion_order(
        keys in prop::collection::vec(key_strategy(), 0..24),
    ) {
        let mut cfg = ClientDiscoveryConfig::fresh_self_host();
        let mut seen = BTreeSet::new();
        let mut expected = Vec::new();
        for key in &keys {
            cfg.subscribe(*key);
            if seen.insert(*key) {
                expected.push(*key);
            }
        }

        prop_assert_eq!(&cfg.subscribed_registries, &expected);
        prop_assert_eq!(cfg.subscription_count(), expected.len());
        prop_assert_eq!(cfg.is_invite_only(), expected.is_empty());
        for key in &expected {
            prop_assert!(cfg.is_subscribed(key));
        }
    }

    #[test]
    fn unsubscribe_removes_only_target_and_is_idempotent(
        keys in prop::collection::vec(key_strategy(), 1..16),
        target in key_strategy(),
    ) {
        let mut cfg = ClientDiscoveryConfig::fresh_self_host();
        for key in &keys {
            cfg.subscribe(*key);
        }
        let expected_after: Vec<[u8; 32]> = cfg
            .subscribed_registries
            .iter()
            .copied()
            .filter(|k| *k != target)
            .collect();

        cfg.unsubscribe(&target);
        prop_assert!(!cfg.is_subscribed(&target));
        prop_assert_eq!(&cfg.subscribed_registries, &expected_after);

        // Second unsubscribe is a no-op.
        cfg.unsubscribe(&target);
        prop_assert_eq!(&cfg.subscribed_registries, &expected_after);
    }

    #[test]
    fn relay_and_facts_builders_control_direct_connections_and_disclosure(
        relay_req in any::<bool>(),
        facts_req in any::<bool>(),
    ) {
        let cfg = ClientDiscoveryConfig::fresh_self_host()
            .with_relay_required(relay_req)
            .with_facts_required(facts_req);

        prop_assert_eq!(cfg.relay_required, relay_req);
        prop_assert_eq!(cfg.facts_required, facts_req);
        prop_assert_eq!(cfg.allows_direct_connections(), !relay_req);
        prop_assert_eq!(direct_connections_allowed(relay_req), !relay_req);
        if relay_req {
            prop_assert_eq!(cfg.relay_disclosure(), Some(RELAY_REQUIRED_DISCLOSURE));
        } else {
            prop_assert_eq!(cfg.relay_disclosure(), None);
        }
    }

    #[test]
    fn visibility_predicates_enforce_private_and_unlisted_boundaries(
        vis in visibility_strategy(),
    ) {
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
}
