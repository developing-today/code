//! Canonical `id_core::signed_envelope::Envelope` conformance and
//! single-bit tampering oracles (issue #10192).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_core::hash_profile::ProfileDispatch;
use id_core::id_shape::{ContentId, HashProfile};
use id_core::signed_envelope::{Body, Envelope, LogicalGraphId, PayloadId, SUITE_ED25519};

const RAW: HashProfile = HashProfile::RawBlake3_256;

fn key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn signed(domain: &str, context: &str, payload: &[u8], seed: u8) -> Envelope {
    let k = key(seed);
    let body = Body {
        domain: domain.to_string(),
        context: context.to_string(),
        subject: Some(ContentId::of_bytes(RAW, b"subj-1").unwrap()),
        graph: Some(LogicalGraphId::new([0x61; 32])),
        predecessor: None,
        signer_id: "alice".to_string(),
        key: k.verifying_key().to_bytes(),
        suite: SUITE_ED25519.to_string(),
        payload_id: PayloadId::of(RAW, payload).unwrap(),
        payload_length: payload.len() as u64,
    };
    Envelope::sign(body, payload.to_vec(), &k).unwrap()
}

#[test]
fn canonical_roundtrip_and_id_separation_hold() {
    let dispatch = ProfileDispatch::default();
    let e1 = signed("id/conf/a", "tenant-a", b"hello", 11);
    e1.verify(&dispatch).unwrap();

    let bytes = e1.canonical_bytes().unwrap();
    let decoded = Envelope::decode(&bytes).unwrap();
    assert_eq!(decoded, e1);
    assert_eq!(decoded.canonical_bytes().unwrap(), bytes);
    assert_eq!(decoded.id(RAW).unwrap(), e1.id(RAW).unwrap());

    // Distinct domain, context, or payload produce distinct EnvelopeIds.
    let diff_domain = signed("id/conf/b", "tenant-a", b"hello", 11);
    let diff_ctx = signed("id/conf/a", "tenant-b", b"hello", 11);
    let diff_payload = signed("id/conf/a", "tenant-a", b"world", 11);
    assert_ne!(e1.id(RAW).unwrap(), diff_domain.id(RAW).unwrap());
    assert_ne!(e1.id(RAW).unwrap(), diff_ctx.id(RAW).unwrap());
    assert_ne!(e1.id(RAW).unwrap(), diff_payload.id(RAW).unwrap());
}

#[test]
fn mutating_any_signed_field_payload_or_signature_fails_verification() {
    let dispatch = ProfileDispatch::default();
    let base = signed("id/conf/a", "tenant-a", b"hello", 11);

    let mut bad_sig = base.clone();
    bad_sig.signature[31] ^= 0x01;
    assert_eq!(
        bad_sig.verify(&dispatch).unwrap_err().class(),
        "bad_signature"
    );

    let mut bad_domain = base.clone();
    bad_domain.body.domain = "id/conf/tampered".to_string();
    assert_eq!(
        bad_domain.verify(&dispatch).unwrap_err().class(),
        "bad_signature"
    );

    let mut bad_ctx = base.clone();
    bad_ctx.body.context = "tenant-z".to_string();
    assert_eq!(
        bad_ctx.verify(&dispatch).unwrap_err().class(),
        "bad_signature"
    );

    let mut bad_payload = base.clone();
    bad_payload.payload = b"hell0".to_vec();
    assert_eq!(
        bad_payload.verify(&dispatch).unwrap_err().class(),
        "digest_mismatch"
    );

    let mut bad_len = base;
    bad_len.payload.push(0);
    assert_eq!(
        bad_len.verify(&dispatch).unwrap_err().class(),
        "payload_length"
    );
}
