#![allow(clippy::unwrap_used, clippy::expect_used)]

use ed25519_dalek::SigningKey;
use id_caps::declaration::ProviderIdentity;
use id_caps::platform_declaration::{
    PLATFORM_FORMAT_VERSION, PlatformRefusal, RESERVED_EXTENSIONS, SignedPlatformDeclaration,
    gemini_platform_declaration, roc_world_platform_declaration, validate_platform_declaration,
};

#[test]
fn builtin_platform_declarations_validate_and_sign_cleanly() {
    let key = SigningKey::from_bytes(&[11u8; 32]);
    let identity = ProviderIdentity::from_verifying_key(&key.verifying_key());

    let gemini = gemini_platform_declaration(identity, 1, 1_700_000_000);
    assert_eq!(gemini.format_version, PLATFORM_FORMAT_VERSION);
    assert!(!RESERVED_EXTENSIONS.is_empty());
    assert!(validate_platform_declaration(&gemini, None).is_ok());

    let signed = SignedPlatformDeclaration::sign(gemini.clone(), &key);
    assert!(signed.verify_signature().is_ok());
    assert!(signed.verify_and_validate(None).is_ok());

    let roc_world = roc_world_platform_declaration(identity, 2, 1_700_000_010);
    assert!(validate_platform_declaration(&roc_world, Some(1)).is_ok());
    assert_ne!(gemini.digest(), roc_world.digest());
}

#[test]
fn platform_declaration_refuses_non_forward_epoch_and_bad_format() {
    let key = SigningKey::from_bytes(&[13u8; 32]);
    let identity = ProviderIdentity::from_verifying_key(&key.verifying_key());

    let decl = gemini_platform_declaration(identity, 3, 1_700_000_000);
    let err = validate_platform_declaration(&decl, Some(3)).unwrap_err();
    assert_eq!(
        err,
        PlatformRefusal::EpochNotForward {
            previous: 3,
            offered: 3
        }
    );
    assert!(!err.code().is_empty());

    let mut bad_fmt = decl;
    bad_fmt.format_version = PLATFORM_FORMAT_VERSION + 1;
    assert_eq!(
        validate_platform_declaration(&bad_fmt, None),
        Err(PlatformRefusal::UnsupportedFormat(
            PLATFORM_FORMAT_VERSION + 1
        ))
    );
}
