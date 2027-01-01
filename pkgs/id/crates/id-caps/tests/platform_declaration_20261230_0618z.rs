//! Integration regression tests for `id_caps::platform_declaration` (#18876).
//!
//! Verifies signed v1 Roc platform declarations: canonical digest stability,
//! Ed25519 signature verification and tamper detection, forward-only epoch
//! admission, expiry-after-issue bounds, unknown-capability refusal, and
//! required `RESERVED_EXTENSIONS` invariants.

use ed25519_dalek::SigningKey;
use id_caps::declaration::ProviderIdentity;
use id_caps::platform_declaration::{
    PLATFORM_FORMAT_VERSION, PlatformRefusal, RESERVED_EXTENSIONS, SignedPlatformDeclaration,
    gemini_platform_declaration, validate_platform_declaration,
};

fn signing_key(seed_byte: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed_byte; 32])
}

#[test]
fn signed_gemini_declaration_verifies_validates_and_detects_tampering() {
    let key = signing_key(11);
    let identity = ProviderIdentity(key.verifying_key().to_bytes());
    let decl = gemini_platform_declaration(identity, 2, 1_700_000_000);

    assert_eq!(decl.format_version, PLATFORM_FORMAT_VERSION);
    assert_eq!(decl.reserved_extensions.len(), RESERVED_EXTENSIONS.len());
    assert!(decl.offers_capability("layout.self"));
    assert!(decl.provides_component("gemini-tls-server"));

    let signed = SignedPlatformDeclaration::sign(decl.clone(), &key);
    assert_eq!(signed.digest(), decl.digest());
    assert_eq!(signed.digest().len(), 64);
    assert_eq!(signed.verify_signature(), Ok(()));
    assert_eq!(signed.verify_and_validate(Some(1)), Ok(()));

    // Mutating any signed field after signing must break signature verification.
    let mut tampered = signed.clone();
    tampered.declaration.epoch = 3;
    assert_ne!(tampered.digest(), signed.digest());
    assert_eq!(
        tampered.verify_signature(),
        Err(PlatformRefusal::BadSignature)
    );
    assert_eq!(
        tampered.verify_and_validate(Some(1)),
        Err(PlatformRefusal::BadSignature)
    );

    // Signing with a different key than the declared identity fails verification.
    let wrong_key = signing_key(22);
    let forged = SignedPlatformDeclaration::sign(decl, &wrong_key);
    assert_eq!(
        forged.verify_signature(),
        Err(PlatformRefusal::BadSignature)
    );
}

#[test]
fn validation_enforces_format_epoch_expiry_and_catalogue_rules() {
    let key = signing_key(33);
    let identity = ProviderIdentity(key.verifying_key().to_bytes());
    let base = gemini_platform_declaration(identity, 5, 1_000);

    // Forward-only epoch rule: equal or lower epoch is refused.
    assert_eq!(
        validate_platform_declaration(&base, Some(5)),
        Err(PlatformRefusal::EpochNotForward {
            previous: 5,
            offered: 5,
        })
    );
    assert_eq!(
        validate_platform_declaration(&base, Some(6)),
        Err(PlatformRefusal::EpochNotForward {
            previous: 6,
            offered: 5,
        })
    );
    assert_eq!(validate_platform_declaration(&base, Some(4)), Ok(()));

    // Unsupported format version is refused.
    let mut bad_format = base.clone();
    bad_format.format_version = PLATFORM_FORMAT_VERSION + 1;
    assert_eq!(
        validate_platform_declaration(&bad_format, None),
        Err(PlatformRefusal::UnsupportedFormat(
            PLATFORM_FORMAT_VERSION + 1
        ))
    );

    // Empty/whitespace platform name is refused.
    let mut blank_name = base.clone();
    blank_name.platform = String::from("   ");
    assert_eq!(
        validate_platform_declaration(&blank_name, None),
        Err(PlatformRefusal::EmptyField("platform"))
    );

    // Expiry must be strictly after issued_at.
    let mut bad_expiry = base.clone();
    bad_expiry.expires_at = Some(1_000);
    assert_eq!(
        validate_platform_declaration(&bad_expiry, None),
        Err(PlatformRefusal::ExpiryNotAfterIssue)
    );
    bad_expiry.expires_at = Some(1_001);
    assert_eq!(validate_platform_declaration(&bad_expiry, None), Ok(()));
    assert!(!bad_expiry.is_expired_at(1_000));
    assert!(bad_expiry.is_expired_at(1_001));

    // Unknown capability not in world_caps catalog is refused.
    let mut unknown_cap = base.clone();
    unknown_cap
        .offered_capabilities
        .push(String::from("nonexistent.cap"));
    assert_eq!(
        validate_platform_declaration(&unknown_cap, None),
        Err(PlatformRefusal::UnknownCapability(String::from(
            "nonexistent.cap"
        )))
    );

    // Reserved extensions mismatch is refused.
    let mut missing_ext = base;
    missing_ext.reserved_extensions.pop();
    assert_eq!(
        validate_platform_declaration(&missing_ext, None),
        Err(PlatformRefusal::ReservedExtensionsMismatch)
    );
    assert_eq!(
        PlatformRefusal::ReservedExtensionsMismatch.code(),
        "reserved_extensions_mismatch"
    );
}
