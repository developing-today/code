#![forbid(unsafe_code)]
//! Integration property-based tests for `id_sync::discovery_client`
//! (run `061017`, deduplication order, flag preservation, and visibility truth table).

use id_sync::announcement::Visibility;
use id_sync::discovery_client::{
    ClientDiscoveryConfig, RELAY_REQUIRED_DISCLOSURE, direct_connections_allowed,
    pkarr_publishable, registry_listable,
};
use proptest::collection::vec;
use proptest::prelude::*;

fn arb_key() -> impl Strategy<Value = [u8; 32]> {
    any::<[u8; 32]>()
}

proptest! {
    #[test]
    fn subscribe_sequence_deduplicates_preserving_first_seen_order(
        keys in vec(arb_key(), 0..16),
        probe in arb_key(),
    ) {
        let mut cfg = ClientDiscoveryConfig::fresh_self_host();
        let mut expected = Vec::new();
        for key in &keys {
            cfg.subscribe(*key);
            if !expected.contains(key) {
                expected.push(*key);
            }
        }
        prop_assert_eq!(cfg.subscribed_registries.as_slice(), expected.as_slice());
        prop_assert_eq!(cfg.subscription_count(), expected.len());
        prop_assert_eq!(cfg.is_invite_only(), expected.is_empty());
        prop_assert_eq!(cfg.is_subscribed(&probe), expected.contains(&probe));
    }

    #[test]
    fn unsubscribe_all_keys_returns_to_invite_only_preserving_flags(
        keys in vec(arb_key(), 0..12),
        relay_required in any::<bool>(),
        facts_required in any::<bool>(),
    ) {
        let mut cfg = ClientDiscoveryConfig::fresh_self_host()
            .with_relay_required(relay_required)
            .with_facts_required(facts_required);
        for key in &keys {
            cfg.subscribe(*key);
        }
        for key in &keys {
            cfg.unsubscribe(key);
        }
        prop_assert!(cfg.is_invite_only());
        prop_assert_eq!(cfg.subscription_count(), 0);
        prop_assert_eq!(cfg.relay_required, relay_required);
        prop_assert_eq!(cfg.facts_required, facts_required);
        prop_assert_eq!(cfg.allows_direct_connections(), direct_connections_allowed(relay_required));
        let expected_disclosure = if relay_required {
            Some(RELAY_REQUIRED_DISCLOSURE)
        } else {
            None
        };
        prop_assert_eq!(cfg.relay_disclosure(), expected_disclosure);
    }

    #[test]
    fn hosted_with_curated_subscribe_same_key_is_idempotent(curated in arb_key()) {
        let mut cfg = ClientDiscoveryConfig::hosted_with_curated(curated);
        cfg.subscribe(curated);
        prop_assert_eq!(cfg.subscription_count(), 1);
        prop_assert_eq!(cfg.subscribed_registries.as_slice(), &[curated]);
        prop_assert!(!cfg.is_invite_only());
        prop_assert!(!cfg.relay_required);
        prop_assert!(!cfg.facts_required);
        prop_assert!(cfg.allows_direct_connections());
        prop_assert_eq!(cfg.relay_disclosure(), None);
    }

    #[test]
    fn visibility_truth_table_exhaustive_contract(variant in 0u8..3u8) {
        let (vis, exp_pkarr, exp_registry) = match variant {
            0 => (None, false, false),
            1 => (Some(Visibility::Unlisted), true, false),
            _ => (Some(Visibility::Listed), true, true),
        };
        prop_assert_eq!(pkarr_publishable(vis), exp_pkarr);
        prop_assert_eq!(registry_listable(vis), exp_registry);
    }

    #[test]
    fn relay_disclosure_nonempty_and_coupled_to_direct_connections(
        relay_required in any::<bool>(),
    ) {
        prop_assert!(!RELAY_REQUIRED_DISCLOSURE.is_empty());
        prop_assert!(RELAY_REQUIRED_DISCLOSURE.contains("relay"));
        prop_assert!(RELAY_REQUIRED_DISCLOSURE.contains("IP"));

        let cfg = ClientDiscoveryConfig::fresh_self_host().with_relay_required(relay_required);
        prop_assert_eq!(cfg.relay_disclosure().is_some(), relay_required);
        prop_assert_eq!(cfg.relay_disclosure().is_none(), cfg.allows_direct_connections());
    }
}
