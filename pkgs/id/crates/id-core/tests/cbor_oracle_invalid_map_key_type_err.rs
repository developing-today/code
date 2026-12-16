#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_core::canonical_cbor::{CborError, Value, decode_canonical, encode_canonical};

#[test]
fn canonical_cbor_rejects_bytes_or_bool_map_keys() {
    let bad = Value::Map(vec![(Value::Bytes(vec![1, 2]), Value::UInt(1))]);
    assert_eq!(encode_canonical(&bad), Err(CborError::InvalidMapKey));

    // Map(1): true -> 1
    let raw = [0xa1, 0xf5, 0x01];
    assert_eq!(decode_canonical(&raw), Err(CborError::InvalidMapKey));
}
