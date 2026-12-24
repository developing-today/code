#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Cross-module property-based invariants for `preflight`, `declaration`,
//! and `platform_declaration`.
//!
//! Covers:
//! - Signed `PlatformDeclaration` -> `OfferedSide::from` -> `preflight` pass
//!   invariants for certified capability subsets.
//! - Blocking `DisagreementKind::ScannedExceedsDeclared` and
//!   `DisagreementKind::ScanUncertified` enforcement.
//! - Epoch monotonicity (`EpochNotForward`) and expiry (`ExpiryNotAfterIssue`)
//!   validation on `PlatformDeclaration`.
//! - Signature tamper rejection (`BadSignature`) and digest sensitivity to
//!   epoch changes.
//! - `DeclarationRegistry::load_static_catalog` completeness and default
//!   ceiling coverage against `PROVIDER_REGISTRY`.

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_caps::declaration::{DeclarationRegistry, ProviderIdentity};
use id_caps::platform_declaration::{
    PlatformRefusal, SignedPlatformDeclaration, gemini_platform_declaration,
    roc_world_platform_declaration, validate_platform_declaration,
};
use id_caps::preflight::{DeclaredSide, DisagreementKind, OfferedSide, ScannedSide, preflight};
use id_caps::world_caps::PROVIDER_REGISTRY;
use proptest::prelude::*;

fn key_from_seed(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn prop_signed_platform_declaration_drives_passing_preflight(
        seed in 1u8..=250,
        epoch in 1u64..10_000,
        issued_at in 1_000_000u64..2_000_000_000,
        use_gemini in any::<bool>(),
    ) {
        let key = key_from_seed(seed);
        let id = ProviderIdentity::from_verifying_key(&key.verifying_key());
        let decl = if use_gemini {
            gemini_platform_declaration(id, epoch, issued_at)
        } else {
            roc_world_platform_declaration(id, epoch, issued_at)
        };
        let signed = SignedPlatformDeclaration::sign(decl.clone(), &key);
        prop_assert!(signed.verify_and_validate(None).is_ok());

        let offered = OfferedSide::from(&decl);
        let subset_caps: BTreeSet<String> = offered.capabilities.iter().take(2).cloned().collect();
        let subset_comps: BTreeSet<String> = offered.components.iter().take(1).cloned().collect();

        let declared = DeclaredSide {
            capabilities: subset_caps.clone(),
            components: subset_comps,
        };
        let scanned = ScannedSide {
            capabilities: subset_caps,
            certified: true,
        };

        let report = preflight(&declared, &scanned, &offered);
        prop_assert!(report.passes());
        prop_assert!(report.disagreements.is_empty());
    }

    #[test]
    fn prop_preflight_blocks_on_undeclared_scanned_or_uncertified_scan(
        cap_suffix in "[a-z0-9]{1,8}",
        certified in any::<bool>(),
    ) {
        let cap_name = format!("undeclared.cap.{cap_suffix}");
        let declared = DeclaredSide {
            capabilities: BTreeSet::new(),
            components: BTreeSet::new(),
        };
        let scanned = ScannedSide {
            capabilities: BTreeSet::from([cap_name.clone()]),
            certified,
        };
        let offered = OfferedSide {
            capabilities: BTreeSet::from([cap_name]),
            components: BTreeSet::new(),
        };

        let report = preflight(&declared, &scanned, &offered);
        prop_assert!(!report.passes());
        prop_assert!(
            report
                .blocking()
                .any(|d| d.kind == DisagreementKind::ScannedExceedsDeclared)
        );
        if !certified {
            prop_assert!(
                report
                    .blocking()
                    .any(|d| d.kind == DisagreementKind::ScanUncertified)
            );
        }
    }

    #[test]
    fn prop_platform_declaration_epoch_and_expiry_guards(
        seed in 1u8..=250,
        prev_epoch in 1u64..10_000,
        regress_delta in 0u64..100,
        issued_at in 1_000_000u64..2_000_000_000,
    ) {
        let key = key_from_seed(seed);
        let id = ProviderIdentity::from_verifying_key(&key.verifying_key());
        let offered_epoch = prev_epoch.saturating_sub(regress_delta).max(1);
        let decl = roc_world_platform_declaration(id, offered_epoch, issued_at);

        if offered_epoch <= prev_epoch {
            prop_assert_eq!(
                validate_platform_declaration(&decl, Some(prev_epoch)),
                Err(PlatformRefusal::EpochNotForward {
                    previous: prev_epoch,
                    offered: offered_epoch,
                })
            );
        }

        let mut bad_expiry = decl;
        bad_expiry.expires_at = Some(issued_at);
        prop_assert_eq!(
            validate_platform_declaration(&bad_expiry, None),
            Err(PlatformRefusal::ExpiryNotAfterIssue)
        );
    }

    #[test]
    fn prop_platform_declaration_tamper_fails_and_epoch_changes_digest(
        seed in 1u8..=250,
        epoch in 1u64..10_000,
        issued_at in 1_000_000u64..2_000_000_000,
        byte_idx in 0usize..64,
        bit_mask in 1u8..=255,
    ) {
        let key = key_from_seed(seed);
        let id = ProviderIdentity::from_verifying_key(&key.verifying_key());
        let d1 = gemini_platform_declaration(id, epoch, issued_at);
        let d2 = gemini_platform_declaration(id, epoch + 1, issued_at);
        prop_assert_ne!(d1.digest(), d2.digest());

        let mut signed = SignedPlatformDeclaration::sign(d1, &key);
        signed.signature[byte_idx] ^= bit_mask;
        prop_assert_eq!(signed.verify_signature(), Err(PlatformRefusal::BadSignature));
    }

    #[test]
    fn prop_declaration_registry_static_catalog_covers_default_ceiling(
        entry_idx in 0usize..PROVIDER_REGISTRY.entries().len(),
    ) {
        let mut reg = DeclarationRegistry::new();
        let digests = reg.load_static_catalog(&PROVIDER_REGISTRY);
        prop_assert_eq!(digests.len(), PROVIDER_REGISTRY.entries().len());

        let digest = &digests[entry_idx];
        let record = reg.fetch_by_digest(digest).unwrap();
        let decl_digest = record.declaration.digest();
        prop_assert_eq!(decl_digest.as_str(), digest.as_str());

        let all_names: BTreeSet<&str> = PROVIDER_REGISTRY.entries().iter().map(|e| e.name).collect();
        for name in reg.default_ceiling_names() {
            prop_assert!(all_names.contains(name.as_str()));
        }
    }
}
