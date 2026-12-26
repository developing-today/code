//! Property-based tests for `id_sync::discovery_client`.
//!
//! Exercises `ClientDiscoveryConfig` policy builders (`with_relay_required`,
//! `with_facts_required`), query helpers (`is_invite_only`, `subscription_count`,
//! `allows_direct_connections`, `relay_disclosure`), mixed state-machine
//! transitions across `subscribe`/`unsubscribe`, re-subscription ordering, and
//! `pkarr_publishable`/`registry_listable` visibility monotonicity.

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
    SetRelayRequired(bool),
    SetFactsRequired(bool),
}

fn key_from_tag(tag: u8) -> [u8; 32] {
    [tag; 32]
}

fn arb_config_op() -> impl Strategy<Value = ConfigOp> {
    prop_oneof![
        (0_u8..12_u8).prop_map(ConfigOp::Subscribe),
        (0_u8..12_u8).prop_map(ConfigOp::Unsubscribe),
        any::<bool>().prop_map(ConfigOp::SetRelayRequired),
        any::<bool>().prop_map(ConfigOp::SetFactsRequired),
    ]
}

fn arb_visibility() -> impl Strategy<Value = Option<Visibility>> {
    prop_oneof![
        Just(None),
        Just(Some(Visibility::Unlisted)),
        Just(Some(Visibility::Listed)),
    ]
}

fn arb_distinct_tags(min_len: usize, max_len: usize) -> impl Strategy<Value = Vec<u8>> {
    prop::collection::vec(0_u8..32_u8, min_len..=max_len).prop_map(|tags| {
        let mut unique = Vec::new();
        for tag in tags {
            if !unique.contains(&tag) {
                unique.push(tag);
            }
        }
        unique
    })
}

fn assert_no_duplicates(keys: &[[u8; 32]]) -> bool {
    for (idx, key) in keys.iter().enumerate() {
        if let Some(rest) = keys.get(idx.saturating_add(1)..) {
            if rest.contains(key) {
                return false;
            }
        }
    }
    true
}

#[test]
fn relay_required_disclosure_constant_is_non_empty_and_honest() {
    assert!(!RELAY_REQUIRED_DISCLOSURE.is_empty());
    assert!(RELAY_REQUIRED_DISCLOSURE.contains("relay"));
    assert!(RELAY_REQUIRED_DISCLOSURE.contains("expose your IP"));
}

