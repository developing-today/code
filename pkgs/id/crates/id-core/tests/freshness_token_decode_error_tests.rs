#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    missing_docs,
    missing_debug_implementations
)]

use id_core::canonical_cbor::{Value, encode_canonical};
use id_core::freshness::{DecodeError, FreshnessToken};

#[test]
fn decode_rejects_non_canonical_and_truncated_bytes() {
    let err = FreshnessToken::decode(&[0xff, 0x00]).unwrap_err();
    assert!(matches!(err, DecodeError::NotCanonical(_)));
    assert!(format!("{err}").contains("not canonical CBOR"));
}

#[test]
fn decode_rejects_malformed_top_level_and_missing_fields() {
    let int_bytes = encode_canonical(&Value::UInt(42)).unwrap();
    let err = FreshnessToken::decode(&int_bytes).unwrap_err();
    assert!(matches!(err, DecodeError::Malformed(_)));
    assert!(format!("{err}").contains("malformed freshness token"));

    let empty_map = encode_canonical(&Value::Map(vec![])).unwrap();
    let err_empty = FreshnessToken::decode(&empty_map).unwrap_err();
    assert!(matches!(err_empty, DecodeError::Malformed(_)));
}

#[test]
fn decode_rejects_bad_view_id_length_and_unknown_input_kind() {
    let bad_view = Value::Map(vec![
        (Value::Text("view_id".into()), Value::Bytes(vec![1u8; 16])),
        (Value::Text("frontier".into()), Value::Map(vec![])),
        (Value::Text("issued_at".into()), Value::UInt(1)),
        (Value::Text("server".into()), Value::Bytes(vec![2u8; 32])),
        (Value::Text("signature".into()), Value::Bytes(vec![3u8; 64])),
    ]);
    let bytes = encode_canonical(&bad_view).unwrap();
    assert!(matches!(
        FreshnessToken::decode(&bytes),
        Err(DecodeError::Malformed(_))
    ));

    let bad_kind = Value::Map(vec![
        (Value::Text("view_id".into()), Value::Bytes(vec![1u8; 32])),
        (
            Value::Text("frontier".into()),
            Value::Map(vec![(
                Value::Text("x".into()),
                Value::Map(vec![(
                    Value::Text("kind".into()),
                    Value::Text("unknown".into()),
                )]),
            )]),
        ),
        (Value::Text("issued_at".into()), Value::UInt(1)),
        (Value::Text("server".into()), Value::Bytes(vec![2u8; 32])),
        (Value::Text("signature".into()), Value::Bytes(vec![3u8; 64])),
    ]);
    let bytes2 = encode_canonical(&bad_kind).unwrap();
    assert!(matches!(
        FreshnessToken::decode(&bytes2),
        Err(DecodeError::Malformed(_))
    ));
}
