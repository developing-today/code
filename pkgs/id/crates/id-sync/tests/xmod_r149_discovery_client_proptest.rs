//! Property-based tests for `id_sync::discovery_client` (#10709, #6287, #15646, #18843, #4406).
//!
//! Run 149 (`gemini-id-sync-audit-r149`) producer-authored test suite.

use id_sync::announcement::Visibility;
use id_sync::discovery_client::{
    ClientDiscoveryConfig, RELAY_REQUIRED_DISCLOSURE, direct_connections_allowed,
    pkarr_publishable, registry_listable,
};
use proptest::prelude::*;

#[derive(Clone, Copy, Debug)]
enum SubAction {
    Subscribe(u8),
    Unsubscribe(u8),
}

fn sub_action_strategy() -> impl Strategy<Value = SubAction> {
    prop_oneof![
        (0u8..12u8).prop_map(SubAction::Subscribe),
        (0u8..12u8).prop_map(SubAction::Unsubscribe),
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
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn proptest_subscribe_unsubscribe_set_and_order_invariants(
        ops in prop::collection::vec(sub_action_strategy(), 0..48),
    ) {
        let mut config = ClientDiscoveryConfig::fresh_self_host();
        let mut expected: Vec<[u8; 32]> = Vec::new();

        for op in ops {
            match op {
                SubAction::Subscribe(tag) => {
                    let key = [tag; 32];
                    config.subscribe(key);
                    if !expected.contains(&key) {
                        expected.push(key);
                    }
                }
                SubAction::Unsubscribe(tag) => {
                    let key = [tag; 32];
                    config.unsubscribe(&key);
                    expected.retain(|existing| existing != &key);
                }
            }

            prop_assert_eq!(&config.subscribed_registries, &expected);
            prop_assert_eq!(config.subscription_count(), expected.len());
            prop_assert_eq!(config.is_invite_only(), expected.is_empty());

            // Every subscribed key is unique and reported by is_subscribed.
            for (idx, key) in config.subscribed_registries.iter().enumerate() {
                prop_assert!(config.is_subscribed(key));
                prop_assert!(!config.subscribed_registries[idx + 1..].contains(key));
            }
        }

        // Unsubscribing every present key returns to invite-only state.
        let snapshot = config.subscribed_registries.clone();
        for key in &snapshot {
            config.unsubscribe(key);
            prop_assert!(!config.is_subscribed(key));
        }
        prop_assert!(config.is_invite_only());
        prop_assert_eq!(config.subscription_count(), 0);
    }

    #[test]
    fn proptest_builders_relay_and_facts_policy_invariants(
        curated_key in any::<[u8; 32]>(),
        other_delta in 1u8..=255u8,
        relay_required in any::<bool>(),
        facts_required in any::<bool>(),
    ) {
        let mut other_key = curated_key;
        other_key[0] = other_key[0].wrapping_add(other_delta);

        let base = ClientDiscoveryConfig::hosted_with_curated(curated_key);
        prop_assert!(!base.is_invite_only());
        prop_assert_eq!(base.subscription_count(), 1);
        prop_assert!(base.is_subscribed(&curated_key));
        prop_assert!(!base.is_subscribed(&other_key));
        prop_assert!(base.allows_direct_connections());
        prop_assert!(!base.facts_required);
        prop_assert_eq!(base.relay_disclosure(), None);

        let configured = base
            .clone()
            .with_relay_required(relay_required)
            .with_facts_required(facts_required);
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
        // Subscription list is preserved across policy builders.
        prop_assert_eq!(configured.subscribed_registries, base.subscribed_registries);
    }

    #[test]
    fn proptest_visibility_layer_monotonicity_invariants(
        visibility in visibility_strategy(),
        relay_required in any::<bool>(),
    ) {
        let pkarr = pkarr_publishable(visibility);
        let reg = registry_listable(visibility);

        // Anything listable in a registry must also be publishable to pkarr.
        if reg {
            prop_assert!(pkarr);
        }

        match visibility {
            None => {
                prop_assert!(!pkarr);
                prop_assert!(!reg);
            }
            Some(Visibility::Unlisted) => {
                prop_assert!(pkarr);
                prop_assert!(!reg);
            }
            Some(Visibility::Listed) => {
                prop_assert!(pkarr);
                prop_assert!(reg);
            }
        }

        prop_assert_eq!(direct_connections_allowed(relay_required), !relay_required);
    }
}
