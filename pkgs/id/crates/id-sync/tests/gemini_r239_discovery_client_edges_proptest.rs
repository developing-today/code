//! Complementary boundary property-based tests for `id_sync::discovery_client`
//! (Run 239, `2027-01-01T16:42:00Z`; Refs #10709).
//!
//! Covers subscription set idempotence, subscribe/unsubscribe permutation
//! invariants, unsubscribe of absent keys, builder toggle commutativity, and
//! invite-only transitions across arbitrary 32-byte registry keys.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use id_sync::discovery_client::{
    ClientDiscoveryConfig, RELAY_REQUIRED_DISCLOSURE, direct_connections_allowed,
};
use proptest::prelude::*;

proptest! {
    /// Subscribing to the same registry key multiple times is idempotent,
    /// and unsubscribing an absent key never panics or alters existing entries.
    #[test]
    fn subscribe_idempotent_and_absent_unsubscribe_noop(
        key in any::<[u8; 32]>(),
        other in any::<[u8; 32]>(),
        repeats in 1usize..=8usize,
    ) {
        let mut cfg = ClientDiscoveryConfig::fresh_self_host();
        for _ in 0..repeats {
            cfg.subscribe(key);
        }
        prop_assert_eq!(cfg.subscription_count(), 1);
        prop_assert!(cfg.is_subscribed(&key));
        prop_assert!(!cfg.is_invite_only());

        if other != key {
            cfg.unsubscribe(&other);
            prop_assert_eq!(cfg.subscription_count(), 1);
            prop_assert!(cfg.is_subscribed(&key));
        }

        cfg.unsubscribe(&key);
        prop_assert_eq!(cfg.subscription_count(), 0);
        prop_assert!(!cfg.is_subscribed(&key));
        prop_assert!(cfg.is_invite_only());
    }

    /// Arbitrary subscribe/unsubscribe sequences match a reference `BTreeSet<[u8; 32]>`
    /// across count, membership, and `is_invite_only()`.
    #[test]
    fn subscription_state_matches_reference_btreeset(
        ops in prop::collection::vec((any::<bool>(), any::<[u8; 32]>()), 0..64),
    ) {
        let mut cfg = ClientDiscoveryConfig::fresh_self_host();
        let mut model: BTreeSet<[u8; 32]> = BTreeSet::new();

        for (is_add, key) in ops {
            if is_add {
                cfg.subscribe(key);
                model.insert(key);
            } else {
                cfg.unsubscribe(&key);
                model.remove(&key);
            }
            prop_assert_eq!(cfg.subscription_count(), model.len());
            prop_assert_eq!(cfg.is_invite_only(), model.is_empty());
            prop_assert_eq!(cfg.is_subscribed(&key), model.contains(&key));
        }
    }

    /// `with_relay_required` and `with_facts_required` commute and preserve
    /// `relay_disclosure()` and `direct_connections_allowed()`.
    #[test]
    fn builder_flags_commute_and_match_disclosure(
        relay_req in any::<bool>(),
        facts_req in any::<bool>(),
        curated in any::<[u8; 32]>(),
    ) {
        let a = ClientDiscoveryConfig::hosted_with_curated(curated)
            .with_relay_required(relay_req)
            .with_facts_required(facts_req);
        let b = ClientDiscoveryConfig::hosted_with_curated(curated)
            .with_facts_required(facts_req)
            .with_relay_required(relay_req);

        prop_assert_eq!(&a, &b);
        prop_assert_eq!(
            a.allows_direct_connections(),
            direct_connections_allowed(relay_req)
        );
        prop_assert_eq!(
            a.relay_disclosure(),
            if relay_req {
                Some(RELAY_REQUIRED_DISCLOSURE)
            } else {
                None
            }
        );
    }
}
