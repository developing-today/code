//! Integration tests for `id_caps::platform_declaration`.
//!
//! Verifies signed v1 `gemini` and `roc-world` platform declarations, canonical
//! digest stability, signature tamper detection, forward-only epochs, expiry
//! boundaries, reserved extension enforcement, and refusal code stability.

use ed25519_dalek::SigningKey;
use id_caps::declaration::{ContractVersion, ProviderIdentity};
use id_caps::platform_declaration::{
    PLATFORM_FORMAT_VERSION, PlatformRefusal, RESERVED_EXTENSIONS, SignedPlatformDeclaration,
    gemini_platform_declaration, roc_world_platform_declaration, validate_platform_declaration,
};

fn signing_key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

#[test]
fn gemini_and_roc_world_declarations_sign_verify_and_have_distinct_digests() {
    let key = signing_key(11);
    let id = ProviderIdentity::from_verifying_key(&key.verifying_key());

    let gemini = gemini_platform_declaration(id.clone(), 1, 1_700_000_000);
    let roc_world = roc_world_platform_declaration(id, 1, 1_700_000_000);

    assert_eq!(gemini.format_version, PLATFORM_FORMAT_VERSION);
    assert_eq!(gemini.version, ContractVersion { major: 1, minor: 0 });
    assert_eq!(gemini.component_count(), 2);
    assert_eq!(gemini.capability_count(), 3);
    assert!(gemini.provides_component("gemini-tls-server"));
    assert!(gemini.offers_capability("layout.self"));
    assert!(!gemini.offers_capability("time.now"));

    assert_eq!(roc_world.component_count(), 9);
    assert_eq!(roc_world.capability_count(), 11);
    assert!(roc_world.provides_component("roc-cap"));
    assert!(roc_world.offers_capability("time.tick"));
    assert!(roc_world.offers_capability("players"));
    assert!(roc_world.offers_capability("world.info"));

    let signed_gemini = SignedPlatformDeclaration::sign(gemini.clone(), &key);
    let signed_roc = SignedPlatformDeclaration::sign(roc_world.clone(), &key);

    assert_eq!(signed_gemini.verify_and_validate(None), Ok(()));
    assert_eq!(signed_roc.verify_and_validate(Some(0)), Ok(()));
    assert_eq!(signed_gemini.digest(), gemini.digest());
    assert_eq!(signed_roc.digest(), roc_world.digest());
    assert_eq!(signed_gemini.digest().len(), 64);
    assert_ne!(signed_gemini.digest(), signed_roc.digest());
    assert_ne!(gemini.canonical_bytes(), roc_world.canonical_bytes());
}

#[test]
fn wrong_signer_or_tampered_fields_fail_signature_verification() {
    let signer_a = signing_key(1);
    let signer_b = signing_key(2);
    let id_a = ProviderIdentity::from_verifying_key(&signer_a.verifying_key());

    let decl = roc_world_platform_declaration(id_a, 2, 1_700_000_000);
    // Signing a declaration claiming identity A with key B must fail verification.
    let wrong_key_signed = SignedPlatformDeclaration::sign(decl.clone(), &signer_b);
    assert_eq!(
        wrong_key_signed.verify_signature(),
        Err(PlatformRefusal::BadSignature)
    );
    assert_eq!(
        wrong_key_signed.verify_and_validate(Some(1)),
        Err(PlatformRefusal::BadSignature)
    );

    // Mutating epoch after signing breaks the signature.
    let mut tampered = SignedPlatformDeclaration::sign(decl, &signer_a);
    tampered.declaration.epoch = 3;
    assert_eq!(
        tampered.verify_signature(),
        Err(PlatformRefusal::BadSignature)
    );
}

#[test]
fn validation_enforces_format_fields_epochs_expiry_and_reserved_extensions() {
    let key = signing_key(3);
    let id = ProviderIdentity::from_verifying_key(&key.verifying_key());
    let base = gemini_platform_declaration(id, 5, 1_700_000_000);

    // Unsupported format version
    let mut bad_fmt = base.clone();
    bad_fmt.format_version = 99;
    assert_eq!(
        validate_platform_declaration(&bad_fmt, None),
        Err(PlatformRefusal::UnsupportedFormat(99))
    );

    // Blank platform name
    let mut blank_name = base.clone();
    blank_name.platform = "   ".to_owned();
    assert_eq!(
        validate_platform_declaration(&blank_name, None),
        Err(PlatformRefusal::EmptyField("platform"))
    );

    // Non-advancing epoch
    assert_eq!(
        validate_platform_declaration(&base, Some(5)),
        Err(PlatformRefusal::EpochNotForward {
            previous: 5,
            offered: 5,
        })
    );
    assert_eq!(validate_platform_declaration(&base, Some(4)), Ok(()));

    // Expiry must be strictly after issued_at
    let mut bad_expiry = base.clone();
    bad_expiry.expires_at = Some(bad_expiry.issued_at);
    assert_eq!(
        validate_platform_declaration(&bad_expiry, None),
        Err(PlatformRefusal::ExpiryNotAfterIssue)
    );
    assert!(bad_expiry.is_expired_at(bad_expiry.issued_at));

    let mut good_expiry = base.clone();
    good_expiry.expires_at = Some(good_expiry.issued_at + 120);
    assert_eq!(validate_platform_declaration(&good_expiry, None), Ok(()));
    assert!(!good_expiry.is_expired_at(good_expiry.issued_at + 119));
    assert!(good_expiry.is_expired_at(good_expiry.issued_at + 120));

    // Reserved extensions must match RESERVED_EXTENSIONS with no duplicates
    let mut dup_ext = base.clone();
    dup_ext
        .reserved_extensions
        .push(RESERVED_EXTENSIONS[0].to_owned());
    assert_eq!(
        validate_platform_declaration(&dup_ext, None),
        Err(PlatformRefusal::ReservedExtensionsMismatch)
    );
}

#[test]
fn refusal_codes_are_stable_wire_identifiers() {
    assert_eq!(PlatformRefusal::BadSignature.code(), "bad_signature");
    assert_eq!(
        PlatformRefusal::UnsupportedFormat(2).code(),
        "unsupported_format"
    );
    assert_eq!(
        PlatformRefusal::EmptyField("platform").code(),
        "empty_field"
    );
    assert_eq!(
        PlatformRefusal::EmptyList("components").code(),
        "empty_list"
    );
    assert_eq!(
        PlatformRefusal::DuplicateEntry("x".to_owned()).code(),
        "duplicate_entry"
    );
    assert_eq!(
        PlatformRefusal::UnknownCapability("x".to_owned()).code(),
        "unknown_capability"
    );
    assert_eq!(
        PlatformRefusal::ReservedExtensionsMismatch.code(),
        "reserved_extensions_mismatch"
    );
    assert_eq!(
        PlatformRefusal::EpochNotForward {
            previous: 2,
            offered: 1,
        }
        .code(),
        "epoch_not_forward"
    );
    assert_eq!(
        PlatformRefusal::ExpiryNotAfterIssue.code(),
        "expiry_not_after_issue"
    );
}
