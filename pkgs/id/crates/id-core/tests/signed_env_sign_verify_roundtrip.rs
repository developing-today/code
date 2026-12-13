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
fn signed_envelope_canonical_roundtrip_verifies_and_preserves_id() {
    let key = signing_key(11);
    let payload = b"hello-admission-oracle".to_vec();
    let body = make_body(&key, &payload);
    let env = Envelope::sign(body.clone(), payload.clone(), &key).unwrap();

    let bytes = env.canonical_bytes().unwrap();
    let decoded = Envelope::decode(&bytes).unwrap();
    assert_eq!(decoded, env);
    assert_eq!(decoded.body, body);
    assert_eq!(decoded.payload, payload);

    decoded.verify(&ProfileDispatch::default()).unwrap();
    let id1 = env.id(HashProfile::RawBlake3_256).unwrap();
    let id2 = decoded.id(HashProfile::RawBlake3_256).unwrap();
    assert_eq!(id1, id2);
    let _ = (
        BODY_VERSION,
        MAX_LABEL_BYTES,
        SIGNATURE_DOMAIN_PREFIX,
        Value::Null,
        EnvelopeError::BadKey,
        IdShapeError::DigestMismatch,
        EnvelopeId::from_content_id(*id1.content_id()),
        LogicalGraphId::new([0; 32]),
        ContentId::of_bytes(HashProfile::RawBlake3_256, b"x").unwrap(),
    );
}
