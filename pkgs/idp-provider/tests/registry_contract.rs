#![allow(clippy::unwrap_used, clippy::expect_used)]

use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD as B64URL};
use idp_provider::registry::{
    CREDENTIAL_HASH_ITERATIONS, Identity, LOCAL_DOOR_PROVIDER, SAML_ATTRIBUTES, SamlSp,
    pbkdf2_sha256, random_b64url, random_bytes, url_encode, verify_credential,
};

#[test]
fn identity_key_and_saml_sp_exact_acs_matching() {
    assert!(!LOCAL_DOOR_PROVIDER.is_empty());
    assert!(!SAML_ATTRIBUTES.is_empty());
    assert!(CREDENTIAL_HASH_ITERATIONS >= 100_000);

    let id = Identity {
        provider: "github".to_owned(),
        subject: "42".to_owned(),
    };
    assert_eq!(id.key(), "github:42");

    let sp = SamlSp {
        entity_id: "urn:example:sp".to_owned(),
        acs_urls: vec!["https://sp.example/acs".to_owned()],
        request_signing_certificate: None,
        released_attributes: vec!["roles".to_owned()],
        require_signed_requests: false,
    };
    assert!(sp.accepts_acs("https://sp.example/acs"));
    assert!(!sp.accepts_acs("https://sp.example/acs/"));
    assert!(!sp.accepts_acs("https://SP.example/acs"));
}

#[test]
fn encoding_random_and_pbkdf2_credential_verification() {
    assert_eq!(url_encode("a b+c/d"), "a%20b%2Bc%2Fd");
    assert_eq!(random_bytes(16).len(), 16);
    assert!(!random_b64url(16).is_empty());

    let salt = b"0123456789abcdef";
    let dk = pbkdf2_sha256(b"correct-horse", salt, 10);
    let stored = format!(
        "pbkdf2-sha256$10${}${}",
        B64URL.encode(salt),
        B64URL.encode(dk)
    );
    assert!(verify_credential("correct-horse", &stored));
    assert!(!verify_credential("wrong-horse", &stored));
    assert!(!verify_credential("correct-horse", ""));
}
