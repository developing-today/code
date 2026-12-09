//! Integration tests pinning `id_core::graph::record::GraphRecord` canonical
//! CBOR payload encoding and decoding round-trips.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::graph::record::GraphRecord;
use id_core::graph::term::{Term, Triple};
use id_core::id_shape::{ContentId, HashProfile};
use id_core::signed_envelope::{EnvelopeId, LogicalGraphId};

#[test]
fn empty_and_sourced_records_roundtrip_exact_canonical_payload_bytes() {
    let graph = LogicalGraphId::new([0x12; 32]);
    let empty = GraphRecord::new(graph, vec![]);
    let empty_bytes = empty.payload_bytes().unwrap();
    assert_eq!(GraphRecord::from_payload(&empty_bytes).unwrap(), empty);

    let source = EnvelopeId::from_content_id(ContentId::new(
        HashProfile::RawBlake3_256,
        [0x34; 32],
    ));
    let sourced = GraphRecord {
        graph,
        triples: vec![Triple {
            subject: Term::typed(1, b"s".to_vec()),
            predicate: Term::typed(1, b"p".to_vec()),
            object: Term::typed(1, b"o".to_vec()),
        }],
        source_record: Some(source),
    };
    let bytes = sourced.payload_bytes().unwrap();
    let decoded = GraphRecord::from_payload(&bytes).unwrap();
    assert_eq!(decoded, sourced);
    assert_eq!(decoded.payload_bytes().unwrap(), bytes);
}
