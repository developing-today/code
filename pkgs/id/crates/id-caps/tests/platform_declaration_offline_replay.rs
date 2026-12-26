//! Defensive offline-replay verification suite for `id_caps::platform_declaration` (Refs #18876).
//!
//! Validates Ed25519 signature verification and tamper rejection, forward-only
//! epoch monotonicity, expiry boundary semantics, format/field/catalog checks,
//! exact v1 reserved-extension enforcement, and domain-separated canonical bytes.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use ed25519_dalek::SigningKey;
use id_caps::declaration::ProviderIdentity;
use id_caps::platform_declaration::{
    PLATFORM_FORMAT_VERSION, PlatformDeclaration, PlatformRefusal, RESERVED_EXTENSIONS,
    SignedPlatformDeclaration, gemini_platform_declaration, roc_world_platform_declaration,
    validate_platform_declaration,
};

fn signing_key(seed_byte: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed_byte; 32])
}

fn identity_for(key: &SigningKey) -> ProviderIdentity {
    ProviderIdentity::from_verifying_key(&key.verifying_key())
}

#[test]
fn signed_builtin_declarations_verify_and_produce_stable_digests() {
    let key = signing_key(0x11);
    let id = identity_for(&key);

    let gemini = gemini_platform_declaration(id.clone(), 1, 1_700_000_000);
    let signed_gemini = SignedPlatformDeclaration::sign(gemini.clone(), &key);
    assert_eq!(signed_gemini.verify_and_validate(None), Ok(()));
    assert_eq!(signed_gemini.digest().len(), 64);
    assert_eq!(signed_gemini.digest(), gemini.digest());
    assert!(gemini.provides_component("gemini-tls-server"));
    assert!(!gemini.provides_component("nonexistent"));
    assert!(gemini.offers_capability("layout.self"));
    assert!(!gemini.offers_capability("not.a.cap"));
    assert_eq!(gemini.component_count(), 2);
    assert_eq!(gemini.capability_count(), 3);

    let roc = roc_world_platform_declaration(id, 2, 1_700_000_100);
    let signed_roc = SignedPlatformDeclaration::sign(roc.clone(), &key);
    assert_eq!(signed_roc.verify_and_validate(Some(1)), Ok(()));
    assert_eq!(signed_roc.digest().len(), 64);
    assert_ne!(signed_gemini.digest(), signed_roc.digest());
    assert!(roc.provides_component("roc-cap"));
    assert!(roc.offers_capability("time.now"));
}

#[test]
fn signature_and_domain_tampering_fail_closed_with_bad_signature() {
    let key = signing_key(0x22);
    let other_key = signing_key(0x33);
    let decl = gemini_platform_declaration(identity_for(&key), 5, 1_700_000_000);
    let signed = SignedPlatformDeclaration::sign(decl, &key);
    assert_eq!(signed.verify_signature(), Ok(()));

    // Bit-flip in signature fails closed.
    let mut bad_sig = signed.clone();
    bad_sig.signature[0] ^= 0x01;
    assert_eq!(
        bad_sig.verify_signature(),
        Err(PlatformRefusal::BadSignature)
    );
    assert_eq!(PlatformRefusal::BadSignature.code(), "bad_signature");

    // Mutating epoch after signing fails closed.
    let mut bad_epoch = signed.clone();
    bad_epoch.declaration.epoch += 1;
    assert_eq!(
        bad_epoch.verify_and_validate(Some(4)),
        Err(PlatformRefusal::BadSignature)
    );

    // Mutating offered capabilities after signing fails closed.
    let mut bad_caps = signed.clone();
    bad_caps
        .declaration
        .offered_capabilities
        .push("time.now".to_owned());
    assert_eq!(
        bad_caps.verify_signature(),
        Err(PlatformRefusal::BadSignature)
    );

    // Substituting another identity key fails closed.
    let mut wrong_id = signed;
    wrong_id.declaration.identity = identity_for(&other_key);
    assert_eq!(
        wrong_id.verify_signature(),
        Err(PlatformRefusal::BadSignature)
    );
}

