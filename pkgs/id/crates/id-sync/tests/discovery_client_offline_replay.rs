//! Defensive offline-replay verification suite for `id_sync::discovery_client` (Refs #10709).
//!
//! Validates client-side discovery settings: zero-registry fresh self-host
//! defaults, hosted curated subscription initialization, idempotent order-preserving
//! registry subscription management, strict private/unlisted/listed visibility
//! gating, per-client relay-required IP-exposure disclosure, and orthogonal
//! `relay_required` / `facts_required` toggles.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_sync::announcement::Visibility;
use id_sync::discovery_client::{
    ClientDiscoveryConfig, RELAY_REQUIRED_DISCLOSURE, direct_connections_allowed,
    pkarr_publishable, registry_listable,
};

#[test]
fn fresh_self_host_defaults_to_invite_only_without_hidden_registries() {
    let cfg = ClientDiscoveryConfig::fresh_self_host();
    assert_eq!(cfg, ClientDiscoveryConfig::default());
    assert!(cfg.is_invite_only());
    assert_eq!(cfg.subscription_count(), 0);
    assert!(cfg.subscribed_registries.is_empty());
    assert!(!cfg.relay_required);
    assert!(!cfg.facts_required);
    assert!(cfg.allows_direct_connections());
    assert_eq!(cfg.relay_disclosure(), None);
}

#[test]
fn hosted_with_curated_starts_subscribed_to_curated_registry_only() {
    let curated = [0x42_u8; 32];
    let other = [0x99_u8; 32];
    let cfg = ClientDiscoveryConfig::hosted_with_curated(curated);

    assert!(!cfg.is_invite_only());
    assert_eq!(cfg.subscription_count(), 1);
    assert!(cfg.is_subscribed(&curated));
    assert!(!cfg.is_subscribed(&other));
    assert!(!cfg.relay_required);
    assert!(!cfg.facts_required);
    assert!(cfg.allows_direct_connections());
}

#[test]
fn subscribe_preserves_insertion_order_and_unsubscribe_handles_unknown_keys() {
    let k1 = [0x01_u8; 32];
    let k2 = [0x02_u8; 32];
    let k3 = [0x03_u8; 32];
    let unknown = [0xFF_u8; 32];

    let mut cfg = ClientDiscoveryConfig::fresh_self_host();
    cfg.subscribe(k1);
    cfg.subscribe(k2);
    cfg.subscribe(k1); // duplicate must be ignored without reordering
    cfg.subscribe(k3);

    assert_eq!(cfg.subscribed_registries, vec![k1, k2, k3]);
    assert_eq!(cfg.subscription_count(), 3);
    assert!(!cfg.is_invite_only());

    cfg.unsubscribe(&unknown);
    assert_eq!(cfg.subscribed_registries, vec![k1, k2, k3]);

    cfg.unsubscribe(&k2);
    assert_eq!(cfg.subscribed_registries, vec![k1, k3]);
    assert!(!cfg.is_subscribed(&k2));

    cfg.unsubscribe(&k1);
    cfg.unsubscribe(&k3);
    assert!(cfg.is_invite_only());
    assert_eq!(cfg.subscription_count(), 0);
}

#[test]
fn visibility_gate_keeps_private_undiscoverable_and_unlisted_off_registries() {
    // Private world (None): undiscoverable at every layer.
    assert!(!pkarr_publishable(None));
    assert!(!registry_listable(None));

    // Unlisted world: direct pkarr lookup allowed, registry listing forbidden.
    assert!(pkarr_publishable(Some(Visibility::Unlisted)));
    assert!(!registry_listable(Some(Visibility::Unlisted)));

    // Listed world: both pkarr lookup and registry listing allowed.
    assert!(pkarr_publishable(Some(Visibility::Listed)));
    assert!(registry_listable(Some(Visibility::Listed)));
}

#[test]
fn relay_required_blocks_direct_connections_and_surfaces_honest_disclosure() {
    assert!(direct_connections_allowed(false));
    assert!(!direct_connections_allowed(true));

    let cfg = ClientDiscoveryConfig::fresh_self_host().with_relay_required(true);
    assert!(cfg.relay_required);
    assert!(!cfg.allows_direct_connections());
    let disclosure = cfg.relay_disclosure().expect("disclosure must be present");
    assert_eq!(disclosure, RELAY_REQUIRED_DISCLOSURE);
    assert!(disclosure.contains("relay"));
    assert!(disclosure.contains("IP"));

    let relaxed = cfg.with_relay_required(false);
    assert!(!relaxed.relay_required);
    assert!(relaxed.allows_direct_connections());
    assert_eq!(relaxed.relay_disclosure(), None);
}

#[test]
fn builder_toggles_are_orthogonal_and_preserve_subscriptions() {
    let curated = [0x77_u8; 32];
    let strict = ClientDiscoveryConfig::hosted_with_curated(curated)
        .with_relay_required(true)
        .with_facts_required(true);

    assert!(strict.is_subscribed(&curated));
    assert_eq!(strict.subscription_count(), 1);
    assert!(strict.relay_required);
    assert!(strict.facts_required);
    assert!(!strict.allows_direct_connections());

    let facts_off = strict.with_facts_required(false);
    assert!(facts_off.relay_required);
    assert!(!facts_off.facts_required);
    assert!(facts_off.is_subscribed(&curated));
}
