//! Property-based tests for `id_sync::discovery_client` flag idempotence,
//! last-write-wins builder algebra, clone isolation, and
//! `direct_connections_allowed` involution (Refs #10709).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use id_sync::discovery_client::{ClientDiscoveryConfig, direct_connections_allowed};
use proptest::prelude::*;

proptest! {
    #[test]
    fn builder_flag_setters_are_idempotent_and_last_write_wins(
        r1 in any::<bool>(),
        r2 in any::<bool>(),
        f1 in any::<bool>(),
        f2 in any::<bool>(),
    ) {
        let base = ClientDiscoveryConfig::fresh_self_host();

        let twice_same = base.clone().with_relay_required(r1).with_relay_required(r1);
        let once_same = base.clone().with_relay_required(r1);
        prop_assert_eq!(twice_same, once_same);

        let overwritten = base
            .clone()
            .with_relay_required(r1)
            .with_relay_required(r2)
            .with_facts_required(f1)
            .with_facts_required(f2);
        prop_assert_eq!(overwritten.relay_required, r2);
        prop_assert_eq!(overwritten.facts_required, f2);
        prop_assert_eq!(
            overwritten.allows_direct_connections(),
            direct_connections_allowed(r2)
        );
    }

    #[test]
    fn cloned_config_mutations_do_not_alias_original_and_debug_names_fields(
        keys in proptest::collection::vec(any::<[u8; 32]>(), 0..12),
        extra in any::<[u8; 32]>(),
        relay_required in any::<bool>(),
        facts_required in any::<bool>(),
    ) {
        let mut original = ClientDiscoveryConfig::fresh_self_host()
            .with_relay_required(relay_required)
            .with_facts_required(facts_required);
        for key in &keys {
            original.subscribe(*key);
        }

        let snapshot = original.clone();
        let mut mutated = original.clone();
        mutated.subscribe(extra);
        mutated.unsubscribe(&extra);

        prop_assert_eq!(&original, &snapshot);

        let dbg = format!("{original:?}");
        prop_assert!(dbg.contains("ClientDiscoveryConfig"));
        prop_assert!(dbg.contains("relay_required"));
        prop_assert!(dbg.contains("facts_required"));
    }

    #[test]
    fn direct_connections_allowed_is_strict_boolean_negation(flag in any::<bool>()) {
        prop_assert_ne!(direct_connections_allowed(flag), flag);
        prop_assert_eq!(
            direct_connections_allowed(direct_connections_allowed(flag)),
            flag
        );
    }
}
