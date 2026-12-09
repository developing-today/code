//! Integration tests pinning `GraphRecord::check_not_self_referential`
//! rejecting self-referencing `source_record`, envelope terms, and payload hashes.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::graph::record::{GraphRecord, RECORD_ID_PROFILE, RecordError};
use id_core::graph::term::{ObjectRef, Term, Triple};
use id_core::id_shape::{ContentId, HashProfile};
use id_core::signed_envelope::{EnvelopeId, LogicalGraphId};

#[test]
fn self_reference_via_source_envelope_or_payload_content_id_is_rejected() {
    let graph = LogicalGraphId::new([0x42; 32]);
    let own = EnvelopeId::from_content_id(ContentId::new(
        HashProfile::RawBlake3_256,
        [0x55; 32],
    ));

    let via_source = GraphRecord {
        graph,
        triples: vec![],
        source_record: Some(own),
    };
    let bytes = via_source.payload_bytes().unwrap();
    assert_eq!(
        via_source.check_not_self_referential(&own, &bytes),
        Err(RecordError::SelfReference)
    );

    let via_triple = GraphRecord::new(
        graph,
        vec![Triple {
            subject: Term::Object(ObjectRef::Envelope(own)),
            predicate: Term::typed(1, b"self".to_vec()),
            object: Term::typed(1, b"x".to_vec()),
        }],
    );
    let bytes = via_triple.payload_bytes().unwrap();
    assert_eq!(
        via_triple.check_not_self_referential(&own, &bytes),
        Err(RecordError::SelfReference)
    );

    // Payload ContentId referenced inside a triple.
    let fake_payload = b"fixed-payload-bytes";
    let payload_cid = ContentId::of_bytes(RECORD_ID_PROFILE, fake_payload).unwrap();
    let via_payload = GraphRecord::new(
        graph,
        vec![Triple {
            subject: Term::typed(1, b"a".to_vec()),
            predicate: Term::typed(1, b"b".to_vec()),
            object: Term::Object(ObjectRef::Content(payload_cid)),
        }],
    );
    assert_eq!(
        via_payload.check_not_self_referential(&own, fake_payload),
        Err(RecordError::SelfReference)
    );
}
