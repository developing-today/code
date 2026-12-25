#![allow(clippy::unwrap_used, clippy::expect_used)]

use ed25519_dalek::SigningKey;
use id_caps::declaration::ProviderIdentity;
use id_caps::platform_declaration::{
    PLATFORM_FORMAT_VERSION, PlatformRefusal, SignedPlatformDeclaration,
    gemini_platform_declaration, roc_world_platform_declaration, validate_platform_declaration,
};

fn key(byte: u8) -> SigningKey {
    SigningKey::from_bytes(&[byte; 32])
}

#[test]
fn builtin_platform_declarations_validate_and_verify_when_signed() {
    let sk = key(9);
    let id = ProviderIdentity::from_verifying_key(&sk.verifying_key());

    let gemini = gemini_platform_declaration(id.clone(), 1, 1_000);
    assert_eq!(gemini.format_version, PLATFORM_FORMAT_VERSION);
    assert_eq!(gemini.digest().len(), 64);
    assert!(validate_platform_declaration(&gemini, None).is_ok());

    let signed = SignedPlatformDeclaration::sign(gemini, &sk);
    assert!(signed.verify_signature().is_ok());
    assert!(signed.verify_and_validate(None).is_ok());

    let roc = roc_world_platform_declaration(id, 2, 1_001);
    assert!(validate_platform_declaration(&roc, Some(1)).is_ok());
}

#[test]
fn epoch_regression_and_bad_expiry_are_refused() {
    let sk = key(10);
    let id = ProviderIdentity::from_verifying_key(&sk.verifying_key());
    let mut decl = gemini_platform_declaration(id, 5, 1_000);
    assert_eq!(
        validate_platform_declaration(&decl, Some(5)),
        Err(PlatformRefusal::EpochNotForward {
            previous: 5,
            offered: 5,
        })
    );

    decl.expires_at = Some(1_000);
    assert_eq!(
        validate_platform_declaration(&decl, None),
        Err(PlatformRefusal::ExpiryNotAfterIssue)
    );
}

#[test]
fn tampered_signature_fails_verification() {
    let sk = key(11);
    let id = ProviderIdentity::from_verifying_key(&sk.verifying_key());
    let decl = gemini_platform_declaration(id, 1, 1_000);
    let mut signed = SignedPlatformDeclaration::sign(decl, &sk);
    signed.signature[0] ^= 0xFF;
    assert_eq!(
        signed.verify_signature(),
        Err(PlatformRefusal::BadSignature)
    );
}
