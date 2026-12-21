#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_core::canonical_cbor::{CborError, decode_canonical};

#[test]
fn decode_canonical_rejects_non_shortest_integer_forms() {
    // 0 encoded with 1-byte argument (0x18 0x00) instead of 0x00
    assert_eq!(
        decode_canonical(&[0x18, 0x00]),
        Err(CborError::NonShortestForm)
    );
    // 255 encoded with 2-byte argument (0x19 0x00 0xff) instead of 0x18 0xff
    assert_eq!(
        decode_canonical(&[0x19, 0x00, 0xff]),
        Err(CborError::NonShortestForm)
    );
    // 65535 encoded with 4-byte argument
    assert_eq!(
        decode_canonical(&[0x1a, 0x00, 0x00, 0xff, 0xff]),
        Err(CborError::NonShortestForm)
    );
}
