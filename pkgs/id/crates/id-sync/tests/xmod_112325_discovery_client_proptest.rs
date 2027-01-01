//! Property-based integration tests for `id_sync::discovery_client` (Refs #10709).
//!
//! Complements the unit tests in `discovery_client.rs` by exercising the public
//! API across full 32-byte keys and builder transitions: `with_relay_required` /
//! `with_facts_required` commutativity and idempotence, `subscription_count` /
//! `is_invite_only` invariants, subsequence order preservation on unsubscribe,
//! `hosted_with_curated` equivalence, `relay_disclosure` accuracy, and visibility
//! policy invariants.

#![forbid(unsafe_code)]

use std::collections::HashSet;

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
    #[test]
    fn prop_builders_commute_are_idempotent_and_preserve_subscriptions(
        keys in prop::collection::vec(any::<[u8; 32]>(), 0..=16),
        relay_a in any::<bool>(),
        relay_b in any::<bool>(),
        facts_a in any::<bool>(),
        facts_b in any::<bool>(),
    ) {
        let mut base = ClientDiscoveryConfig::fresh_self_host();
        for key in keys {
            base.subscribe(key);
        }
        let expected_subs = base.subscribed_registries.clone();

        let rf = base
            .clone()
            .with_relay_required(relay_a)
            .with_facts_required(facts_a);
        let fr = base
            .clone()
            .with_facts_required(facts_a)
            .with_relay_required(relay_a);
        prop_assert_eq!(&rf, &fr);
        prop_assert_eq!(&rf.subscribed_registries, &expected_subs);
        prop_assert_eq!(rf.relay_required, relay_a);
        prop_assert_eq!(rf.facts_required, facts_a);
        prop_assert_eq!(
            rf.allows_direct_connections(),
            direct_connections_allowed(relay_a)
        );
        prop_assert_eq!(rf.allows_direct_connections(), !relay_a);

        let expected_disclosure = if relay_a {
            Some(RELAY_REQUIRED_DISCLOSURE)
        } else {
            None
        };
        prop_assert_eq!(rf.relay_disclosure(), expected_disclosure);

        // Last write wins for repeated builder calls.
        let overwritten = rf.with_relay_required(relay_b).with_facts_required(facts_b);
        prop_assert_eq!(overwritten.relay_required, relay_b);
        prop_assert_eq!(overwritten.facts_required, facts_b);
        prop_assert_eq!(overwritten.subscribed_registries, expected_subs);
    }

    #[test]
    fn prop_full_key_subscriptions_maintain_count_uniqueness_and_invite_only(
        keys in prop::collection::vec(any::<[u8; 32]>(), 0..=32),
        remove_mask in prop::collection::vec(any::<bool>(), 0..=32),
    ) {
        let mut config = ClientDiscoveryConfig::fresh_self_host();
        let mut inserted: Vec<[u8; 32]> = Vec::new();
        for &key in &keys {
            config.subscribe(key);
            if !inserted.contains(&key) {
                inserted.push(key);
            }
            prop_assert_eq!(config.subscription_count(), config.subscribed_registries.len());
            prop_assert_eq!(config.is_invite_only(), config.subscription_count() == 0);
            prop_assert!(config.is_subscribed(&key));
        }

        let unique: HashSet<[u8; 32]> = config.subscribed_registries.iter().copied().collect();
        prop_assert_eq!(unique.len(), config.subscription_count());
        prop_assert_eq!(&config.subscribed_registries, &inserted);

        let mut removed: HashSet<[u8; 32]> = HashSet::new();
        for (idx, &key) in keys.iter().enumerate() {
            if remove_mask.get(idx).copied().unwrap_or(false) {
                config.unsubscribe(&key);
                removed.insert(key);
            }
        }
        let expected_remaining: Vec<[u8; 32]> = inserted
            .into_iter()
            .filter(|k| !removed.contains(k))
            .collect();
        prop_assert_eq!(&config.subscribed_registries, &expected_remaining);
        prop_assert_eq!(config.subscription_count(), expected_remaining.len());
        prop_assert_eq!(config.is_invite_only(), expected_remaining.is_empty());
        for key in &removed {
            prop_assert!(!config.is_subscribed(key));
        }
        for key in &expected_remaining {
            prop_assert!(config.is_subscribed(key));
        }
    }

    #[test]
    fn prop_hosted_with_curated_matches_single_subscribe_from_fresh_self_host(
        curated in any::<[u8; 32]>(),
        other in any::<[u8; 32]>(),
    ) {
        let hosted = ClientDiscoveryConfig::hosted_with_curated(curated);
        let mut manual = ClientDiscoveryConfig::fresh_self_host();
        manual.subscribe(curated);

        prop_assert_eq!(&hosted, &manual);
        prop_assert_eq!(hosted.subscription_count(), 1);
        prop_assert!(!hosted.is_invite_only());
        prop_assert!(hosted.is_subscribed(&curated));
        prop_assert_eq!(hosted.is_subscribed(&other), other == curated);
        prop_assert!(hosted.allows_direct_connections());
        prop_assert!(!hosted.facts_required);
        prop_assert_eq!(hosted.relay_disclosure(), None);

        let mut cleared = hosted.clone();
        cleared.unsubscribe(&curated);
        prop_assert_eq!(cleared, ClientDiscoveryConfig::default());
        let hosted_debug = format!("{hosted:?}");
        prop_assert!(hosted_debug.contains("ClientDiscoveryConfig"));
    }

    #[test]
    fn prop_visibility_policy_implication_and_disclosure_non_empty(
        vis in visibility_strategy(),
        relay_required in any::<bool>(),
    ) {
        if registry_listable(vis) {
            prop_assert!(pkarr_publishable(vis));
        }
        if vis.is_none() {
            prop_assert!(!pkarr_publishable(vis));
            prop_assert!(!registry_listable(vis));
        }
        if vis == Some(Visibility::Unlisted) {
            prop_assert!(pkarr_publishable(vis));
            prop_assert!(!registry_listable(vis));
        }
        if vis == Some(Visibility::Listed) {
            prop_assert!(pkarr_publishable(vis));
            prop_assert!(registry_listable(vis));
        }
        prop_assert_eq!(direct_connections_allowed(relay_required), !relay_required);
        prop_assert!(!RELAY_REQUIRED_DISCLOSURE.is_empty());
        prop_assert!(RELAY_REQUIRED_DISCLOSURE.contains("relay"));
    }
}
