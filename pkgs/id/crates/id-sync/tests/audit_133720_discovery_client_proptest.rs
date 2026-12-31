//! Property-based tests for `discovery_client`
//! (Run 225 audit, seed `9a427cdb40d472d6`, Refs #10708 #10709 #15646 #18843 #4406).

use std::collections::BTreeSet;

use id_sync::announcement::Visibility;
use id_sync::discovery_client::{
    ClientDiscoveryConfig, RELAY_REQUIRED_DISCLOSURE, direct_connections_allowed,
    pkarr_publishable, registry_listable,
};
use proptest::prelude::*;

#[derive(Debug, Clone)]
enum SubOp {
    Subscribe([u8; 32]),
    Unsubscribe([u8; 32]),
}

fn sub_op_strategy() -> impl Strategy<Value = SubOp> {
    prop_oneof![
        (0u8..=15).prop_map(|b| SubOp::Subscribe([b; 32])),
        (0u8..=15).prop_map(|b| SubOp::Unsubscribe([b; 32])),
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
    /// Model-based state-machine check: arbitrary `subscribe`/`unsubscribe` sequences
    /// preserve insertion order without duplicates and stay in bijection with a set oracle.
    #[test]
    fn prop_subscription_state_machine_matches_set_oracle(
        ops in prop::collection::vec(sub_op_strategy(), 0..64),
    ) {
        let mut cfg = ClientDiscoveryConfig::fresh_self_host();
        let mut model: Vec<[u8; 32]> = Vec::new();

        prop_assert!(cfg.is_invite_only());
        prop_assert_eq!(cfg.subscription_count(), 0);
        prop_assert!(cfg.allows_direct_connections());
        prop_assert_eq!(cfg.relay_disclosure(), None);

        for op in ops {
            match op {
                SubOp::Subscribe(k) => {
                    cfg.subscribe(k);
                    if !model.contains(&k) {
                        model.push(k);
                    }
                }
                SubOp::Unsubscribe(k) => {
                    cfg.unsubscribe(&k);
                    model.retain(|existing| existing != &k);
                }
            }

            prop_assert_eq!(&cfg.subscribed_registries, &model);
            prop_assert_eq!(cfg.subscription_count(), model.len());
            prop_assert_eq!(cfg.is_invite_only(), model.is_empty());

            let unique: BTreeSet<[u8; 32]> = cfg.subscribed_registries.iter().copied().collect();
            prop_assert_eq!(unique.len(), cfg.subscription_count());
            for probe in 0u8..=15 {
                let key = [probe; 32];
                prop_assert_eq!(cfg.is_subscribed(&key), unique.contains(&key));
            }
        }
    }

    /// Verifies `hosted_with_curated` defaults, idempotent re-subscription, and
    /// independence of `with_relay_required` and `with_facts_required` builders.
    #[test]
    fn prop_hosted_and_flag_builders_independent(
        curated in any::<[u8; 32]>(),
        relay_req in any::<bool>(),
        facts_req in any::<bool>(),
    ) {
        let mut cfg = ClientDiscoveryConfig::hosted_with_curated(curated);
        prop_assert!(!cfg.is_invite_only());
        prop_assert_eq!(cfg.subscription_count(), 1);
        prop_assert!(cfg.is_subscribed(&curated));
        prop_assert!(!cfg.relay_required);
        prop_assert!(!cfg.facts_required);

        // Re-subscribing the curated key is a no-op.
        cfg.subscribe(curated);
        prop_assert_eq!(cfg.subscription_count(), 1);

        let updated = cfg
            .clone()
            .with_relay_required(relay_req)
            .with_facts_required(facts_req);

        prop_assert_eq!(&updated.subscribed_registries, &cfg.subscribed_registries);
        prop_assert_eq!(updated.relay_required, relay_req);
        prop_assert_eq!(updated.facts_required, facts_req);
        prop_assert_eq!(
            updated.allows_direct_connections(),
            direct_connections_allowed(relay_req)
        );
        prop_assert_eq!(updated.allows_direct_connections(), !relay_req);
        prop_assert_eq!(
            updated.relay_disclosure(),
            if relay_req {
                Some(RELAY_REQUIRED_DISCLOSURE)
            } else {
                None
            }
        );
    }

    /// Verifies visibility scoping monotonicity: every `registry_listable` visibility
    /// is also `pkarr_publishable`, and `None` (private) is neither.
    #[test]
    fn prop_visibility_publish_and_list_monotonicity(vis in visibility_strategy()) {
        let pub_pkarr = pkarr_publishable(vis);
        let list_reg = registry_listable(vis);
        if list_reg {
            prop_assert!(pub_pkarr);
        }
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
    }
}
