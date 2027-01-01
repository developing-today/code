//! Property-based tests for [`id_sync::discovery_client`] (`Refs #29141`, `Refs #10709`).
//!
//! Covers registry subscription deduplication and order preservation, idempotent
//! unsubscription, fresh self-host vs. hosted curated defaults, relay/facts builder
//! commutativity and disclosures, and the visibility publishability/listability matrix.

use std::collections::BTreeSet;

use id_sync::announcement::Visibility;
use id_sync::discovery_client::{
    ClientDiscoveryConfig, RELAY_REQUIRED_DISCLOSURE, direct_connections_allowed,
    pkarr_publishable, registry_listable,
};
use proptest::prelude::*;

fn arb_key_byte() -> impl Strategy<Value = [u8; 32]> {
    (0u8..=16u8).prop_map(|b| [b; 32])
}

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
    fn subscribe_is_idempotent_preserves_first_seen_order_and_dedups(
        keys in prop::collection::vec(arb_key_byte(), 0..32),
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

        // Re-subscribing every key is a pure no-op.
        let snapshot = cfg.clone();
        for key in &keys {
            cfg.subscribe(*key);
        }
        prop_assert_eq!(cfg, snapshot);
    }

    #[test]
    fn unsubscribe_removes_only_target_preserves_order_and_is_idempotent(
        keys in prop::collection::vec(arb_key_byte(), 1..24),
        remove_idx in any::<usize>(),
        absent_byte in 100u8..=250u8,
    ) {
        let mut cfg = ClientDiscoveryConfig::fresh_self_host();
        for key in &keys {
            cfg.subscribe(*key);
        }
        let target = cfg.subscribed_registries[remove_idx % cfg.subscribed_registries.len()];
        let expected_remaining: Vec<[u8; 32]> = cfg
            .subscribed_registries
            .iter()
            .copied()
            .filter(|k| *k != target)
            .collect();

        cfg.unsubscribe(&target);
        prop_assert!(!cfg.is_subscribed(&target));
        prop_assert_eq!(&cfg.subscribed_registries, &expected_remaining);
        prop_assert_eq!(cfg.subscription_count(), expected_remaining.len());

        // Second unsubscribe and unsubscribing an unknown key are no-ops.
        let after_first = cfg.clone();
        cfg.unsubscribe(&target);
        cfg.unsubscribe(&[absent_byte; 32]);
        prop_assert_eq!(cfg, after_first);
    }

    #[test]
    fn hosted_with_curated_and_fresh_self_host_defaults(
        curated_key in any::<[u8; 32]>(),
    ) {
        let fresh = ClientDiscoveryConfig::fresh_self_host();
        prop_assert!(fresh.is_invite_only());
        prop_assert_eq!(fresh.subscription_count(), 0);
        prop_assert!(!fresh.relay_required);
        prop_assert!(!fresh.facts_required);
        prop_assert!(fresh.allows_direct_connections());
        prop_assert_eq!(fresh.relay_disclosure(), None);

        let hosted = ClientDiscoveryConfig::hosted_with_curated(curated_key);
        prop_assert!(!hosted.is_invite_only());
        prop_assert_eq!(hosted.subscription_count(), 1);
        prop_assert!(hosted.is_subscribed(&curated_key));
        prop_assert!(!hosted.relay_required);
        prop_assert!(!hosted.facts_required);
        prop_assert!(hosted.allows_direct_connections());
        prop_assert_eq!(hosted.relay_disclosure(), None);
    }

    #[test]
    fn relay_and_facts_builders_commute_and_match_disclosure(
        relay_required in any::<bool>(),
        facts_required in any::<bool>(),
        curated_key in any::<[u8; 32]>(),
    ) {
        let a = ClientDiscoveryConfig::hosted_with_curated(curated_key)
            .with_relay_required(relay_required)
            .with_facts_required(facts_required);
        let b = ClientDiscoveryConfig::hosted_with_curated(curated_key)
            .with_facts_required(facts_required)
            .with_relay_required(relay_required);

        prop_assert_eq!(&a, &b);
        prop_assert_eq!(a.relay_required, relay_required);
        prop_assert_eq!(a.facts_required, facts_required);
        prop_assert_eq!(a.allows_direct_connections(), !relay_required);
        prop_assert_eq!(
            a.allows_direct_connections(),
            direct_connections_allowed(relay_required)
        );
        if relay_required {
            prop_assert_eq!(a.relay_disclosure(), Some(RELAY_REQUIRED_DISCLOSURE));
        } else {
            prop_assert_eq!(a.relay_disclosure(), None);
        }
    }

    #[test]
    fn visibility_publishability_and_listability_invariants(
        vis in arb_visibility(),
    ) {
        let pkarr = pkarr_publishable(vis);
        let listable = registry_listable(vis);

        // Any registry-listable world must also be pkarr-publishable.
        if listable {
            prop_assert!(pkarr);
        }

        match vis {
            None => {
                prop_assert!(!pkarr);
                prop_assert!(!listable);
            }
            Some(Visibility::Unlisted) => {
                prop_assert!(pkarr);
                prop_assert!(!listable);
            }
            Some(Visibility::Listed) => {
                prop_assert!(pkarr);
                prop_assert!(listable);
            }
        }
    }
}
