#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Cross-module property-based tests for `id_caps::cap_class` and
//! `id_caps::platform_declaration` (Refs #4403, Refs #25105).
//!
//! Verifies capability-class lookup invariants, fail-closed unknown class
//! resolution, Ed25519 platform declaration signing and epoch monotonicity,
//! expiry boundaries, and refusal codes across randomized inputs.

use ed25519_dalek::SigningKey;
use id_caps::cap_class::{
    CAP_CLASS_TABLE_VERSION, CAP_CLASSES, CLASS_NONE, CLASS_UNKNOWN, UNKNOWN_CAP_CLASS, cap_class,
    is_known_cap_class, resolve_cap_class,
};
use id_caps::declaration::ProviderIdentity;
use id_caps::platform_declaration::{
    PLATFORM_FORMAT_VERSION, PlatformRefusal, RESERVED_EXTENSIONS, SignedPlatformDeclaration,
    gemini_platform_declaration, roc_world_platform_declaration, validate_platform_declaration,
};
use id_caps::world_caps::PROVIDER_REGISTRY;
use proptest::prelude::*;

fn arb_seed() -> impl Strategy<Value = [u8; 32]> {
    prop::array::uniform32(any::<u8>())
}

fn arb_unknown_class_id() -> impl Strategy<Value = String> {
    "[a-z]{3,8}\\.[a-z]{3,8}\\.unregistered"
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(128))]

    /// Every capability offered by the built-in `gemini` and `roc-world`
    /// platform declarations resolves through `PROVIDER_REGISTRY` to a known,
    /// non-unknown `CapClass` in the v3 capability-class table.
    #[test]
    fn built_in_platform_capabilities_resolve_to_known_cap_classes(
        seed in arb_seed(),
        epoch in 1u64..=10_000,
        issued_at in 1_000_000u64..=2_000_000_000,
    ) {
        prop_assert_eq!(CAP_CLASS_TABLE_VERSION, 3);
        let key = SigningKey::from_bytes(&seed);
        let identity = ProviderIdentity::from_verifying_key(&key.verifying_key());

        let decls = [
            gemini_platform_declaration(identity.clone(), epoch, issued_at),
            roc_world_platform_declaration(identity, epoch, issued_at),
        ];

        for decl in &decls {
            prop_assert!(decl.component_count() > 0);
            prop_assert!(decl.capability_count() > 0);
            for cap in &decl.offered_capabilities {
                prop_assert!(decl.offers_capability(cap));
                let cls = PROVIDER_REGISTRY.class_for_name(cap);
                prop_assert!(is_known_cap_class(cls.id));
                prop_assert!(!cls.is_unknown());
                prop_assert_eq!(resolve_cap_class(cls.id).id, cls.id);
                if let Some(looked_up) = cap_class(cls.id) {
                    prop_assert_eq!(looked_up.id, cls.id);
                } else {
                    prop_assert!(false, "known class id must resolve via cap_class");
                }
            }
        }
    }

    /// Any unregistered capability class identifier fails closed to
    /// `UNKNOWN_CAP_CLASS` (which is always disclosing and non-reserved).
    #[test]
    fn unknown_cap_class_id_fails_closed(unknown_id in arb_unknown_class_id()) {
        prop_assume!(!CAP_CLASSES.iter().any(|c| c.id == unknown_id));
        prop_assert!(cap_class(&unknown_id).is_none());
        prop_assert!(!is_known_cap_class(&unknown_id));

        let resolved = resolve_cap_class(&unknown_id);
        prop_assert_eq!(resolved.id, UNKNOWN_CAP_CLASS.id);
        prop_assert_eq!(resolved.id, CLASS_UNKNOWN);
        prop_assert!(resolved.is_unknown());
        prop_assert!(resolved.disclosing());
        prop_assert!(!resolved.is_none());
        prop_assert!(!resolved.is_reserved());

        let none_cls = resolve_cap_class(CLASS_NONE);
        prop_assert!(none_cls.is_none());
        prop_assert!(!none_cls.disclosing());
    }

    /// Signing a built-in platform declaration produces a deterministic
    /// 64-character hex digest and passes `verify_and_validate(prev_epoch)`
    /// if and only if `prev_epoch` is `None` or strictly less than `epoch`.
    #[test]
    fn signed_platform_declaration_roundtrip_and_epoch_monotonicity(
        seed in arb_seed(),
        use_roc in any::<bool>(),
        epoch in 1u64..=100_000,
        issued_at in 1_000u64..=2_000_000_000,
        prev_epoch in prop::option::of(0u64..=100_000),
    ) {
        let key = SigningKey::from_bytes(&seed);
        let identity = ProviderIdentity::from_verifying_key(&key.verifying_key());
        let decl = if use_roc {
            roc_world_platform_declaration(identity, epoch, issued_at)
        } else {
            gemini_platform_declaration(identity, epoch, issued_at)
        };

        let expected_digest = decl.digest();
        prop_assert_eq!(expected_digest.len(), 64);
        prop_assert_eq!(decl.canonical_bytes(), decl.canonical_bytes());

        let signed = SignedPlatformDeclaration::sign(decl, &key);
        prop_assert_eq!(signed.digest(), expected_digest);
        prop_assert_eq!(signed.verify_signature(), Ok(()));

        match prev_epoch {
            Some(prev) if epoch <= prev => {
                let res = signed.verify_and_validate(Some(prev));
                prop_assert_eq!(
                    res,
                    Err(PlatformRefusal::EpochNotForward {
                        previous: prev,
                        offered: epoch,
                    })
                );
            }
            _ => {
                prop_assert_eq!(signed.verify_and_validate(prev_epoch), Ok(()));
            }
        }
    }

    /// Flipping any signature byte fails verification with `BadSignature`,
    /// and `expires_at` must be strictly greater than `issued_at`.
    #[test]
    fn signature_mutation_and_expiry_boundaries_are_enforced(
        seed in arb_seed(),
        byte_idx in 0usize..64,
        xor_mask in 1u8..=255u8,
        issued_at in 100u64..=1_000_000,
        delta in -50i64..=50i64,
        probe_offset in -10i64..=10i64,
    ) {
        let key = SigningKey::from_bytes(&seed);
        let identity = ProviderIdentity::from_verifying_key(&key.verifying_key());
        let mut decl = gemini_platform_declaration(identity, 2, issued_at);

        let mut tampered = SignedPlatformDeclaration::sign(decl.clone(), &key);
        tampered.signature[byte_idx] ^= xor_mask;
        prop_assert_eq!(tampered.verify_signature(), Err(PlatformRefusal::BadSignature));

        let expires_at = issued_at.saturating_add_signed(delta);
        decl.expires_at = Some(expires_at);
        let res = validate_platform_declaration(&decl, Some(1));
        if expires_at <= issued_at {
            prop_assert_eq!(res, Err(PlatformRefusal::ExpiryNotAfterIssue));
        } else {
            prop_assert_eq!(res, Ok(()));
            let probe = expires_at.saturating_add_signed(probe_offset);
            prop_assert_eq!(decl.is_expired_at(probe), probe >= expires_at);
        }
    }

    /// Unsupported format versions, unknown capabilities, and modified
    /// `reserved_extensions` are refused with exact `PlatformRefusal` variants.
    #[test]
    fn platform_declaration_structural_refusals(
        seed in arb_seed(),
        bad_version in 2u32..=100u32,
        unknown_cap in arb_unknown_class_id(),
    ) {
        let key = SigningKey::from_bytes(&seed);
        let identity = ProviderIdentity::from_verifying_key(&key.verifying_key());

        let mut bad_fmt = gemini_platform_declaration(identity.clone(), 1, 1_700_000_000);
        bad_fmt.format_version = bad_version;
        prop_assert_ne!(bad_fmt.format_version, PLATFORM_FORMAT_VERSION);
        prop_assert_eq!(
            validate_platform_declaration(&bad_fmt, None),
            Err(PlatformRefusal::UnsupportedFormat(bad_version))
        );

        let mut bad_cap = gemini_platform_declaration(identity.clone(), 1, 1_700_000_000);
        bad_cap.offered_capabilities.push(unknown_cap.clone());
        prop_assert_eq!(
            validate_platform_declaration(&bad_cap, None),
            Err(PlatformRefusal::UnknownCapability(unknown_cap))
        );

        let mut bad_ext = gemini_platform_declaration(identity, 1, 1_700_000_000);
        prop_assert_eq!(bad_ext.reserved_extensions.len(), RESERVED_EXTENSIONS.len());
        bad_ext.reserved_extensions.pop();
        prop_assert_eq!(
            validate_platform_declaration(&bad_ext, None),
            Err(PlatformRefusal::ReservedExtensionsMismatch)
        );
    }
}
