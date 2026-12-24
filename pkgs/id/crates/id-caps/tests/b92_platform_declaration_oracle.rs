#![allow(clippy::unwrap_used, clippy::expect_used)]

use ed25519_dalek::SigningKey;
use id_caps::declaration::ProviderIdentity;
use id_caps::platform_declaration::{
    PlatformRefusal, SignedPlatformDeclaration, gemini_platform_declaration,
    roc_world_platform_declaration, validate_platform_declaration,
};

#[test]
fn built_in_platform_declarations_sign_and_validate_cleanly() {
    let key = SigningKey::from_bytes(&[12u8; 32]);
    let id = ProviderIdentity::from_verifying_key(&key.verifying_key());

    let gemini = gemini_platform_declaration(id, 1, 1_000);
    let signed_g = SignedPlatformDeclaration::sign(gemini, &key);
    assert!(signed_g.verify_and_validate(None).is_ok());

    let roc = roc_world_platform_declaration(id, 2, 1_100);
    let signed_r = SignedPlatformDeclaration::sign(roc, &key);
    assert!(signed_r.verify_and_validate(Some(1)).is_ok());
}

#[test]
fn validation_refuses_unknown_capability_and_unsupported_format() {
    let key = SigningKey::from_bytes(&[13u8; 32]);
    let id = ProviderIdentity::from_verifying_key(&key.verifying_key());
    let mut decl = gemini_platform_declaration(id, 1, 1_000);
    decl.offered_capabilities
        .push("bogus.nonexistent.cap".to_owned());
    assert!(matches!(
        validate_platform_declaration(&decl, None).unwrap_err(),
        PlatformRefusal::UnknownCapability(_)
    ));

    let mut bad_ver = gemini_platform_declaration(id, 1, 1_000);
    bad_ver.format_version = 99;
    assert_eq!(
        validate_platform_declaration(&bad_ver, None).unwrap_err(),
        PlatformRefusal::UnsupportedFormat(99)
    );
}

#[test]
fn tampered_signature_is_refused() {
    let key = SigningKey::from_bytes(&[14u8; 32]);
    let id = ProviderIdentity::from_verifying_key(&key.verifying_key());
    let decl = roc_world_platform_declaration(id, 3, 2_000);
    let mut signed = SignedPlatformDeclaration::sign(decl, &key);
    signed.declaration.epoch = 4;
    assert_eq!(
        signed.verify_signature().unwrap_err(),
        PlatformRefusal::BadSignature
    );
}
