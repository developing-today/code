//! Cross-module property-based tests for the `session_synth/platforms` x `conformance_kit` x `platform_declaration` seam.
//!
//! Run telemetry:
//! - Model: Gemini (runtime exposes only the generic name `Gemini`)
//! - Timestamp (UTC): `2026-12-23T18:51:16Z`
//! - Timestamp (`America/Chicago`): `2026-12-23T12:51:16-06:00`
//! - Seed: `Gemini|2026-12-23T18:51:16Z|2026-12-23T12:51:16-06:00`

use ed25519_dalek::SigningKey;
use id_caps::conformance_kit::{ConformanceSuite, run_core_conformance_kit};
use id_caps::declaration::ProviderIdentity;
use id_caps::platform_declaration::{
    PLATFORM_FORMAT_VERSION, SignedPlatformDeclaration, validate_platform_declaration,
};
use id_caps::session_synth::platforms::{
    BuiltinSurface, default_surface_identity, platform_aliases_match,
    verify_all_builtin_surfaces_conformance,
};
use id_caps::world_caps::PROVIDER_REGISTRY;
use proptest::prelude::*;

fn builtin_surface_strategy() -> impl Strategy<Value = BuiltinSurface> {
    (0..BuiltinSurface::ALL.len()).prop_map(|idx| BuiltinSurface::ALL[idx])
}

proptest! {
    #[test]
    fn prop_builtin_surface_declaration_validation_and_signing_roundtrip(
        surface in builtin_surface_strategy(),
        epoch in 1_u64..=100_000_u64,
        issued_at in 1_u64..=2_000_000_000_u64,
        key_seed in 1_u8..=255_u8,
    ) {
        // verify_signature checks against the declaration identity's
        // own key, so the identity must be built from the signing key
        // (default_surface_identity's key is not reproducible here).
        let signing_key = SigningKey::from_bytes(&[key_seed; 32]);
        let identity = ProviderIdentity(signing_key.verifying_key().to_bytes());
        let _ = default_surface_identity(surface);
        let decl = surface.declaration(identity, epoch, issued_at);
        prop_assert_eq!(decl.format_version, PLATFORM_FORMAT_VERSION);
        prop_assert!(validate_platform_declaration(&decl, None).is_ok());

        let decl_repeat = surface.declaration(identity, epoch, issued_at);
        prop_assert_eq!(decl.canonical_bytes(), decl_repeat.canonical_bytes());
        prop_assert_eq!(decl.digest(), decl_repeat.digest());

        let signed = SignedPlatformDeclaration::sign(decl, &signing_key);
        prop_assert!(signed.verify_signature().is_ok());
        prop_assert!(signed.verify_and_validate(None).is_ok());

        if epoch < u64::MAX {
            prop_assert!(signed.verify_and_validate(Some(epoch + 1)).is_err());
        }
    }

    #[test]
    fn prop_builtin_surface_core_conformance_kit_passes(
        surface in builtin_surface_strategy(),
        epoch in 1_u64..=10_000_u64,
        issued_at in 1_u64..=2_000_000_000_u64,
    ) {
        // verify_signature checks against the declaration identity's
        // own key, so the identity must be built from the signing key
        // (default_surface_identity's key is not reproducible here).
        let signing_key = SigningKey::from_bytes(&[key_seed; 32]);
        let identity = ProviderIdentity(signing_key.verifying_key().to_bytes());
        let _ = default_surface_identity(surface);
        let decl = surface.declaration(identity, epoch, issued_at);
        let report = run_core_conformance_kit(&decl, &PROVIDER_REGISTRY);

        prop_assert!(report.all_passed());
        prop_assert_eq!(report.passed, report.total);
        prop_assert!(report.total > 0);
        prop_assert!(!report.by_suite(ConformanceSuite::DeclarationMatrix).is_empty());
    }

    #[test]
    fn prop_builtin_surface_parse_and_alias_symmetry(
        surface in builtin_surface_strategy(),
    ) {
        let canonical = surface.canonical_name();
        let alias = surface.app_manifest_alias();

        prop_assert_eq!(BuiltinSurface::parse(canonical), Some(surface));
        prop_assert_eq!(BuiltinSurface::parse(alias), Some(surface));
        prop_assert!(platform_aliases_match(canonical, alias));
        prop_assert!(platform_aliases_match(alias, canonical));
        prop_assert!(platform_aliases_match(canonical, canonical));
    }

    #[test]
    fn prop_all_builtin_surfaces_conformance_matches_individual(
        id_byte in 1_u8..=255_u8,
        epoch in 1_u64..=10_000_u64,
        issued_at in 1_u64..=2_000_000_000_u64,
    ) {
        let identity = ProviderIdentity([id_byte; 32]);
        let batch = verify_all_builtin_surfaces_conformance(
            identity,
            epoch,
            issued_at,
            &PROVIDER_REGISTRY,
        );
        prop_assert_eq!(batch.len(), BuiltinSurface::ALL.len());

        for (surface, report) in BuiltinSurface::ALL.iter().zip(batch.iter()) {
            prop_assert!(report.all_passed());
            let single = run_core_conformance_kit(
                &surface.declaration(identity, epoch, issued_at),
                &PROVIDER_REGISTRY,
            );
            prop_assert_eq!(report.total, single.total);
            prop_assert_eq!(report.passed, single.passed);
        }
    }
}
