//! ABI.md drift-audit note (2027-01-02): pure Rust host-side integration test.
//! Verifies `id_core::signed_envelope` `MAX_LABEL_BYTES` rejection only;
//! defines no `wasm32` `web_*` exports, `plaza_*` guest ABI v1 symbols, or
//! `roc_init`/`roc_update`/`roc_view` native stdio callbacks.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use ed25519_dalek::SigningKey;
use id_core::canonical_cbor::Value;
use id_core::hash_profile::ProfileDispatch;
use id_core::id_shape::{ContentId, HashProfile, IdShapeError};
use id_core::signed_envelope::{
    BODY_VERSION, Body, Envelope, EnvelopeError, EnvelopeId, LogicalGraphId, MAX_LABEL_BYTES,
    PayloadId, SIGNATURE_DOMAIN_PREFIX, SUITE_ED25519, signature_preimage,
};

fn signing_key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn make_body(key: &SigningKey, payload: &[u8]) -> Body {
    Body {
        domain: "id/atlas".to_owned(),
        context: "tenant-a".to_owned(),
        subject: None,
        graph: None,
        predecessor: None,
        signer_id: "alice".to_owned(),
        key: key.verifying_key().to_bytes(),
        suite: SUITE_ED25519.to_owned(),
        payload_id: PayloadId::of(HashProfile::RawBlake3_256, payload).unwrap(),
        payload_length: payload.len() as u64,
    }
}

#[test]
fn body_canonical_bytes_accepts_max_label_bytes_and_rejects_overflow() {
    let key = signing_key(21);
    let payload = b"label-bound".to_vec();

    let mut exact = make_body(&key, &payload);
    exact.domain = "d".repeat(MAX_LABEL_BYTES);
    exact.context = "c".repeat(MAX_LABEL_BYTES);
    assert!(exact.canonical_bytes().is_ok());

    let mut over = make_body(&key, &payload);
    over.domain = "d".repeat(MAX_LABEL_BYTES + 1);
    let err = over.canonical_bytes().unwrap_err();
    assert_eq!(err.class(), "malformed");
    assert!(matches!(
        err,
        EnvelopeError::Field {
            field: "domain",
            ..
        }
    ));
    let _ = (
        BODY_VERSION,
        SIGNATURE_DOMAIN_PREFIX,
        Value::Null,
        IdShapeError::DigestMismatch,
        EnvelopeId::from_content_id,
        LogicalGraphId::new,
        ContentId::of_bytes,
        ProfileDispatch::default,
        Envelope::decode,
        signature_preimage,
    );
}
