#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]
//! Property-based tests for `id_sync::discovery_client` ordering and disclosure invariants.
//!
//! Covers first-seen subscription ordering under duplicates, middle-element
//! unsubscribe/resubscribe order semantics, builder commutativity, relay
//! disclosure bijection, and visibility monotonicity.
//! Refs #10709.

use id_sync::announcement::Visibility;
use id_sync::discovery_client::{
    ClientDiscoveryConfig, RELAY_REQUIRED_DISCLOSURE, direct_connections_allowed,
    pkarr_publishable, registry_listable,
};
use proptest::prelude::*;

fn arb_visibility_opt() -> impl Strategy<Value = Option<Visibility>> {
    prop_oneof![
        Just(None),
        Just(Some(Visibility::Unlisted)),
        Just(Some(Visibility::Listed)),
    ]
}

proptest! {
    #[test]
    fn subscribe_preserves_first_seen_order_and_deduplicates(
        keys in prop::collection::vec(any::<[u8; 32]>(), 0..32),
    ) {
        let mut cfg = ClientDiscoveryConfig::fresh_self_host();
        let mut expected: Vec<[u8; 32]> = Vec::new();
        for key in &keys {
            cfg.subscribe(*key);
            if !expected.contains(key) {
                expected.push(*key);
            }
        }
        prop_assert_eq!(&cfg.subscribed_registries, &expected);
        prop_assert_eq!(cfg.subscription_count(), expected.len());
        prop_assert_eq!(cfg.is_invite_only(), expected.is_empty());
        for key in &expected {
            prop_assert!(cfg.is_subscribed(key));
        }
    }

    #[test]
    fn unsubscribe_middle_and_resubscribe_moves_key_to_tail(
        raw_keys in prop::collection::vec(any::<[u8; 32]>(), 2..16),
        pick_index in any::<usize>(),
    ) {
        let mut cfg = ClientDiscoveryConfig::fresh_self_host();
        for key in raw_keys {
            cfg.subscribe(key);
        }
        if cfg.subscription_count() >= 2 {
            let idx = pick_index % cfg.subscription_count();
            let target = cfg.subscribed_registries[idx];
            let mut remaining = cfg.subscribed_registries.clone();
            remaining.remove(idx);

            cfg.unsubscribe(&target);
            prop_assert!(!cfg.is_subscribed(&target));
            prop_assert_eq!(&cfg.subscribed_registries, &remaining);

            cfg.subscribe(target);
            remaining.push(target);
            prop_assert!(cfg.is_subscribed(&target));
            prop_assert_eq!(&cfg.subscribed_registries, &remaining);
        }
    }

    #[test]
    fn hosted_with_curated_unsubscribe_returns_to_fresh_self_host(
        curated in any::<[u8; 32]>(),
    ) {
        let mut cfg = ClientDiscoveryConfig::hosted_with_curated(curated);
        prop_assert!(!cfg.is_invite_only());
        prop_assert_eq!(cfg.subscription_count(), 1);
        prop_assert!(cfg.is_subscribed(&curated));

        cfg.unsubscribe(&curated);
        prop_assert!(cfg.is_invite_only());
        prop_assert_eq!(cfg.subscription_count(), 0);
        prop_assert_eq!(cfg, ClientDiscoveryConfig::fresh_self_host());
    }

    #[test]
    fn builders_commute_and_relay_disclosure_matches_direct_flag(
        keys in prop::collection::vec(any::<[u8; 32]>(), 0..8),
        relay_required in any::<bool>(),
        facts_required in any::<bool>(),
    ) {
        let mut base = ClientDiscoveryConfig::fresh_self_host();
        for key in keys {
            base.subscribe(key);
        }
        let ab = base
            .clone()
            .with_relay_required(relay_required)
            .with_facts_required(facts_required);
        let ba = base
            .clone()
            .with_facts_required(facts_required)
            .with_relay_required(relay_required);

        prop_assert_eq!(&ab, &ba);
        prop_assert_eq!(&ab.subscribed_registries, &base.subscribed_registries);
        prop_assert_eq!(ab.allows_direct_connections(), direct_connections_allowed(relay_required));
        prop_assert_eq!(ab.allows_direct_connections(), !relay_required);
        let expected_disclosure = if relay_required {
            Some(RELAY_REQUIRED_DISCLOSURE)
        } else {
            None
        };
        prop_assert_eq!(ab.relay_disclosure(), expected_disclosure);
    }

    #[test]
    fn registry_listable_strictly_implies_pkarr_publishable(
        visibility in arb_visibility_opt(),
    ) {
        let pkarr = pkarr_publishable(visibility);
        let listable = registry_listable(visibility);
        if listable {
            prop_assert!(pkarr);
        }
        match visibility {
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
