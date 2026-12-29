#![allow(missing_docs)]

use ed25519_dalek::SigningKey;
use id_caps::declaration::ProviderIdentity;
use id_caps::platform_declaration::{
    PLATFORM_FORMAT_VERSION, PlatformRefusal, RESERVED_EXTENSIONS, SignedPlatformDeclaration,
    gemini_platform_declaration, roc_world_platform_declaration, validate_platform_declaration,
};

fn signing_key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

#[test]
fn roc_world_and_gemini_declarations_sign_verify_and_have_distinct_digests() {
    let key = signing_key(11);
    let identity = ProviderIdentity::from_verifying_key(&key.verifying_key());

    let gemini = gemini_platform_declaration(identity, 1, 1_700_000_000);
    let roc_world = roc_world_platform_declaration(identity, 1, 1_700_000_000);

    let signed_gemini = SignedPlatformDeclaration::sign(gemini.clone(), &key);
    let signed_roc = SignedPlatformDeclaration::sign(roc_world.clone(), &key);

    assert_eq!(signed_gemini.verify_and_validate(None), Ok(()));
    assert_eq!(signed_roc.verify_and_validate(None), Ok(()));
    assert_eq!(signed_gemini.digest(), gemini.digest());
    assert_eq!(signed_roc.digest(), roc_world.digest());
    assert_eq!(signed_roc.digest().len(), 64);
    assert_ne!(signed_gemini.digest(), signed_roc.digest());
}

#[test]
fn forward_epoch_expiry_and_format_version_refusals() {
    let key = signing_key(12);
    let identity = ProviderIdentity::from_verifying_key(&key.verifying_key());
    let base = roc_world_platform_declaration(identity, 5, 1_700_000_000);

    assert_eq!(validate_platform_declaration(&base, Some(4)), Ok(()));
    assert_eq!(
        validate_platform_declaration(&base, Some(5)),
        Err(PlatformRefusal::EpochNotForward {
            previous: 5,
            offered: 5
        })
    );
    assert_eq!(
        validate_platform_declaration(&base, Some(9)),
        Err(PlatformRefusal::EpochNotForward {
            previous: 9,
            offered: 5
        })
    );

    let mut bad_format = base.clone();
    bad_format.format_version = PLATFORM_FORMAT_VERSION + 1;
    assert_eq!(
        validate_platform_declaration(&bad_format, None),
        Err(PlatformRefusal::UnsupportedFormat(
            PLATFORM_FORMAT_VERSION + 1
        ))
    );

    let mut bad_expiry = base.clone();
    bad_expiry.expires_at = Some(bad_expiry.issued_at);
    assert_eq!(
        validate_platform_declaration(&bad_expiry, None),
        Err(PlatformRefusal::ExpiryNotAfterIssue)
    );

    let mut valid_expiry = base;
    valid_expiry.expires_at = Some(valid_expiry.issued_at + 120);
    assert_eq!(validate_platform_declaration(&valid_expiry, None), Ok(()));
    assert!(!valid_expiry.is_expired_at(valid_expiry.issued_at + 119));
    assert!(valid_expiry.is_expired_at(valid_expiry.issued_at + 120));
}

#[test]
fn signature_verification_rejects_tampered_fields_and_wrong_key() {
    let key_a = signing_key(21);
    let key_b = signing_key(22);
    let identity_a = ProviderIdentity::from_verifying_key(&key_a.verifying_key());

    let decl = gemini_platform_declaration(identity_a, 2, 1_700_000_100);
    let mut signed = SignedPlatformDeclaration::sign(decl.clone(), &key_a);
    assert_eq!(signed.verify_signature(), Ok(()));

    signed.declaration.epoch = 3;
    assert_eq!(
        signed.verify_signature(),
        Err(PlatformRefusal::BadSignature)
    );

    let wrong_signer = SignedPlatformDeclaration::sign(decl, &key_b);
    assert_eq!(
        wrong_signer.verify_signature(),
        Err(PlatformRefusal::BadSignature)
    );
}

#[test]
fn reserved_extensions_duplicates_empty_lists_and_unknown_caps_refused() {
    let key = signing_key(33);
    let identity = ProviderIdentity::from_verifying_key(&key.verifying_key());
    let base = roc_world_platform_declaration(identity, 1, 1_700_000_000);

    let mut empty_name = base.clone();
    empty_name.platform = "   ".to_owned();
    assert_eq!(
        validate_platform_declaration(&empty_name, None),
        Err(PlatformRefusal::EmptyField("platform"))
    );

    let mut empty_caps = base.clone();
    empty_caps.offered_capabilities.clear();
    assert_eq!(
        validate_platform_declaration(&empty_caps, None),
        Err(PlatformRefusal::EmptyList("offered_capabilities"))
    );

    let mut dup_comp = base.clone();
    dup_comp.components.push("screen".to_owned());
    assert_eq!(
        validate_platform_declaration(&dup_comp, None),
        Err(PlatformRefusal::DuplicateEntry("screen".to_owned()))
    );

    let mut unknown_cap = base.clone();
    unknown_cap
        .offered_capabilities
        .push("nonexistent.cap".to_owned());
    assert_eq!(
        validate_platform_declaration(&unknown_cap, None),
        Err(PlatformRefusal::UnknownCapability(
            "nonexistent.cap".to_owned()
        ))
    );

    let mut bad_reserved = base;
    bad_reserved
        .reserved_extensions
        .push(RESERVED_EXTENSIONS[0].to_owned());
    assert_eq!(
        validate_platform_declaration(&bad_reserved, None),
        Err(PlatformRefusal::ReservedExtensionsMismatch)
    );
}

#[test]
fn refusal_codes_are_stable_and_query_helpers_match_surface() {
    let key = signing_key(44);
    let identity = ProviderIdentity::from_verifying_key(&key.verifying_key());
    let roc_world = roc_world_platform_declaration(identity, 1, 1_700_000_000);

    assert!(roc_world.provides_component("roc-cap"));
    assert!(!roc_world.provides_component("unknown-component"));
    assert!(roc_world.offers_capability("time.now"));
    assert!(roc_world.offers_capability("time.tick"));
    assert!(!roc_world.offers_capability("layout.self"));
    assert_eq!(roc_world.component_count(), 9);
    assert_eq!(roc_world.capability_count(), 11);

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
        PlatformRefusal::DuplicateEntry("x".to_owned()).code(),
        "duplicate_entry"
    );
    assert_eq!(
        PlatformRefusal::UnknownCapability("x".to_owned()).code(),
        "unknown_capability"
    );
    assert_eq!(
        PlatformRefusal::ReservedExtensionsMismatch.code(),
        "reserved_extensions_mismatch"
    );
    assert_eq!(
        PlatformRefusal::EpochNotForward {
            previous: 2,
            offered: 1
        }
        .code(),
        "epoch_not_forward"
    );
    assert_eq!(
        PlatformRefusal::ExpiryNotAfterIssue.code(),
        "expiry_not_after_issue"
    );
}
