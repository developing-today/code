//! Integration tests for `id_caps::platform_declaration` signed platform
//! artefacts, validation refusals, expiry bounds, and built-in platform
//! surface declarations (Refs #18876).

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

fn identity_for(key: &SigningKey) -> ProviderIdentity {
    ProviderIdentity::from_verifying_key(&key.verifying_key())
}

#[test]
fn builtin_platform_declarations_validate_verify_and_expose_surface_queries() {
    let key = signing_key(11);
    let id = identity_for(&key);

    let gemini = gemini_platform_declaration(id.clone(), 1, 1_700_000_000);
    let roc_world = roc_world_platform_declaration(id, 1, 1_700_000_000);

    assert_eq!(gemini.format_version, PLATFORM_FORMAT_VERSION);
    assert_eq!(gemini.component_count(), 2);
    assert_eq!(gemini.capability_count(), 3);
    assert!(gemini.provides_component("gemini-tls-server"));
    assert!(gemini.offers_capability("layout.self"));
    assert!(!gemini.offers_capability("time.now"));

    assert_eq!(roc_world.component_count(), 9);
    assert_eq!(roc_world.capability_count(), 11);
    assert!(roc_world.provides_component("roc-cap"));
    assert!(roc_world.offers_capability("time.now"));
    assert!(roc_world.offers_capability("time.tick"));
    assert!(roc_world.offers_capability("players"));
    assert!(!roc_world.offers_capability("layout.self"));

    let signed_gemini = SignedPlatformDeclaration::sign(gemini.clone(), &key);
    let signed_roc = SignedPlatformDeclaration::sign(roc_world.clone(), &key);
    assert_eq!(signed_gemini.verify_and_validate(None), Ok(()));
    assert_eq!(signed_roc.verify_and_validate(None), Ok(()));
    assert_eq!(signed_gemini.digest().len(), 64);
    assert_eq!(signed_roc.digest().len(), 64);
    assert_ne!(signed_gemini.digest(), signed_roc.digest());
}

#[test]
fn expiry_boundary_is_inclusive_and_none_never_expires() {
    let key = signing_key(19);
    let mut decl = gemini_platform_declaration(identity_for(&key), 2, 1_700_000_000);

    assert!(!decl.is_expired_at(0));
    assert!(!decl.is_expired_at(u64::MAX));

    decl.expires_at = Some(1_700_003_600);
    assert_eq!(validate_platform_declaration(&decl, Some(1)), Ok(()));
    assert!(!decl.is_expired_at(1_700_003_599));
    assert!(decl.is_expired_at(1_700_003_600));
    assert!(decl.is_expired_at(1_700_003_601));

    decl.expires_at = Some(1_700_000_000);
    assert_eq!(
        validate_platform_declaration(&decl, None),
        Err(PlatformRefusal::ExpiryNotAfterIssue)
    );
    assert_eq!(
        PlatformRefusal::ExpiryNotAfterIssue.code(),
        "expiry_not_after_issue"
    );
}

#[test]
fn forward_only_epoch_and_structural_refusal_codes_fail_closed() {
    let key = signing_key(23);
    let base = roc_world_platform_declaration(identity_for(&key), 5, 1_700_000_000);

    assert_eq!(validate_platform_declaration(&base, Some(4)), Ok(()));
    let same_epoch = validate_platform_declaration(&base, Some(5));
    assert_eq!(
        same_epoch,
        Err(PlatformRefusal::EpochNotForward {
            previous: 5,
            offered: 5,
        })
    );
    assert_eq!(
        PlatformRefusal::EpochNotForward {
            previous: 5,
            offered: 5,
        }
        .code(),
        "epoch_not_forward"
    );

    let mut bad_format = base.clone();
    bad_format.format_version = 99;
    assert_eq!(
        validate_platform_declaration(&bad_format, None),
        Err(PlatformRefusal::UnsupportedFormat(99))
    );
    assert_eq!(
        PlatformRefusal::UnsupportedFormat(99).code(),
        "unsupported_format"
    );

    let mut blank_name = base.clone();
    blank_name.platform = "   ".to_owned();
    assert_eq!(
        validate_platform_declaration(&blank_name, None),
        Err(PlatformRefusal::EmptyField("platform"))
    );
    assert_eq!(
        PlatformRefusal::EmptyField("platform").code(),
        "empty_field"
    );

    let mut no_components = base.clone();
    no_components.components.clear();
    assert_eq!(
        validate_platform_declaration(&no_components, None),
        Err(PlatformRefusal::EmptyList("components"))
    );
    assert_eq!(
        PlatformRefusal::EmptyList("components").code(),
        "empty_list"
    );

    let mut dup_cap = base.clone();
    dup_cap.offered_capabilities.push("time.now".to_owned());
    assert_eq!(
        validate_platform_declaration(&dup_cap, None),
        Err(PlatformRefusal::DuplicateEntry("time.now".to_owned()))
    );
    assert_eq!(
        PlatformRefusal::DuplicateEntry("time.now".to_owned()).code(),
        "duplicate_entry"
    );

    let mut unknown_cap = base.clone();
    unknown_cap
        .offered_capabilities
        .push("unknown.cap.v99".to_owned());
    assert_eq!(
        validate_platform_declaration(&unknown_cap, None),
        Err(PlatformRefusal::UnknownCapability(
            "unknown.cap.v99".to_owned()
        ))
    );
    assert_eq!(
        PlatformRefusal::UnknownCapability("unknown.cap.v99".to_owned()).code(),
        "unknown_capability"
    );

    let mut bad_ext: PlatformDeclaration = base;
    bad_ext.reserved_extensions = RESERVED_EXTENSIONS[..2]
        .iter()
        .map(|name| (*name).to_owned())
        .collect();
    assert_eq!(
        validate_platform_declaration(&bad_ext, None),
        Err(PlatformRefusal::ReservedExtensionsMismatch)
    );
    assert_eq!(
        PlatformRefusal::ReservedExtensionsMismatch.code(),
        "reserved_extensions_mismatch"
    );
}

#[test]
fn signature_verification_rejects_tampered_payload_or_signature_bytes() {
    let key = signing_key(31);
    let decl = roc_world_platform_declaration(identity_for(&key), 3, 1_700_000_000);
    let mut tampered_payload = SignedPlatformDeclaration::sign(decl.clone(), &key);
    tampered_payload.declaration.epoch = 4;
    assert_eq!(
        tampered_payload.verify_signature(),
        Err(PlatformRefusal::BadSignature)
    );
    assert_eq!(
        tampered_payload.verify_and_validate(Some(2)),
        Err(PlatformRefusal::BadSignature)
    );

    let mut tampered_sig = SignedPlatformDeclaration::sign(decl, &key);
    tampered_sig.signature[0] ^= 0xFF;
    assert_eq!(
        tampered_sig.verify_signature(),
        Err(PlatformRefusal::BadSignature)
    );
    assert_eq!(PlatformRefusal::BadSignature.code(), "bad_signature");
}
