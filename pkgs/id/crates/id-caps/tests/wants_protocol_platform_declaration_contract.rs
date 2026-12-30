//! Contract and property tests pinning `id_caps::platform_declaration` against
//! `WANTS_PROTOCOL.md` (`PLATFORM_FORMAT_VERSION`, `RESERVED_EXTENSIONS`, all 9
//! `PlatformRefusal::code()` strings, canonical encoding domain separation and
//! content-address digest invariants, Ed25519 signing/verification, validation
//! rules, and built-in `gemini` / `roc-world` platform declarations).

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_caps::declaration::ProviderIdentity;
use id_caps::platform_declaration::{
    PLATFORM_FORMAT_VERSION, PlatformDeclaration, PlatformRefusal, RESERVED_EXTENSIONS,
    SignedPlatformDeclaration, gemini_platform_declaration, roc_world_platform_declaration,
    validate_platform_declaration,
};
use id_caps::world_caps::CATALOG;
use proptest::prelude::*;

fn test_key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn test_identity(seed: u8) -> ProviderIdentity {
    ProviderIdentity::from_verifying_key(&test_key(seed).verifying_key())
}

#[test]
fn constants_and_all_nine_platform_refusal_codes_are_stable_and_distinct() {
    assert_eq!(PLATFORM_FORMAT_VERSION, 1);
    assert_eq!(
        RESERVED_EXTENSIONS,
        &[
            "companion-processes",
            "performance-class",
            "specializations",
        ]
    );

    let all_refusals = [
        (PlatformRefusal::BadSignature, "bad_signature"),
        (PlatformRefusal::UnsupportedFormat(2), "unsupported_format"),
        (PlatformRefusal::EmptyField("platform"), "empty_field"),
        (PlatformRefusal::EmptyList("components"), "empty_list"),
        (
            PlatformRefusal::DuplicateEntry("dup".to_owned()),
            "duplicate_entry",
        ),
        (
            PlatformRefusal::UnknownCapability("no.cap".to_owned()),
            "unknown_capability",
        ),
        (
            PlatformRefusal::ReservedExtensionsMismatch,
            "reserved_extensions_mismatch",
        ),
        (
            PlatformRefusal::EpochNotForward {
                previous: 2,
                offered: 2,
            },
            "epoch_not_forward",
        ),
        (
            PlatformRefusal::ExpiryNotAfterIssue,
            "expiry_not_after_issue",
        ),
    ];

    let mut seen = BTreeSet::new();
    for (refusal, expected) in all_refusals {
        assert_eq!(refusal.code(), expected);
        assert!(seen.insert(expected));
    }
    assert_eq!(seen.len(), 9);
}

#[test]
fn builtin_gemini_and_roc_world_declarations_are_valid_and_in_catalog() {
    let key = test_key(7);
    let identity = ProviderIdentity::from_verifying_key(&key.verifying_key());

    let gemini = gemini_platform_declaration(identity, 1, 1_700_000_000);
    let roc_world = roc_world_platform_declaration(identity, 1, 1_700_000_000);

    assert_eq!(gemini.platform, "gemini");
    assert_eq!(roc_world.platform, "roc-world");
    assert_ne!(gemini.digest(), roc_world.digest());

    for cap in &gemini.offered_capabilities {
        assert!(CATALOG.contains(&cap.as_str()));
    }
    for cap in &roc_world.offered_capabilities {
        assert!(CATALOG.contains(&cap.as_str()));
    }

    let signed_gemini = SignedPlatformDeclaration::sign(gemini, &key);
    let signed_roc = SignedPlatformDeclaration::sign(roc_world, &key);
    assert_eq!(signed_gemini.verify_and_validate(None), Ok(()));
    assert_eq!(signed_gemini.verify_and_validate(Some(0)), Ok(()));
    assert_eq!(signed_roc.verify_and_validate(None), Ok(()));
    assert_eq!(signed_roc.verify_and_validate(Some(0)), Ok(()));
}

