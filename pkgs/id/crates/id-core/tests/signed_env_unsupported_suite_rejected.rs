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
fn envelope_sign_rejects_unsupported_signature_suite() {
    let key = signing_key(16);
    let payload = b"bad-suite".to_vec();
    let mut body = make_body(&key, &payload);
    body.suite = "rsa-pss".to_owned();

    let err = Envelope::sign(body, payload, &key).unwrap_err();
    assert_eq!(err, EnvelopeError::UnsupportedSuite("rsa-pss".to_owned()));
    assert_eq!(err.class(), "unsupported");
    let _ = (
        BODY_VERSION,
        MAX_LABEL_BYTES,
        SIGNATURE_DOMAIN_PREFIX,
        Value::Null,
        IdShapeError::DigestMismatch,
        EnvelopeId::from_content_id,
        LogicalGraphId::new,
        ContentId::of_bytes,
        ProfileDispatch::default,
        signature_preimage,
    );
}
