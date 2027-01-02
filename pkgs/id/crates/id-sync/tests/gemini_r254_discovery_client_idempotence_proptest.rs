#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]
//! Property-based tests for `id_sync::discovery_client` idempotence and builder invariants.
//!
//! Verifies repeated `subscribe`/`unsubscribe` idempotence, unknown-key
//! `unsubscribe` no-op invariance, last-write-wins builder idempotence,
//! and `Clone`/`Eq`/`Debug` consistency.
//! Refs #10709.

use id_sync::discovery_client::ClientDiscoveryConfig;
use proptest::prelude::*;

proptest! {
    #[test]
    fn repeated_subscribe_and_unsubscribe_are_idempotent(
        seed_keys in prop::collection::vec(any::<[u8; 32]>(), 0..16),
        target in any::<[u8; 32]>(),
        repeats in 1_usize..=8,
    ) {
        let mut once = ClientDiscoveryConfig::fresh_self_host();
        for k in &seed_keys {
            once.subscribe(*k);
        }
        let mut many = once.clone();

        once.subscribe(target);
        for _ in 0..repeats {
            many.subscribe(target);
        }
        prop_assert_eq!(&once, &many);
        prop_assert!(many.is_subscribed(&target));

        once.unsubscribe(&target);
        for _ in 0..repeats {
            many.unsubscribe(&target);
        }
        prop_assert_eq!(&once, &many);
        prop_assert!(!many.is_subscribed(&target));
    }

    #[test]
    fn unsubscribing_unknown_key_leaves_config_unchanged(
        keys in prop::collection::vec(any::<[u8; 32]>(), 0..16),
        probe in any::<[u8; 32]>(),
        relay_required in any::<bool>(),
        facts_required in any::<bool>(),
    ) {
        let mut cfg = ClientDiscoveryConfig::fresh_self_host()
            .with_relay_required(relay_required)
            .with_facts_required(facts_required);
        for k in keys {
            if k != probe {
                cfg.subscribe(k);
            }
        }
        let before = cfg.clone();
        cfg.unsubscribe(&probe);
        prop_assert_eq!(&cfg, &before);
        prop_assert_eq!(cfg.subscription_count(), before.subscription_count());
    }

    #[test]
    fn builder_methods_are_last_write_wins_and_debug_is_non_empty(
        keys in prop::collection::vec(any::<[u8; 32]>(), 0..8),
        r1 in any::<bool>(),
        r2 in any::<bool>(),
        f1 in any::<bool>(),
        f2 in any::<bool>(),
    ) {
        let mut base = ClientDiscoveryConfig::fresh_self_host();
        for k in keys {
            base.subscribe(k);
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

        prop_assert_eq!(&chained, &direct);
        prop_assert_eq!(chained.relay_required, r2);
        prop_assert_eq!(chained.facts_required, f2);
        let rendered = format!("{chained:?}");
        prop_assert!(rendered.contains("ClientDiscoveryConfig"));
    }
}
