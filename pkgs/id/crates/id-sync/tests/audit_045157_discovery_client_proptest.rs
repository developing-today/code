//! Property-based tests for [`id_sync::discovery_client`].
//!
//! Audited target: `pkgs/id/crates/id-sync/src/discovery_client.rs`.
//! Covers builder flag commutativity and idempotence, relay disclosure and
//! direct-connection invariants, ordered-set `subscribe`/`unsubscribe`
//! transitions, duplicate cleanup on directly constructed configs,
//! constructor defaults, and visibility gate implications.

use std::collections::HashSet;

use id_sync::announcement::Visibility;
use id_sync::discovery_client::{
    ClientDiscoveryConfig, RELAY_REQUIRED_DISCLOSURE, direct_connections_allowed,
    pkarr_publishable, registry_listable,
};
use proptest::prelude::*;

#[derive(Clone, Copy, Debug)]
enum ConfigOp {
    Subscribe([u8; 32]),
    Unsubscribe([u8; 32]),
}

fn arb_small_key() -> impl Strategy<Value = [u8; 32]> {
    (0u8..6u8).prop_map(|byte| [byte; 32])
}

fn arb_op() -> impl Strategy<Value = ConfigOp> {
    prop_oneof![
        arb_small_key().prop_map(ConfigOp::Subscribe),
        arb_small_key().prop_map(ConfigOp::Unsubscribe),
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
    fn builder_flags_are_commutative_and_preserve_subscriptions(
        keys in prop::collection::vec(arb_small_key(), 0..12),
        relay_a in any::<bool>(),
        relay_b in any::<bool>(),
        facts_a in any::<bool>(),
        facts_b in any::<bool>(),
    ) {
        let mut base = ClientDiscoveryConfig::fresh_self_host();
        for key in keys {
            base.subscribe(key);
        }

        let relay_then_facts = base
            .clone()
            .with_relay_required(relay_a)
            .with_facts_required(facts_a);
        let facts_then_relay = base
            .clone()
            .with_facts_required(facts_a)
            .with_relay_required(relay_a);

        prop_assert_eq!(&relay_then_facts, &facts_then_relay);
        prop_assert_eq!(relay_then_facts.relay_required, relay_a);
        prop_assert_eq!(relay_then_facts.facts_required, facts_a);
        prop_assert_eq!(
            &relay_then_facts.subscribed_registries,
            &base.subscribed_registries
        );
        prop_assert_eq!(
            relay_then_facts.subscription_count(),
            base.subscription_count()
        );
        prop_assert_eq!(relay_then_facts.is_invite_only(), base.is_invite_only());

        let overwritten = relay_then_facts
            .with_relay_required(relay_b)
            .with_facts_required(facts_b);
        prop_assert_eq!(overwritten.relay_required, relay_b);
        prop_assert_eq!(overwritten.facts_required, facts_b);
        prop_assert_eq!(
            &overwritten.subscribed_registries,
            &base.subscribed_registries
        );
    }

    #[test]
    fn relay_required_controls_direct_connections_and_disclosure_bijectively(
        keys in prop::collection::vec(arb_small_key(), 0..8),
        relay_required in any::<bool>(),
        facts_required in any::<bool>(),
    ) {
        let mut cfg = ClientDiscoveryConfig::fresh_self_host()
            .with_relay_required(relay_required)
            .with_facts_required(facts_required);
        for key in keys {
            cfg.subscribe(key);
        }

        prop_assert_eq!(
            cfg.allows_direct_connections(),
            direct_connections_allowed(relay_required)
        );
        prop_assert_eq!(cfg.allows_direct_connections(), !relay_required);
        prop_assert!(!RELAY_REQUIRED_DISCLOSURE.is_empty());

        if relay_required {
            prop_assert_eq!(cfg.relay_disclosure(), Some(RELAY_REQUIRED_DISCLOSURE));
        } else {
            prop_assert_eq!(cfg.relay_disclosure(), None);
        }
        prop_assert_eq!(
            cfg.relay_disclosure().is_some(),
            !cfg.allows_direct_connections()
        );
    }

    #[test]
    fn stateful_subscribe_unsubscribe_preserves_ordered_set_and_count_invariants(
        use_hosted in any::<bool>(),
        seed_key in arb_small_key(),
        ops in prop::collection::vec(arb_op(), 0..40),
    ) {
        let mut cfg = if use_hosted {
            ClientDiscoveryConfig::hosted_with_curated(seed_key)
        } else {
            ClientDiscoveryConfig::fresh_self_host()
        };
        let mut expected = if use_hosted {
            vec![seed_key]
        } else {
            Vec::new()
        };

        for op in ops {
            match op {
                ConfigOp::Subscribe(key) => {
                    cfg.subscribe(key);
                    if !expected.contains(&key) {
                        expected.push(key);
                    }
                }
                ConfigOp::Unsubscribe(key) => {
                    cfg.unsubscribe(&key);
                    expected.retain(|existing| existing != &key);
                }
            }

            prop_assert_eq!(&cfg.subscribed_registries, &expected);
            prop_assert_eq!(cfg.subscription_count(), expected.len());
            prop_assert_eq!(cfg.is_invite_only(), expected.is_empty());

            let unique: HashSet<[u8; 32]> =
                cfg.subscribed_registries.iter().copied().collect();
            prop_assert_eq!(unique.len(), cfg.subscription_count());

            for byte in 0u8..6u8 {
                let probe = [byte; 32];
                prop_assert_eq!(cfg.is_subscribed(&probe), expected.contains(&probe));
            }
        }
    }

    #[test]
    fn unsubscribe_purges_all_copies_from_directly_constructed_duplicates(
        raw_keys in prop::collection::vec(arb_small_key(), 0..24),
        target in arb_small_key(),
    ) {
        let mut cfg = ClientDiscoveryConfig {
            subscribed_registries: raw_keys.clone(),
            relay_required: false,
            facts_required: false,
        };

        prop_assert_eq!(cfg.subscription_count(), raw_keys.len());
        prop_assert_eq!(cfg.is_invite_only(), raw_keys.is_empty());
        prop_assert_eq!(cfg.is_subscribed(&target), raw_keys.contains(&target));

        cfg.unsubscribe(&target);

        let expected_remaining: Vec<[u8; 32]> = raw_keys
            .iter()
            .copied()
            .filter(|key| key != &target)
            .collect();

        prop_assert!(!cfg.is_subscribed(&target));
        prop_assert_eq!(&cfg.subscribed_registries, &expected_remaining);
        prop_assert_eq!(cfg.subscription_count(), expected_remaining.len());
        prop_assert_eq!(cfg.is_invite_only(), expected_remaining.is_empty());

        let snapshot = cfg.clone();
        cfg.unsubscribe(&target);
        prop_assert_eq!(&cfg, &snapshot);
    }

    #[test]
    fn hosted_and_self_host_constructors_match_documented_defaults(
        curated_key in any::<[u8; 32]>(),
    ) {
        let fresh = ClientDiscoveryConfig::fresh_self_host();
        prop_assert_eq!(&fresh, &ClientDiscoveryConfig::default());
        prop_assert!(fresh.is_invite_only());
        prop_assert_eq!(fresh.subscription_count(), 0);
        prop_assert!(!fresh.relay_required);
        prop_assert!(!fresh.facts_required);
        prop_assert!(fresh.allows_direct_connections());
        prop_assert_eq!(fresh.relay_disclosure(), None);

        let mut hosted = ClientDiscoveryConfig::hosted_with_curated(curated_key);
        prop_assert!(!hosted.is_invite_only());
        prop_assert_eq!(hosted.subscription_count(), 1);
        prop_assert!(hosted.is_subscribed(&curated_key));
        prop_assert!(!hosted.relay_required);
        prop_assert!(!hosted.facts_required);
        prop_assert!(hosted.allows_direct_connections());
        prop_assert_eq!(hosted.relay_disclosure(), None);

        hosted.subscribe(curated_key);
        prop_assert_eq!(hosted.subscription_count(), 1);

        hosted.unsubscribe(&curated_key);
        prop_assert_eq!(&hosted, &fresh);
    }

    #[test]
    fn visibility_gates_satisfy_monotonic_implication_and_exact_truth_table(
        visibility in arb_visibility(),
    ) {
        let publishable = pkarr_publishable(visibility);
        let listable = registry_listable(visibility);

        prop_assert!(!listable || publishable);
        prop_assert_eq!(publishable, visibility.is_some());
        prop_assert_eq!(listable, matches!(visibility, Some(Visibility::Listed)));
    }

    #[test]
    fn clone_eq_and_debug_format_are_consistent(
        keys in prop::collection::vec(any::<[u8; 32]>(), 0..8),
        relay_required in any::<bool>(),
        facts_required in any::<bool>(),
    ) {
        let mut cfg = ClientDiscoveryConfig::fresh_self_host()
            .with_relay_required(relay_required)
            .with_facts_required(facts_required);
        for key in keys {
            cfg.subscribe(key);
        }

        let cloned = cfg.clone();
        prop_assert_eq!(&cfg, &cloned);

        let debug_repr = format!("{cfg:?}");
        prop_assert!(debug_repr.contains("ClientDiscoveryConfig"));
    }
}
