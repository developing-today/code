#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Property-based audit tests for `id_sync::discovery_client`.
//!
//! Run 188 (`Gemini`, `2026-12-30T00:46:20Z`, seed `47100f25229f476f`).
//! Refs #10709.

use id_sync::announcement::Visibility;
use id_sync::discovery_client::{
    ClientDiscoveryConfig, RELAY_REQUIRED_DISCLOSURE, direct_connections_allowed,
    pkarr_publishable, registry_listable,
};
use proptest::prelude::*;

fn visibility_strategy() -> impl Strategy<Value = Option<Visibility>> {
    prop_oneof![
        Just(None),
        Just(Some(Visibility::Unlisted)),
        Just(Some(Visibility::Listed)),
    ]
}

proptest! {
    #[test]
    fn subscriptions_preserve_order_uniqueness_and_invite_only_flag(
        initial in prop::option::of(prop::array::uniform32(any::<u8>())),
        ops in prop::collection::vec((any::<bool>(), prop::array::uniform32(any::<u8>())), 0..=32),
    ) {
        let mut config = match initial {
            Some(key) => ClientDiscoveryConfig::hosted_with_curated(key),
            None => ClientDiscoveryConfig::fresh_self_host(),
        };
        let mut model: Vec<[u8; 32]> = initial.into_iter().collect();

        for (is_sub, key) in ops {
            if is_sub {
                config.subscribe(key);
                config.subscribe(key);
                if !model.contains(&key) {
                    model.push(key);
                }
            } else {
                config.unsubscribe(&key);
                config.unsubscribe(&key);
                model.retain(|k| k != &key);
            }

            prop_assert_eq!(&config.subscribed_registries, &model);
            prop_assert_eq!(config.subscription_count(), model.len());
            prop_assert_eq!(config.is_invite_only(), model.is_empty());
            prop_assert_eq!(config.is_subscribed(&key), model.contains(&key));
        }
    }

    #[test]
    fn policy_builders_and_relay_disclosure_match_flags(
        curated in prop::option::of(prop::array::uniform32(any::<u8>())),
        relay_required in any::<bool>(),
        facts_required in any::<bool>(),
    ) {
        let base = match curated {
            Some(key) => ClientDiscoveryConfig::hosted_with_curated(key),
            None => ClientDiscoveryConfig::fresh_self_host(),
        };
        let expected_regs = base.subscribed_registries.clone();

        let configured = base
            .with_relay_required(relay_required)
            .with_facts_required(facts_required);

        prop_assert_eq!(configured.subscribed_registries.clone(), expected_regs);
        prop_assert_eq!(configured.relay_required, relay_required);
        prop_assert_eq!(configured.facts_required, facts_required);
        prop_assert_eq!(
            configured.allows_direct_connections(),
            direct_connections_allowed(relay_required)
        );
        prop_assert_eq!(configured.allows_direct_connections(), !relay_required);

        if relay_required {
            prop_assert_eq!(configured.relay_disclosure(), Some(RELAY_REQUIRED_DISCLOSURE));
        } else {
            prop_assert_eq!(configured.relay_disclosure(), None);
        }
    }

    #[test]
    fn visibility_layer_monotonicity(vis in visibility_strategy()) {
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
}
