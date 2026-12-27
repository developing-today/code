//! Integration tests pinning `MAX_TRIPLES` enforcement in
//! `id_core::graph::record::GraphRecord`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::canonical_cbor::{Value, encode_canonical};
use id_core::graph::record::{GraphRecord, MAX_TRIPLES, RecordError, SCHEMA_VERSION};
use id_core::graph::term::{Term, Triple};
use id_core::signed_envelope::LogicalGraphId;

#[test]
fn over_max_triples_is_rejected_on_both_encode_and_decode() {
    let t = Triple {
        subject: Term::typed(1, b"s".to_vec()),
        predicate: Term::typed(1, b"p".to_vec()),
        object: Term::typed(1, b"o".to_vec()),
    };
    let over = GraphRecord::new(LogicalGraphId::new([9; 32]), vec![t; MAX_TRIPLES + 1]);
    assert_eq!(
        over.to_value(),
        Err(RecordError::TooManyTriples(MAX_TRIPLES + 1))
    );
    assert_eq!(
        over.payload_bytes(),
        Err(RecordError::TooManyTriples(MAX_TRIPLES + 1))
    );

    let raw = Value::Map(vec![
        (Value::Text("v".to_owned()), Value::UInt(SCHEMA_VERSION)),
        (Value::Text("graph".to_owned()), Value::Bytes(vec![9; 32])),
        (
            Value::Text("triples".to_owned()),
            Value::Array(vec![Value::Null; MAX_TRIPLES + 1]),
        ),
    ]);
    let bytes = encode_canonical(&raw).unwrap();
    assert_eq!(
        GraphRecord::from_payload(&bytes),
        Err(RecordError::TooManyTriples(MAX_TRIPLES + 1))
    );
}
