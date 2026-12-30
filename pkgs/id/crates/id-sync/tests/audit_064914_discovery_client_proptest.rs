//! Property-based audit tests for `id_sync::discovery_client` (Run 194).
//!
//! Covers constructor defaults, ordered-set subscribe/unsubscribe semantics,
//! builder flag orthogonality, visibility lattice invariants, and relay
//! disclosure contracts (Refs #10709, #15646, #18843, #4406, #25105).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_sync::announcement::Visibility;
use id_sync::discovery_client::{
    ClientDiscoveryConfig, RELAY_REQUIRED_DISCLOSURE, direct_connections_allowed,
    pkarr_publishable, registry_listable,
};
use proptest::prelude::*;

#[derive(Clone, Copy, Debug)]
enum SubAction {
    Subscribe([u8; 32]),
    Unsubscribe([u8; 32]),
}

fn key_strategy() -> impl Strategy<Value = [u8; 32]> {
    (0u8..12).prop_map(|b| [b; 32])
}

fn action_strategy() -> impl Strategy<Value = SubAction> {
    prop_oneof![
        key_strategy().prop_map(SubAction::Subscribe),
        key_strategy().prop_map(SubAction::Unsubscribe),
    ]
}

fn visibility_strategy() -> impl Strategy<Value = Option<Visibility>> {
    prop_oneof![
        Just(None),
        Just(Some(Visibility::Unlisted)),
        Just(Some(Visibility::Listed)),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 128, ..ProptestConfig::default() })]

    #[test]
    fn prop_hosted_and_self_host_constructors_invariants(
        curated in any::<[u8; 32]>(),
        other in any::<[u8; 32]>(),
    ) {
        let self_host = ClientDiscoveryConfig::fresh_self_host();
        prop_assert_eq!(&self_host, &ClientDiscoveryConfig::default());
        prop_assert!(self_host.is_invite_only());
        prop_assert_eq!(self_host.subscription_count(), 0);
        prop_assert!(!self_host.relay_required);
        prop_assert!(!self_host.facts_required);
        prop_assert!(self_host.allows_direct_connections());
        prop_assert_eq!(self_host.relay_disclosure(), None);
        prop_assert!(!self_host.is_subscribed(&curated));

        let hosted = ClientDiscoveryConfig::hosted_with_curated(curated);
        prop_assert!(!hosted.is_invite_only());
        prop_assert_eq!(hosted.subscription_count(), 1);
        prop_assert_eq!(&hosted.subscribed_registries, &vec![curated]);
        prop_assert!(hosted.is_subscribed(&curated));
        prop_assert_eq!(hosted.is_subscribed(&other), other == curated);
        prop_assert!(!hosted.relay_required);
        prop_assert!(!hosted.facts_required);
        prop_assert!(hosted.allows_direct_connections());
        prop_assert_eq!(hosted.relay_disclosure(), None);
    }

    #[test]
    fn prop_subscribe_unsubscribe_preserves_order_uniqueness_and_counts(
        initial_curated in prop::option::of(key_strategy()),
        actions in prop::collection::vec(action_strategy(), 0..=64),
    ) {
        let mut config = match initial_curated {
            Some(k) => ClientDiscoveryConfig::hosted_with_curated(k),
            None => ClientDiscoveryConfig::fresh_self_host(),
        };
        let mut model: Vec<[u8; 32]> = match initial_curated {
            Some(k) => vec![k],
            None => Vec::new(),
        };

        for action in actions {
            match action {
                SubAction::Subscribe(k) => {
                    config.subscribe(k);
                    config.subscribe(k);
                    if !model.contains(&k) {
                        model.push(k);
                    }
                }
                SubAction::Unsubscribe(k) => {
                    config.unsubscribe(&k);
                    config.unsubscribe(&k);
                    model.retain(|entry| entry != &k);
                }
            }

            prop_assert_eq!(&config.subscribed_registries, &model);
            prop_assert_eq!(config.subscription_count(), model.len());
            prop_assert_eq!(config.is_invite_only(), model.is_empty());

            for probe_byte in 0u8..12 {
                let probe = [probe_byte; 32];
                prop_assert_eq!(config.is_subscribed(&probe), model.contains(&probe));
            }
        }
    }

    #[test]
    fn prop_builder_flags_are_orthogonal_and_preserve_subscriptions(
        keys in prop::collection::vec(key_strategy(), 0..=16),
        relay_first in any::<bool>(),
        facts_first in any::<bool>(),
        relay_second in any::<bool>(),
        facts_second in any::<bool>(),
    ) {
        let mut config = ClientDiscoveryConfig::fresh_self_host();
        for key in keys {
            config.subscribe(key);
        }
        let expected_subs = config.subscribed_registries.clone();

        let updated = config
            .with_relay_required(relay_first)
            .with_facts_required(facts_first)
            .with_relay_required(relay_second)
            .with_facts_required(facts_second);

        prop_assert_eq!(&updated.subscribed_registries, &expected_subs);
        prop_assert_eq!(updated.relay_required, relay_second);
        prop_assert_eq!(updated.facts_required, facts_second);
        prop_assert_eq!(
            updated.allows_direct_connections(),
            direct_connections_allowed(relay_second)
        );
        prop_assert_eq!(updated.allows_direct_connections(), !relay_second);
        let expected_disclosure = if relay_second {
            Some(RELAY_REQUIRED_DISCLOSURE)
        } else {
            None
        };
        prop_assert_eq!(updated.relay_disclosure(), expected_disclosure);
    }

    #[test]
    fn prop_visibility_lattice_and_relay_disclosure_invariants(
        vis in visibility_strategy(),
        relay_required in any::<bool>(),
    ) {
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

        prop_assert_eq!(direct_connections_allowed(relay_required), !relay_required);
        prop_assert!(!RELAY_REQUIRED_DISCLOSURE.is_empty());
        prop_assert!(RELAY_REQUIRED_DISCLOSURE.contains("relay"));
    }
}
