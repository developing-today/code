//! Integration tests pinning `GraphRecord::from_payload` rejections for
//! unknown fields, unsupported schema versions, and malformed fields.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::canonical_cbor::{CborError, Value, encode_canonical};
use id_core::graph::record::{GraphRecord, RecordError, SCHEMA_VERSION};

fn base_map() -> Vec<(Value, Value)> {
    vec![
        (Value::Text("v".to_owned()), Value::UInt(SCHEMA_VERSION)),
        (Value::Text("graph".to_owned()), Value::Bytes(vec![1; 32])),
        (Value::Text("triples".to_owned()), Value::Array(vec![])),
    ]
}

#[test]
fn non_map_unknown_field_unsupported_schema_and_bad_fields_reject() {
    let non_map = encode_canonical(&Value::Array(vec![])).unwrap();
    assert_eq!(
        GraphRecord::from_payload(&non_map),
        Err(RecordError::Field {
            field: "record",
            problem: "must be a map",
        })
    );

    let mut unknown = base_map();
    unknown.push((Value::Text("extra".to_owned()), Value::UInt(1)));
    let unknown_bytes = encode_canonical(&Value::Map(unknown)).unwrap();
    assert_eq!(
        GraphRecord::from_payload(&unknown_bytes),
        Err(RecordError::Cbor(CborError::UnknownCriticalField {
            field: "extra".to_owned(),
        }))
    );

    let mut bad_schema = base_map();
    bad_schema[0].1 = Value::UInt(SCHEMA_VERSION + 1);
    let bad_schema_bytes = encode_canonical(&Value::Map(bad_schema)).unwrap();
    assert_eq!(
        GraphRecord::from_payload(&bad_schema_bytes),
        Err(RecordError::UnsupportedSchema(SCHEMA_VERSION + 1))
    );

    let mut short_graph = base_map();
    short_graph[1].1 = Value::Bytes(vec![1; 31]);
    let short_graph_bytes = encode_canonical(&Value::Map(short_graph)).unwrap();
    assert_eq!(
        GraphRecord::from_payload(&short_graph_bytes),
        Err(RecordError::Field {
            field: "graph",
            problem: "must be 32 bytes",
        })
    );

    let mut missing_triples = base_map();
    missing_triples.pop();
    let missing_triples_bytes = encode_canonical(&Value::Map(missing_triples)).unwrap();
    assert_eq!(
        GraphRecord::from_payload(&missing_triples_bytes),
        Err(RecordError::Field {
            field: "triples",
            problem: "is missing",
        })
    );
}
