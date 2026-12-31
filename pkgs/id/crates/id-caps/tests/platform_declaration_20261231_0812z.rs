#![forbid(unsafe_code)]
//! Integration tests for `id_caps::platform_declaration` (#18876).
//!
//! Covers built-in `gemini` and `roc-world` v1 declarations, Ed25519 signing
//! and tamper rejection, content-addressed digests, expiry boundaries,
//! `PlatformRefusal::code` stability, and all validation refusal paths.

use ed25519_dalek::SigningKey;
use id_caps::declaration::{ContractVersion, ProviderIdentity};
use id_caps::platform_declaration::{
    PLATFORM_FORMAT_VERSION, PlatformDeclaration, PlatformRefusal, RESERVED_EXTENSIONS,
    SignedPlatformDeclaration, gemini_platform_declaration, roc_world_platform_declaration,
    validate_platform_declaration,
};

fn key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn identity(seed: u8) -> ProviderIdentity {
    ProviderIdentity::from_verifying_key(&key(seed).verifying_key())
}

fn valid_declaration(seed: u8, epoch: u64) -> PlatformDeclaration {
    gemini_platform_declaration(identity(seed), epoch, 1_700_000_000)
}

#[test]
fn builtin_gemini_and_roc_world_declarations_sign_verify_and_validate() {
    let gemini_key = key(11);
    let gemini = gemini_platform_declaration(
        ProviderIdentity::from_verifying_key(&gemini_key.verifying_key()),
        1,
        1_700_000_000,
    );
    assert_eq!(gemini.format_version, PLATFORM_FORMAT_VERSION);
    assert_eq!(gemini.platform, "gemini");
    assert_eq!(gemini.component_count(), 2);
    assert_eq!(gemini.capability_count(), 3);
    assert!(gemini.provides_component("gemini-tls-server"));
    assert!(gemini.provides_component("html-gateway"));
    assert!(!gemini.provides_component("unknown-component"));
    assert!(gemini.offers_capability("layout.self"));
    assert!(!gemini.offers_capability("time.now"));
    assert!(!gemini.is_expired_at(u64::MAX));

    let signed_gemini = SignedPlatformDeclaration::sign(gemini.clone(), &gemini_key);
    assert_eq!(signed_gemini.digest(), gemini.digest());
    assert_eq!(signed_gemini.digest().len(), 64);
    assert_eq!(signed_gemini.verify_and_validate(None), Ok(()));
    assert_eq!(signed_gemini.verify_and_validate(Some(0)), Ok(()));

    let roc_key = key(12);
    let roc_world = roc_world_platform_declaration(
        ProviderIdentity::from_verifying_key(&roc_key.verifying_key()),
        2,
        1_700_000_100,
    );
    assert_eq!(roc_world.platform, "roc-world");
    assert!(roc_world.provides_component("roc-cap"));
    assert!(roc_world.offers_capability("time.now"));
    assert!(roc_world.offers_capability("time.tick"));
    assert!(roc_world.offers_capability("players"));

    let signed_roc = SignedPlatformDeclaration::sign(roc_world, &roc_key);
    assert_eq!(signed_roc.verify_and_validate(Some(1)), Ok(()));
}

#[test]
fn platform_refusal_codes_are_stable() {
    assert_eq!(PlatformRefusal::BadSignature.code(), "bad_signature");
    assert_eq!(
        PlatformRefusal::UnsupportedFormat(99).code(),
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
        PlatformRefusal::DuplicateEntry("dup".to_string()).code(),
        "duplicate_entry"
    );
    assert_eq!(
        PlatformRefusal::UnknownCapability("bad.cap".to_string()).code(),
        "unknown_capability"
    );
    assert_eq!(
        PlatformRefusal::ReservedExtensionsMismatch.code(),
        "reserved_extensions_mismatch"
    );
    assert_eq!(
        PlatformRefusal::EpochNotForward {
            previous: 5,
            offered: 5,
        }
        .code(),
        "epoch_not_forward"
    );
    assert_eq!(
        PlatformRefusal::ExpiryNotAfterIssue.code(),
        "expiry_not_after_issue"
    );
}

