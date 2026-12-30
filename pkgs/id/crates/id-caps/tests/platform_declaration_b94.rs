#![allow(clippy::unwrap_used, clippy::expect_used)]

use ed25519_dalek::SigningKey;
use id_caps::declaration::ProviderIdentity;
use id_caps::platform_declaration::{
    PlatformRefusal, SignedPlatformDeclaration, gemini_platform_declaration,
    roc_world_platform_declaration, validate_platform_declaration,
};

fn test_key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

#[test]
fn signed_gemini_and_roc_world_declarations_verify_and_validate() {
    let key = test_key(21);
    let id = ProviderIdentity::from_verifying_key(&key.verifying_key());

    let gem = gemini_platform_declaration(id, 1, 1_700_000_000);
    let signed_gem = SignedPlatformDeclaration::sign(gem.clone(), &key);
    assert!(signed_gem.verify_and_validate(None).is_ok());
    assert_eq!(gem.digest(), signed_gem.declaration.digest());

    let roc = roc_world_platform_declaration(id, 2, 1_700_000_100);
    let signed_roc = SignedPlatformDeclaration::sign(roc, &key);
    assert!(signed_roc.verify_and_validate(Some(1)).is_ok());
}

#[test]
fn epoch_regression_and_bad_expiry_are_refused() {
    let key = test_key(22);
    let id = ProviderIdentity::from_verifying_key(&key.verifying_key());
    let mut decl = roc_world_platform_declaration(id, 5, 1_700_000_000);
    assert!(matches!(
        validate_platform_declaration(&decl, Some(5)),
        Err(PlatformRefusal::EpochNotForward {
            previous: 5,
            offered: 5
        })
    ));

    decl.expires_at = Some(1_700_000_000);
    assert_eq!(
        validate_platform_declaration(&decl, None),
        Err(PlatformRefusal::ExpiryNotAfterIssue)
    );
}

#[test]
fn tampered_signature_and_reserved_extensions_mismatch_are_refused() {
    let key = test_key(23);
    let id = ProviderIdentity::from_verifying_key(&key.verifying_key());
    let decl = gemini_platform_declaration(id, 1, 1_700_000_000);
    let mut signed = SignedPlatformDeclaration::sign(decl, &key);
    signed.signature[0] ^= 0xff;
    assert_eq!(
        signed.verify_signature(),
        Err(PlatformRefusal::BadSignature)
    );

    let mut bad_ext = gemini_platform_declaration(id, 2, 1_700_000_000);
    bad_ext.reserved_extensions.clear();
    assert_eq!(
        validate_platform_declaration(&bad_ext, None),
        Err(PlatformRefusal::ReservedExtensionsMismatch)
    );
}
