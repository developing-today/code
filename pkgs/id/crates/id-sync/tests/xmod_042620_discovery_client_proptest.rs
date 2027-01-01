//! Property-based integration tests for `id_sync::discovery_client`.
//!
//! Verifies builder commutativity (`with_relay_required`, `with_facts_required`),
//! full `ClientDiscoveryConfig` state-machine invariants (`is_invite_only`,
//! `subscription_count`, `is_subscribed`, `allows_direct_connections`,
//! `relay_disclosure`), duplicate-purging `unsubscribe` over directly-populated
//! `subscribed_registries`, `pkarr_publishable` / `registry_listable` visibility
//! lattice laws, and `Clone`/`Eq`/`Debug` sensitivity.
//!
//! Refs #10709, #15646, #18843.

#![forbid(unsafe_code)]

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

fn config_op_strategy() -> impl Strategy<Value = ConfigOp> {
    prop_oneof![
        (0u8..10).prop_map(ConfigOp::Subscribe),
        (0u8..10).prop_map(ConfigOp::Unsubscribe),
        any::<bool>().prop_map(ConfigOp::SetRelay),
        any::<bool>().prop_map(ConfigOp::SetFacts),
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
    #![proptest_config(ProptestConfig::with_cases(128))]

    #[test]
    fn prop_builders_commute_and_preserve_subscriptions(
        keys in prop::collection::vec(any::<[u8; 32]>(), 0..=8),
        relay in any::<bool>(),
        facts in any::<bool>(),
    ) {
        let mut base = ClientDiscoveryConfig::fresh_self_host();
        for key in &keys {
            base.subscribe(*key);
        }

        let order_a = base.clone().with_relay_required(relay).with_facts_required(facts);
        let order_b = base.clone().with_facts_required(facts).with_relay_required(relay);

        prop_assert_eq!(&order_a, &order_b);
        prop_assert_eq!(&order_a.subscribed_registries, &base.subscribed_registries);
        prop_assert_eq!(order_a.relay_required, relay);
        prop_assert_eq!(order_a.facts_required, facts);
        prop_assert_eq!(order_a.allows_direct_connections(), direct_connections_allowed(relay));
        prop_assert_eq!(order_a.allows_direct_connections(), !relay);
        prop_assert_eq!(
            order_a.relay_disclosure(),
            if relay { Some(RELAY_REQUIRED_DISCLOSURE) } else { None }
        );
    }

    #[test]
    fn prop_state_machine_matches_ordered_set_and_policy_queries(
        curated in prop::option::of(0u8..10),
        ops in prop::collection::vec(config_op_strategy(), 0..=40),
    ) {
        let mut cfg = match curated {
            Some(byte) => ClientDiscoveryConfig::hosted_with_curated([byte; 32]),
            None => ClientDiscoveryConfig::fresh_self_host(),
        };
        let mut expected_keys: Vec<[u8; 32]> = match curated {
            Some(byte) => vec![[byte; 32]],
            None => Vec::new(),
        };
        let mut expected_relay = false;
        let mut expected_facts = false;

        for op in ops {
            match op {
                ConfigOp::Subscribe(byte) => {
                    let key = [byte; 32];
                    cfg.subscribe(key);
                    cfg.subscribe(key);
                    if !expected_keys.contains(&key) {
                        expected_keys.push(key);
                    }
                }
                ConfigOp::Unsubscribe(byte) => {
                    let key = [byte; 32];
                    cfg.unsubscribe(&key);
                    cfg.unsubscribe(&key);
                    expected_keys.retain(|existing| existing != &key);
                }
                ConfigOp::SetRelay(flag) => {
                    cfg = cfg.with_relay_required(flag);
                    expected_relay = flag;
                }
                ConfigOp::SetFacts(flag) => {
                    cfg = cfg.with_facts_required(flag);
                    expected_facts = flag;
                }
            }

            prop_assert_eq!(&cfg.subscribed_registries, &expected_keys);
            prop_assert_eq!(cfg.subscription_count(), expected_keys.len());
            prop_assert_eq!(cfg.is_invite_only(), expected_keys.is_empty());
            prop_assert_eq!(cfg.relay_required, expected_relay);
            prop_assert_eq!(cfg.facts_required, expected_facts);
            prop_assert_eq!(cfg.allows_direct_connections(), !expected_relay);
            prop_assert_eq!(
                cfg.relay_disclosure(),
                if expected_relay {
                    Some(RELAY_REQUIRED_DISCLOSURE)
                } else {
                    None
                }
            );
            for probe in 0u8..10 {
                let probe_key = [probe; 32];
                prop_assert_eq!(cfg.is_subscribed(&probe_key), expected_keys.contains(&probe_key));
            }
        }
    }

    #[test]
    fn prop_unsubscribe_purges_all_duplicate_entries_in_pub_vec(
        raw_bytes in prop::collection::vec(0u8..6, 0..=24),
        target_byte in 0u8..6,
    ) {
        let target = [target_byte; 32];
        let raw_keys: Vec<[u8; 32]> = raw_bytes.into_iter().map(|b| [b; 32]).collect();
        let expected_remaining: Vec<[u8; 32]> =
            raw_keys.iter().copied().filter(|k| k != &target).collect();

        let mut cfg = ClientDiscoveryConfig {
            subscribed_registries: raw_keys,
            relay_required: false,
            facts_required: false,
        };
        cfg.unsubscribe(&target);

        prop_assert!(!cfg.is_subscribed(&target));
        prop_assert_eq!(&cfg.subscribed_registries, &expected_remaining);
        prop_assert_eq!(cfg.subscription_count(), expected_remaining.len());

        // Re-subscribing appends exactly one copy at the tail.
        cfg.subscribe(target);
        prop_assert!(cfg.is_subscribed(&target));
        prop_assert_eq!(cfg.subscription_count(), expected_remaining.len() + 1);
        prop_assert_eq!(cfg.subscribed_registries.last(), Some(&target));
    }

    #[test]
    fn prop_visibility_lattice_and_monotone_implication(vis in visibility_strategy()) {
        let publishable = pkarr_publishable(vis);
        let listable = registry_listable(vis);

        // Listing in a registry strictly implies pkarr publishability.
        if listable {
            prop_assert!(publishable);
        }

        match vis {
            None => {
                prop_assert!(!publishable);
                prop_assert!(!listable);
            }
            Some(Visibility::Unlisted) => {
                prop_assert!(publishable);
                prop_assert!(!listable);
            }
            Some(Visibility::Listed) => {
                prop_assert!(publishable);
                prop_assert!(listable);
            }
        }
    }

    #[test]
    fn prop_fresh_self_host_and_hosted_with_curated_invariants(curated in any::<[u8; 32]>()) {
        let fresh = ClientDiscoveryConfig::fresh_self_host();
        prop_assert_eq!(&fresh, &ClientDiscoveryConfig::default());
        prop_assert!(fresh.is_invite_only());
        prop_assert_eq!(fresh.subscription_count(), 0);
        prop_assert!(fresh.allows_direct_connections());
        prop_assert!(!fresh.facts_required);
        prop_assert_eq!(fresh.relay_disclosure(), None);

        let hosted = ClientDiscoveryConfig::hosted_with_curated(curated);
        let mut built = ClientDiscoveryConfig::fresh_self_host();
        built.subscribe(curated);

        prop_assert_eq!(&hosted, &built);
        prop_assert!(!hosted.is_invite_only());
        prop_assert_eq!(hosted.subscription_count(), 1);
        prop_assert!(hosted.is_subscribed(&curated));
        let hosted_debug = format!("{hosted:?}");
        prop_assert!(hosted_debug.contains("ClientDiscoveryConfig"));
    }

    #[test]
    fn prop_disclosure_text_and_clone_eq_sensitivity(
        key_a in any::<[u8; 32]>(),
        key_b in any::<[u8; 32]>(),
        relay in any::<bool>(),
        facts in any::<bool>(),
    ) {
        prop_assert!(RELAY_REQUIRED_DISCLOSURE.contains("Relay-required"));
        prop_assert!(RELAY_REQUIRED_DISCLOSURE.contains("expose your IP"));

        let base = ClientDiscoveryConfig::hosted_with_curated(key_a)
            .with_relay_required(relay)
            .with_facts_required(facts);
        prop_assert_eq!(&base, &base.clone());
        prop_assert_ne!(&base, &base.clone().with_relay_required(!relay));
        prop_assert_ne!(&base, &base.clone().with_facts_required(!facts));

        if key_a != key_b {
            let mut extended = base.clone();
            extended.subscribe(key_b);
            prop_assert_ne!(&base, &extended);
        }
    }
}
