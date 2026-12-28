//! Cross-module property-based tests for `platform_declaration` and `platform_operand`.
//!
//! Producer run: 2026-12-26T16:13:59Z (2026-12-26T10:13:59-06:00 America/Chicago)
//! Active model: Gemini (runtime exposes only the generic name `Gemini`)
//! Seed: Gemini|2026-12-26T16:13:59Z|2026-12-26T10:13:59-06:00
//! Refs #4403, Refs #25105

use ed25519_dalek::SigningKey;
use id_caps::composition_purity::{CapabilityProfile, CompositionMode};
use id_caps::declaration::ProviderIdentity;
use id_caps::platform_declaration::{
    SignedPlatformDeclaration, gemini_platform_declaration, roc_world_platform_declaration,
};
use id_caps::platform_operand::{
    Absence, Fallback, OptionalSpecialization, evaluate_on_platform,
};
use id_caps::world_caps::PROVIDER_REGISTRY;
use proptest::prelude::*;

proptest! {
    #[test]
    fn signed_platform_declarations_verify_and_validate_across_keys_and_epochs(
        key_seed in any::<[u8; 32]>(),
        epoch in 1u64..100_000u64,
        issued_at in 1_000_000u64..2_000_000_000u64,
        use_gemini in any::<bool>(),
    ) {
        let key = SigningKey::from_bytes(&key_seed);
        let identity = ProviderIdentity::from_verifying_key(&key.verifying_key());
        let decl = if use_gemini {
            gemini_platform_declaration(identity, epoch, issued_at)
        } else {
            roc_world_platform_declaration(identity, epoch, issued_at)
        };

        prop_assert!(decl.component_count() > 0);
        prop_assert!(decl.capability_count() > 0);
        prop_assert_eq!(decl.digest().len(), 64);

        let signed = SignedPlatformDeclaration::sign(decl, &key);
        prop_assert!(signed.verify_signature().is_ok());
        prop_assert!(signed.verify_and_validate(None).is_ok());
        prop_assert!(signed.verify_and_validate(Some(epoch)).is_err());
        if epoch > 1 {
            prop_assert!(signed.verify_and_validate(Some(epoch - 1)).is_ok());
        }
    }

    #[test]
    fn platform_operand_missing_component_degrades_or_refuses_by_fallback(
        key_seed in any::<[u8; 32]>(),
        missing_comp in "[a-z]{3,10}_absent_comp",
        refuse_on_absent in any::<bool>(),
    ) {
        let key = SigningKey::from_bytes(&key_seed);
        let identity = ProviderIdentity::from_verifying_key(&key.verifying_key());
        let decl = roc_world_platform_declaration(identity, 1, 1_700_000_000);
        prop_assume!(!decl.provides_component(&missing_comp));

        let parent = CapabilityProfile::default();
        let child = CapabilityProfile::default();
        let spec = OptionalSpecialization {
            component: missing_comp.clone(),
            profile: CapabilityProfile::default(),
            fallback: if refuse_on_absent {
                Fallback::Refuse
            } else {
                Fallback::Unspecialized
            },
        };

        let res = evaluate_on_platform(
            CompositionMode::Embed,
            &parent,
            &child,
            &[spec],
            &decl,
            &PROVIDER_REGISTRY,
        );

        if refuse_on_absent {
            prop_assert!(res.is_err());
            if let Err(err) = res {
                prop_assert_eq!(err.missing.len(), 1);
                prop_assert_eq!(&err.missing[0].component, &missing_comp);
                prop_assert_eq!(&err.missing[0].why, &Absence::MissingComponent);
            }
        } else {
            prop_assert!(res.is_ok());
            if let Ok(comp) = res {
                prop_assert!(comp.integrated.is_empty());
                prop_assert_eq!(comp.degraded.len(), 1);
                prop_assert_eq!(&comp.degraded[0].component, &missing_comp);
                prop_assert_eq!(&comp.degraded[0].why, &Absence::MissingComponent);
            }
        }
    }
}
