//! Property-based tests for `id_sync::discovery_client::ClientDiscoveryConfig`
//! subscribe/unsubscribe insertion-order preservation, deduplication, and full
//! drain invariants (Refs #10709).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use id_sync::discovery_client::ClientDiscoveryConfig;
use proptest::prelude::*;

fn dedup_preserve_order(keys: &[[u8; 32]]) -> Vec<[u8; 32]> {
    let mut expected = Vec::new();
    for key in keys {
        if !expected.contains(key) {
            expected.push(*key);
        }
    }
    expected
}

proptest! {
    #[test]
    fn subscribe_preserves_first_seen_order_and_is_idempotent(
        keys in proptest::collection::vec(any::<[u8; 32]>(), 0..24),
    ) {
        let mut cfg = ClientDiscoveryConfig::fresh_self_host();
        for key in &keys {
            cfg.subscribe(*key);
        }

        let expected = dedup_preserve_order(&keys);
        prop_assert_eq!(&cfg.subscribed_registries, &expected);
        prop_assert_eq!(cfg.subscription_count(), expected.len());
        prop_assert_eq!(cfg.is_invite_only(), expected.is_empty());

        // Re-subscribing every key must leave the config completely unchanged.
        let snapshot = cfg.clone();
        for key in &keys {
            cfg.subscribe(*key);
        }
        prop_assert_eq!(cfg, snapshot);
    }

    #[test]
    fn unsubscribe_preserves_relative_order_and_ignores_unknown_keys(
        keys in proptest::collection::vec(any::<[u8; 32]>(), 0..20),
        target in any::<[u8; 32]>(),
    ) {
        let mut cfg = ClientDiscoveryConfig::fresh_self_host();
        for key in &keys {
            cfg.subscribe(*key);
        }

        let was_present = cfg.is_subscribed(&target);
        let before_count = cfg.subscription_count();
        let expected_after: Vec<[u8; 32]> = cfg
            .subscribed_registries
            .iter()
            .copied()
            .filter(|k| k != &target)
            .collect();

        cfg.unsubscribe(&target);
        prop_assert!(!cfg.is_subscribed(&target));
        prop_assert_eq!(&cfg.subscribed_registries, &expected_after);
        prop_assert_eq!(
            cfg.subscription_count(),
            if was_present { before_count - 1 } else { before_count }
        );

        // Unsubscribing the same key a second time is a no-op.
        let after_first = cfg.clone();
        cfg.unsubscribe(&target);
        prop_assert_eq!(cfg, after_first);
    }

    #[test]
    fn draining_all_subscriptions_preserves_policy_flags(
        keys in proptest::collection::vec(any::<[u8; 32]>(), 0..16),
        relay_required in any::<bool>(),
        facts_required in any::<bool>(),
    ) {
        let mut cfg = ClientDiscoveryConfig::fresh_self_host()
            .with_relay_required(relay_required)
            .with_facts_required(facts_required);
        for key in &keys {
            cfg.subscribe(*key);
        }

        for key in keys.iter().rev() {
            cfg.unsubscribe(key);
        }

        prop_assert!(cfg.is_invite_only());
        prop_assert_eq!(cfg.subscription_count(), 0);
        prop_assert_eq!(cfg.relay_required, relay_required);
        prop_assert_eq!(cfg.facts_required, facts_required);
    }
}
