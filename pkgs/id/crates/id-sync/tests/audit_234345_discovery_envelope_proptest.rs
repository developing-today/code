//! Property-based tests for `id_sync::discovery_client` and `id_sync::envelope`.
//!
//! Covers `ClientDiscoveryConfig` subscription set idempotence, visibility/privacy
//! predicates (`pkarr_publishable`, `registry_listable`, `direct_connections_allowed`),
//! and `Envelope` signing, verification, JSON round-trip, sender-key binding, and
//! tamper rejection.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use ed25519_dalek::SigningKey;
use id_sync::announcement::Visibility;
use id_sync::discovery_client::{
    ClientDiscoveryConfig, RELAY_REQUIRED_DISCLOSURE, direct_connections_allowed,
    pkarr_publishable, registry_listable,
};
use id_sync::envelope::{Envelope, EnvelopeKind};
use proptest::prelude::*;

fn hex_encode(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0f) as usize] as char);
    }
    out
}

proptest! {
    #[test]
    fn client_discovery_config_subscribe_unsubscribe_is_idempotent_set(
        curated in prop::array::uniform32(any::<u8>()),
        keys in prop::collection::vec(prop::array::uniform32(any::<u8>()), 0..16),
        probe in prop::array::uniform32(any::<u8>())
    ) {
        let fresh = ClientDiscoveryConfig::fresh_self_host();
        prop_assert!(fresh.subscribed_registries.is_empty());
        prop_assert!(!fresh.is_subscribed(&curated));
        prop_assert!(!RELAY_REQUIRED_DISCLOSURE.is_empty());

        let mut cfg = ClientDiscoveryConfig::hosted_with_curated(curated);
        prop_assert!(cfg.is_subscribed(&curated));

        for &k in &keys {
            cfg.subscribe(k);
            cfg.subscribe(k); // idempotent duplicate
            prop_assert!(cfg.is_subscribed(&k));
        }

        // No duplicate keys in subscribed_registries.
        let mut sorted = cfg.subscribed_registries.clone();
        sorted.sort_unstable();
        sorted.dedup();
        prop_assert_eq!(sorted.len(), cfg.subscribed_registries.len());

        cfg.unsubscribe(&probe);
        prop_assert!(!cfg.is_subscribed(&probe));
    }

    #[test]
    fn visibility_and_relay_predicates_hold(
        vis in prop::option::of(prop_oneof![
            Just(Visibility::Unlisted),
            Just(Visibility::Listed),
        ]),
        relay_required in any::<bool>()
    ) {
        prop_assert_eq!(pkarr_publishable(vis), vis.is_some());
        prop_assert_eq!(registry_listable(vis), vis == Some(Visibility::Listed));
        prop_assert_eq!(direct_connections_allowed(relay_required), !relay_required);
    }

    #[test]
    fn envelope_sign_verify_json_roundtrip_and_tamper_rejection(
        seed in any::<u8>(),
        kind in prop_oneof![
            Just(EnvelopeKind::FriendRequest),
            Just(EnvelopeKind::FriendAccept),
        ],
        to in "[0-9a-f]{64}",
        audience in "[0-9a-f]{64}",
        request in prop::option::of("[0-9a-f]{32}"),
        at in any::<u64>()
    ) {
        let key = SigningKey::from_bytes(&[seed; 32]);
        let from = hex_encode(&key.verifying_key().to_bytes());

        // Mismatched sender key is refused at sign time.
        let wrong_key = SigningKey::from_bytes(&[seed.wrapping_add(1); 32]);
        let wrong_from = hex_encode(&wrong_key.verifying_key().to_bytes());
        prop_assert!(
            Envelope::signed(&key, kind, &wrong_from, &to, &audience, request.as_deref(), at)
                .is_err()
        );

        let env = Envelope::signed(&key, kind, &from, &to, &audience, request.as_deref(), at)
            .expect("valid envelope signs");
        prop_assert!(env.verify().is_ok());

        let json = serde_json::to_string(&env).expect("envelope serializes");
        let back: Envelope = serde_json::from_str(&json).expect("envelope deserializes");
        prop_assert_eq!(&back, &env);
        prop_assert!(back.verify().is_ok());

        // Tampering timestamp or audience breaks verification.
        let mut tampered_at = env.clone();
        tampered_at.at = tampered_at.at.wrapping_add(1);
        prop_assert!(tampered_at.verify().is_err());

        let mut tampered_aud = env;
        tampered_aud.audience.push('0');
        prop_assert!(tampered_aud.verify().is_err());
    }
}
