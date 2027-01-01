//! Integration tests for `id_caps::platform_declaration` (#18876, #18877).
//!
//! Covers built-in `gemini` and `roc-world` platform declarations, Ed25519
//! signing and tamper detection, forward-only epoch enforcement, expiry checks,
//! catalogue capability validation, reserved-extension set matching, and
//! machine-readable refusal codes.

use ed25519_dalek::SigningKey;
use id_caps::declaration::ProviderIdentity;
use id_caps::platform_declaration::{
    PLATFORM_FORMAT_VERSION, PlatformDeclaration, PlatformRefusal, RESERVED_EXTENSIONS,
    SignedPlatformDeclaration, gemini_platform_declaration, roc_world_platform_declaration,
    validate_platform_declaration,
};

fn signing_key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn roc_world_decl(key: &SigningKey, epoch: u64, issued_at: u64) -> PlatformDeclaration {
    roc_world_platform_declaration(
        ProviderIdentity::from_verifying_key(&key.verifying_key()),
        epoch,
        issued_at,
    )
}

#[test]
fn builtin_gemini_and_roc_world_declarations_sign_verify_and_expose_accessors() {
    let key = signing_key(7);
    let identity = ProviderIdentity::from_verifying_key(&key.verifying_key());

    let gemini = gemini_platform_declaration(identity.clone(), 1, 1_700_000_000);
    let roc_world = roc_world_platform_declaration(identity, 2, 1_700_000_100);

    assert_eq!(gemini.format_version, PLATFORM_FORMAT_VERSION);
    assert_eq!(gemini.component_count(), 2);
    assert_eq!(gemini.capability_count(), 3);
    assert!(gemini.provides_component("gemini-tls-server"));
    assert!(gemini.offers_capability("layout.self"));
    assert!(!gemini.offers_capability("time.now"));
    assert!(!gemini.is_expired_at(u64::MAX));

    assert_eq!(roc_world.component_count(), 9);
    assert_eq!(roc_world.capability_count(), 11);
    assert!(roc_world.provides_component("roc-cap"));
    assert!(roc_world.offers_capability("time.tick"));
    assert!(roc_world.offers_capability("world.info"));
    assert!(!roc_world.provides_component("gemini-tls-server"));

    let signed_gemini = SignedPlatformDeclaration::sign(gemini, &key);
    let signed_roc = SignedPlatformDeclaration::sign(roc_world, &key);

    assert_eq!(signed_gemini.verify_and_validate(None), Ok(()));
    assert_eq!(signed_roc.verify_and_validate(Some(1)), Ok(()));
    assert_eq!(signed_roc.digest().len(), 64);
    assert_ne!(signed_gemini.digest(), signed_roc.digest());
}

#[test]
fn tampered_declaration_or_wrong_key_refuses_with_bad_signature() {
    let key_a = signing_key(1);
    let key_b = signing_key(2);

    let decl = roc_world_decl(&key_a, 1, 1_700_000_000);
    let mut signed = SignedPlatformDeclaration::sign(decl.clone(), &key_a);
    assert_eq!(signed.verify_signature(), Ok(()));

    // Mutating any covered field invalidates the signature.
    signed.declaration.epoch = 2;
    assert_eq!(
        signed.verify_signature(),
        Err(PlatformRefusal::BadSignature)
    );
    assert_eq!(PlatformRefusal::BadSignature.code(), "bad_signature");

    // Signing with a different key than the declared identity fails verification.
    let wrong_sig = SignedPlatformDeclaration::sign(decl, &key_b);
    assert_eq!(
        wrong_sig.verify_and_validate(None),
        Err(PlatformRefusal::BadSignature)
    );
}

#[test]
fn validator_enforces_format_epoch_expiry_uniqueness_catalogue_and_reserved_extensions() {
    let key = signing_key(9);
    let base = roc_world_decl(&key, 5, 1_700_000_000);

    // Forward-only epoch rule.
    assert_eq!(
        validate_platform_declaration(&base, Some(5)),
        Err(PlatformRefusal::EpochNotForward {
            previous: 5,
            offered: 5,
        })
    );
    assert_eq!(
        PlatformRefusal::EpochNotForward {
            previous: 5,
            offered: 4,
        }
        .code(),
        "epoch_not_forward"
    );
    assert_eq!(validate_platform_declaration(&base, Some(4)), Ok(()));

    // Unsupported format version.
    let mut bad_fmt = base.clone();
    bad_fmt.format_version = PLATFORM_FORMAT_VERSION + 1;
    assert_eq!(
        validate_platform_declaration(&bad_fmt, None),
        Err(PlatformRefusal::UnsupportedFormat(
            PLATFORM_FORMAT_VERSION + 1
        ))
    );
    assert_eq!(
        PlatformRefusal::UnsupportedFormat(2).code(),
        "unsupported_format"
    );

    // Empty platform name.
    let mut empty_name = base.clone();
    empty_name.platform = "   ".to_owned();
    assert_eq!(
        validate_platform_declaration(&empty_name, None),
        Err(PlatformRefusal::EmptyField("platform"))
    );
    assert_eq!(
        PlatformRefusal::EmptyField("platform").code(),
        "empty_field"
    );

    // Expiry must be strictly after issued_at; is_expired_at is inclusive.
    let mut bad_exp = base.clone();
    bad_exp.expires_at = Some(base.issued_at);
    assert_eq!(
        validate_platform_declaration(&bad_exp, None),
        Err(PlatformRefusal::ExpiryNotAfterIssue)
    );
    assert_eq!(
        PlatformRefusal::ExpiryNotAfterIssue.code(),
        "expiry_not_after_issue"
    );
    let mut valid_exp = base.clone();
    valid_exp.expires_at = Some(base.issued_at + 60);
    assert_eq!(validate_platform_declaration(&valid_exp, None), Ok(()));
    assert!(!valid_exp.is_expired_at(base.issued_at + 59));
    assert!(valid_exp.is_expired_at(base.issued_at + 60));

    // Empty list and duplicate entry checks.
    let mut empty_comp = base.clone();
    empty_comp.components.clear();
    assert_eq!(
        validate_platform_declaration(&empty_comp, None),
        Err(PlatformRefusal::EmptyList("components"))
    );
    assert_eq!(
        PlatformRefusal::EmptyList("components").code(),
        "empty_list"
    );

    let mut dup_comp = base.clone();
    dup_comp.components.push("screen".to_owned());
    assert_eq!(
        validate_platform_declaration(&dup_comp, None),
        Err(PlatformRefusal::DuplicateEntry("screen".to_owned()))
    );
    assert_eq!(
        PlatformRefusal::DuplicateEntry("screen".to_owned()).code(),
        "duplicate_entry"
    );

    // Unknown capability not in world_caps CATALOG.
    let mut unknown_cap = base.clone();
    unknown_cap
        .offered_capabilities
        .push("nonexistent.cap.v99".to_owned());
    assert_eq!(
        validate_platform_declaration(&unknown_cap, None),
        Err(PlatformRefusal::UnknownCapability(
            "nonexistent.cap.v99".to_owned()
        ))
    );
    assert_eq!(
        PlatformRefusal::UnknownCapability("x".to_owned()).code(),
        "unknown_capability"
    );

    // Reserved extensions must match RESERVED_EXTENSIONS exactly without duplicates.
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
    assert_eq!(RESERVED_EXTENSIONS.len(), 3);
}
