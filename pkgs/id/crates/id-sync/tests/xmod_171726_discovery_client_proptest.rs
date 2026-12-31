//! Property-based integration tests for `id_sync::discovery_client`.
//!
//! Verifies builder commutativity and query helpers (`with_relay_required`,
//! `with_facts_required`, `allows_direct_connections`, `relay_disclosure`,
//! `is_invite_only`, `subscription_count`), stateful subscription/policy
//! transitions against a reference model, visibility monotonicity, and
//! `Clone`/`Eq`/`Default`/`Debug` invariants.
//!
//! Refs #10709, #18843.

#![forbid(unsafe_code)]

use std::collections::BTreeSet;

use id_sync::announcement::Visibility;
use id_sync::discovery_client::{
    ClientDiscoveryConfig, RELAY_REQUIRED_DISCLOSURE, direct_connections_allowed,
    pkarr_publishable, registry_listable,
};
use proptest::prelude::*;

#[derive(Clone, Copy, Debug)]
enum ConfigOp {
    Subscribe(u8),
    Unsubscribe(u8),
    SetRelay(bool),
    SetFacts(bool),
}

fn arb_config_op() -> impl Strategy<Value = ConfigOp> {
    prop_oneof![
        (0u8..12).prop_map(ConfigOp::Subscribe),
        (0u8..12).prop_map(ConfigOp::Unsubscribe),
        any::<bool>().prop_map(ConfigOp::SetRelay),
        any::<bool>().prop_map(ConfigOp::SetFacts),
    ]
}

fn arb_visibility() -> impl Strategy<Value = Option<Visibility>> {
    prop_oneof![
        Just(None),
        Just(Some(Visibility::Unlisted)),
        Just(Some(Visibility::Listed)),
    ]
}

proptest! {
    #[test]
    fn builder_chaining_is_commutative_and_matches_query_helpers(
        curated in prop::option::of(any::<[u8; 32]>()),
        relay_required in any::<bool>(),
        facts_required in any::<bool>(),
    ) {
        let base = match curated {
            Some(key) => ClientDiscoveryConfig::hosted_with_curated(key),
            None => ClientDiscoveryConfig::fresh_self_host(),
        };

        let a = base
            .clone()
            .with_relay_required(relay_required)
            .with_facts_required(facts_required);
        let b = base
            .with_facts_required(facts_required)
            .with_relay_required(relay_required);

        prop_assert_eq!(&a, &b);
        prop_assert_eq!(a.relay_required, relay_required);
        prop_assert_eq!(a.facts_required, facts_required);
        prop_assert_eq!(a.allows_direct_connections(), direct_connections_allowed(relay_required));
        prop_assert_eq!(a.allows_direct_connections(), !relay_required);
        prop_assert_eq!(
            a.relay_disclosure(),
            relay_required.then_some(RELAY_REQUIRED_DISCLOSURE)
        );
        prop_assert_eq!(a.is_invite_only(), curated.is_none());
        prop_assert_eq!(a.subscription_count(), usize::from(curated.is_some()));

        if let Some(key) = curated {
            prop_assert!(a.is_subscribed(&key));
        }
    }

    #[test]
    fn stateful_subscription_and_policy_model_preserves_invariants(
        initial_curated in prop::option::of(0u8..12),
        ops in prop::collection::vec(arb_config_op(), 0..=48),
    ) {
        let mut cfg = match initial_curated {
            Some(b) => ClientDiscoveryConfig::hosted_with_curated([b; 32]),
            None => ClientDiscoveryConfig::fresh_self_host(),
        };
        let mut model_keys: Vec<[u8; 32]> =
            initial_curated.map_or_else(Vec::new, |b| vec![[b; 32]]);
        let mut model_relay = false;
        let mut model_facts = false;

        for op in ops {
            match op {
                ConfigOp::Subscribe(b) => {
                    let key = [b; 32];
                    cfg.subscribe(key);
                    cfg.subscribe(key);
                    if !model_keys.contains(&key) {
                        model_keys.push(key);
                    }
                }
                ConfigOp::Unsubscribe(b) => {
                    let key = [b; 32];
                    cfg.unsubscribe(&key);
                    cfg.unsubscribe(&key);
                    model_keys.retain(|k| k != &key);
                }
                ConfigOp::SetRelay(flag) => {
                    cfg = cfg.with_relay_required(flag);
                    model_relay = flag;
                }
                ConfigOp::SetFacts(flag) => {
                    cfg = cfg.with_facts_required(flag);
                    model_facts = flag;
                }
            }

            prop_assert_eq!(&cfg.subscribed_registries, &model_keys);
            prop_assert_eq!(cfg.subscription_count(), model_keys.len());
            prop_assert_eq!(cfg.is_invite_only(), model_keys.is_empty());
            prop_assert_eq!(cfg.relay_required, model_relay);
            prop_assert_eq!(cfg.facts_required, model_facts);
            prop_assert_eq!(cfg.allows_direct_connections(), !model_relay);
            prop_assert_eq!(
                cfg.relay_disclosure(),
                model_relay.then_some(RELAY_REQUIRED_DISCLOSURE)
            );

            // Uniqueness check via BTreeSet.
            let unique: BTreeSet<[u8; 32]> = cfg.subscribed_registries.iter().copied().collect();
            prop_assert_eq!(unique.len(), cfg.subscription_count());

            for probe in 0u8..12 {
                let key = [probe; 32];
                prop_assert_eq!(cfg.is_subscribed(&key), unique.contains(&key));
            }
        }
    }

    #[test]
    fn visibility_monotonicity_and_private_isolation(vis in arb_visibility()) {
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

    #[test]
    fn config_clone_default_and_debug_invariants(
        keys in proptest::collection::vec(any::<[u8; 32]>(), 0..=8),
        relay_required in any::<bool>(),
        facts_required in any::<bool>(),
    ) {
        prop_assert_eq!(
            ClientDiscoveryConfig::fresh_self_host(),
            ClientDiscoveryConfig::default()
        );

        let mut cfg = ClientDiscoveryConfig::fresh_self_host()
            .with_relay_required(relay_required)
            .with_facts_required(facts_required);
        for key in keys {
            cfg.subscribe(key);
        }

        let cloned = cfg.clone();
        prop_assert_eq!(&cloned, &cfg);
        let dbg = format!("{cfg:?}");
        prop_assert!(dbg.contains("ClientDiscoveryConfig"));
        prop_assert!(RELAY_REQUIRED_DISCLOSURE.contains("relay"));
        prop_assert!(RELAY_REQUIRED_DISCLOSURE.contains("expose your IP"));
    }
}
