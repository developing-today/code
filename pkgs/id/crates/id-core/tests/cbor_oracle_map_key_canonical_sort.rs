#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_core::canonical_cbor::{Value, decode_canonical, encode_canonical};

#[test]
fn canonical_cbor_sorts_map_keys_by_encoded_bytes() {
    let unsorted = Value::Map(vec![
        (Value::Text("bb".to_owned()), Value::UInt(2)),
        (Value::Text("a".to_owned()), Value::UInt(1)),
        (Value::Text("aa".to_owned()), Value::UInt(3)),
    ]);
    let encoded = encode_canonical(&unsorted).unwrap();
    let decoded = decode_canonical(&encoded).unwrap();
    let expected = Value::Map(vec![
        (Value::Text("a".to_owned()), Value::UInt(1)),
        (Value::Text("aa".to_owned()), Value::UInt(3)),
        (Value::Text("bb".to_owned()), Value::UInt(2)),
    ]);
    assert_eq!(decoded, expected);
}
