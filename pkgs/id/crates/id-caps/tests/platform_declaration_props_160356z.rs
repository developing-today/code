//! Property-based tests for `id_caps::platform_declaration` signed manifest
//! verification, forward-only epochs, expiry monotonicity, catalogue checks,
//! and reserved-extension enforcement (Refs #20785, #4403).

use ed25519_dalek::SigningKey;
use id_caps::declaration::{ContractVersion, ProviderIdentity};
use id_caps::platform_declaration::{
    PLATFORM_FORMAT_VERSION, PlatformDeclaration, PlatformRefusal, RESERVED_EXTENSIONS,
    SignedPlatformDeclaration, gemini_platform_declaration, roc_world_platform_declaration,
    validate_platform_declaration,
};
use id_caps::world_caps::CATALOG;
use proptest::prelude::*;

fn key_from_seed(seed: u8) -> SigningKey {
    let byte = if seed == 0 { 1 } else { seed };
    SigningKey::from_bytes(&[byte; 32])
}

fn arb_nonempty_label() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{0,15}"
}

fn arb_catalog_subset() -> impl Strategy<Value = Vec<String>> {
    prop::collection::btree_set(0usize..CATALOG.len(), 1..=6).prop_map(|indices| {
        indices
            .into_iter()
            .map(|idx| CATALOG[idx].to_owned())
            .collect()
    })
}