#[test]
fn validation_rejects_every_malformed_field_condition() {
    let base = gemini_platform_declaration(test_identity(11), 5, 1_700_000_000);

    // Unsupported format
    let mut bad_fmt = base.clone();
    bad_fmt.format_version = PLATFORM_FORMAT_VERSION + 1;
    assert_eq!(
        validate_platform_declaration(&bad_fmt, None),
        Err(PlatformRefusal::UnsupportedFormat(
            PLATFORM_FORMAT_VERSION + 1
        ))
    );

    // Whitespace-only platform name
    let mut blank_platform = base.clone();
    blank_platform.platform = "   ".to_owned();
    assert_eq!(
        validate_platform_declaration(&blank_platform, None),
        Err(PlatformRefusal::EmptyField("platform"))
    );

    // Epoch not forward (equal and lower)
    assert_eq!(
        validate_platform_declaration(&base, Some(5)),
        Err(PlatformRefusal::EpochNotForward {
            previous: 5,
            offered: 5,
        })
    );
    assert_eq!(
        validate_platform_declaration(&base, Some(9)),
        Err(PlatformRefusal::EpochNotForward {
            previous: 9,
            offered: 5,
        })
    );

    // Expiry not strictly after issue
    let mut bad_expiry_eq = base.clone();
    bad_expiry_eq.expires_at = Some(base.issued_at);
    assert_eq!(
        validate_platform_declaration(&bad_expiry_eq, None),
        Err(PlatformRefusal::ExpiryNotAfterIssue)
    );
    let mut bad_expiry_lt = base.clone();
    bad_expiry_lt.expires_at = Some(base.issued_at.saturating_sub(1));
    assert_eq!(
        validate_platform_declaration(&bad_expiry_lt, None),
        Err(PlatformRefusal::ExpiryNotAfterIssue)
    );

    // Empty and whitespace components / offered_capabilities
    let mut empty_comp = base.clone();
    empty_comp.components.clear();
    assert_eq!(
        validate_platform_declaration(&empty_comp, None),
        Err(PlatformRefusal::EmptyList("components"))
    );
    let mut blank_comp = base.clone();
    blank_comp.components.push("\t".to_owned());
    assert_eq!(
        validate_platform_declaration(&blank_comp, None),
        Err(PlatformRefusal::EmptyField("components"))
    );
    let mut dup_cap = base.clone();
    dup_cap.offered_capabilities.push("layout.self".to_owned());
    assert_eq!(
        validate_platform_declaration(&dup_cap, None),
        Err(PlatformRefusal::DuplicateEntry("layout.self".to_owned()))
    );

    // Unknown capability
    let mut unknown_cap = base.clone();
    unknown_cap
        .offered_capabilities
        .push("nonexistent.cap".to_owned());
    assert_eq!(
        validate_platform_declaration(&unknown_cap, None),
        Err(PlatformRefusal::UnknownCapability(
            "nonexistent.cap".to_owned()
        ))
    );

    // Reserved extensions mismatch: missing, extra, and duplicate
    let mut missing_ext = base.clone();
    missing_ext.reserved_extensions.pop();
    assert_eq!(
        validate_platform_declaration(&missing_ext, None),
        Err(PlatformRefusal::ReservedExtensionsMismatch)
    );
    let mut extra_ext = base.clone();
    extra_ext
        .reserved_extensions
        .push("unknown-extension".to_owned());
    assert_eq!(
        validate_platform_declaration(&extra_ext, None),
        Err(PlatformRefusal::ReservedExtensionsMismatch)
    );
    let mut dup_ext = base;
    dup_ext
        .reserved_extensions
        .push("specializations".to_owned());
    assert_eq!(
        validate_platform_declaration(&dup_ext, None),
        Err(PlatformRefusal::ReservedExtensionsMismatch)
    );
}

