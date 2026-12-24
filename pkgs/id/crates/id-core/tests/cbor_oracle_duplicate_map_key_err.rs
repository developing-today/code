#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_core::canonical_cbor::{CborError, Value, decode_canonical, encode_canonical};

#[test]
fn canonical_cbor_rejects_duplicate_map_keys() {
    let dup = Value::Map(vec![
        (Value::Text("k".to_owned()), Value::UInt(1)),
        (Value::Text("k".to_owned()), Value::UInt(2)),
    ]);
    assert_eq!(encode_canonical(&dup), Err(CborError::DuplicateKey));

    // Hand-encoded map(2): "a": 1, "a": 2
    let raw = [0xa2, 0x61, b'a', 0x01, 0x61, b'a', 0x02];
    assert_eq!(decode_canonical(&raw), Err(CborError::DuplicateKey));
}
