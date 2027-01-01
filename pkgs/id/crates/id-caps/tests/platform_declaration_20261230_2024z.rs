//! Integration tests for `id_caps::platform_declaration` (Refs #18876).
//!
//! Verifies `PlatformDeclaration` canonical encoding, content-addressed digest
//! determinism, expiry/component/capability queries, all nine `PlatformRefusal`
//! codes, `validate_platform_declaration` checks, and `SignedPlatformDeclaration`
//! Ed25519 signing, verification, and tamper rejection.

use ed25519_dalek::SigningKey;
use id_caps::declaration::{ContractVersion, ProviderIdentity};
use id_caps::platform_declaration::{
    PLATFORM_FORMAT_VERSION, PlatformDeclaration, PlatformRefusal, RESERVED_EXTENSIONS,
    SignedPlatformDeclaration, validate_platform_declaration,
};

fn signing_key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn sample_declaration(key: &SigningKey) -> PlatformDeclaration {
    PlatformDeclaration {
        format_version: PLATFORM_FORMAT_VERSION,
        platform: "roc-desktop".to_string(),
        identity: ProviderIdentity(key.verifying_key().to_bytes()),
        epoch: 1,
        version: ContractVersion { major: 1, minor: 0 },
        issued_at: 1_700_000_000,
        expires_at: Some(1_800_000_000),
        components: vec!["tls-gateway".to_string(), "roc-host".to_string()],
        offered_capabilities: vec!["time.now".to_string(), "random.u64".to_string()],
        reserved_extensions: RESERVED_EXTENSIONS
            .iter()
            .map(|s| (*s).to_string())
            .collect(),
    }
}

#[test]
fn platform_refusal_codes_are_stable() {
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
        PlatformRefusal::DuplicateEntry("x".to_string()).code(),
        "duplicate_entry"
    );
    assert_eq!(
        PlatformRefusal::UnknownCapability("x".to_string()).code(),
        "unknown_capability"
    );
    assert_eq!(
        PlatformRefusal::ReservedExtensionsMismatch.code(),
        "reserved_extensions_mismatch"
    );
    assert_eq!(
        PlatformRefusal::EpochNotForward {
            previous: 2,
            offered: 2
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
fn declaration_helpers_digest_and_expiry_boundaries() {
    let key = signing_key(1);
    let decl = sample_declaration(&key);

    assert_eq!(decl.component_count(), 2);
    assert_eq!(decl.capability_count(), 2);
    assert!(decl.provides_component("roc-host"));
    assert!(!decl.provides_component("missing-component"));
    assert!(decl.offers_capability("time.now"));
    assert!(!decl.offers_capability("http.fetch"));

    // Expiry is inclusive of expires_at; None never expires.
    assert!(!decl.is_expired_at(1_799_999_999));
    assert!(decl.is_expired_at(1_800_000_000));
    assert!(decl.is_expired_at(1_800_000_001));

    let mut never_expires = decl.clone();
    never_expires.expires_at = None;
    assert!(!never_expires.is_expired_at(u64::MAX));

    // Digest is deterministic 64-char lowercase hex and changes when any field changes.
    let d1 = decl.digest();
    let d2 = decl.digest();
    assert_eq!(d1, d2);
    assert_eq!(d1.len(), 64);
    assert_ne!(d1, never_expires.digest());
}

#[test]
fn validate_platform_declaration_enforces_format_epoch_expiry_uniqueness_and_extensions() {
    let key = signing_key(2);
    let valid = sample_declaration(&key);
    assert_eq!(validate_platform_declaration(&valid, None), Ok(()));
    assert_eq!(validate_platform_declaration(&valid, Some(0)), Ok(()));

    // Forward-only epoch rule rejects equal or lower epochs.
    assert_eq!(
        validate_platform_declaration(&valid, Some(1)),
        Err(PlatformRefusal::EpochNotForward {
            previous: 1,
            offered: 1
        })
    );
    assert_eq!(
        validate_platform_declaration(&valid, Some(5)),
        Err(PlatformRefusal::EpochNotForward {
            previous: 5,
            offered: 1
        })
    );

    // Unsupported format version.
    let mut bad_fmt = valid.clone();
    bad_fmt.format_version = PLATFORM_FORMAT_VERSION + 1;
    assert_eq!(
        validate_platform_declaration(&bad_fmt, None),
        Err(PlatformRefusal::UnsupportedFormat(
            PLATFORM_FORMAT_VERSION + 1
        ))
    );

    // Empty platform name.
    let mut empty_name = valid.clone();
    empty_name.platform = "   ".to_string();
    assert_eq!(
        validate_platform_declaration(&empty_name, None),
        Err(PlatformRefusal::EmptyField("platform"))
    );

    // Expiry not strictly after issued_at.
    let mut bad_expiry = valid.clone();
    bad_expiry.expires_at = Some(bad_expiry.issued_at);
    assert_eq!(
        validate_platform_declaration(&bad_expiry, None),
        Err(PlatformRefusal::ExpiryNotAfterIssue)
    );

    // Empty and duplicate lists.
    let mut empty_components = valid.clone();
    empty_components.components.clear();
    assert_eq!(
        validate_platform_declaration(&empty_components, None),
        Err(PlatformRefusal::EmptyList("components"))
    );

    let mut dup_caps = valid.clone();
    dup_caps.offered_capabilities.push("time.now".to_string());
    assert_eq!(
        validate_platform_declaration(&dup_caps, None),
        Err(PlatformRefusal::DuplicateEntry("time.now".to_string()))
    );

    // Unknown capability not in world_caps::CATALOG.
    let mut unknown_cap = valid.clone();
    unknown_cap
        .offered_capabilities
        .push("nonexistent.cap.v9".to_string());
    assert_eq!(
        validate_platform_declaration(&unknown_cap, None),
        Err(PlatformRefusal::UnknownCapability(
            "nonexistent.cap.v9".to_string()
        ))
    );

    // Reserved extensions mismatch (missing one or extra entry).
    let mut bad_ext = valid;
    bad_ext.reserved_extensions.pop();
    assert_eq!(
        validate_platform_declaration(&bad_ext, None),
        Err(PlatformRefusal::ReservedExtensionsMismatch)
    );
}

#[test]
fn signed_platform_declaration_verifies_and_rejects_tampering_or_wrong_key() {
    let key_a = signing_key(10);
    let key_b = signing_key(20);
    let decl = sample_declaration(&key_a);

    let signed = SignedPlatformDeclaration::sign(decl.clone(), &key_a);
    assert_eq!(signed.digest(), decl.digest());
    assert_eq!(signed.verify_signature(), Ok(()));
    assert_eq!(signed.verify_and_validate(Some(0)), Ok(()));
    assert_eq!(
        signed.verify_and_validate(Some(1)),
        Err(PlatformRefusal::EpochNotForward {
            previous: 1,
            offered: 1
        })
    );

    // Tampering with a declared field invalidates the signature.
    let mut tampered = signed.clone();
    tampered.declaration.epoch = 2;
    assert_eq!(
        tampered.verify_signature(),
        Err(PlatformRefusal::BadSignature)
    );
    assert_eq!(
        tampered.verify_and_validate(Some(1)),
        Err(PlatformRefusal::BadSignature)
    );

    // Signing with a key different from declaration.identity fails verification.
    let mismatched = SignedPlatformDeclaration::sign(decl, &key_b);
    assert_eq!(
        mismatched.verify_signature(),
        Err(PlatformRefusal::BadSignature)
    );
}
