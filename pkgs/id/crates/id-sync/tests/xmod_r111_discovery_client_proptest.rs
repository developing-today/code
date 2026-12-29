//! Property-based tests for [`id_sync::discovery_client`].
//!
//! Covers [`ClientDiscoveryConfig`] subscription insertion-order/deduplication
//! invariants, `fresh_self_host` vs `hosted_with_curated` defaults,
//! `relay_required` / `facts_required` builder commutativity, honest UI
//! disclosure invariants, and [`pkarr_publishable`] / [`registry_listable`]
//! visibility monotonicity.

use id_sync::announcement::Visibility;
use id_sync::discovery_client::{
    ClientDiscoveryConfig, RELAY_REQUIRED_DISCLOSURE, direct_connections_allowed,
    pkarr_publishable, registry_listable,
};
use proptest::prelude::*;

/// Builds a 32-byte registry key strategy drawn from a compact domain so
/// collisions and duplicate subscriptions occur frequently.
fn arb_registry_key() -> impl Strategy<Value = [u8; 32]> {
    (0u8..12u8).prop_map(|tag| [tag; 32])
}

/// Builds an arbitrary `Option<Visibility>`.
fn arb_opt_visibility() -> impl Strategy<Value = Option<Visibility>> {
    prop_oneof![
        Just(None),
        Just(Some(Visibility::Unlisted)),
        Just(Some(Visibility::Listed)),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn subscription_set_order_dedup_and_unsubscribe_invariants(
        curated in arb_registry_key(),
        ops in prop::collection::vec((any::<bool>(), arb_registry_key()), 0..32),
    ) {
        let fresh = ClientDiscoveryConfig::fresh_self_host();
        prop_assert!(fresh.is_invite_only());
        prop_assert_eq!(fresh.subscription_count(), 0);
        prop_assert!(fresh.allows_direct_connections());
        prop_assert!(!fresh.relay_required);
        prop_assert!(!fresh.facts_required);
        prop_assert_eq!(fresh.relay_disclosure(), None);

        let mut cfg = ClientDiscoveryConfig::hosted_with_curated(curated);
        prop_assert!(!cfg.is_invite_only());
        prop_assert_eq!(cfg.subscription_count(), 1);
        prop_assert!(cfg.is_subscribed(&curated));

        let mut model: Vec<[u8; 32]> = vec![curated];
        for (is_sub, key) in ops {
            if is_sub {
                cfg.subscribe(key);
                if !model.contains(&key) {
                    model.push(key);
                }
            } else {
                cfg.unsubscribe(&key);
                model.retain(|k| k != &key);
            }

            prop_assert_eq!(&cfg.subscribed_registries, &model);
            prop_assert_eq!(cfg.subscription_count(), model.len());
            prop_assert_eq!(cfg.is_invite_only(), model.is_empty());
            prop_assert_eq!(cfg.is_subscribed(&key), model.contains(&key));
        }

        // Unsubscribing every remaining key restores invite-only mode.
        for key in model {
            cfg.unsubscribe(&key);
            prop_assert!(!cfg.is_subscribed(&key));
        }
        prop_assert!(cfg.is_invite_only());
        prop_assert_eq!(cfg.subscription_count(), 0);
    }

    #[test]
    fn relay_required_and_facts_required_builder_and_disclosure_matrix(
        keys in prop::collection::vec(arb_registry_key(), 0..6),
        relay_required in any::<bool>(),
        facts_required in any::<bool>(),
    ) {
        let mut base = ClientDiscoveryConfig::fresh_self_host();
        for key in keys {
            base.subscribe(key);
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
        prop_assert_eq!(order_a.relay_required, relay_required);
        prop_assert_eq!(order_a.facts_required, facts_required);
        prop_assert_eq!(
            order_a.allows_direct_connections(),
            direct_connections_allowed(relay_required)
        );
        prop_assert_eq!(order_a.allows_direct_connections(), !relay_required);

        if relay_required {
            prop_assert_eq!(order_a.relay_disclosure(), Some(RELAY_REQUIRED_DISCLOSURE));
            prop_assert!(!RELAY_REQUIRED_DISCLOSURE.is_empty());
        } else {
            prop_assert_eq!(order_a.relay_disclosure(), None);
        }
    }

    #[test]
    fn visibility_publishability_and_registry_listability_matrix(
        vis in arb_opt_visibility(),
    ) {
        let pub_pkarr = pkarr_publishable(vis);
        let list_reg = registry_listable(vis);

        match vis {
            None => {
                prop_assert!(!pub_pkarr);
                prop_assert!(!list_reg);
            }
            Some(Visibility::Unlisted) => {
                prop_assert!(pub_pkarr);
                prop_assert!(!list_reg);
            }
            Some(Visibility::Listed) => {
                prop_assert!(pub_pkarr);
                prop_assert!(list_reg);
            }
        }

        // Monotonicity invariant: anything listable in a registry is also pkarr-publishable.
        if list_reg {
            prop_assert!(pub_pkarr);
        }
    }
}