proptest! {
    #[test]
    fn state_machine_policy_and_subscription_invariants(
        start_hosted in any::<bool>(),
        curated_tag in 0_u8..12_u8,
        ops in prop::collection::vec(arb_config_op(), 0..=32),
    ) {
        let (mut cfg, mut expected_keys) = if start_hosted {
            let k = key_from_tag(curated_tag);
            (ClientDiscoveryConfig::hosted_with_curated(k), vec![k])
        } else {
            (ClientDiscoveryConfig::fresh_self_host(), Vec::new())
        };
        let mut expected_relay = false;
        let mut expected_facts = false;

        for op in ops {
            match op {
                ConfigOp::Subscribe(tag) => {
                    let k = key_from_tag(tag);
                    cfg.subscribe(k);
                    if !expected_keys.contains(&k) {
                        expected_keys.push(k);
                    }
                }
                ConfigOp::Unsubscribe(tag) => {
                    let k = key_from_tag(tag);
                    cfg.unsubscribe(&k);
                    expected_keys.retain(|existing| existing != &k);
                }
                ConfigOp::SetRelayRequired(flag) => {
                    cfg = cfg.with_relay_required(flag);
                    expected_relay = flag;
                }
                ConfigOp::SetFactsRequired(flag) => {
                    cfg = cfg.with_facts_required(flag);
                    expected_facts = flag;
                }
            }

            prop_assert_eq!(&cfg.subscribed_registries, &expected_keys);
            prop_assert!(assert_no_duplicates(&cfg.subscribed_registries));
            prop_assert_eq!(cfg.subscription_count(), expected_keys.len());
            prop_assert_eq!(cfg.is_invite_only(), expected_keys.is_empty());
            prop_assert_eq!(cfg.relay_required, expected_relay);
            prop_assert_eq!(cfg.facts_required, expected_facts);
            prop_assert_eq!(
                cfg.allows_direct_connections(),
                direct_connections_allowed(expected_relay)
            );
            prop_assert_eq!(cfg.allows_direct_connections(), !expected_relay);
            let expected_disclosure = if expected_relay {
                Some(RELAY_REQUIRED_DISCLOSURE)
            } else {
                None
            };
            prop_assert_eq!(cfg.relay_disclosure(), expected_disclosure);

            for tag in 0_u8..12_u8 {
                let k = key_from_tag(tag);
                prop_assert_eq!(cfg.is_subscribed(&k), expected_keys.contains(&k));
            }
        }
    }

    #[test]
    fn builder_methods_preserve_subscriptions_and_commute(
        tags in arb_distinct_tags(0, 8),
        init_relay in any::<bool>(),
        init_facts in any::<bool>(),
        next_relay in any::<bool>(),
        next_facts in any::<bool>(),
    ) {
        let mut base = ClientDiscoveryConfig::fresh_self_host()
            .with_relay_required(init_relay)
            .with_facts_required(init_facts);
        for tag in &tags {
            base.subscribe(key_from_tag(*tag));
        }

        let order_ab = base
            .clone()
            .with_relay_required(next_relay)
            .with_facts_required(next_facts);
        let order_ba = base
            .clone()
            .with_facts_required(next_facts)
            .with_relay_required(next_relay);

        prop_assert_eq!(&order_ab, &order_ba);
        prop_assert_eq!(&order_ab.subscribed_registries, &base.subscribed_registries);
        prop_assert_eq!(order_ab.relay_required, next_relay);
        prop_assert_eq!(order_ab.facts_required, next_facts);
    }

    #[test]
    fn builder_methods_last_write_wins(
        tags in arb_distinct_tags(0, 6),
        r1 in any::<bool>(),
        r2 in any::<bool>(),
        f1 in any::<bool>(),
        f2 in any::<bool>(),
    ) {
        let mut base = ClientDiscoveryConfig::fresh_self_host();
        for tag in &tags {
            base.subscribe(key_from_tag(*tag));
        }

        let chained = base
            .clone()
            .with_relay_required(r1)
            .with_relay_required(r2)
            .with_facts_required(f1)
            .with_facts_required(f2);
        let direct = base
            .with_relay_required(r2)
            .with_facts_required(f2);

        prop_assert_eq!(chained, direct);
    }

    #[test]
    fn resubscribing_after_unsubscribe_moves_key_to_tail(
        tags in arb_distinct_tags(2, 8).prop_filter("need at least two distinct tags", |t| t.len() >= 2),
        pick in any::<usize>(),
    ) {
        let idx = pick % tags.len();
        let Some(&chosen_tag) = tags.get(idx) else {
            return Ok(());
        };
        let chosen_key = key_from_tag(chosen_tag);

        let mut cfg = ClientDiscoveryConfig::fresh_self_host();
        for &tag in &tags {
            cfg.subscribe(key_from_tag(tag));
        }
        let original_count = cfg.subscription_count();

        cfg.unsubscribe(&chosen_key);
        prop_assert!(!cfg.is_subscribed(&chosen_key));
        prop_assert_eq!(cfg.subscription_count(), original_count.saturating_sub(1));

        cfg.subscribe(chosen_key);
        prop_assert!(cfg.is_subscribed(&chosen_key));
        prop_assert_eq!(cfg.subscription_count(), original_count);
        prop_assert_eq!(cfg.subscribed_registries.last(), Some(&chosen_key));

        let mut expected: Vec<[u8; 32]> = tags
            .iter()
            .copied()
            .filter(|&t| t != chosen_tag)
            .map(key_from_tag)
            .collect();
        expected.push(chosen_key);
        prop_assert_eq!(cfg.subscribed_registries, expected);
    }

    #[test]
    fn visibility_monotonicity_and_private_isolation(vis in arb_visibility()) {
        let publishable = pkarr_publishable(vis);
        let listable = registry_listable(vis);

        // Monotonicity: any listable visibility must also be pkarr-publishable.
        prop_assert!(!listable || publishable);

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
    fn hosted_with_curated_never_invite_only_and_defaults_permissive(
        curated in prop::array::uniform32(any::<u8>()),
        other in prop::array::uniform32(any::<u8>()),
    ) {
        let cfg = ClientDiscoveryConfig::hosted_with_curated(curated);
        prop_assert!(!cfg.is_invite_only());
        prop_assert_eq!(cfg.subscription_count(), 1);
        prop_assert!(cfg.is_subscribed(&curated));
        prop_assert_eq!(cfg.is_subscribed(&other), other == curated);
        prop_assert!(cfg.allows_direct_connections());
        prop_assert_eq!(cfg.relay_disclosure(), None);
        prop_assert!(!cfg.facts_required);
    }
}
