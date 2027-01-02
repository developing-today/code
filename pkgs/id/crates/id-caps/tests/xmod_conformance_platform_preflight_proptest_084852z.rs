//! Cross-module property-based tests for `conformance_kit`,
//! `platform_declaration`, and `preflight` (`20261224-084852z`).
//!
//! Verifies:
//! - `gemini_platform_declaration` and `roc_world_platform_declaration`
//!   deterministic canonical bytes, digest stability, signature verification,
//!   and `run_core_conformance_kit` pass invariants.
//! - `preflight_against_declaration` agreement with `preflight` +
//!   `OfferedSide::from(&PlatformDeclaration)`, blocking on uncertified scans
//!   or missing offered capabilities/components.
//!
//! ABI drift-audit scope (Run 231, 2026-12-31T20:18:27Z):
//! Audited against `pkgs/id/examples/roc-world/ABI.md`, `pkgs/id/examples/roc-world/platform.roc`,
//! `pkgs/id/examples/roc-web-wasm/ABI.md`, `pkgs/id/examples/roc-web-wasm/platform.roc`, and
//! `pkgs/id/examples/roc-stdio/platform.roc` at `15a61b64e1b3`.
//! This file is a pure Rust `id-caps` conformance and preflight property-based test suite with no FFI exports,
//! host shims, or Roc platform bindings; zero ABI drift found (Refs #20792, Refs #20785).

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_caps::conformance_kit::run_core_conformance_kit;
use id_caps::declaration::ProviderIdentity;
use id_caps::platform_declaration::{
    SignedPlatformDeclaration, gemini_platform_declaration, roc_world_platform_declaration,
    validate_platform_declaration,
};
use id_caps::preflight::{
    DeclaredSide, OfferedSide, ScannedSide, preflight, preflight_against_declaration,
};
use id_caps::world_caps::PROVIDER_REGISTRY;
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn prop_signed_platform_declarations_validate_and_pass_conformance(
        secret in any::<[u8; 32]>(),
        epoch in 1u64..=10_000u64,
        issued_at in 1_000u64..=1_000_000u64,
        use_roc in any::<bool>(),
    ) {
        let key = SigningKey::from_bytes(&secret);
        let identity = ProviderIdentity::from_verifying_key(&key.verifying_key());
        let decl = if use_roc {
            roc_world_platform_declaration(identity, epoch, issued_at)
        } else {
            gemini_platform_declaration(identity, epoch, issued_at)
        };

        prop_assert_eq!(decl.canonical_bytes(), decl.canonical_bytes());
        prop_assert_eq!(decl.digest(), decl.digest());
        prop_assert!(validate_platform_declaration(&decl, None).is_ok());

        let signed = SignedPlatformDeclaration::sign(decl.clone(), &key);
        prop_assert!(signed.verify_signature().is_ok());
        prop_assert!(signed.verify_and_validate(None).is_ok());
        prop_assert!(signed.verify_and_validate(Some(epoch.saturating_sub(1))).is_ok());

        let report = run_core_conformance_kit(&decl, &PROVIDER_REGISTRY);
        prop_assert!(report.all_passed());
        prop_assert_eq!(report.failed, 0);
        prop_assert_eq!(report.passed, report.total);
    }

    #[test]
    fn prop_preflight_against_declaration_blocks_uncertified_or_missing_offers(
        secret in any::<[u8; 32]>(),
        epoch in 1u64..=100u64,
        certified in any::<bool>(),
        add_missing_cap in any::<bool>(),
    ) {
        let key = SigningKey::from_bytes(&secret);
        let identity = ProviderIdentity::from_verifying_key(&key.verifying_key());
        let decl = gemini_platform_declaration(identity, epoch, 1_700_000_000);

        let mut caps: BTreeSet<String> = decl.offered_capabilities.iter().cloned().collect();
        if add_missing_cap {
            caps.insert("unoffered.cap.example".to_owned());
        }
        let declared = DeclaredSide {
            capabilities: caps.clone(),
            components: decl.components.iter().cloned().collect(),
        };
        let scanned = ScannedSide {
            capabilities: caps,
            certified,
        };

        let report_decl = preflight_against_declaration(&declared, &scanned, &decl);
        let report_direct = preflight(&declared, &scanned, &OfferedSide::from(&decl));
        prop_assert_eq!(&report_decl, &report_direct);

        if certified && !add_missing_cap {
            prop_assert!(report_decl.passes());
            prop_assert_eq!(report_decl.blocking().count(), 0);
        } else {
            prop_assert!(!report_decl.passes());
            prop_assert!(report_decl.blocking().count() > 0);
        }
    }
}
