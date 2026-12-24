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
fn signed_envelope_optional_subject_graph_predecessor_roundtrip() {
    let key = signing_key(12);
    let payload = b"with-optional-refs".to_vec();
    let mut body = make_body(&key, &payload);
    let subject = ContentId::of_bytes(HashProfile::RawBlake3_256, b"subj-1").unwrap();
    let graph = LogicalGraphId::new([0x5a; 32]);
    let pred = EnvelopeId::from_content_id(
        ContentId::of_bytes(HashProfile::RawBlake3_256, b"pred-1").unwrap(),
    );
    body.subject = Some(subject);
    body.graph = Some(graph);
    body.predecessor = Some(pred);

    let env = Envelope::sign(body, payload, &key).unwrap();
    let decoded = Envelope::decode(&env.canonical_bytes().unwrap()).unwrap();
    decoded.verify(&ProfileDispatch::default()).unwrap();
    assert_eq!(decoded.body.subject, Some(subject));
    assert_eq!(decoded.body.graph, Some(graph));
    assert_eq!(decoded.body.predecessor, Some(pred));
    assert_eq!(decoded.body.graph.unwrap().as_bytes(), &[0x5a; 32]);
    let _ = (
        BODY_VERSION,
        MAX_LABEL_BYTES,
        SIGNATURE_DOMAIN_PREFIX,
        Value::Null,
        EnvelopeError::BadKey,
        IdShapeError::DigestMismatch,
        signature_preimage,
    );
}
