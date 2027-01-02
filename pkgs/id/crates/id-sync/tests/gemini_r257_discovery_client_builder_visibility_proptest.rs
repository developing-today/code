//! Property-based tests for `id_sync::discovery_client` builder commutativity,
//! `hosted_with_curated` round-trip invariants, and visibility monotonicity
//! (Refs #10709).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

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
    #[test]
    fn fresh_self_host_matches_default_and_is_invite_only(probe in any::<[u8; 32]>()) {
        let cfg = ClientDiscoveryConfig::fresh_self_host();
        prop_assert_eq!(&cfg, &ClientDiscoveryConfig::default());
        prop_assert!(cfg.is_invite_only());
        prop_assert_eq!(cfg.subscription_count(), 0);
        prop_assert!(!cfg.is_subscribed(&probe));
        prop_assert!(cfg.allows_direct_connections());
        prop_assert!(cfg.relay_disclosure().is_none());
    }

    #[test]
    fn hosted_with_curated_round_trips_back_to_fresh_self_host(
        curated in any::<[u8; 32]>(),
        other in any::<[u8; 32]>(),
    ) {
        let mut cfg = ClientDiscoveryConfig::hosted_with_curated(curated);
        prop_assert!(!cfg.is_invite_only());
        prop_assert_eq!(cfg.subscription_count(), 1);
        prop_assert!(cfg.is_subscribed(&curated));
        prop_assert_eq!(cfg.is_subscribed(&other), other == curated);

        cfg.unsubscribe(&curated);
        prop_assert_eq!(cfg, ClientDiscoveryConfig::fresh_self_host());
    }

    #[test]
    fn builder_flags_commute_and_preserve_subscriptions(
        keys in proptest::collection::vec(any::<[u8; 32]>(), 0..16),
        relay_required in any::<bool>(),
        facts_required in any::<bool>(),
    ) {
        let mut base = ClientDiscoveryConfig::fresh_self_host();
        for key in &keys {
            base.subscribe(*key);
        }

        let order_a = base
            .clone()
            .with_relay_required(relay_required)
            .with_facts_required(facts_required);
        let order_b = base
            .clone()
            .with_facts_required(facts_required)
            .with_relay_required(relay_required);

        prop_assert_eq!(&order_a, &order_b);
        prop_assert_eq!(&order_a.subscribed_registries, &base.subscribed_registries);
        prop_assert_eq!(
            order_a.allows_direct_connections(),
            direct_connections_allowed(relay_required)
        );
        prop_assert_eq!(
            order_a.relay_disclosure(),
            if relay_required {
                Some(RELAY_REQUIRED_DISCLOSURE)
            } else {
                None
            }
        );
    }

    #[test]
    fn visibility_listability_implies_pkarr_publishability(vis in arb_visibility_opt()) {
        let listable = registry_listable(vis);
        let publishable = pkarr_publishable(vis);
        if listable {
            prop_assert!(publishable);
        }
        if vis.is_none() {
            prop_assert!(!listable);
            prop_assert!(!publishable);
        }
    }
}
