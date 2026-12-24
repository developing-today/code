#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_caps::composition_purity::{
    CapabilityProfile, CompositionMode, ISOLATION_BOUNDARY_VIOLATION, check_cross_boundary_call,
    evaluate, evaluate_dual_vector,
};
use id_caps::declaration::ProviderIdentity;
use id_caps::platform_declaration::{
    PLATFORM_FORMAT_VERSION, PlatformRefusal, SignedPlatformDeclaration,
    gemini_platform_declaration, roc_world_platform_declaration,
};
use id_caps::preflight::{Disagreement, DisagreementKind, PreflightReport, Side};
use id_caps::preflight_text::render_compatibility;
use id_caps::world_caps::PROVIDER_REGISTRY;
use proptest::prelude::*;

proptest! {
    #[test]
    fn composition_purity_embed_vs_integrate_and_dual_vector_escalation(
        parent_names in prop::collection::btree_set("[a-z]{3,6}\\.[a-z]{3,6}", 0..4),
        child_names in prop::collection::btree_set("[a-z]{3,6}\\.[a-z]{3,6}", 0..4),
        shared_channel in "[a-z]{3,8}",
    ) {
        let parent = CapabilityProfile::from_names(&PROVIDER_REGISTRY, &parent_names);
        let child = CapabilityProfile::from_names(&PROVIDER_REGISTRY, &child_names);

        // Embed keeps sides isolated and forbids direct IPC.
        let embed = evaluate(CompositionMode::Embed, &parent, &child, &PROVIDER_REGISTRY);
        prop_assert_eq!(embed.mode, CompositionMode::Embed);
        prop_assert!(embed.unified.is_none());
        prop_assert!(!embed.allow_direct_ipc);
        prop_assert_eq!(embed.parent_effective, parent.clone());
        prop_assert_eq!(embed.child_effective, child.clone());

        let cross_err = check_cross_boundary_call(
            CompositionMode::Embed,
            "outer-app",
            "inner-app",
            "kv.write",
        )
        .unwrap_err();
        prop_assert_eq!(cross_err.code, ISOLATION_BOUNDARY_VIOLATION);

        // Integrate merges profiles via upsert and allows direct IPC.
        let integ = evaluate(CompositionMode::Integrate, &parent, &child, &PROVIDER_REGISTRY);
        prop_assert_eq!(integ.mode, CompositionMode::Integrate);
        prop_assert!(integ.allow_direct_ipc);
        prop_assert_eq!(integ.unified, Some(parent.upsert(&child)));
        prop_assert!(
            check_cross_boundary_call(
                CompositionMode::Integrate,
                "outer-app",
                "inner-app",
                "kv.write",
            )
            .is_ok()
        );

        // Dual-vector evaluation: B1 shared writable channel escalates Embed -> Integrate.
        let shared = BTreeSet::from([shared_channel]);
        let vec_breached = evaluate_dual_vector(
            CompositionMode::Embed,
            &parent,
            &child,
            &shared,
            &PROVIDER_REGISTRY,
        );
        prop_assert!(vec_breached.escalated_to_integrate);
        prop_assert_eq!(vec_breached.self_level, vec_breached.envelope_level);
        prop_assert!(!vec_breached.breaches.is_empty());
    }

    #[test]
    fn platform_declaration_sign_verify_and_epoch_monotonicity(
        key_byte in 1_u8..250,
        epoch in 2_u64..1_000,
        issued_at in 1_000_u64..100_000,
        use_roc in any::<bool>(),
    ) {
        let key = SigningKey::from_bytes(&[key_byte; 32]);
        let identity = ProviderIdentity::from_verifying_key(&key.verifying_key());
        let decl = if use_roc {
            roc_world_platform_declaration(identity, epoch, issued_at)
        } else {
            gemini_platform_declaration(identity, epoch, issued_at)
        };

        let signed = SignedPlatformDeclaration::sign(decl.clone(), &key);
        prop_assert!(signed.verify_signature().is_ok());
        prop_assert!(signed.verify_and_validate(Some(epoch - 1)).is_ok());

        // Non-advancing epoch is refused.
        prop_assert_eq!(
            signed.verify_and_validate(Some(epoch)),
            Err(PlatformRefusal::EpochNotForward {
                previous: epoch,
                offered: epoch,
            })
        );

        // Tampered declaration fails signature verification.
        let mut tampered = signed;
        tampered.declaration.epoch = epoch + 1;
        prop_assert_eq!(tampered.verify_signature(), Err(PlatformRefusal::BadSignature));

        // Unsupported format version fails validation even with a fresh signature.
        let mut bad_fmt = decl;
        bad_fmt.format_version = PLATFORM_FORMAT_VERSION + 1;
        let signed_bad_fmt = SignedPlatformDeclaration::sign(bad_fmt, &key);
        prop_assert_eq!(
            signed_bad_fmt.verify_and_validate(None),
            Err(PlatformRefusal::UnsupportedFormat(PLATFORM_FORMAT_VERSION + 1))
        );
    }

    #[test]
    fn preflight_text_render_compatibility_deterministic_and_complete(
        subject in "[a-z]{3,8}\\.[a-z]{3,8}",
        kind_idx in 0_u8..5,
    ) {
        let empty = PreflightReport {
            disagreements: Vec::new(),
            disclosures: Vec::new(),
        };
        prop_assert!(empty.passes());
        let empty_text = render_compatibility(&empty);
        prop_assert!(!empty_text.trim().is_empty());
        prop_assert_eq!(&empty_text, &render_compatibility(&empty));

        let (kind, present_on, is_component) = match kind_idx {
            0 => (DisagreementKind::ScannedExceedsDeclared, None, false),
            1 => (DisagreementKind::NotOffered, Some(Side::Declared), false),
            2 => (DisagreementKind::DeclaredNotScanned, None, false),
            3 => (DisagreementKind::ComponentNotOffered, None, true),
            _ => (DisagreementKind::ScanUncertified, None, false),
        };
        let report = PreflightReport {
            disagreements: vec![Disagreement {
                subject: subject.clone(),
                is_component,
                kind,
                present_on,
            }],
            disclosures: Vec::new(),
        };
        prop_assert_eq!(report.passes(), !kind.is_blocking());
        let rendered = render_compatibility(&report);
        prop_assert!(!rendered.trim().is_empty());
        prop_assert_eq!(&rendered, &render_compatibility(&report));
        if kind != DisagreementKind::ScanUncertified {
            prop_assert!(rendered.contains(&subject));
        }
    }
}