fn make_valid_declaration(
    platform: String,
    key: &SigningKey,
    epoch: u64,
    major: u32,
    minor: u32,
    issued_at: u64,
    expires_at: Option<u64>,
    components: Vec<String>,
    offered_capabilities: Vec<String>,
) -> PlatformDeclaration {
    PlatformDeclaration {
        format_version: PLATFORM_FORMAT_VERSION,
        platform,
        identity: ProviderIdentity::from_verifying_key(&key.verifying_key()),
        epoch,
        version: ContractVersion { major, minor },
        issued_at,
        expires_at,
        components,
        offered_capabilities,
        reserved_extensions: RESERVED_EXTENSIONS
            .iter()
            .map(|s| (*s).to_owned())
            .collect(),
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn platform_declaration_sign_verify_and_digest_determinism(
        platform in arb_nonempty_label(),
        seed in 1u8..250u8,
        epoch in 1u64..10_000u64,
        major in 0u32..10u32,
        minor in 0u32..100u32,
        issued_at in 1u64..10_000_000u64,
        ttl in prop::option::of(1u64..1_000_000u64),
        caps in arb_catalog_subset(),
        flip_idx in 0usize..64usize,
    ) {
        let key = key_from_seed(seed);
        let other_key = key_from_seed(seed.wrapping_add(1).max(1));
        let expires_at = ttl.map(|d| issued_at.saturating_add(d));
        let decl = make_valid_declaration(
            platform,
            &key,
            epoch,
            major,
            minor,
            issued_at,
            expires_at,
            vec!["gateway".to_owned(), "runtime".to_owned()],
            caps,
        );

        // Digest is deterministic 64-char lowercase hex SHA-256.
        let d1 = decl.digest();
        let d2 = decl.digest();
        prop_assert_eq!(&d1, &d2);
        prop_assert_eq!(d1.len(), 64);
        prop_assert!(d1.bytes().all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase()));

        let signed = SignedPlatformDeclaration::sign(decl.clone(), &key);
        prop_assert!(signed.verify_and_validate(None).is_ok());

        // Single-byte signature tamper fails closed with BadSignature.
        let mut tampered_sig = signed.clone();
        tampered_sig.signature[flip_idx] ^= 0x01;
        prop_assert_eq!(tampered_sig.verify_signature(), Err(PlatformRefusal::BadSignature));

        // Field mutation after signing invalidates signature.
        let mut tampered_field = signed.clone();
        tampered_field.declaration.epoch = tampered_field.declaration.epoch.wrapping_add(1);
        prop_assert_eq!(tampered_field.verify_signature(), Err(PlatformRefusal::BadSignature));

        // Signing with a different key than declared identity fails closed.
        if key.verifying_key() != other_key.verifying_key() {
            let wrong_signed = SignedPlatformDeclaration::sign(decl, &other_key);
            prop_assert_eq!(wrong_signed.verify_signature(), Err(PlatformRefusal::BadSignature));
        }
    }

    #[test]
    fn platform_declaration_epoch_and_expiry_monotonicity(
        platform in arb_nonempty_label(),
        prev_epoch in 0u64..10_000u64,
        offered_epoch in 0u64..10_000u64,
        issued_at in 1u64..10_000u64,
        expires_at in 0u64..20_000u64,
        caps in arb_catalog_subset(),
    ) {
        let key = key_from_seed(42);
        let decl = make_valid_declaration(
            platform,
            &key,
            offered_epoch,
            1,
            0,
            issued_at,
            Some(expires_at),
            vec!["server".to_owned()],
            caps,
        );

        let res = validate_platform_declaration(&decl, Some(prev_epoch));
        if offered_epoch <= prev_epoch {
            prop_assert_eq!(
                res,
                Err(PlatformRefusal::EpochNotForward {
                    previous: prev_epoch,
                    offered: offered_epoch,
                })
            );
        } else if expires_at <= issued_at {
            prop_assert_eq!(res, Err(PlatformRefusal::ExpiryNotAfterIssue));
        } else {
            prop_assert_eq!(res, Ok(()));
        }
    }

    #[test]
    fn platform_declaration_catalog_uniqueness_and_reserved_extensions(
        platform in arb_nonempty_label(),
        bad_version in 2u32..100u32,
        unknown_cap in "unknown\\.[a-z]{3,10}",
        caps in arb_catalog_subset(),
    ) {
        let key = key_from_seed(77);
        let base = make_valid_declaration(
            platform,
            &key,
            5,
            1,
            0,
            1_000,
            None,
            vec!["comp-a".to_owned(), "comp-b".to_owned()],
            caps,
        );

        // Unsupported format version.
        let mut wrong_ver = base.clone();
        wrong_ver.format_version = bad_version;
        prop_assert_eq!(
            validate_platform_declaration(&wrong_ver, None),
            Err(PlatformRefusal::UnsupportedFormat(bad_version))
        );

        // Whitespace-only platform name.
        let mut blank_platform = base.clone();
        blank_platform.platform = "   ".to_owned();
        prop_assert_eq!(
            validate_platform_declaration(&blank_platform, None),
            Err(PlatformRefusal::EmptyField("platform"))
        );

        // Duplicate component.
        let mut dup_comp = base.clone();
        dup_comp.components.push("comp-a".to_owned());
        prop_assert_eq!(
            validate_platform_declaration(&dup_comp, None),
            Err(PlatformRefusal::DuplicateEntry("comp-a".to_owned()))
        );

        // Unknown capability outside world_caps::CATALOG.
        if !CATALOG.contains(&unknown_cap.as_str()) {
            let mut bad_cap = base.clone();
            bad_cap.offered_capabilities.push(unknown_cap.clone());
            prop_assert_eq!(
                validate_platform_declaration(&bad_cap, None),
                Err(PlatformRefusal::UnknownCapability(unknown_cap))
            );
        }

        // Missing reserved extension is rejected.
        let mut missing_ext = base.clone();
        missing_ext.reserved_extensions.pop();
        prop_assert_eq!(
            validate_platform_declaration(&missing_ext, None),
            Err(PlatformRefusal::ReservedExtensionsMismatch)
        );

        // Reversed permutation of the exact 3 reserved extensions is accepted by validation.
        let mut reversed_ext = base;
        reversed_ext.reserved_extensions.reverse();
        prop_assert_eq!(validate_platform_declaration(&reversed_ext, None), Ok(()));
    }

    #[test]
    fn builtin_platform_declarations_validate_and_verify(
        seed in 1u8..250u8,
        epoch in 1u64..10_000u64,
        issued_at in 1u64..10_000_000u64,
    ) {
        let key = key_from_seed(seed);
        let identity = ProviderIdentity::from_verifying_key(&key.verifying_key());

        let gemini = SignedPlatformDeclaration::sign(
            gemini_platform_declaration(identity.clone(), epoch, issued_at),
            &key,
        );
        prop_assert!(gemini.verify_and_validate(Some(epoch - 1)).is_ok());

        let roc = SignedPlatformDeclaration::sign(
            roc_world_platform_declaration(identity, epoch, issued_at),
            &key,
        );
        prop_assert!(roc.verify_and_validate(Some(epoch - 1)).is_ok());
    }
}
