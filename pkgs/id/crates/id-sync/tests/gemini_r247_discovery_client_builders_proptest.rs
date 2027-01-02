//! Complementary builder-commutativity, disclosure-consistency, and
//! insertion-order preservation property-based tests for
//! `id_sync::discovery_client` (Run 247, `2027-01-02T00:22:12Z`; Refs #10709).
//!
//! Covers orthogonality and commutativity of `with_relay_required` /
//! `with_facts_required`, exact alignment of `relay_disclosure()`,
//! `allows_direct_connections()`, and `relay_required`, relative order
//! preservation on `unsubscribe`, and original-position preservation on
//! duplicate `subscribe`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use id_sync::discovery_client::{ClientDiscoveryConfig, RELAY_REQUIRED_DISCLOSURE};
use proptest::prelude::*;

#[test]
fn relay_disclosure_matches_constant_and_policy_flag() {
    let off = ClientDiscoveryConfig::fresh_self_host().with_relay_required(false);
    assert!(off.allows_direct_connections());
    assert_eq!(off.relay_disclosure(), None);

    let on = ClientDiscoveryConfig::fresh_self_host().with_relay_required(true);
    assert!(!on.allows_direct_connections());
    assert_eq!(on.relay_disclosure(), Some(RELAY_REQUIRED_DISCLOSURE));
    assert!(RELAY_REQUIRED_DISCLOSURE.contains("expose your IP"));
}

proptest! {
    /// `with_relay_required` and `with_facts_required` commute and never alter
    /// registry subscriptions.
    #[test]
    fn builders_commute_and_preserve_subscriptions(
        keys in prop::collection::vec(any::<[u8; 32]>(), 0..=16),
        relay in any::<bool>(),
        facts in any::<bool>(),
    ) {
        let mut base = ClientDiscoveryConfig::fresh_self_host();
        for &k in &keys {
            base.subscribe(k);
        }
        let expected_subs = base.subscribed_registries.clone();

        let rf = base
            .clone()
            .with_relay_required(relay)
            .with_facts_required(facts);
        let fr = base
            .with_facts_required(facts)
            .with_relay_required(relay);

        prop_assert_eq!(&rf, &fr);
        prop_assert_eq!(&rf.subscribed_registries, &expected_subs);
        prop_assert_eq!(rf.subscription_count(), expected_subs.len());
        prop_assert_eq!(rf.is_invite_only(), expected_subs.is_empty());
        prop_assert_eq!(rf.allows_direct_connections(), !relay);
        prop_assert_eq!(rf.relay_disclosure().is_some(), relay);
        if let Some(msg) = rf.relay_disclosure() {
            prop_assert_eq!(msg, RELAY_REQUIRED_DISCLOSURE);
        }
    }

    /// Re-subscribing to an already-present key leaves its original insertion
    /// position unchanged.
    #[test]
    fn duplicate_subscribe_preserves_original_position(
        raw_keys in prop::collection::vec(0u8..16, 1..=24),
        pick in any::<usize>(),
    ) {
        let mut cfg = ClientDiscoveryConfig::fresh_self_host();
        for b in raw_keys {
            cfg.subscribe([b; 32]);
        }
        let before = cfg.subscribed_registries.clone();
        let target = before[pick % before.len()];
        cfg.subscribe(target);
        prop_assert_eq!(cfg.subscribed_registries, before);
    }

    /// Unsubscribing one key removes only that key and preserves the exact
    /// relative insertion order of all remaining keys.
    #[test]
    fn unsubscribe_preserves_relative_order_of_remaining_keys(
        raw_keys in prop::collection::vec(0u8..16, 1..=24),
        pick in any::<usize>(),
    ) {
        let mut cfg = ClientDiscoveryConfig::fresh_self_host();
        for b in raw_keys {
            cfg.subscribe([b; 32]);
        }
        let before = cfg.subscribed_registries.clone();
        let target = before[pick % before.len()];
        let expected: Vec<[u8; 32]> = before.into_iter().filter(|k| k != &target).collect();

        cfg.unsubscribe(&target);
        prop_assert_eq!(&cfg.subscribed_registries, &expected);
        prop_assert!(!cfg.is_subscribed(&target));
        prop_assert_eq!(cfg.subscription_count(), expected.len());
    }
}
