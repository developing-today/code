//! Complementary disjoint-unsubscribe and builder-sequence property-based
//! tests for `id_sync::discovery_client`
//! (Run 250, `2027-01-02T03:21:16Z`; Refs #10709).
//!
//! Covers invariance under unsubscribing arbitrary disjoint key sets, exact
//! reversion of `hosted_with_curated(k)` to `fresh_self_host()` upon
//! `unsubscribe(&k)`, and last-write-wins behavior over arbitrary sequences
//! of `with_relay_required` / `with_facts_required`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use id_sync::discovery_client::{ClientDiscoveryConfig, RELAY_REQUIRED_DISCLOSURE};
use proptest::prelude::*;

proptest! {
    /// Unsubscribing any collection of keys disjoint from the currently
    /// subscribed set leaves `ClientDiscoveryConfig` completely unchanged.
    #[test]
    fn unsubscribing_disjoint_keys_is_a_strict_noop(
        subscribed in prop::collection::vec(0u8..128, 0..=24),
        absent in prop::collection::vec(128u8..=255, 0..=24),
    ) {
        let mut cfg = ClientDiscoveryConfig::fresh_self_host();
        for b in subscribed {
            cfg.subscribe([b; 32]);
        }
        let snapshot = cfg.clone();

        for b in absent {
            cfg.unsubscribe(&[b; 32]);
        }
        prop_assert_eq!(cfg, snapshot);
    }

    /// `hosted_with_curated(k)` followed by `unsubscribe(&k)` always equals
    /// `fresh_self_host()` and reports `is_invite_only() == true`.
    #[test]
    fn hosted_with_curated_then_unsubscribe_equals_fresh_self_host(key in any::<[u8; 32]>()) {
        let mut cfg = ClientDiscoveryConfig::hosted_with_curated(key);
        prop_assert!(!cfg.is_invite_only());
        prop_assert_eq!(cfg.subscription_count(), 1);

        cfg.unsubscribe(&key);
        prop_assert!(cfg.is_invite_only());
        prop_assert_eq!(cfg.subscription_count(), 0);
        prop_assert!(!cfg.is_subscribed(&key));
        prop_assert_eq!(cfg, ClientDiscoveryConfig::fresh_self_host());
    }

    /// Applying arbitrary sequences of `with_relay_required` and
    /// `with_facts_required` obeys last-write-wins for each flag independently
    /// and keeps `allows_direct_connections()` / `relay_disclosure()` consistent.
    #[test]
    fn builder_flag_sequences_obey_last_write_wins(
        relay_seq in prop::collection::vec(any::<bool>(), 1..=12),
        facts_seq in prop::collection::vec(any::<bool>(), 1..=12),
    ) {
        let mut cfg = ClientDiscoveryConfig::fresh_self_host();
        for &r in &relay_seq {
            cfg = cfg.with_relay_required(r);
        }
        for &f in &facts_seq {
            cfg = cfg.with_facts_required(f);
        }

        let last_relay = *relay_seq.last().unwrap();
        let last_facts = *facts_seq.last().unwrap();

        prop_assert_eq!(cfg.relay_required, last_relay);
        prop_assert_eq!(cfg.facts_required, last_facts);
        prop_assert_eq!(cfg.allows_direct_connections(), !last_relay);
        prop_assert_eq!(
            cfg.relay_disclosure(),
            if last_relay {
                Some(RELAY_REQUIRED_DISCLOSURE)
            } else {
                None
            }
        );
    }
}
