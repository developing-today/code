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
fn envelope_verify_rejects_corrupted_signature_bytes() {
    let key = signing_key(19);
    let payload = b"sig-tamper".to_vec();
    let body = make_body(&key, &payload);
    let mut env = Envelope::sign(body, payload, &key).unwrap();
    env.signature[0] ^= 0x01;

    let err = env.verify(&ProfileDispatch::default()).unwrap_err();
    assert_eq!(err, EnvelopeError::BadSignature);
    assert_eq!(err.class(), "bad_signature");
    let _ = (
        BODY_VERSION,
        MAX_LABEL_BYTES,
        SIGNATURE_DOMAIN_PREFIX,
        Value::Null,
        IdShapeError::DigestMismatch,
        EnvelopeId::from_content_id,
        LogicalGraphId::new,
        ContentId::of_bytes,
        signature_preimage,
    );
}
