//! SAML rollover tests (S4 parity, #13796): the SAML signing key
//! as a *served set*, following the Slice 5 OIDC pattern exercised
//! in `tests/rollover.rs`.
//!
//! The phases mirror the OIDC rollover record's evidence shape:
//! - Overlap: metadata publishes BOTH certificates (one
//!   `KeyDescriptor` each), so an SP refreshing metadata learns the
//!   successor before the flip; the document is signed with the
//!   still-active incumbent.
//! - Flip: the same set with the successor named active signs
//!   metadata and responses with the new key — no SP flag day,
//!   because the new certificate was already published.
//! - Retirement: the set holds only the successor; the retired
//!   certificate leaves the metadata and signatures made under it
//!   no longer verify as this provider's.
//!
//! The oracle throughout is samael's XML-DSig verifier plus the
//! published-certificate contents of the metadata document itself.

use base64::{Engine as _, engine::general_purpose::STANDARD as B64};
use idp_provider::cert_thumbprint_sha256;
use idp_provider::saml::MetadataSigner;
use rsa::{RsaPrivateKey, pkcs1::DecodeRsaPrivateKey};
use samael::{
    crypto::{CertificateDer, Crypto, CryptoProvider},
    idp::{IdentityProvider, KeyType, Rsa},
};

const ISSUER: &str = "https://idp.example";

struct TestKey {
    key: RsaPrivateKey,
    cert: CertificateDer,
    cert_der: Vec<u8>,
}

fn gen_key(common_name: &str) -> TestKey {
    let idp = IdentityProvider::generate_new(KeyType::Rsa(Rsa::Rsa2048)).unwrap();
    let cert = idp
        .create_certificate(&samael::idp::CertificateParams {
            common_name,
            issuer_name: common_name,
            days_until_expiration: 1,
        })
        .unwrap();
    let key = RsaPrivateKey::from_pkcs1_der(&idp.export_private_key_der().unwrap()).unwrap();
    let cert_der = cert.der_data().to_vec();
    TestKey {
        key,
        cert,
        cert_der,
    }
}

fn pair(k: &TestKey) -> (RsaPrivateKey, Vec<u8>) {
    (k.key.clone(), k.cert_der.clone())
}

fn kid(k: &TestKey) -> String {
    cert_thumbprint_sha256(&k.cert_der)
}

fn key_descriptor_count(metadata_xml: &str) -> usize {
    metadata_xml.matches("<md:KeyDescriptor").count()
}

#[test]
fn overlap_metadata_publishes_both_certificates_and_signs_with_active() {
    let old = gen_key("old-idp");
    let new = gen_key("new-idp");
    let signer =
        MetadataSigner::from_pairs(ISSUER, &[pair(&old), pair(&new)], Some(&kid(&old))).unwrap();
    assert_eq!(signer.kid(), kid(&old));
    assert_eq!(signer.kids(), vec![kid(&old), kid(&new)]);

    let metadata = signer.metadata_xml().unwrap();
    // Overlap publication: both certificates are served, one
    // KeyDescriptor each — the SP learns the successor from this
    // document, before any flip.
    assert_eq!(key_descriptor_count(&metadata), 2);
    assert!(metadata.contains(&B64.encode(&old.cert_der)));
    assert!(metadata.contains(&B64.encode(&new.cert_der)));
    // The document itself is signed with the active (old) key:
    // samael's verifier accepts it under the old certificate and
    // rejects it under the new one.
    Crypto::verify_signed_xml(&metadata, &old.cert, Some("ID")).unwrap();
    assert!(Crypto::verify_signed_xml(&metadata, &new.cert, Some("ID")).is_err());
}

#[test]
fn flip_signs_metadata_and_responses_with_the_new_key() {
    let old = gen_key("old-idp");
    let new = gen_key("new-idp");
    // Same served set as the overlap; only the active kid changes.
    let signer =
        MetadataSigner::from_pairs(ISSUER, &[pair(&old), pair(&new)], Some(&kid(&new))).unwrap();
    assert_eq!(signer.kid(), kid(&new));

    let metadata = signer.metadata_xml().unwrap();
    assert_eq!(key_descriptor_count(&metadata), 2);
    Crypto::verify_signed_xml(&metadata, &new.cert, Some("ID")).unwrap();
    assert!(Crypto::verify_signed_xml(&metadata, &old.cert, Some("ID")).is_err());

    // Responses carry the active key too: the signed response
    // verifies under the new certificate, not the retired-to-be
    // one. (Certificates are published in metadata, above; samael's
    // response KeyInfo is keyed by the signing key itself, so the
    // oracle here is cryptographic verification, not embedding.)
    let response = signer
        .signed_response(
            "account-123",
            "https://sp.example/entity",
            "http://127.0.0.1:8914/saml/acs",
            "_request-1",
            &[],
            idp_provider::saml::AuthenticationContext::Unknown,
        )
        .unwrap();
    Crypto::verify_signed_xml(&response, &new.cert, Some("ID")).unwrap();
    assert!(Crypto::verify_signed_xml(&response, &old.cert, Some("ID")).is_err());
}

#[test]
fn retirement_removes_the_old_certificate_from_the_served_set() {
    let old = gen_key("old-idp");
    let new = gen_key("new-idp");
    // Retirement is configuration: the set holds only the new pair.
    let signer = MetadataSigner::from_pairs(ISSUER, &[pair(&new)], None).unwrap();
    assert_eq!(signer.kids(), vec![kid(&new)]);

    let metadata = signer.metadata_xml().unwrap();
    assert_eq!(key_descriptor_count(&metadata), 1);
    assert!(metadata.contains(&B64.encode(&new.cert_der)));
    assert!(!metadata.contains(&B64.encode(&old.cert_der)));
    Crypto::verify_signed_xml(&metadata, &new.cert, Some("ID")).unwrap();
}

#[test]
fn from_pairs_rejects_bad_sets() {
    let old = gen_key("old-idp");
    let other = gen_key("other-idp");
    assert!(
        MetadataSigner::from_pairs(ISSUER, &[], None).is_err(),
        "empty set"
    );
    assert!(
        MetadataSigner::from_pairs(ISSUER, &[pair(&old), pair(&old)], None).is_err(),
        "duplicate certificate rejected"
    );
    assert!(
        MetadataSigner::from_pairs(ISSUER, &[pair(&old)], Some("no-such-kid")).is_err(),
        "active kid must be in the set"
    );
    assert!(
        MetadataSigner::from_pairs(ISSUER, &[(other.key.clone(), old.cert_der.clone())], None)
            .is_err(),
        "key must match its certificate"
    );
    // The single-pair constructor keeps the pre-rollover shape.
    let single = MetadataSigner::new(ISSUER, &old.key, old.cert_der.clone()).unwrap();
    assert_eq!(single.kid(), kid(&old));
    assert_eq!(key_descriptor_count(&single.metadata_xml().unwrap()), 1);
}
