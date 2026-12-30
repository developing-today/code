//! Property-based audit suite for `id-sync` `discovery_client`.
//!
//! Covers subscription set uniqueness and order preservation, default vs
//! hosted-curated config invariants, commuting relay/facts builder flags and
//! disclosure semantics, visibility publishability/listability implication,
//! and subscribe/unsubscribe idempotence (Refs #10709, #15646).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use id_sync::announcement::Visibility;
use id_sync::discovery_client::{
    ClientDiscoveryConfig, RELAY_REQUIRED_DISCLOSURE, direct_connections_allowed,
    pkarr_publishable, registry_listable,
};
use proptest::prelude::*;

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
    fn subscribe_unsubscribe_order_uniqueness_and_count_invariants(
        ops in prop::collection::vec((any::<bool>(), 0u8..12u8), 0..=48),
    ) {
        let mut config = ClientDiscoveryConfig::fresh_self_host();
        let mut model: Vec<[u8; 32]> = Vec::new();

        for (is_sub, key_byte) in ops {
            let key = [key_byte; 32];
            if is_sub {
                config.subscribe(key);
                if !model.contains(&key) {
                    model.push(key);
                }
            } else {
                config.unsubscribe(&key);
                model.retain(|k| k != &key);
            }

            prop_assert_eq!(&config.subscribed_registries, &model);
            prop_assert_eq!(config.subscription_count(), model.len());
            prop_assert_eq!(config.is_invite_only(), model.is_empty());

            let unique: BTreeSet<[u8; 32]> = config.subscribed_registries.iter().copied().collect();
            prop_assert_eq!(unique.len(), config.subscribed_registries.len());

            for b in 0u8..12u8 {
                let probe = [b; 32];
                prop_assert_eq!(config.is_subscribed(&probe), unique.contains(&probe));
            }
        }
    }

    #[test]
    fn hosted_with_curated_and_fresh_self_host_defaults(
        curated_key in any::<[u8; 32]>(),
        other_key in any::<[u8; 32]>(),
    ) {
        prop_assume!(curated_key != other_key);

        let fresh = ClientDiscoveryConfig::fresh_self_host();
        prop_assert_eq!(&fresh, &ClientDiscoveryConfig::default());
        prop_assert!(fresh.is_invite_only());
        prop_assert_eq!(fresh.subscription_count(), 0);
        prop_assert!(fresh.allows_direct_connections());
        prop_assert_eq!(fresh.relay_disclosure(), None);
        prop_assert!(!fresh.facts_required);

        let mut hosted = ClientDiscoveryConfig::hosted_with_curated(curated_key);
        prop_assert!(!hosted.is_invite_only());
        prop_assert_eq!(hosted.subscription_count(), 1);
        prop_assert!(hosted.is_subscribed(&curated_key));
        prop_assert!(!hosted.is_subscribed(&other_key));
        prop_assert!(hosted.allows_direct_connections());
        prop_assert_eq!(hosted.relay_disclosure(), None);
        prop_assert!(!hosted.facts_required);

        hosted.unsubscribe(&curated_key);
        prop_assert_eq!(hosted, fresh);
    }

    #[test]
    fn relay_and_facts_builders_preserve_subscriptions_and_disclosure(
        keys in prop::collection::vec(any::<[u8; 32]>(), 0..=8),
        relay_required in any::<bool>(),
        facts_required in any::<bool>(),
    ) {
        let mut base = ClientDiscoveryConfig::fresh_self_host();
        for key in keys {
            base.subscribe(key);
        }

        let built_ab = base
            .clone()
            .with_relay_required(relay_required)
            .with_facts_required(facts_required);
        let built_ba = base
            .clone()
            .with_facts_required(facts_required)
            .with_relay_required(relay_required);

        prop_assert_eq!(&built_ab, &built_ba);
        prop_assert_eq!(&built_ab.subscribed_registries, &base.subscribed_registries);
        prop_assert_eq!(built_ab.relay_required, relay_required);
        prop_assert_eq!(built_ab.facts_required, facts_required);
        prop_assert_eq!(
            built_ab.allows_direct_connections(),
            direct_connections_allowed(relay_required)
        );
        prop_assert_eq!(built_ab.allows_direct_connections(), !relay_required);
        prop_assert_eq!(
            built_ab.relay_disclosure(),
            if relay_required {
                Some(RELAY_REQUIRED_DISCLOSURE)
            } else {
                None
            }
        );
    }

    #[test]
    fn visibility_publishability_and_listability_monotone_implication(
        vis in visibility_strategy(),
    ) {
        let pub_pkarr = pkarr_publishable(vis);
        let listable = registry_listable(vis);

        // Being registry-listable always implies being pkarr-publishable.
        if listable {
            prop_assert!(pub_pkarr);
        }

        match vis {
            None => {
                prop_assert!(!pub_pkarr);
                prop_assert!(!listable);
            }
            Some(Visibility::Unlisted) => {
                prop_assert!(pub_pkarr);
                prop_assert!(!listable);
            }
            Some(Visibility::Listed) => {
                prop_assert!(pub_pkarr);
                prop_assert!(listable);
            }
        }
    }

    #[test]
    fn subscribe_and_unsubscribe_idempotence(
        initial_keys in prop::collection::vec(any::<[u8; 32]>(), 0..=6),
        target_key in any::<[u8; 32]>(),
    ) {
        let mut base = ClientDiscoveryConfig::fresh_self_host();
        for k in initial_keys {
            base.subscribe(k);
        }

        let mut sub_once = base.clone();
        sub_once.subscribe(target_key);
        let mut sub_twice = sub_once.clone();
        sub_twice.subscribe(target_key);
        prop_assert_eq!(sub_once, sub_twice);

        let mut unsub_once = base;
        unsub_once.unsubscribe(&target_key);
        let mut unsub_twice = unsub_once.clone();
        unsub_twice.unsubscribe(&target_key);
        prop_assert_eq!(unsub_once, unsub_twice);
    }
}
