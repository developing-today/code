#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_core::canonical_cbor::{CborError, decode_canonical};

#[test]
fn decode_canonical_rejects_out_of_order_map_keys() {
    // Map(2): "b": 1, "a": 2 (out of canonical order)
    let raw = [0xa2, 0x61, b'b', 0x01, 0x61, b'a', 0x02];
    assert_eq!(decode_canonical(&raw), Err(CborError::KeysOutOfOrder));
}
