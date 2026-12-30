//! Property-based tests for `world_facts_pkarr` and `discovery_client` (Run 30).

use id_sync::announcement::Visibility;
use id_sync::discovery_client::{
    ClientDiscoveryConfig, RELAY_REQUIRED_DISCLOSURE, direct_connections_allowed,
    pkarr_publishable, registry_listable,
};
use id_sync::world_facts_pkarr::{FACTS_RECORD_LABEL, resolve_facts, resolve_with_facts};
use proptest::prelude::*;

proptest! {
    #[test]
    fn client_discovery_config_subscribe_unsubscribe_invariants(
        keys in prop::collection::vec(any::<[u8; 32]>(), 0..16),
        extra in any::<[u8; 32]>()
    ) {
        let mut cfg = ClientDiscoveryConfig::fresh_self_host();
        prop_assert!(cfg.subscribed_registries.is_empty());
        prop_assert!(!cfg.relay_required);
        prop_assert!(!cfg.facts_required);

        for k in &keys {
            cfg.subscribe(*k);
            prop_assert!(cfg.is_subscribed(k));
        }

        // Duplicate subscriptions must never create duplicate entries.
        let unique_len = cfg.subscribed_registries.len();
        for k in &keys {
            cfg.subscribe(*k);
        }
        prop_assert_eq!(cfg.subscribed_registries.len(), unique_len);

        // Unsubscribing removes the key cleanly; repeating is a no-op.
        cfg.unsubscribe(&extra);
        prop_assert!(!cfg.is_subscribed(&extra));
        cfg.unsubscribe(&extra);
        prop_assert!(!cfg.is_subscribed(&extra));

        let hosted = ClientDiscoveryConfig::hosted_with_curated(extra);
        prop_assert_eq!(hosted.subscribed_registries.clone(), vec![extra]);
        prop_assert!(hosted.is_subscribed(&extra));
    }

    #[test]
    fn visibility_and_relay_policy_truth_tables(
        vis_choice in 0u8..3,
        relay_required in any::<bool>()
    ) {
        let visibility = match vis_choice {
            0 => None,
            1 => Some(Visibility::Unlisted),
            _ => Some(Visibility::Listed),
        };

        // Private (None) is never publishable or listable; Unlisted publishes to pkarr only; Listed does both.
        match visibility {
            None => {
                prop_assert!(!pkarr_publishable(visibility));
                prop_assert!(!registry_listable(visibility));
            }
            Some(Visibility::Unlisted) => {
                prop_assert!(pkarr_publishable(visibility));
                prop_assert!(!registry_listable(visibility));
            }
            Some(Visibility::Listed) => {
                prop_assert!(pkarr_publishable(visibility));
                prop_assert!(registry_listable(visibility));
            }
        }

        prop_assert_eq!(direct_connections_allowed(relay_required), !relay_required);
        prop_assert!(RELAY_REQUIRED_DISCLOSURE.contains("relay"));
        prop_assert!(RELAY_REQUIRED_DISCLOSURE.contains("IP"));
    }

    #[test]
    fn world_facts_pkarr_rejects_short_or_malformed_relay_payloads(
        world_key in any::<[u8; 32]>(),
        payload in prop::collection::vec(any::<u8>(), 0..71),
        now in any::<u64>()
    ) {
        // Any payload shorter than the 72-byte pkarr header (64-byte sig + 8-byte timestamp) must fail.
        prop_assert_eq!(FACTS_RECORD_LABEL, "_idf");
        prop_assert!(resolve_facts(&world_key, &payload).is_err());
        prop_assert!(resolve_with_facts(&world_key, &payload, now).is_err());
    }
}
