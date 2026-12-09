#![allow(clippy::unwrap_used, clippy::expect_used)]

use ed25519_dalek::SigningKey;
use id_caps::declaration::{ContractVersion, ProviderIdentity};
use id_caps::platform_declaration::{
    PLATFORM_FORMAT_VERSION, PlatformDeclaration, PlatformRefusal, RESERVED_EXTENSIONS,
    SignedPlatformDeclaration, validate_platform_declaration,
};
use id_caps::world_caps::ProviderRegistry;

fn sample_decl(key: &SigningKey, epoch: u64) -> PlatformDeclaration {
    let first_cap = ProviderRegistry::default()
        .all()
        .next()
        .unwrap()
        .name
        .to_owned();
    PlatformDeclaration {
        format_version: PLATFORM_FORMAT_VERSION,
        platform: "roc-world".to_owned(),
        identity: ProviderIdentity::from_verifying_key(&key.verifying_key()),
        epoch,
        version: ContractVersion { major: 1, minor: 0 },
        issued_at: 1_700_000_000,
        expires_at: Some(1_800_000_000),
        components: vec!["gateway".to_owned()],
        offered_capabilities: vec![first_cap],
        reserved_extensions: RESERVED_EXTENSIONS.iter().map(|s| (*s).to_owned()).collect(),
    }
}

#[test]
fn valid_platform_declaration_passes_and_digest_is_deterministic() {
    let key = SigningKey::from_bytes(&[11u8; 32]);
    let decl = sample_decl(&key, 1);

    assert!(validate_platform_declaration(&decl, None).is_ok());
    assert!(validate_platform_declaration(&decl, Some(0)).is_ok());
    assert_eq!(decl.digest(), decl.digest());
    assert_eq!(decl.digest().len(), 64);

    let signed = SignedPlatformDeclaration::sign(decl, &key);
    assert_eq!(signed.signature.len(), 64);
}

#[test]
fn rejects_non_advancing_epoch_and_bad_format_version() {
    let key = SigningKey::from_bytes(&[12u8; 32]);
    let decl = sample_decl(&key, 3);
    assert_eq!(
        validate_platform_declaration(&decl, Some(3)),
        Err(PlatformRefusal::EpochNotForward {
            previous: 3,
            offered: 3
        })
    );

    let mut bad_fmt = decl;
    bad_fmt.format_version = 99;
    assert_eq!(
        validate_platform_declaration(&bad_fmt, None),
        Err(PlatformRefusal::UnsupportedFormat(99))
    );
}

#[test]
fn rejects_expiry_not_after_issue_and_unknown_capability() {
    let key = SigningKey::from_bytes(&[13u8; 32]);
    let mut bad_exp = sample_decl(&key, 1);
    bad_exp.expires_at = Some(bad_exp.issued_at);
    assert_eq!(
        validate_platform_declaration(&bad_exp, None),
        Err(PlatformRefusal::ExpiryNotAfterIssue)
    );

    let mut bad_cap = sample_decl(&key, 1);
    bad_cap.offered_capabilities = vec!["nonexistent.cap.b88".to_owned()];
    assert!(matches!(
        validate_platform_declaration(&bad_cap, None),
        Err(PlatformRefusal::UnknownCapability(_))
    ));
}