#[test]
fn forward_only_epoch_and_expiry_boundaries_reject_replay_and_skew() {
    let key = signing_key(0x44);
    let mut decl = gemini_platform_declaration(identity_for(&key), 10, 5_000);
    decl.expires_at = Some(6_000);

    // Replay of same epoch or rollback to lower epoch is refused.
    assert_eq!(
        validate_platform_declaration(&decl, Some(10)),
        Err(PlatformRefusal::EpochNotForward {
            previous: 10,
            offered: 10,
        })
    );
    assert_eq!(
        validate_platform_declaration(&decl, Some(11)),
        Err(PlatformRefusal::EpochNotForward {
            previous: 11,
            offered: 10,
        })
    );
    assert_eq!(validate_platform_declaration(&decl, Some(9)), Ok(()));

    // Expiry boundary is inclusive of expires_at.
    assert!(!decl.is_expired_at(5_999));
    assert!(decl.is_expired_at(6_000));
    assert!(decl.is_expired_at(6_001));

    // expires_at <= issued_at is refused.
    let mut equal_expiry = decl.clone();
    equal_expiry.expires_at = Some(5_000);
    assert_eq!(
        validate_platform_declaration(&equal_expiry, None),
        Err(PlatformRefusal::ExpiryNotAfterIssue)
    );
    let mut earlier_expiry = decl.clone();
    earlier_expiry.expires_at = Some(4_999);
    assert_eq!(
        validate_platform_declaration(&earlier_expiry, None),
        Err(PlatformRefusal::ExpiryNotAfterIssue)
    );

    // None expiry never expires, even at u64::MAX.
    decl.expires_at = None;
    assert!(!decl.is_expired_at(u64::MAX));
}

#[test]
fn format_version_empty_fields_duplicates_and_unknown_capability_refused() {
    let key = signing_key(0x55);
    let base = gemini_platform_declaration(identity_for(&key), 1, 1_000);

    let mut bad_fmt = base.clone();
    bad_fmt.format_version = PLATFORM_FORMAT_VERSION + 1;
    assert_eq!(
        validate_platform_declaration(&bad_fmt, None),
        Err(PlatformRefusal::UnsupportedFormat(
            PLATFORM_FORMAT_VERSION + 1
        ))
    );

    let mut empty_name = base.clone();
    empty_name.platform = "   ".to_owned();
    assert_eq!(
        validate_platform_declaration(&empty_name, None),
        Err(PlatformRefusal::EmptyField("platform"))
    );

    let mut empty_components = base.clone();
    empty_components.components.clear();
    assert_eq!(
        validate_platform_declaration(&empty_components, None),
        Err(PlatformRefusal::EmptyList("components"))
    );

    let mut dup_comp = base.clone();
    dup_comp.components.push("html-gateway".to_owned());
    assert_eq!(
        validate_platform_declaration(&dup_comp, None),
        Err(PlatformRefusal::DuplicateEntry("html-gateway".to_owned()))
    );

    let mut unknown_cap = base;
    unknown_cap
        .offered_capabilities
        .push("fabricated.cap.v99".to_owned());
    assert_eq!(
        validate_platform_declaration(&unknown_cap, None),
        Err(PlatformRefusal::UnknownCapability(
            "fabricated.cap.v99".to_owned()
        ))
    );
}

#[test]
fn reserved_extensions_must_match_exact_v1_set_without_duplicates() {
    let key = signing_key(0x66);
    let base = gemini_platform_declaration(identity_for(&key), 1, 1_000);

    let mut missing = base.clone();
    missing.reserved_extensions.pop();
    assert_eq!(
        validate_platform_declaration(&missing, None),
        Err(PlatformRefusal::ReservedExtensionsMismatch)
    );

    let mut duplicated = base.clone();
    duplicated
        .reserved_extensions
        .push(RESERVED_EXTENSIONS[0].to_owned());
    assert_eq!(
        validate_platform_declaration(&duplicated, None),
        Err(PlatformRefusal::ReservedExtensionsMismatch)
    );

    let mut unknown = base.clone();
    unknown.reserved_extensions[0] = "unrecognized-ext".to_owned();
    assert_eq!(
        validate_platform_declaration(&unknown, None),
        Err(PlatformRefusal::ReservedExtensionsMismatch)
    );

    // Reordering the exact 3 entries validates, yet alters canonical bytes & digest.
    let mut reordered: PlatformDeclaration = base.clone();
    reordered.reserved_extensions.reverse();
    assert_eq!(validate_platform_declaration(&reordered, None), Ok(()));
    assert_ne!(base.digest(), reordered.digest());
}

#[test]
fn canonical_bytes_are_domain_separated_and_length_prefixed() {
    let key = signing_key(0x77);
    let mut no_expiry = gemini_platform_declaration(identity_for(&key), 1, 1_000);
    no_expiry.expires_at = None;
    let bytes = no_expiry.canonical_bytes();

    let domain = b"id.platform-manifest.v1";
    let expected_len = u32::try_from(domain.len())
        .expect("domain fits in u32")
        .to_be_bytes();
    assert_eq!(&bytes[0..4], &expected_len);
    assert_eq!(&bytes[4..4 + domain.len()], domain);

    let mut with_expiry = no_expiry.clone();
    with_expiry.expires_at = Some(2_000);
    assert_ne!(no_expiry.canonical_bytes(), with_expiry.canonical_bytes());
    assert_ne!(no_expiry.digest(), with_expiry.digest());
}
