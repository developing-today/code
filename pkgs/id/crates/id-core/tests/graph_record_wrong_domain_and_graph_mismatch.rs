//! Integration tests pinning `id_core::graph::record::open` rejections for
//! wrong domain, graph mismatch, and tampered signature.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_core::graph::record::{
    GRAPH_RECORD_DOMAIN, GraphRecord, RECORD_ID_PROFILE, RecordError, open,
};
use id_core::hash_profile::ProfileDispatch;
use id_core::signed_envelope::{Body, Envelope, LogicalGraphId, PayloadId, SUITE_ED25519};

#[test]
fn open_rejects_wrong_domain_graph_mismatch_and_tampered_signature() {
    let key = SigningKey::from_bytes(&[5; 32]);
    let graph_a = LogicalGraphId::new([1; 32]);
    let graph_b = LogicalGraphId::new([2; 32]);
    let record = GraphRecord::new(graph_a, vec![]);
    let payload = record.payload_bytes().unwrap();
    let payload_id = PayloadId::of(RECORD_ID_PROFILE, &payload).unwrap();
    let dispatch = ProfileDispatch::default();

    // Wrong domain.
    let wrong_domain = Envelope::sign(
        Body {
            domain: "other/domain".to_owned(),
            context: "ctx".to_owned(),
            subject: None,
            graph: Some(graph_a),
            predecessor: None,
            signer_id: "alice".to_owned(),
            key: key.verifying_key().to_bytes(),
            suite: SUITE_ED25519.to_owned(),
            payload_id: payload_id.clone(),
            payload_length: payload.len() as u64,
        },
        payload.clone(),
        &key,
    )
    .unwrap();
    assert_eq!(
        open(wrong_domain, &dispatch),
        Err(RecordError::WrongDomain("other/domain".to_owned()))
    );

    // Body names graph_b while payload names graph_a.
    let mismatch = Envelope::sign(
        Body {
            domain: GRAPH_RECORD_DOMAIN.to_owned(),
            context: "ctx".to_owned(),
            subject: None,
            graph: Some(graph_b),
            predecessor: None,
            signer_id: "alice".to_owned(),
            key: key.verifying_key().to_bytes(),
            suite: SUITE_ED25519.to_owned(),
            payload_id,
            payload_length: payload.len() as u64,
        },
        payload,
        &key,
    )
    .unwrap();
    assert_eq!(open(mismatch, &dispatch), Err(RecordError::GraphMismatch));

    // Tampered signature.
    let mut signed = record.sign("ctx", "alice", &key).unwrap().envelope;
    signed.signature[0] ^= 0xff;
    assert!(matches!(
        open(signed, &dispatch),
        Err(RecordError::Envelope(_))
    ));
}
