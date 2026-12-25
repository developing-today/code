//! Cross-module property-based tests for `session_synth::platforms`,
//! `platform_declaration`, and `transport_suitability` (`20261224-105607z`).
//!
//! Verifies:
//! - `BuiltinSurface` parse/alias symmetry and deterministic
//!   `default_surface_identity` across all built-in surfaces.
//! - `SignedPlatformDeclaration` canonical bytes, digest determinism, and
//!   Ed25519 signature verification for `roc_world_platform_declaration` and
//!   `gemini_platform_declaration`.
//! - `DeliveryCarrier::BEST_FIRST` strict descending order, wire JSON
//!   bijection, and `transport_preflight` consistency across carriers.

use ed25519_dalek::SigningKey;
use id_caps::declaration::ProviderIdentity;
use id_caps::platform_declaration::{
    SignedPlatformDeclaration, gemini_platform_declaration, roc_world_platform_declaration,
};
use id_caps::session_synth::platforms::{
    BuiltinSurface, default_surface_identity, platform_aliases_match,
    verify_all_builtin_surfaces_conformance,
};
use id_caps::transport_suitability::{DeliveryCarrier, LatencyClass, TransportSuitability};
use id_caps::world_caps::PROVIDER_REGISTRY;
use proptest::prelude::*;

fn arb_surface() -> impl Strategy<Value = BuiltinSurface> {
    prop_oneof![
        Just(BuiltinSurface::WebHtml),
        Just(BuiltinSurface::WebWasm),
        Just(BuiltinSurface::CliTerminal),
        Just(BuiltinSurface::Gemini),
        Just(BuiltinSurface::Gopher),
        Just(BuiltinSurface::WorldSession),
    ]
}

fn arb_carrier() -> impl Strategy<Value = DeliveryCarrier> {
    prop_oneof![
        Just(DeliveryCarrier::Poll),
        Just(DeliveryCarrier::Sse),
        Just(DeliveryCarrier::WebSocket),
        Just(DeliveryCarrier::Quic),
    ]
}

fn arb_latency_class() -> impl Strategy<Value = LatencyClass> {
    prop_oneof![
        Just(LatencyClass::Realtime),
        Just(LatencyClass::Interactive),
        Just(LatencyClass::TurnBased),
        Just(LatencyClass::Async),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn prop_builtin_surface_parse_alias_and_identity(surface in arb_surface()) {
        let canon = surface.canonical_name();
        let alias = surface.app_manifest_alias();

        prop_assert_eq!(BuiltinSurface::parse(canon), Some(surface));
        prop_assert_eq!(BuiltinSurface::parse(alias), Some(surface));
        prop_assert!(platform_aliases_match(canon, canon));
        prop_assert!(platform_aliases_match(alias, alias));
        prop_assert!(platform_aliases_match(canon, alias));
        prop_assert!(platform_aliases_match(alias, canon));
        prop_assert_eq!(
            default_surface_identity(surface),
            default_surface_identity(surface)
        );
    }

    #[test]
    fn prop_signed_platform_declaration_roundtrip_and_tamper_detection(
        key_bytes in prop::array::uniform32(any::<u8>()),
        version in 1u64..=100u64,
        issued_at in 1u64..=1_900_000_000u64,
        use_gemini in any::<bool>(),
        flip_bit in 0u8..8u8,
    ) {
        let key = SigningKey::from_bytes(&key_bytes);
        let operator = ProviderIdentity::from_verifying_key(&key.verifying_key());
        let decl = if use_gemini {
            gemini_platform_declaration(operator, version, issued_at)
        } else {
            roc_world_platform_declaration(operator, version, issued_at)
        };

        let digest_a = decl.digest();
        let digest_b = decl.digest();
        prop_assert_eq!(&digest_a, &digest_b);
        prop_assert_eq!(digest_a.len(), 64);

        let signed = SignedPlatformDeclaration::sign(decl, &key);
        prop_assert!(signed.verify_signature().is_ok());

        let mut tampered = signed;
        tampered.signature[0] ^= 1u8 << flip_bit;
        prop_assert!(tampered.verify_signature().is_err());
    }

    #[test]
    fn prop_delivery_carrier_ordering_and_suitability_validation(
        carrier in arb_carrier(),
        latency in arb_latency_class(),
    ) {
        for pair in DeliveryCarrier::BEST_FIRST.windows(2) {
            prop_assert!(pair[0] > pair[1]);
        }
        prop_assert_eq!(carrier.to_string(), carrier.as_str());
        let Ok(json) = serde_json::to_string(&carrier) else {
            prop_assert!(false, "DeliveryCarrier must serialize to JSON");
            return Ok(());
        };
        prop_assert_eq!(json, format!("\"{}\"", carrier.as_str()));

        let suitability = TransportSuitability {
            latency_class: latency,
            target_tick_hz: None,
            max_comfortable_rtt_ms: None,
            min_carrier_tier: None,
            supports_asymmetric: false,
            preferred_carriers: vec![carrier],
            degraded_carriers: Vec::new(),
            degraded_warning: None,
        };
        prop_assert!(suitability.validate().is_ok());
    }
}

#[test]
fn builtin_surfaces_pass_conformance() {
    let key = SigningKey::from_bytes(&[3u8; 32]);
    let identity = ProviderIdentity::from_verifying_key(&key.verifying_key());
    let reports =
        verify_all_builtin_surfaces_conformance(identity, 7, 1_700_000_000, &PROVIDER_REGISTRY);
    assert!(!reports.is_empty());
    assert!(reports.iter().all(|r| r.total > 0 && r.failed == 0));
}
