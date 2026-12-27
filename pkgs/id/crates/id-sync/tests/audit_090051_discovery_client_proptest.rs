//! Property-based tests for `id_sync::discovery_client` registry subscription
//! invariants, visibility publication rules, and relay-required disclosures.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_sync::announcement::Visibility;
use id_sync::discovery_client::{
    ClientDiscoveryConfig, RELAY_REQUIRED_DISCLOSURE, direct_connections_allowed,
    pkarr_publishable, registry_listable,
};
use proptest::prelude::*;

proptest! {
    /// Subscribing to arbitrary sequences of registry keys preserves first-seen
    /// order, deduplicates repeats, and keeps `subscription_count`,
    /// `is_invite_only`, and `is_subscribed` consistent.
    #[test]
    fn subscribe_deduplicates_and_preserves_insertion_order(
        keys in prop::collection::vec(any::<[u8; 32]>(), 0..=24),
        probe in any::<[u8; 32]>(),
    ) {
        let mut cfg = ClientDiscoveryConfig::fresh_self_host();
        prop_assert!(cfg.is_invite_only());
        prop_assert_eq!(cfg.subscription_count(), 0);

        let mut expected = Vec::new();
        for key in &keys {
            cfg.subscribe(*key);
            if !expected.contains(key) {
                expected.push(*key);
            }
        }

        prop_assert_eq!(&cfg.subscribed_registries, &expected);
        prop_assert_eq!(cfg.subscription_count(), expected.len());
        prop_assert_eq!(cfg.is_invite_only(), expected.is_empty());
        prop_assert_eq!(cfg.is_subscribed(&probe), expected.contains(&probe));

        for key in &expected {
            prop_assert!(cfg.is_subscribed(key));
        }
    }

    /// Unsubscribing removes only the targeted key, preserves relative order
    /// of remaining keys, and is idempotent on absent keys.
    #[test]
    fn unsubscribe_removes_target_and_is_idempotent(
        keys in prop::collection::vec(any::<[u8; 32]>(), 0..=20),
        remove in any::<[u8; 32]>(),
    ) {
        let mut cfg = ClientDiscoveryConfig::fresh_self_host();
        for key in &keys {
            cfg.subscribe(*key);
        }
        let before = cfg.subscribed_registries.clone();

        cfg.unsubscribe(&remove);
        let expected: Vec<[u8; 32]> = before.into_iter().filter(|k| *k != remove).collect();
        prop_assert_eq!(&cfg.subscribed_registries, &expected);
        prop_assert!(!cfg.is_subscribed(&remove));

        // Second unsubscribe is a no-op.
        cfg.unsubscribe(&remove);
        prop_assert_eq!(&cfg.subscribed_registries, &expected);
    }

    /// Hosted defaults, builder flags (`with_relay_required`, `with_facts_required`),
    /// and relay disclosure text stay mutually consistent across all bool combinations.
    #[test]
    fn builder_flags_and_relay_disclosure_are_consistent(
        curated in any::<[u8; 32]>(),
        relay_required in any::<bool>(),
        facts_required in any::<bool>(),
    ) {
        let cfg = ClientDiscoveryConfig::hosted_with_curated(curated)
            .with_relay_required(relay_required)
            .with_facts_required(facts_required);

        prop_assert_eq!(cfg.subscription_count(), 1);
        prop_assert!(!cfg.is_invite_only());
        prop_assert!(cfg.is_subscribed(&curated));
        prop_assert_eq!(cfg.relay_required, relay_required);
        prop_assert_eq!(cfg.facts_required, facts_required);
        prop_assert_eq!(cfg.allows_direct_connections(), !relay_required);
        prop_assert_eq!(
            direct_connections_allowed(relay_required),
            cfg.allows_direct_connections()
        );

        let expected_disclosure = if relay_required {
            Some(RELAY_REQUIRED_DISCLOSURE)
        } else {
            None
        };
        prop_assert_eq!(cfg.relay_disclosure(), expected_disclosure);
    }
}

#[test]
fn visibility_layer_publication_matrix() {
    assert!(!pkarr_publishable(None));
    assert!(pkarr_publishable(Some(Visibility::Unlisted)));
    assert!(pkarr_publishable(Some(Visibility::Listed)));

    assert!(!registry_listable(None));
    assert!(!registry_listable(Some(Visibility::Unlisted)));
    assert!(registry_listable(Some(Visibility::Listed)));
}
