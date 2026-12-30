//! Integration tests pinning `id_core::graph::record::{GraphRecord, open}`
//! sign/open round-trip, assertion provenance, and reference ordering.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_core::graph::record::{GraphRecord, open};
use id_core::graph::term::{ObjectRef, Term, Triple};
use id_core::hash_profile::ProfileDispatch;
use id_core::id_shape::{ContentId, HashProfile};
use id_core::signed_envelope::{EnvelopeId, LogicalGraphId};

const fn env_id(byte: u8) -> EnvelopeId {
    EnvelopeId::from_content_id(ContentId::new(HashProfile::RawBlake3_256, [byte; 32]))
}

#[test]
fn sign_open_assertions_and_references_preserve_signed_order() {
    let key = SigningKey::from_bytes(&[7; 32]);
    let graph = LogicalGraphId::new([0xaa; 32]);
    let src = env_id(1);
    let obj_a = ObjectRef::Envelope(env_id(2));
    let obj_b = ObjectRef::Content(ContentId::new(HashProfile::RawBlake3_256, [3; 32]));

    let t0 = Triple {
        subject: Term::Object(obj_a),
        predicate: Term::typed(1, b"links".to_vec()),
        object: Term::Object(obj_b),
    };
    let t1 = Triple {
        subject: Term::Object(obj_b),
        predicate: Term::typed(1, b"label".to_vec()),
        object: Term::typed(1, b"leaf".to_vec()),
    };

    let record = GraphRecord {
        graph,
        triples: vec![t0.clone(), t1.clone()],
        source_record: Some(src),
    };
    let refs: Vec<ObjectRef> = record.references().collect();
    assert_eq!(refs, vec![ObjectRef::Envelope(src), obj_a, obj_b, obj_b]);

    let signed = record.sign("ctx/v1", "alice", &key).unwrap();
    let opened = open(signed.envelope.clone(), &ProfileDispatch::default()).unwrap();
    assert_eq!(opened.id, signed.id);
    assert_eq!(opened.record, record);

    let assertions: Vec<_> = opened.assertions().collect();
    assert_eq!(assertions.len(), 2);
    assert_eq!(assertions[0].record, opened.id);
    assert_eq!(assertions[0].index, 0);
    assert_eq!(assertions[0].graph, graph);
    assert_eq!(assertions[0].triple, &t0);
    assert_eq!(assertions[0].source_record, Some(src));
    assert_eq!(assertions[1].index, 1);
    assert_eq!(assertions[1].triple, &t1);
}
