//! Property-based tests for `id_sync::discovery_client`.
//!
//! Covers `ClientDiscoveryConfig` subscription ordering, deduplication,
//! idempotent unsubscription, builder flag invariants, `RELAY_REQUIRED_DISCLOSURE`,
//! and visibility layer predicates (`pkarr_publishable`, `registry_listable`).
//!
//! Refs #10708, #10709, #15646, #18843.

use id_sync::announcement::Visibility;
use id_sync::discovery_client::{
    ClientDiscoveryConfig, RELAY_REQUIRED_DISCLOSURE, direct_connections_allowed,
    pkarr_publishable, registry_listable,
};
use proptest::prelude::*;

fn arb_visibility_opt() -> impl Strategy<Value = Option<Visibility>> {
    prop_oneof![
        Just(None),
        Just(Some(Visibility::Unlisted)),
        Just(Some(Visibility::Listed)),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    /// `subscribe` deduplicates while preserving first-seen insertion order,
    /// and `unsubscribe` removes keys idempotently without disturbing order.
    #[test]
    fn prop_subscription_order_deduplication_and_removal(
        raw_keys in prop::collection::vec(1_u8..=12_u8, 0..20),
        remove_keys in prop::collection::vec(1_u8..=16_u8, 0..10),
    ) {
        let mut config = ClientDiscoveryConfig::fresh_self_host();
        prop_assert!(config.is_invite_only());
        prop_assert_eq!(config.subscription_count(), 0);
        prop_assert_eq!(&config, &ClientDiscoveryConfig::default());

        let mut expected: Vec<[u8; 32]> = Vec::new();
        for b in raw_keys {
            let key = [b; 32];
            config.subscribe(key);
            if !expected.contains(&key) {
                expected.push(key);
            }
            prop_assert_eq!(&config.subscribed_registries, &expected);
            prop_assert_eq!(config.subscription_count(), expected.len());
            prop_assert_eq!(config.is_invite_only(), expected.is_empty());
            prop_assert!(config.is_subscribed(&key));
        }

        for b in remove_keys {
            let key = [b; 32];
            config.unsubscribe(&key);
            expected.retain(|k| k != &key);
            prop_assert_eq!(&config.subscribed_registries, &expected);
            prop_assert!(!config.is_subscribed(&key));
            // Second removal of the same key is a no-op.
            config.unsubscribe(&key);
            prop_assert_eq!(&config.subscribed_registries, &expected);
        }
    }

    /// `hosted_with_curated` and flag builders preserve subscriptions while
    /// maintaining exact `allows_direct_connections` and `relay_disclosure` parity.
    #[test]
    fn prop_hosted_with_curated_and_builder_flags_invariants(
        curated in any::<[u8; 32]>(),
        other in any::<[u8; 32]>(),
        relay_required in any::<bool>(),
        facts_required in any::<bool>(),
    ) {
        let base = ClientDiscoveryConfig::hosted_with_curated(curated);
        prop_assert_eq!(base.subscription_count(), 1);
        prop_assert!(!base.is_invite_only());
        prop_assert!(base.is_subscribed(&curated));
        prop_assert_eq!(base.is_subscribed(&other), curated == other);
        prop_assert!(!base.relay_required);
        prop_assert!(!base.facts_required);

        let configured = base
            .with_relay_required(relay_required)
            .with_facts_required(facts_required);
        prop_assert_eq!(&configured.subscribed_registries, &vec![curated]);
        prop_assert_eq!(configured.relay_required, relay_required);
        prop_assert_eq!(configured.facts_required, facts_required);
        prop_assert_eq!(
            configured.allows_direct_connections(),
            direct_connections_allowed(relay_required)
        );
        prop_assert_eq!(configured.allows_direct_connections(), !relay_required);

        let expected_disclosure = if relay_required {
            Some(RELAY_REQUIRED_DISCLOSURE)
        } else {
            None
        };
        prop_assert_eq!(configured.relay_disclosure(), expected_disclosure);

        let dbg_str = format!("{configured:?}");
        prop_assert!(dbg_str.contains("ClientDiscoveryConfig"));
    }

    /// Visibility predicates satisfy `registry_listable(v) => pkarr_publishable(v)`
    /// and keep private (`None`) worlds undiscoverable on every layer.
    #[test]
    fn prop_visibility_layer_predicates_invariants(
        vis in arb_visibility_opt(),
    ) {
        let pkarr = pkarr_publishable(vis);
        let reg = registry_listable(vis);
        match vis {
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
        prop_assert!(!reg || pkarr);
        prop_assert!(!RELAY_REQUIRED_DISCLOSURE.is_empty());
    }
}