#[test]
fn signature_verification_rejects_tampering_and_wrong_signer() {
    let signer = key(21);
    let wrong_signer = key(22);
    let decl = valid_declaration(21, 3);

    let wrong_signed = SignedPlatformDeclaration::sign(decl.clone(), &wrong_signer);
    assert_eq!(
        wrong_signed.verify_signature(),
        Err(PlatformRefusal::BadSignature)
    );
    assert_eq!(
        wrong_signed.verify_and_validate(None),
        Err(PlatformRefusal::BadSignature)
    );

    let mut tampered = SignedPlatformDeclaration::sign(decl, &signer);
    let original_digest = tampered.digest();
    tampered.declaration.epoch = 4;
    assert_ne!(tampered.digest(), original_digest);
    assert_eq!(
        tampered.verify_signature(),
        Err(PlatformRefusal::BadSignature)
    );
}

#[test]
fn expiry_is_inclusive_and_requires_strictly_later_timestamp() {
    let mut decl = valid_declaration(31, 1);
    decl.expires_at = Some(decl.issued_at);
    assert_eq!(
        validate_platform_declaration(&decl, None),
        Err(PlatformRefusal::ExpiryNotAfterIssue)
    );

    decl.expires_at = Some(decl.issued_at - 1);
    assert_eq!(
        validate_platform_declaration(&decl, None),
        Err(PlatformRefusal::ExpiryNotAfterIssue)
    );

    let expiry = decl.issued_at + 3_600;
    decl.expires_at = Some(expiry);
    assert_eq!(validate_platform_declaration(&decl, None), Ok(()));
    assert!(!decl.is_expired_at(expiry - 1));
    assert!(decl.is_expired_at(expiry));
    assert!(decl.is_expired_at(expiry + 1));
}

#[test]
fn validation_enforces_format_fields_uniqueness_catalog_extensions_and_epoch() {
    let mut bad_format = valid_declaration(41, 1);
    bad_format.format_version = PLATFORM_FORMAT_VERSION + 1;
    assert_eq!(
        validate_platform_declaration(&bad_format, None),
        Err(PlatformRefusal::UnsupportedFormat(
            PLATFORM_FORMAT_VERSION + 1
        ))
    );

    let mut empty_name = valid_declaration(41, 1);
    empty_name.platform = "   ".to_string();
    assert_eq!(
        validate_platform_declaration(&empty_name, None),
        Err(PlatformRefusal::EmptyField("platform"))
    );

    let epoch_decl = valid_declaration(41, 5);
    assert_eq!(
        validate_platform_declaration(&epoch_decl, Some(5)),
        Err(PlatformRefusal::EpochNotForward {
            previous: 5,
            offered: 5,
        })
    );
    assert_eq!(
        validate_platform_declaration(&epoch_decl, Some(6)),
        Err(PlatformRefusal::EpochNotForward {
            previous: 6,
            offered: 5,
        })
    );

    let mut empty_components = valid_declaration(41, 1);
    empty_components.components.clear();
    assert_eq!(
        validate_platform_declaration(&empty_components, None),
        Err(PlatformRefusal::EmptyList("components"))
    );

    let mut dup_component = valid_declaration(41, 1);
    dup_component.components.push("html-gateway".to_string());
    assert_eq!(
        validate_platform_declaration(&dup_component, None),
        Err(PlatformRefusal::DuplicateEntry("html-gateway".to_string()))
    );

    let mut unknown_cap = valid_declaration(41, 1);
    unknown_cap
        .offered_capabilities
        .push("nonexistent.cap".to_string());
    assert_eq!(
        validate_platform_declaration(&unknown_cap, None),
        Err(PlatformRefusal::UnknownCapability(
            "nonexistent.cap".to_string()
        ))
    );

    let mut bad_reserved = PlatformDeclaration {
        format_version: PLATFORM_FORMAT_VERSION,
        platform: "custom".to_string(),
        identity: identity(41),
        epoch: 1,
        version: ContractVersion { major: 1, minor: 0 },
        issued_at: 1_700_000_000,
        expires_at: None,
        components: vec!["core".to_string()],
        offered_capabilities: vec!["time.now".to_string()],
        reserved_extensions: vec![RESERVED_EXTENSIONS[0].to_string()],
    };
    assert_eq!(
        validate_platform_declaration(&bad_reserved, None),
        Err(PlatformRefusal::ReservedExtensionsMismatch)
    );

    bad_reserved.reserved_extensions = RESERVED_EXTENSIONS
        .iter()
        .map(|ext| (*ext).to_string())
        .collect();
    bad_reserved
        .reserved_extensions
        .push(RESERVED_EXTENSIONS[0].to_string());
    assert_eq!(
        validate_platform_declaration(&bad_reserved, None),
        Err(PlatformRefusal::ReservedExtensionsMismatch)
    );
}
