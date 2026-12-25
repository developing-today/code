#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_core::canonical_cbor::{Value, decode_canonical, encode_canonical};

#[test]
fn canonical_cbor_roundtrips_all_closed_model_variants() {
    let samples = vec![
        Value::Null,
        Value::Bool(false),
        Value::Bool(true),
        Value::UInt(0),
        Value::UInt(23),
        Value::UInt(24),
        Value::UInt(u64::from(u16::MAX) + 1),
        Value::UInt(u64::MAX),
        Value::Int(-1),
        Value::Int(-24),
        Value::Int(-25),
        Value::Int(i64::MIN),
        Value::Bytes(vec![0x00, 0x7f, 0xff]),
        Value::Text("canonical-utf8".to_owned()),
        Value::Array(vec![Value::UInt(1), Value::Bool(true), Value::Null]),
    ];
    for val in samples {
        let encoded = encode_canonical(&val).unwrap();
        let decoded = decode_canonical(&encoded).unwrap();
        assert_eq!(decoded, val);
    }
}
