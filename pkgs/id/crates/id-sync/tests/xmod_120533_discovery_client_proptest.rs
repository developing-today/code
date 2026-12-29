//! Property-based tests for `id_sync::discovery_client` policy builders,
//! subscription ordering, direct-field duplicate cleanup, and visibility lattice
//! invariants (run 20261226-120533, Refs #10709, Refs #6287, Refs #15646, Refs #18843).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::HashSet;

use id_sync::announcement::Visibility;
use id_sync::discovery_client::{
    ClientDiscoveryConfig, RELAY_REQUIRED_DISCLOSURE, direct_connections_allowed,
    pkarr_publishable, registry_listable,
};
use proptest::prelude::*;

fn reg_key(seed: u8) -> [u8; 32] {
    let mut k = [0_u8; 32];
    k[0] = seed;
    k[31] = seed.wrapping_mul(17);
    k
}

#[derive(Clone, Copy, Debug)]
enum SubAction {
    Subscribe(u8),
    Unsubscribe(u8),
}

fn sub_action_strategy() -> impl Strategy<Value = SubAction> {
    prop_oneof![
        (0_u8..32_u8).prop_map(SubAction::Subscribe),
        (0_u8..32_u8).prop_map(SubAction::Unsubscribe),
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
    fn prop_builders_and_policy_helpers_preserve_subscriptions_and_flags(
        seeds in prop::collection::vec(0_u8..32_u8, 0..16),
        relay_required in any::<bool>(),
        facts_required in any::<bool>(),
    ) {
        let mut base = ClientDiscoveryConfig::fresh_self_host();
        for s in seeds {
            base.subscribe(reg_key(s));
        }
        let expected_subs = base.subscribed_registries.clone();
        let expected_count = expected_subs.len();
        let expected_invite_only = expected_subs.is_empty();

        let configured = base
            .with_relay_required(relay_required)
            .with_facts_required(facts_required);

        prop_assert_eq!(&configured.subscribed_registries, &expected_subs);
        prop_assert_eq!(configured.subscription_count(), expected_count);
        prop_assert_eq!(configured.is_invite_only(), expected_invite_only);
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
    }

    #[test]
    fn prop_subscribe_unsubscribe_order_preservation_and_metrics_parity(
        actions in prop::collection::vec(sub_action_strategy(), 0..80),
    ) {
        let mut config = ClientDiscoveryConfig::default();
        let mut model: Vec<[u8; 32]> = Vec::new();

        for action in actions {
            match action {
                SubAction::Subscribe(seed) => {
                    let key = reg_key(seed);
                    config.subscribe(key);
                    if !model.contains(&key) {
                        model.push(key);
                    }
                }
                SubAction::Unsubscribe(seed) => {
                    let key = reg_key(seed);
                    config.unsubscribe(&key);
                    model.retain(|k| k != &key);
                }
            }

            prop_assert_eq!(&config.subscribed_registries, &model);
            prop_assert_eq!(config.subscription_count(), model.len());
            prop_assert_eq!(config.is_invite_only(), model.is_empty());

            let unique: HashSet<[u8; 32]> = config.subscribed_registries.iter().copied().collect();
            prop_assert_eq!(unique.len(), config.subscription_count());
        }
    }

    #[test]
    fn prop_hosted_with_curated_vs_fresh_self_host_invariants(
        curated in any::<[u8; 32]>(),
    ) {
        let mut hosted = ClientDiscoveryConfig::hosted_with_curated(curated);
        let mut self_host = ClientDiscoveryConfig::fresh_self_host();
        self_host.subscribe(curated);

        prop_assert_eq!(&hosted, &self_host);
        prop_assert_eq!(hosted.subscription_count(), 1);
        prop_assert!(!hosted.is_invite_only());
        prop_assert!(hosted.is_subscribed(&curated));
        prop_assert!(hosted.allows_direct_connections());
        prop_assert!(!hosted.facts_required);
        prop_assert_eq!(hosted.relay_disclosure(), None);

        hosted.unsubscribe(&curated);
        prop_assert_eq!(&hosted, &ClientDiscoveryConfig::default());
        prop_assert!(hosted.is_invite_only());
        prop_assert_eq!(hosted.subscription_count(), 0);
    }

    #[test]
    fn prop_unsubscribe_removes_all_duplicates_even_from_direct_struct_init(
        target_seed in 0_u8..16_u8,
        raw_seeds in prop::collection::vec(0_u8..16_u8, 0..32),
    ) {
        let target = reg_key(target_seed);
        let raw_keys: Vec<[u8; 32]> = raw_seeds.into_iter().map(reg_key).collect();
        let expected_remaining: Vec<[u8; 32]> = raw_keys
            .iter()
            .copied()
            .filter(|k| k != &target)
            .collect();

        let mut config = ClientDiscoveryConfig {
            subscribed_registries: raw_keys,
            relay_required: false,
            facts_required: false,
        };
        config.unsubscribe(&target);

        prop_assert!(!config.is_subscribed(&target));
        prop_assert_eq!(config.subscribed_registries, expected_remaining);
    }

    #[test]
    fn prop_visibility_lattice_monotonicity_and_private_isolation(
        vis in visibility_strategy(),
    ) {
        let pkarr = pkarr_publishable(vis);
        let listed = registry_listable(vis);

        // Monotonicity: registry-listable strictly implies pkarr-publishable.
        if listed {
            prop_assert!(pkarr);
        }

        match vis {
            None => {
                prop_assert!(!pkarr);
                prop_assert!(!listed);
            }
            Some(Visibility::Unlisted) => {
                prop_assert!(pkarr);
                prop_assert!(!listed);
            }
            Some(Visibility::Listed) => {
                prop_assert!(pkarr);
                prop_assert!(listed);
            }
        }
    }

    #[test]
    fn prop_relay_disclosure_contract_and_flag_idempotence(
        relay in any::<bool>(),
        facts_a in any::<bool>(),
        facts_b in any::<bool>(),
    ) {
        prop_assert!(!RELAY_REQUIRED_DISCLOSURE.is_empty());
        prop_assert!(RELAY_REQUIRED_DISCLOSURE.contains("IP"));

        let once = ClientDiscoveryConfig::default().with_relay_required(relay);
        let twice = once.clone().with_relay_required(relay);
        prop_assert_eq!(&once, &twice);

        let a = once.clone().with_facts_required(facts_a);
        let b = once.with_facts_required(facts_b);
        prop_assert_eq!(a.allows_direct_connections(), b.allows_direct_connections());
        prop_assert_eq!(a.relay_disclosure(), b.relay_disclosure());
    }
}
