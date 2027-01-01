//! Complementary invariant property-based tests for `id_sync::discovery_client`
//! (Run 243, `2027-01-01T20:39:57Z`; Refs #10709).
//!
//! Focuses on multi-key insertion order independence of the subscribed
//! set (the registry list itself keeps insertion order),
//! `hosted_with_curated` equivalence to `fresh_self_host` + `subscribe`,
//! and constant-function truth tables for
//! `Visibility` and relay flags.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use id_sync::announcement::Visibility;
use id_sync::discovery_client::{
    ClientDiscoveryConfig, direct_connections_allowed, pkarr_publishable, registry_listable,
};
use proptest::prelude::*;

#[test]
fn visibility_const_fn_hierarchy_holds() {
    for vis in [None, Some(Visibility::Unlisted), Some(Visibility::Listed)] {
        if registry_listable(vis) {
            assert!(pkarr_publishable(vis));
        }
    }
    assert!(direct_connections_allowed(false));
    assert!(!direct_connections_allowed(true));
}

proptest! {
    /// `hosted_with_curated(k)` produces the exact same config as
    /// `fresh_self_host()` followed by `subscribe(k)`.
    #[test]
    fn hosted_with_curated_matches_fresh_plus_subscribe(key in any::<[u8; 32]>()) {
        let hosted = ClientDiscoveryConfig::hosted_with_curated(key);
        let mut manual = ClientDiscoveryConfig::fresh_self_host();
        manual.subscribe(key);
        prop_assert_eq!(hosted, manual);
    }

    /// Subscribing to a set of keys in forward vs. reverse order yields the
    /// same subscribed set and identical counts/memberships. The configs
    /// themselves need not be `PartialEq`: `subscribed_registries` is an
    /// insertion-ordered `Vec`, so reversed insertion reverses the list.
    #[test]
    fn subscription_membership_order_independent(
        keys in prop::collection::vec(any::<[u8; 32]>(), 0..32),
    ) {
        let mut fwd = ClientDiscoveryConfig::fresh_self_host();
        for &k in &keys {
            fwd.subscribe(k);
        }

        let mut rev = ClientDiscoveryConfig::fresh_self_host();
        for &k in keys.iter().rev() {
            rev.subscribe(k);
        }

        let mut fwd_keys = fwd.subscribed_registries.clone();
        fwd_keys.sort_unstable();
        let mut rev_keys = rev.subscribed_registries.clone();
        rev_keys.sort_unstable();
        prop_assert_eq!(fwd_keys, rev_keys);
        prop_assert_eq!(fwd.relay_required, rev.relay_required);
        prop_assert_eq!(fwd.facts_required, rev.facts_required);
        prop_assert_eq!(fwd.subscription_count(), rev.subscription_count());
        prop_assert_eq!(fwd.is_invite_only(), rev.is_invite_only());
        for &k in &keys {
            prop_assert!(fwd.is_subscribed(&k));
            prop_assert!(rev.is_subscribed(&k));
        }
    }

    /// Subscribing and immediately unsubscribing every key always returns the
    /// config to `fresh_self_host()`.
    #[test]
    fn full_unsubscribe_restores_fresh_self_host(
        keys in prop::collection::vec(any::<[u8; 32]>(), 0..24),
    ) {
        let mut cfg = ClientDiscoveryConfig::fresh_self_host();
        for &k in &keys {
            cfg.subscribe(k);
        }
        for &k in &keys {
            cfg.unsubscribe(&k);
        }
        prop_assert_eq!(cfg, ClientDiscoveryConfig::fresh_self_host());
    }
}
