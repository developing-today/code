//! Integration contract tests for `id_caps::platform_declaration` (#18876).
//!
//! Exercises signed platform declaration verification, canonical digest stability,
//! forward-only epoch enforcement, expiry boundary semantics, reserved-extension
//! checks, and stable machine-readable refusal codes across the `roc-world` and
//! `gemini` platform declarations.

use ed25519_dalek::SigningKey;
use id_caps::declaration::ProviderIdentity;
use id_caps::platform_declaration::{
    PLATFORM_FORMAT_VERSION, PlatformDeclaration, PlatformRefusal, RESERVED_EXTENSIONS,
    SignedPlatformDeclaration, gemini_platform_declaration, roc_world_platform_declaration,
    validate_platform_declaration,
};

fn signing_key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn identity_for(key: &SigningKey) -> ProviderIdentity {
    ProviderIdentity::from_verifying_key(&key.verifying_key())
}

fn valid_roc_world(key: &SigningKey, epoch: u64, issued_at: u64) -> PlatformDeclaration {
    roc_world_platform_declaration(identity_for(key), epoch, issued_at)
}

#[test]
fn signed_roc_world_and_gemini_declarations_verify_and_have_distinct_digests() {
    let key = signing_key(11);
    let roc = valid_roc_world(&key, 1, 1_700_000_000);
    let gem = gemini_platform_declaration(identity_for(&key), 1, 1_700_000_000);

    assert_eq!(roc.format_version, PLATFORM_FORMAT_VERSION);
    assert_eq!(roc.component_count(), 9);
    assert_eq!(roc.capability_count(), 11);
    assert!(roc.provides_component("roc-cap"));
    assert!(roc.offers_capability("time.tick"));
    assert!(!roc.offers_capability("layout.self"));

    assert_eq!(gem.component_count(), 2);
    assert_eq!(gem.capability_count(), 3);
    assert!(gem.provides_component("gemini-tls-server"));
    assert!(gem.offers_capability("layout.self"));

    let signed_roc = SignedPlatformDeclaration::sign(roc.clone(), &key);
    let signed_gem = SignedPlatformDeclaration::sign(gem.clone(), &key);

    assert_eq!(signed_roc.verify_and_validate(None), Ok(()));
    assert_eq!(signed_gem.verify_and_validate(None), Ok(()));
    assert_eq!(signed_roc.digest(), roc.digest());
    assert_eq!(signed_roc.digest().len(), 64);
    assert_ne!(signed_roc.digest(), signed_gem.digest());
}

#[test]
fn tampering_any_signed_field_or_using_wrong_key_fails_signature_verification() {
    let key = signing_key(22);
    let other_key = signing_key(33);
    let decl = valid_roc_world(&key, 2, 1_700_000_000);

    let mut tampered = SignedPlatformDeclaration::sign(decl.clone(), &key);
    tampered.declaration.epoch = 3;
    assert_eq!(
        tampered.verify_signature(),
        Err(PlatformRefusal::BadSignature)
    );
    assert_eq!(
        tampered.verify_and_validate(Some(1)),
        Err(PlatformRefusal::BadSignature)
    );

    let wrong_signer = SignedPlatformDeclaration::sign(decl, &other_key);
    assert_eq!(
        wrong_signer.verify_signature(),
        Err(PlatformRefusal::BadSignature)
    );
}

#[test]
fn forward_only_epoch_and_inclusive_expiry_boundaries_are_enforced() {
    let key = signing_key(44);
    let mut decl = valid_roc_world(&key, 5, 1_700_000_000);
    decl.expires_at = Some(1_700_003_600);

    assert_eq!(validate_platform_declaration(&decl, None), Ok(()));
    assert_eq!(validate_platform_declaration(&decl, Some(4)), Ok(()));
    assert_eq!(
        validate_platform_declaration(&decl, Some(5)),
        Err(PlatformRefusal::EpochNotForward {
            previous: 5,
            offered: 5,
        })
    );
    assert_eq!(
        validate_platform_declaration(&decl, Some(9)),
        Err(PlatformRefusal::EpochNotForward {
            previous: 9,
            offered: 5,
        })
    );

    assert!(!decl.is_expired_at(1_700_003_599));
    assert!(decl.is_expired_at(1_700_003_600));
    assert!(decl.is_expired_at(1_700_003_601));

    decl.expires_at = Some(1_700_000_000);
    assert_eq!(
        validate_platform_declaration(&decl, None),
        Err(PlatformRefusal::ExpiryNotAfterIssue)
    );
}

#[test]
fn format_version_capabilities_lists_and_reserved_extensions_fail_closed() {
    let key = signing_key(55);

    let mut bad_format = valid_roc_world(&key, 1, 1_700_000_000);
    bad_format.format_version = PLATFORM_FORMAT_VERSION + 1;
    assert_eq!(
        validate_platform_declaration(&bad_format, None),
        Err(PlatformRefusal::UnsupportedFormat(
            PLATFORM_FORMAT_VERSION + 1
        ))
    );

    let mut empty_name = valid_roc_world(&key, 1, 1_700_000_000);
    empty_name.platform = String::from("   ");
    assert_eq!(
        validate_platform_declaration(&empty_name, None),
        Err(PlatformRefusal::EmptyField("platform"))
    );

    let mut empty_components = valid_roc_world(&key, 1, 1_700_000_000);
    empty_components.components.clear();
    assert_eq!(
        validate_platform_declaration(&empty_components, None),
        Err(PlatformRefusal::EmptyList("components"))
    );

    let mut dup_component = valid_roc_world(&key, 1, 1_700_000_000);
    dup_component.components.push(String::from("screen"));
    assert_eq!(
        validate_platform_declaration(&dup_component, None),
        Err(PlatformRefusal::DuplicateEntry(String::from("screen")))
    );

    let mut unknown_cap = valid_roc_world(&key, 1, 1_700_000_000);
    unknown_cap
        .offered_capabilities
        .push(String::from("nonexistent.cap.0325z"));
    assert_eq!(
        validate_platform_declaration(&unknown_cap, None),
        Err(PlatformRefusal::UnknownCapability(String::from(
            "nonexistent.cap.0325z"
        )))
    );

    let mut bad_reserved = valid_roc_world(&key, 1, 1_700_000_000);
    bad_reserved.reserved_extensions.pop();
    assert_eq!(
        validate_platform_declaration(&bad_reserved, None),
        Err(PlatformRefusal::ReservedExtensionsMismatch)
    );

    let mut dup_reserved = valid_roc_world(&key, 1, 1_700_000_000);
    if let Some(first) = RESERVED_EXTENSIONS.first() {
        dup_reserved.reserved_extensions.push(String::from(*first));
    }
    assert_eq!(
        validate_platform_declaration(&dup_reserved, None),
        Err(PlatformRefusal::ReservedExtensionsMismatch)
    );
}

#[test]
fn platform_refusal_codes_are_stable() {
    let cases = [
        (PlatformRefusal::BadSignature, "bad_signature"),
        (PlatformRefusal::UnsupportedFormat(2), "unsupported_format"),
        (PlatformRefusal::EmptyField("platform"), "empty_field"),
        (PlatformRefusal::EmptyList("components"), "empty_list"),
        (
            PlatformRefusal::DuplicateEntry(String::from("screen")),
            "duplicate_entry",
        ),
        (
            PlatformRefusal::UnknownCapability(String::from("x")),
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

    for (refusal, expected) in cases {
        assert_eq!(refusal.code(), expected);
    }
}
