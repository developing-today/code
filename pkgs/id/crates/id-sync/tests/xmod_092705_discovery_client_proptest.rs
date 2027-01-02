#![forbid(unsafe_code)]
//! Integration property-based tests for `id_sync::discovery_client`
//! (run `092705`, stateful model equivalence, duplicate-scrubbing unsubscribe, and builder commutativity).

use id_sync::discovery_client::{ClientDiscoveryConfig, direct_connections_allowed};
use proptest::collection::vec;
use proptest::prelude::*;

fn small_key(tag: u8) -> [u8; 32] {
    [tag; 32]
}

proptest! {
    #[test]
    fn interleaved_subscribe_unsubscribe_matches_reference_model(
        ops in vec((any::<bool>(), 0u8..8u8), 0..40),
    ) {
        let mut cfg = ClientDiscoveryConfig::fresh_self_host();
        let mut model: Vec<[u8; 32]> = Vec::new();

        for (is_sub, tag) in ops {
            let key = small_key(tag);
            if is_sub {
                cfg.subscribe(key);
                if !model.contains(&key) {
                    model.push(key);
                }
            } else {
                cfg.unsubscribe(&key);
                model.retain(|k| k != &key);
            }
            prop_assert_eq!(cfg.subscribed_registries.as_slice(), model.as_slice());
            prop_assert_eq!(cfg.subscription_count(), model.len());
            prop_assert_eq!(cfg.is_invite_only(), model.is_empty());
            prop_assert_eq!(cfg.is_subscribed(&key), model.contains(&key));
        }
    }

    #[test]
    fn unsubscribe_removes_all_duplicates_after_direct_field_mutation(
        tags in vec(0u8..6u8, 0..24),
        target_tag in 0u8..6u8,
    ) {
        let mut cfg = ClientDiscoveryConfig::fresh_self_host();
        let target = small_key(target_tag);
        // Populate directly through the public Vec field (may include duplicates).
        cfg.subscribed_registries = tags.iter().map(|t| small_key(*t)).collect();
        let expected_remaining: Vec<[u8; 32]> = tags
            .iter()
            .filter(|t| **t != target_tag)
            .map(|t| small_key(*t))
            .collect();

        cfg.unsubscribe(&target);
        prop_assert!(!cfg.is_subscribed(&target));
        prop_assert_eq!(
            cfg.subscribed_registries.as_slice(),
            expected_remaining.as_slice()
        );
        prop_assert_eq!(cfg.subscription_count(), expected_remaining.len());
    }

    #[test]
    fn hosted_with_curated_keeps_curated_first_across_subscribes(
        curated_tag in any::<u8>(),
        extra_tags in vec(any::<u8>(), 0..16),
    ) {
        let curated = small_key(curated_tag);
        let mut cfg = ClientDiscoveryConfig::hosted_with_curated(curated);
        for tag in extra_tags {
            cfg.subscribe(small_key(tag));
        }
        prop_assert_eq!(cfg.subscribed_registries.first(), Some(&curated));
        prop_assert!(cfg.is_subscribed(&curated));
        prop_assert!(!cfg.is_invite_only());
        prop_assert!(cfg.subscription_count() >= 1);
    }

    #[test]
    fn with_relay_and_with_facts_commute_on_any_config(
        tags in vec(0u8..10u8, 0..10),
        relay_required in any::<bool>(),
        facts_required in any::<bool>(),
    ) {
        let mut base = ClientDiscoveryConfig::fresh_self_host();
        for tag in tags {
            base.subscribe(small_key(tag));
        }
        let relay_then_facts = base
            .clone()
            .with_relay_required(relay_required)
            .with_facts_required(facts_required);
        let facts_then_relay = base
            .with_facts_required(facts_required)
            .with_relay_required(relay_required);
        prop_assert_eq!(relay_then_facts, facts_then_relay);
    }

    #[test]
    fn direct_connections_allowed_is_exact_boolean_involution(
        relay_required in any::<bool>(),
    ) {
        let allowed = direct_connections_allowed(relay_required);
        prop_assert_eq!(allowed, !relay_required);
        prop_assert_eq!(direct_connections_allowed(allowed), relay_required);
    }
}
