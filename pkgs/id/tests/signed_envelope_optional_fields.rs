//! Optional `Body` field coverage (`subject`, `graph`, `predecessor`) for
//! `id_core::signed_envelope::Envelope` (issue #10192).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_core::hash_profile::ProfileDispatch;
use id_core::id_shape::{ContentId, HashProfile};
use id_core::signed_envelope::{Body, Envelope, LogicalGraphId, PayloadId, SUITE_ED25519};

const RAW: HashProfile = HashProfile::RawBlake3_256;
const GRAPH: LogicalGraphId = LogicalGraphId::new([0x62; 32]);

#[test]
fn optional_body_fields_roundtrip_and_are_covered_by_signature() {
    let key = SigningKey::from_bytes(&[11; 32]);
    let dispatch = ProfileDispatch::default();

    let first_body = Body {
        domain: "id/opt/test".to_string(),
        context: "tenant-a".to_string(),
        subject: None,
        graph: None,
        predecessor: None,
        signer_id: "alice".to_string(),
        key: key.verifying_key().to_bytes(),
        suite: SUITE_ED25519.to_string(),
        payload_id: PayloadId::of(RAW, b"first").unwrap(),
        payload_length: 5,
    };
    let first = Envelope::sign(first_body, b"first".to_vec(), &key).unwrap();
    let first_id = first.id(RAW).unwrap();

    let full_body = Body {
        domain: "id/opt/test".to_string(),
        context: "tenant-a".to_string(),
        subject: Some(ContentId::of_bytes(RAW, b"doc:42").unwrap()),
        graph: Some(GRAPH),
        predecessor: Some(first_id),
        signer_id: "alice".to_string(),
        key: key.verifying_key().to_bytes(),
        suite: SUITE_ED25519.to_string(),
        payload_id: PayloadId::of(RAW, b"second").unwrap(),
        payload_length: 6,
    };
    let full = Envelope::sign(full_body, b"second".to_vec(), &key).unwrap();
    full.verify(&dispatch).unwrap();
    let decoded = Envelope::decode(&full.canonical_bytes().unwrap()).unwrap();
    assert_eq!(decoded, full);
    assert_eq!(
        decoded.body.subject,
        Some(ContentId::of_bytes(RAW, b"doc:42").unwrap())
    );
    assert_eq!(decoded.body.graph, Some(GRAPH));
    assert_eq!(decoded.body.predecessor, Some(first_id));

    // Mutating any optional field invalidates the signature.
    let mut bad_subj = full.clone();
    bad_subj.body.subject = Some(ContentId::of_bytes(RAW, b"doc:99").unwrap());
    assert_eq!(
        bad_subj.verify(&dispatch).unwrap_err().class(),
        "bad_signature"
    );

    let mut bad_graph = full.clone();
    bad_graph.body.graph = None;
    assert_eq!(
        bad_graph.verify(&dispatch).unwrap_err().class(),
        "bad_signature"
    );

    let mut bad_pred = full;
    bad_pred.body.predecessor = None;
    assert_eq!(
        bad_pred.verify(&dispatch).unwrap_err().class(),
        "bad_signature"
    );
}
