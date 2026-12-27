#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::canonical_cbor::Value;
use id_core::graph::term::{KIND_CONTENT, KIND_TYPED, Term, TermError};

#[test]
fn non_array_wrong_arity_and_wrong_item_types_are_malformed() {
    let cases = vec![
        Value::UInt(0),
        Value::Array(vec![]),
        Value::Array(vec![Value::UInt(0), Value::UInt(1)]),
        Value::Array(vec![
            Value::UInt(0),
            Value::UInt(1),
            Value::Bytes(vec![]),
            Value::UInt(2),
        ]),
        Value::Array(vec![
            Value::Text("0".to_owned()),
            Value::UInt(1),
            Value::Bytes(vec![]),
        ]),
        Value::Array(vec![
            Value::UInt(KIND_TYPED),
            Value::Text("tag".to_owned()),
            Value::Bytes(vec![]),
        ]),
        Value::Array(vec![
            Value::UInt(KIND_TYPED),
            Value::UInt(1),
            Value::Text("not-bytes".to_owned()),
        ]),
        Value::Array(vec![
            Value::UInt(KIND_CONTENT),
            Value::UInt(1),
            Value::Bytes(vec![0u8; 32]),
        ]),
        Value::Array(vec![
            Value::UInt(KIND_CONTENT),
            Value::Text("raw-blake3-256".to_owned()),
            Value::Text("not-bytes".to_owned()),
        ]),
    ];

    for val in cases {
        let err = Term::from_value(&val).unwrap_err();
        assert!(matches!(err, TermError::Malformed { .. }), "got {err:?}");
        assert_eq!(err.class(), "malformed");
    }
}
