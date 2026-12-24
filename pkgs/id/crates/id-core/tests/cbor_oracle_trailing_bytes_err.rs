#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_core::canonical_cbor::{CborError, decode_canonical};

#[test]
fn decode_canonical_rejects_trailing_bytes() {
    // Valid UInt(1) followed by an extra 0x00 byte
    assert_eq!(
        decode_canonical(&[0x01, 0x00]),
        Err(CborError::TrailingBytes)
    );
}
