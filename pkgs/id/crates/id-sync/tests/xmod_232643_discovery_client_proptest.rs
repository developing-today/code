//! Property-based audit suite for `id_sync::discovery_client`.
//!
//! Run: `232643` (`2027-01-01T23:26:43Z` / `2027-01-01T17:26:43-06:00`, Refs #10709, #15646, #18843).
//! Statically audited only (`compiled_by_producer: false`).

#![forbid(unsafe_code)]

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
    /// `ClientDiscoveryConfig::subscribe` and `unsubscribe` maintain exact
    /// uniqueness, insertion order, `subscription_count`, and `is_invite_only`
    /// consistency across arbitrary key sequences.
    #[test]
    fn subscribe_and_unsubscribe_preserve_order_and_counts(
        keys in prop::collection::vec(0_u8..12_u8, 0..=48),
        removals in prop::collection::vec(0_u8..12_u8, 0..=24),
    ) {
        let mut config = ClientDiscoveryConfig::fresh_self_host();
        let mut expected: Vec<[u8; 32]> = Vec::new();

        for byte in keys {
            let key = [byte; 32];
            config.subscribe(key);
            config.subscribe(key);
            if !expected.contains(&key) {
                expected.push(key);
            }
            prop_assert_eq!(config.subscription_count(), expected.len());
            prop_assert_eq!(config.is_invite_only(), expected.is_empty());
            prop_assert!(config.is_subscribed(&key));
        }
        prop_assert_eq!(&config.subscribed_registries, &expected);

        for byte in removals {
            let key = [byte; 32];
            config.unsubscribe(&key);
            config.unsubscribe(&key);
            expected.retain(|existing| existing != &key);
            prop_assert_eq!(config.subscription_count(), expected.len());
            prop_assert_eq!(config.is_invite_only(), expected.is_empty());
            prop_assert!(!config.is_subscribed(&key));
        }
        prop_assert_eq!(&config.subscribed_registries, &expected);
    }

    /// `with_relay_required` and `with_facts_required` commute cleanly, leave
    /// registry subscriptions unchanged, and keep `allows_direct_connections`
    /// and `relay_disclosure` strictly coherent with `direct_connections_allowed`.
    #[test]
    fn builder_flags_commute_and_preserve_disclosure_contract(
        curated_byte in any::<u8>(),
        relay_required in any::<bool>(),
        facts_required in any::<bool>(),
    ) {
        let curated = [curated_byte; 32];
        let a = ClientDiscoveryConfig::hosted_with_curated(curated)
            .with_relay_required(relay_required)
            .with_facts_required(facts_required);
        let b = ClientDiscoveryConfig::hosted_with_curated(curated)
            .with_facts_required(facts_required)
            .with_relay_required(relay_required);

        prop_assert_eq!(&a, &b);
        prop_assert_eq!(a.subscription_count(), 1);
        prop_assert!(!a.is_invite_only());
        prop_assert!(a.is_subscribed(&curated));
        prop_assert_eq!(a.relay_required, relay_required);
        prop_assert_eq!(a.facts_required, facts_required);
        prop_assert_eq!(
            a.allows_direct_connections(),
            direct_connections_allowed(relay_required)
        );
        prop_assert_eq!(
            a.allows_direct_connections(),
            !relay_required
        );
        let expected_disclosure = if relay_required {
            Some(RELAY_REQUIRED_DISCLOSURE)
        } else {
            None
        };
        prop_assert_eq!(a.relay_disclosure(), expected_disclosure);
    }

    /// Visibility policy invariants: `registry_listable` implies
    /// `pkarr_publishable`, private (`None`) is never published or listed, and
    /// `Visibility::Unlisted` is pkarr-publishable but never registry-listable.
    #[test]
    fn visibility_policy_implies_publishable_never_leaks_private(
        vis in visibility_strategy(),
    ) {
        let pub_ok = pkarr_publishable(vis);
        let list_ok = registry_listable(vis);
        if list_ok {
            prop_assert!(pub_ok);
        }
        match vis {
            None => {
                prop_assert!(!pub_ok);
                prop_assert!(!list_ok);
            }
            Some(Visibility::Unlisted) => {
                prop_assert!(pub_ok);
                prop_assert!(!list_ok);
            }
            Some(Visibility::Listed) => {
                prop_assert!(pub_ok);
                prop_assert!(list_ok);
            }
        }
    }
}

#[test]
fn relay_required_disclosure_is_honest_and_non_empty() {
    assert!(!RELAY_REQUIRED_DISCLOSURE.is_empty());
    assert!(RELAY_REQUIRED_DISCLOSURE.is_ascii());
    assert!(RELAY_REQUIRED_DISCLOSURE.contains("relay"));
    assert!(RELAY_REQUIRED_DISCLOSURE.contains("IP"));
}
