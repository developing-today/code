#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;

use id_sync::announcement::Visibility;
use id_sync::discovery_client::{
    ClientDiscoveryConfig, RELAY_REQUIRED_DISCLOSURE, direct_connections_allowed,
    pkarr_publishable, registry_listable,
};
use proptest::prelude::*;

fn arb_visibility() -> impl Strategy<Value = Option<Visibility>> {
    prop_oneof![
        Just(None),
        Just(Some(Visibility::Unlisted)),
        Just(Some(Visibility::Listed)),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn prop_subscribe_deduplicates_and_preserves_insertion_order(
        keys in proptest::collection::vec(any::<[u8; 32]>(), 0..24),
        probe in any::<[u8; 32]>(),
    ) {
        let mut cfg = ClientDiscoveryConfig::fresh_self_host();
        let mut expected = Vec::new();
        let mut seen = BTreeSet::new();

        for key in &keys {
            cfg.subscribe(*key);
            if seen.insert(*key) {
                expected.push(*key);
            }
        }

        prop_assert_eq!(&cfg.subscribed_registries, &expected);
        prop_assert_eq!(cfg.subscription_count(), expected.len());
        prop_assert_eq!(cfg.is_invite_only(), expected.is_empty());
        for key in &expected {
            prop_assert!(cfg.is_subscribed(key));
        }
        prop_assert_eq!(cfg.is_subscribed(&probe), seen.contains(&probe));
    }

    #[test]
    fn prop_unsubscribe_removes_key_and_is_idempotent(
        keys in proptest::collection::vec(any::<[u8; 32]>(), 0..20),
        target in any::<[u8; 32]>(),
    ) {
        let mut cfg = ClientDiscoveryConfig::fresh_self_host();
        for key in &keys {
            cfg.subscribe(*key);
        }
        let before = cfg.subscribed_registries.clone();

        cfg.unsubscribe(&target);
        let expected_after: Vec<[u8; 32]> = before.into_iter().filter(|k| k != &target).collect();
        prop_assert_eq!(&cfg.subscribed_registries, &expected_after);
        prop_assert!(!cfg.is_subscribed(&target));
        prop_assert_eq!(cfg.subscription_count(), expected_after.len());
        prop_assert_eq!(cfg.is_invite_only(), expected_after.is_empty());

        // Second unsubscribe is a no-op.
        cfg.unsubscribe(&target);
        prop_assert_eq!(&cfg.subscribed_registries, &expected_after);
    }

    #[test]
    fn prop_hosted_with_curated_initializes_single_subscription_and_defaults(
        curated in any::<[u8; 32]>(),
        other in any::<[u8; 32]>(),
    ) {
        let cfg = ClientDiscoveryConfig::hosted_with_curated(curated);
        prop_assert_eq!(&cfg.subscribed_registries, &vec![curated]);
        prop_assert!(cfg.is_subscribed(&curated));
        prop_assert_eq!(cfg.is_subscribed(&other), other == curated);
        prop_assert!(!cfg.is_invite_only());
        prop_assert_eq!(cfg.subscription_count(), 1);
        prop_assert!(!cfg.relay_required);
        prop_assert!(!cfg.facts_required);
        prop_assert!(cfg.allows_direct_connections());
        prop_assert_eq!(cfg.relay_disclosure(), None);
    }

    #[test]
    fn prop_fresh_self_host_matches_default_invite_only(probe in any::<[u8; 32]>()) {
        let cfg = ClientDiscoveryConfig::fresh_self_host();
        prop_assert_eq!(&cfg, &ClientDiscoveryConfig::default());
        prop_assert!(cfg.is_invite_only());
        prop_assert_eq!(cfg.subscription_count(), 0);
        prop_assert!(!cfg.is_subscribed(&probe));
        prop_assert!(!cfg.relay_required);
        prop_assert!(!cfg.facts_required);
        prop_assert!(cfg.allows_direct_connections());
        prop_assert_eq!(cfg.relay_disclosure(), None);
    }

    #[test]
    fn prop_relay_required_controls_direct_connections_and_disclosure(
        keys in proptest::collection::vec(any::<[u8; 32]>(), 0..8),
        relay_required in any::<bool>(),
        facts_required in any::<bool>(),
    ) {
        let mut base = ClientDiscoveryConfig::fresh_self_host();
        for key in &keys {
            base.subscribe(*key);
        }
        let expected_regs = base.subscribed_registries.clone();

        let cfg = base
            .with_relay_required(relay_required)
            .with_facts_required(facts_required);

        prop_assert_eq!(&cfg.subscribed_registries, &expected_regs);
        prop_assert_eq!(cfg.relay_required, relay_required);
        prop_assert_eq!(cfg.facts_required, facts_required);
        prop_assert_eq!(cfg.allows_direct_connections(), !relay_required);
        prop_assert_eq!(
            cfg.allows_direct_connections(),
            direct_connections_allowed(relay_required)
        );
        let expected_disclosure = if relay_required {
            Some(RELAY_REQUIRED_DISCLOSURE)
        } else {
            None
        };
        prop_assert_eq!(cfg.relay_disclosure(), expected_disclosure);
    }

    #[test]
    fn prop_visibility_gates_pkarr_and_registry_invariants(vis in arb_visibility()) {
        let pkarr = pkarr_publishable(vis);
        let listed = registry_listable(vis);

        prop_assert_eq!(pkarr, vis.is_some());
        prop_assert_eq!(listed, matches!(vis, Some(Visibility::Listed)));
        // Registry-listable strictly implies pkarr-publishable.
        prop_assert!(!listed || pkarr);
    }

    #[test]
    fn prop_builders_are_pure_and_do_not_mutate_original(
        curated in any::<[u8; 32]>(),
        relay_required in any::<bool>(),
        facts_required in any::<bool>(),
    ) {
        let orig = ClientDiscoveryConfig::hosted_with_curated(curated);
        let updated = orig
            .clone()
            .with_relay_required(relay_required)
            .with_facts_required(facts_required);

        prop_assert!(!orig.relay_required);
        prop_assert!(!orig.facts_required);
        prop_assert_eq!(updated.relay_required, relay_required);
        prop_assert_eq!(updated.facts_required, facts_required);
        prop_assert_eq!(&orig.subscribed_registries, &updated.subscribed_registries);
    }
}
