//! Property-based audit suite for `id_sync::discovery_client` (Run 74, Refs #4406).

use id_sync::announcement::Visibility;
use id_sync::discovery_client::{
    ClientDiscoveryConfig, RELAY_REQUIRED_DISCLOSURE, direct_connections_allowed,
    pkarr_publishable, registry_listable,
};
use proptest::prelude::*;

#[derive(Clone, Copy, Debug)]
enum SubOp {
    Subscribe([u8; 32]),
    Unsubscribe([u8; 32]),
}

fn sub_op_strategy() -> impl Strategy<Value = SubOp> {
    prop_oneof![
        (0_u8..12_u8).prop_map(|b| SubOp::Subscribe([b; 32])),
        (0_u8..12_u8).prop_map(|b| SubOp::Unsubscribe([b; 32])),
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
    /// Builder toggles (`with_relay_required`, `with_facts_required`), query helpers
    /// (`allows_direct_connections`, `relay_disclosure`), and `direct_connections_allowed`
    /// stay mutually consistent across every boolean combination and constructor.
    #[test]
    fn builder_toggles_and_disclosure_stay_consistent(
        curated in prop::option::of(any::<[u8; 32]>()),
        relay_required in any::<bool>(),
        facts_required in any::<bool>(),
    ) {
        let base = match curated {
            Some(key) => ClientDiscoveryConfig::hosted_with_curated(key),
            None => ClientDiscoveryConfig::fresh_self_host(),
        };
        let cfg = base
            .with_relay_required(relay_required)
            .with_facts_required(facts_required);

        prop_assert_eq!(cfg.relay_required, relay_required);
        prop_assert_eq!(cfg.facts_required, facts_required);
        prop_assert_eq!(cfg.allows_direct_connections(), !relay_required);
        prop_assert_eq!(
            cfg.allows_direct_connections(),
            direct_connections_allowed(relay_required)
        );
        prop_assert_eq!(
            cfg.relay_disclosure(),
            if relay_required {
                Some(RELAY_REQUIRED_DISCLOSURE)
            } else {
                None
            }
        );
        prop_assert_eq!(cfg.is_invite_only(), curated.is_none());
        prop_assert_eq!(cfg.subscription_count(), usize::from(curated.is_some()));
    }

    /// Arbitrary subscribe/unsubscribe sequences preserve insertion order, uniqueness,
    /// idempotence, `is_invite_only()`, `subscription_count()`, and `is_subscribed()`.
    #[test]
    fn subscription_state_matches_ordered_unique_set(
        initial in prop::option::of(0_u8..12_u8),
        ops in prop::collection::vec(sub_op_strategy(), 0..=64),
    ) {
        let mut cfg = match initial {
            Some(b) => ClientDiscoveryConfig::hosted_with_curated([b; 32]),
            None => ClientDiscoveryConfig::fresh_self_host(),
        };
        let mut model: Vec<[u8; 32]> = match initial {
            Some(b) => vec![[b; 32]],
            None => Vec::new(),
        };

        for op in ops {
            match op {
                SubOp::Subscribe(key) => {
                    cfg.subscribe(key);
                    cfg.subscribe(key);
                    if !model.contains(&key) {
                        model.push(key);
                    }
                }
                SubOp::Unsubscribe(key) => {
                    cfg.unsubscribe(&key);
                    cfg.unsubscribe(&key);
                    model.retain(|k| k != &key);
                }
            }

            prop_assert_eq!(&cfg.subscribed_registries, &model);
            prop_assert_eq!(cfg.subscription_count(), model.len());
            prop_assert_eq!(cfg.is_invite_only(), model.is_empty());
            for probe in 0_u8..12_u8 {
                let k = [probe; 32];
                prop_assert_eq!(cfg.is_subscribed(&k), model.contains(&k));
            }
        }
    }

    /// Visibility rules: `registry_listable` implies `pkarr_publishable`, `None`
    /// is undiscoverable on both layers, and `Unlisted` is pkarr-only.
    #[test]
    fn visibility_layer_matrix_holds_for_all_variants(vis in visibility_strategy()) {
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
