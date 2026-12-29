//! Property-based tests for `id_caps::platform_declaration` and `id_caps::http_fetch_url`.
//!
//! Covers Ed25519 signing/verification, canonical byte determinism, forward-only
//! epoch validation, expiry boundary checks, reserved extension enforcement,
//! and `http_fetch_url` normalization/validation/admission invariants.

use ed25519_dalek::SigningKey;
use id_caps::declaration::ProviderIdentity;
use id_caps::http_fetch_url::{
    HttpFetchSource, http_fetch_entry_admits, http_fetch_source_admits, normalize_http_fetch_host,
    validate_http_fetch_entry, validate_http_fetch_url,
};
use id_caps::platform_declaration::{
    PLATFORM_FORMAT_VERSION, PlatformRefusal, SignedPlatformDeclaration,
    gemini_platform_declaration, roc_world_platform_declaration, validate_platform_declaration,
};
use proptest::prelude::*;

fn host_label_strat() -> impl Strategy<Value = String> {
    proptest::collection::vec(prop::char::range('a', 'z'), 1..=10)
        .prop_map(|chars| chars.into_iter().collect())
}

proptest! {
    #[test]
    fn prop_signed_platform_declarations_verify_and_enforce_forward_epoch(
        key_bytes in prop::array::uniform32(any::<u8>()),
        epoch in 1u64..10_000,
        issued_at in 1_000u64..2_000_000_000,
        ttl in 1u64..86_400,
        use_gemini in any::<bool>(),
    ) {
        let sk = SigningKey::from_bytes(&key_bytes);
        let id = ProviderIdentity::from_verifying_key(&sk.verifying_key());
        let mut decl = if use_gemini {
            gemini_platform_declaration(id, epoch, issued_at)
        } else {
            roc_world_platform_declaration(id, epoch, issued_at)
        };
        decl.expires_at = Some(issued_at.saturating_add(ttl));

        // Canonical bytes and digest are deterministic.
        prop_assert_eq!(decl.canonical_bytes(), decl.canonical_bytes());
        prop_assert_eq!(decl.digest(), decl.digest());
        prop_assert!(!decl.is_expired_at(issued_at));
        prop_assert!(decl.is_expired_at(issued_at.saturating_add(ttl)));

        let signed = SignedPlatformDeclaration::sign(decl.clone(), &sk);
        prop_assert_eq!(signed.digest(), decl.digest());
        prop_assert_eq!(signed.verify_signature(), Ok(()));
        prop_assert_eq!(signed.verify_and_validate(None), Ok(()));
        prop_assert_eq!(signed.verify_and_validate(Some(epoch - 1)), Ok(()));

        // Same or higher previous epoch must be refused as EpochNotForward.
        let non_forward = signed.verify_and_validate(Some(epoch));
        prop_assert!(matches!(non_forward, Err(PlatformRefusal::EpochNotForward { .. })), "expected Err(PlatformRefusal::EpochNotForward)");

        // Tampering any signature byte fails verification.
        let mut tampered = signed;
        tampered.signature[0] ^= 0x01;
        prop_assert_eq!(tampered.verify_signature(), Err(PlatformRefusal::BadSignature));
    }

    #[test]
    fn prop_platform_declaration_rejects_bad_format_expiry_and_reserved_ext(
        key_bytes in prop::array::uniform32(any::<u8>()),
        bad_version in 2u32..100,
        issued_at in 100u64..10_000,
    ) {
        let sk = SigningKey::from_bytes(&key_bytes);
        let id = ProviderIdentity::from_verifying_key(&sk.verifying_key());

        let mut bad_fmt = gemini_platform_declaration(id.clone(), 1, issued_at);
        bad_fmt.format_version = bad_version;
        prop_assert_eq!(
            validate_platform_declaration(&bad_fmt, None),
            Err(PlatformRefusal::UnsupportedFormat(bad_version))
        );

        let mut bad_exp = gemini_platform_declaration(id.clone(), 1, issued_at);
        bad_exp.expires_at = Some(issued_at);
        prop_assert_eq!(
            validate_platform_declaration(&bad_exp, None),
            Err(PlatformRefusal::ExpiryNotAfterIssue)
        );

        let mut bad_ext = gemini_platform_declaration(id, 1, issued_at);
        bad_ext.reserved_extensions.clear();
        prop_assert_eq!(
            validate_platform_declaration(&bad_ext, None),
            Err(PlatformRefusal::ReservedExtensionsMismatch)
        );
        prop_assert_eq!(PLATFORM_FORMAT_VERSION, 1);
    }

    #[test]
    fn prop_http_fetch_host_normalization_and_admission(
        sub in host_label_strat(),
        tld in prop_oneof![Just("com"), Just("org"), Just("net"), Just("dev")],
        port in proptest::option::of(1u16..=65_534),
        path_seg in host_label_strat(),
    ) {
        let raw_host = format!("{}.{}.{}", sub.to_uppercase(), "Example", tld);
        let norm_host = normalize_http_fetch_host(&raw_host);
        prop_assert_eq!(norm_host.clone(), raw_host.to_ascii_lowercase());

        let entry = match port {
            Some(p) => format!("{raw_host}:{p}"),
            None => raw_host.clone(),
        };
        let canon_entry = validate_http_fetch_entry(&entry)
            .map_err(|e| TestCaseError::fail(e.to_string()))?;

        let url = match port {
            Some(p) => format!("https://{norm_host}:{p}/{path_seg}"),
            None => format!("https://{norm_host}/{path_seg}"),
        };
        // Current contract (http_fetch_url.rs): validate_http_fetch_url
        // returns the normalized host, not a canonical URL.
        let canon_url = validate_http_fetch_url(&url)
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        prop_assert_eq!(canon_url, norm_host.clone());
        prop_assert!(http_fetch_entry_admits(&canon_entry, &url));

        let src = HttpFetchSource {
            entry: canon_entry,
            capture_lifetime_ms: Some(60_000),
        };
        prop_assert!(http_fetch_source_admits(&src, &url));

        // Different host must not be admitted.
        let other_url = format!("https://other-{norm_host}/{path_seg}");
        prop_assert!(!http_fetch_source_admits(&src, &other_url));
    }
}

#[test]
fn http_fetch_rejects_malformed_entries_and_urls() {
    assert!(validate_http_fetch_entry("").is_err());
    assert!(validate_http_fetch_entry("https://example.com").is_err());
    assert!(validate_http_fetch_entry("user@example.com").is_err());
    assert!(validate_http_fetch_entry("example.com/path").is_err());
    assert!(validate_http_fetch_entry("example.com ").is_err());
    assert!(validate_http_fetch_url("ftp://example.com/file").is_err());
    assert!(validate_http_fetch_url("").is_err());
}