#[test]
fn canonical_bytes_starts_with_platform_manifest_domain_and_verify_checks_sig_first() {
    let key = test_key(21);
    let wrong_key = test_key(22);
    let mut decl = gemini_platform_declaration(
        ProviderIdentity::from_verifying_key(&key.verifying_key()),
        1,
        1_700_000_000,
    );
    let domain = b"id.platform-manifest.v1";
    let bytes = decl.canonical_bytes();
    assert!(bytes.len() > 4 + domain.len());
    assert_eq!(&bytes[4..4 + domain.len()], domain);

    // Even when declaration has an invalid format_version, verify_and_validate
    // checks the signature first and returns BadSignature for a wrong key.
    decl.format_version = 999;
    let wrongly_signed = SignedPlatformDeclaration::sign(decl, &wrong_key);
    assert_eq!(
        wrongly_signed.verify_and_validate(None),
        Err(PlatformRefusal::BadSignature)
    );
}

#[test]
fn permuted_reserved_extensions_validate_but_change_digest() {
    // Pins current behavior documented in EXPOSITION.md Finding 1:
    // validate_platform_declaration accepts any permutation of RESERVED_EXTENSIONS,
    // while canonical_bytes preserves Vec order.
    let a = gemini_platform_declaration(test_identity(31), 1, 1_700_000_000);
    let mut b: PlatformDeclaration = a.clone();
    b.reserved_extensions.reverse();

    assert_eq!(validate_platform_declaration(&a, None), Ok(()));
    assert_eq!(validate_platform_declaration(&b, None), Ok(()));
    assert_ne!(a.digest(), b.digest());
}

proptest! {
    #[test]
    fn prop_canonical_bytes_and_digest_are_deterministic_and_epoch_sensitive(
        seed in any::<u8>(),
        epoch in 1u64..10_000,
        delta in 1u64..100,
        issued_at in 1u64..1_000_000,
    ) {
        let id = test_identity(seed);
        let d1 = roc_world_platform_declaration(id, epoch, issued_at);
        let d1_copy = roc_world_platform_declaration(id, epoch, issued_at);
        let d2 = roc_world_platform_declaration(id, epoch.saturating_add(delta), issued_at);

        prop_assert_eq!(d1.canonical_bytes(), d1_copy.canonical_bytes());
        prop_assert_eq!(d1.digest(), d1_copy.digest());
        prop_assert_eq!(d1.digest().len(), 64);
        prop_assert_ne!(d1.canonical_bytes(), d2.canonical_bytes());
        prop_assert_ne!(d1.digest(), d2.digest());
    }

    #[test]
    fn prop_signed_platform_declaration_roundtrip_and_single_bit_tamper_fails(
        seed in any::<u8>(),
        byte_idx in 0usize..64,
        bit_mask in 1u8..=255,
    ) {
        let key = test_key(seed);
        let id = ProviderIdentity::from_verifying_key(&key.verifying_key());
        let decl = gemini_platform_declaration(id, 1, 1_700_000_000);
        let signed = SignedPlatformDeclaration::sign(decl, &key);
        prop_assert_eq!(signed.verify_and_validate(None), Ok(()));

        let mut tampered = signed;
        tampered.signature[byte_idx] ^= bit_mask;
        prop_assert_eq!(
            tampered.verify_signature(),
            Err(PlatformRefusal::BadSignature)
        );
    }

    #[test]
    fn prop_epoch_forward_only_and_expiry_strictly_after_issue(
        seed in any::<u8>(),
        prev in 0u64..100,
        offered in 0u64..100,
        issued_at in 10u64..1000,
        expires_at in 0u64..2000,
    ) {
        let mut decl = gemini_platform_declaration(test_identity(seed), offered, issued_at);
        decl.expires_at = Some(expires_at);
        let res = validate_platform_declaration(&decl, Some(prev));
        if offered <= prev {
            prop_assert_eq!(
                res,
                Err(PlatformRefusal::EpochNotForward {
                    previous: prev,
                    offered,
                })
            );
        } else if expires_at <= issued_at {
            prop_assert_eq!(res, Err(PlatformRefusal::ExpiryNotAfterIssue));
        } else {
            prop_assert_eq!(res, Ok(()));
        }
    }
}
