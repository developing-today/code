//! Property-based tests for `id_sync::discovery_client` settings,
//! subscription deduplication/order, visibility rules, and relay-required
//! invariants (Refs #4406, Refs #20785).

use id_sync::announcement::Visibility;
use id_sync::discovery_client::{
    ClientDiscoveryConfig, RELAY_REQUIRED_DISCLOSURE, direct_connections_allowed,
    pkarr_publishable, registry_listable,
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
    #[test]
    fn fresh_self_host_matches_default_and_follows_no_registries(key in any::<[u8; 32]>()) {
        let cfg = ClientDiscoveryConfig::fresh_self_host();
        prop_assert_eq!(&cfg, &ClientDiscoveryConfig::default());
        prop_assert!(cfg.subscribed_registries.is_empty());
        prop_assert!(!cfg.relay_required);
        prop_assert!(!cfg.facts_required);
        prop_assert!(!cfg.is_subscribed(&key));
    }

    #[test]
    fn hosted_with_curated_subscribes_only_to_curated_key(
        curated in any::<[u8; 32]>(),
        probe in any::<[u8; 32]>(),
    ) {
        let cfg = ClientDiscoveryConfig::hosted_with_curated(curated);
        prop_assert_eq!(&cfg.subscribed_registries, &vec![curated]);
        prop_assert!(cfg.is_subscribed(&curated));
        prop_assert_eq!(cfg.is_subscribed(&probe), probe == curated);
        prop_assert!(!cfg.relay_required);
        prop_assert!(!cfg.facts_required);
    }

    #[test]
    fn subscribe_deduplicates_and_preserves_first_seen_order(
        keys in prop::collection::vec(any::<[u8; 32]>(), 0..24),
        extra_probe in any::<[u8; 32]>(),
    ) {
        let mut cfg = ClientDiscoveryConfig::fresh_self_host();
        let mut expected_order: Vec<[u8; 32]> = Vec::new();
        for key in &keys {
            cfg.subscribe(*key);
            if !expected_order.contains(key) {
                expected_order.push(*key);
            }
        }
        prop_assert_eq!(&cfg.subscribed_registries, &expected_order);
        for key in &expected_order {
            prop_assert!(cfg.is_subscribed(key));
        }
        prop_assert_eq!(cfg.is_subscribed(&extra_probe), expected_order.contains(&extra_probe));

        // Re-subscribing every seen key is strictly idempotent.
        for key in &keys {
            cfg.subscribe(*key);
        }
        prop_assert_eq!(&cfg.subscribed_registries, &expected_order);
    }

    #[test]
    fn unsubscribe_removes_only_target_and_preserves_relative_order(
        keys in prop::collection::vec(any::<[u8; 32]>(), 0..24),
        target in any::<[u8; 32]>(),
    ) {
        let mut cfg = ClientDiscoveryConfig::fresh_self_host();
        for key in &keys {
            cfg.subscribe(*key);
        }
        let before = cfg.subscribed_registries.clone();
        cfg.unsubscribe(&target);

        let expected: Vec<[u8; 32]> = before
            .iter()
            .copied()
            .filter(|key| *key != target)
            .collect();
        prop_assert_eq!(&cfg.subscribed_registries, &expected);
        prop_assert!(!cfg.is_subscribed(&target));

        // Unsubscribing an already absent key is a no-op.
        let after_first = cfg.subscribed_registries.clone();
        cfg.unsubscribe(&target);
        prop_assert_eq!(&cfg.subscribed_registries, &after_first);
    }

    #[test]
    fn unsubscribe_all_clears_subscriptions(
        keys in prop::collection::vec(any::<[u8; 32]>(), 0..24),
    ) {
        let mut cfg = ClientDiscoveryConfig::fresh_self_host();
        for key in &keys {
            cfg.subscribe(*key);
        }
        for key in &keys {
            cfg.unsubscribe(key);
        }
        prop_assert!(cfg.subscribed_registries.is_empty());
        for key in &keys {
            prop_assert!(!cfg.is_subscribed(key));
        }
    }

    #[test]
    fn visibility_publishability_and_listability_contract(vis in arb_visibility()) {
        let pkarr = pkarr_publishable(vis);
        let listable = registry_listable(vis);

        prop_assert_eq!(pkarr, vis.is_some());
        prop_assert_eq!(listable, matches!(vis, Some(Visibility::Listed)));
        if listable {
            prop_assert!(pkarr);
        }
        if vis.is_none() {
            prop_assert!(!pkarr);
            prop_assert!(!listable);
        }
    }

    #[test]
    fn relay_required_is_logical_inverse_of_direct_connections(relay_required in any::<bool>()) {
        prop_assert_eq!(direct_connections_allowed(relay_required), !relay_required);
        prop_assert!(!RELAY_REQUIRED_DISCLOSURE.is_empty());
        prop_assert!(RELAY_REQUIRED_DISCLOSURE.to_ascii_lowercase().contains("relay"));
        prop_assert!(RELAY_REQUIRED_DISCLOSURE.contains("IP"));
    }
}
