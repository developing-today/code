#![allow(clippy::unwrap_used, clippy::expect_used)]

use ed25519_dalek::SigningKey;
use id_caps::declaration::{ContractVersion, ProviderIdentity};
use id_caps::platform_declaration::{
    PLATFORM_FORMAT_VERSION, PlatformDeclaration, PlatformRefusal, RESERVED_EXTENSIONS,
    SignedPlatformDeclaration, validate_platform_declaration,
};
use id_caps::world_caps::default_ceiling_names;

fn sample_declaration(key: &SigningKey, epoch: u64) -> PlatformDeclaration {
    let cap = default_ceiling_names()
        .into_iter()
        .next()
        .expect("default ceiling has at least one capability");
    PlatformDeclaration {
        format_version: PLATFORM_FORMAT_VERSION,
        platform: "id-host-test".to_owned(),
        identity: ProviderIdentity::from_verifying_key(&key.verifying_key()),
        epoch,
        version: ContractVersion { major: 1, minor: 0 },
        issued_at: 1_000,
        expires_at: Some(2_000),
        components: vec!["core-ui".to_owned()],
        offered_capabilities: vec![cap],
        reserved_extensions: RESERVED_EXTENSIONS
            .iter()
            .map(|s| (*s).to_owned())
            .collect(),
    }
}

#[test]
fn valid_signed_platform_declaration_verifies_and_validates() {
    let key = SigningKey::from_bytes(&[7u8; 32]);
    let decl = sample_declaration(&key, 1);
    assert_eq!(validate_platform_declaration(&decl, None), Ok(()));
    assert_eq!(validate_platform_declaration(&decl, Some(0)), Ok(()));

    let signed = SignedPlatformDeclaration::sign(decl, &key);
    assert_eq!(signed.verify_signature(), Ok(()));
}

#[test]
fn platform_declaration_refuses_non_advancing_epoch_and_bad_expiry() {
    let key = SigningKey::from_bytes(&[8u8; 32]);
    let mut decl = sample_declaration(&key, 5);
    assert_eq!(
        validate_platform_declaration(&decl, Some(5)),
        Err(PlatformRefusal::EpochNotForward {
            previous: 5,
            offered: 5,
        })
    );
    decl.expires_at = Some(decl.issued_at);
    assert_eq!(
        validate_platform_declaration(&decl, None),
        Err(PlatformRefusal::ExpiryNotAfterIssue)
    );
}

#[test]
fn tampered_signature_is_refused() {
    let key = SigningKey::from_bytes(&[9u8; 32]);
    let decl = sample_declaration(&key, 1);
    let mut signed = SignedPlatformDeclaration::sign(decl, &key);
    signed.signature[0] ^= 0xff;
    assert_eq!(
        signed.verify_signature(),
        Err(PlatformRefusal::BadSignature)
    );
}
