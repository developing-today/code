//! Property-based tests for `id_sync::discovery_client` (#4406, #10709, #6287).
//!
//! Covers `ClientDiscoveryConfig` subscription deduplication, ordering,
//! removal, builder toggles, `relay_disclosure`, and the visibility matrix of
//! `pkarr_publishable`, `registry_listable`, and `direct_connections_allowed`.

use id_sync::announcement::Visibility;
use id_sync::discovery_client::{
    ClientDiscoveryConfig, RELAY_REQUIRED_DISCLOSURE, direct_connections_allowed,
    pkarr_publishable, registry_listable,
};
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn subscription_operations_preserve_uniqueness_order_and_counts(
        initial in prop::collection::vec(any::<[u8; 32]>(), 0..=10),
        removals in prop::collection::vec(any::<[u8; 32]>(), 0..=6),
    ) {
        let mut config = ClientDiscoveryConfig::fresh_self_host();
        prop_assert!(config.is_invite_only());
        prop_assert_eq!(config.subscription_count(), 0);
        prop_assert_eq!(config.clone(), ClientDiscoveryConfig::default());

        let mut model: Vec<[u8; 32]> = Vec::new();
        for key in &initial {
            config.subscribe(*key);
            if !model.contains(key) {
                model.push(*key);
            }
        }
        prop_assert_eq!(&config.subscribed_registries, &model);
        prop_assert_eq!(config.subscription_count(), model.len());
        prop_assert_eq!(config.is_invite_only(), model.is_empty());

        for key in &model {
            prop_assert!(config.is_subscribed(key));
        }

        for key in &removals {
            config.unsubscribe(key);
            model.retain(|k| k != key);
            prop_assert!(!config.is_subscribed(key));
        }
        prop_assert_eq!(&config.subscribed_registries, &model);
        prop_assert_eq!(config.subscription_count(), model.len());
        prop_assert_eq!(config.is_invite_only(), model.is_empty());
    }

    #[test]
    fn hosted_with_curated_and_builder_flags_are_consistent(
        curated in any::<[u8; 32]>(),
        other in any::<[u8; 32]>(),
        relay_required in any::<bool>(),
        facts_required in any::<bool>(),
    ) {
        let config = ClientDiscoveryConfig::hosted_with_curated(curated)
            .with_relay_required(relay_required)
            .with_facts_required(facts_required);

        prop_assert_eq!(config.subscription_count(), 1);
        prop_assert!(!config.is_invite_only());
        prop_assert!(config.is_subscribed(&curated));
        if other != curated {
            prop_assert!(!config.is_subscribed(&other));
        }

        prop_assert_eq!(config.relay_required, relay_required);
        prop_assert_eq!(config.facts_required, facts_required);
        prop_assert_eq!(
            config.allows_direct_connections(),
            direct_connections_allowed(relay_required)
        );
        prop_assert_eq!(config.allows_direct_connections(), !relay_required);

        let expected_disclosure = if relay_required {
            Some(RELAY_REQUIRED_DISCLOSURE)
        } else {
            None
        };
        prop_assert_eq!(config.relay_disclosure(), expected_disclosure);
    }

    #[test]
    fn visibility_layer_matrix_implies_registry_listable_subset_of_pkarr(
        vis_tag in 0u8..3u8,
    ) {
        let vis = match vis_tag {
            0 => None,
            1 => Some(Visibility::Unlisted),
            _ => Some(Visibility::Listed),
        };
        let pkarr = pkarr_publishable(vis);
        let reg = registry_listable(vis);

        // Every registry-listable world must also be pkarr-publishable.
        if reg {
            prop_assert!(pkarr);
        }
        // Private (None) is undiscoverable on every layer.
        if vis.is_none() {
            prop_assert!(!pkarr);
            prop_assert!(!reg);
        }
        // Unlisted publishes to pkarr but never to registries.
        if vis == Some(Visibility::Unlisted) {
            prop_assert!(pkarr);
            prop_assert!(!reg);
        }
        // Listed publishes to both layers.
        if vis == Some(Visibility::Listed) {
            prop_assert!(pkarr);
            prop_assert!(reg);
        }
    }
}
