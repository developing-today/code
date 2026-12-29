//! Run 37 property-based tests for `discovery_client` and `host` (Refs #4406).
//!
//! ABI.md drift audit (20261228-052309, base `9cb51103d89b`, Refs #20792, Refs #20785):
//! Verified pure safe Rust with zero `unsafe` blocks, zero `extern "C"` or
//! `#[no_mangle]` FFI exports, and zero Roc host ABI shims; no drift against
//! `pkgs/id/examples/roc-world/ABI.md` or `pkgs/id/examples/roc-web-wasm/ABI.md`.

use std::collections::BTreeSet;

use id_sync::announcement::Visibility;
use id_sync::discovery_client::{
    ClientDiscoveryConfig, RELAY_REQUIRED_DISCLOSURE, direct_connections_allowed,
    pkarr_publishable, registry_listable,
};
use id_sync::host::{Availability, EnvelopeReceived};
use proptest::prelude::*;

fn arb_visibility() -> impl Strategy<Value = Option<Visibility>> {
    prop_oneof![
        Just(None),
        Just(Some(Visibility::Unlisted)),
        Just(Some(Visibility::Listed)),
    ]
}

proptest! {
    /// Subscribing is idempotent, preserves first-insertion order, and never
    /// creates duplicate entries; unsubscribing removes the key and is a no-op
    /// for absent keys.
    #[test]
    fn prop_discovery_subscribe_unsubscribe_order_and_uniqueness(
        keys in prop::collection::vec(any::<[u8; 32]>(), 0..24),
        remove_keys in prop::collection::vec(any::<[u8; 32]>(), 0..12),
    ) {
        let mut cfg = ClientDiscoveryConfig::fresh_self_host();
        prop_assert_eq!(&cfg, &ClientDiscoveryConfig::default());
        prop_assert!(cfg.subscribed_registries.is_empty());
        prop_assert!(!cfg.relay_required);
        prop_assert!(!cfg.facts_required);

        let mut expected_order: Vec<[u8; 32]> = Vec::new();
        for k in &keys {
            cfg.subscribe(*k);
            if !expected_order.contains(k) {
                expected_order.push(*k);
            }
        }
        prop_assert_eq!(&cfg.subscribed_registries, &expected_order);

        // Second subscribe pass must be a strict no-op.
        for k in &keys {
            cfg.subscribe(*k);
        }
        prop_assert_eq!(&cfg.subscribed_registries, &expected_order);

        for k in &expected_order {
            prop_assert!(cfg.is_subscribed(k));
        }

        let remove_set: BTreeSet<[u8; 32]> = remove_keys.iter().copied().collect();
        for rk in &remove_keys {
            cfg.unsubscribe(rk);
            prop_assert!(!cfg.is_subscribed(rk));
        }
        let expected_remaining: Vec<[u8; 32]> = expected_order
            .into_iter()
            .filter(|k| !remove_set.contains(k))
            .collect();
        prop_assert_eq!(&cfg.subscribed_registries, &expected_remaining);
    }

    /// `hosted_with_curated` subscribes exclusively to the curated key with
    /// default boolean flags, and `is_subscribed` matches exact key equality.
    #[test]
    fn prop_discovery_hosted_with_curated_exact_membership(
        curated in any::<[u8; 32]>(),
        probe in any::<[u8; 32]>(),
    ) {
        let cfg = ClientDiscoveryConfig::hosted_with_curated(curated);
        prop_assert_eq!(cfg.subscribed_registries.len(), 1);
        prop_assert_eq!(cfg.subscribed_registries[0], curated);
        prop_assert!(!cfg.relay_required);
        prop_assert!(!cfg.facts_required);
        prop_assert_eq!(cfg.is_subscribed(&probe), probe == curated);
    }

    /// Visibility matrix invariant: `registry_listable` implies `pkarr_publishable`,
    /// `None` (private) is neither, `Unlisted` is pkarr-only, and `Listed` is both.
    #[test]
    fn prop_discovery_visibility_and_relay_invariants(
        vis in arb_visibility(),
        relay_required in any::<bool>(),
    ) {
        let pkarr = pkarr_publishable(vis);
        let listable = registry_listable(vis);
        if listable {
            prop_assert!(pkarr);
        }
        match vis {
            None => {
                prop_assert!(!pkarr);
                prop_assert!(!listable);
            }
            Some(Visibility::Unlisted) => {
                prop_assert!(pkarr);
                prop_assert!(!listable);
            }
            Some(Visibility::Listed) => {
                prop_assert!(pkarr);
                prop_assert!(listable);
            }
        }
        prop_assert_eq!(direct_connections_allowed(relay_required), !relay_required);
        prop_assert!(!RELAY_REQUIRED_DISCLOSURE.is_empty());
        prop_assert!(RELAY_REQUIRED_DISCLOSURE.contains("relay"));
    }

    /// `host::Availability` and `host::EnvelopeReceived` preserve payloads and
    /// distinguish Available vs Busy and Applied vs Duplicate.
    #[test]
    fn prop_host_availability_and_envelope_received_variants(val in any::<u64>()) {
        let avail = Availability::Available(val);
        let busy: Availability<u64> = Availability::Busy;
        prop_assert!(matches!(avail, Availability::Available(v) if v == val));
        prop_assert!(matches!(busy, Availability::Busy));
        prop_assert!(!format!("{avail:?}").is_empty(), "condition must hold");
        prop_assert!(!format!("{busy:?}").is_empty(), "condition must hold");

        prop_assert_ne!(EnvelopeReceived::Applied, EnvelopeReceived::Duplicate);
        prop_assert_eq!(EnvelopeReceived::Applied, EnvelopeReceived::Applied);
        prop_assert_eq!(EnvelopeReceived::Duplicate, EnvelopeReceived::Duplicate);
    }
}
