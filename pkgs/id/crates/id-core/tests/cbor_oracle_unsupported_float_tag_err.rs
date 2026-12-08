#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_core::canonical_cbor::{CborError, decode_canonical};

#[test]
fn decode_canonical_rejects_floats_and_tags() {
    // IEEE 754 float16 (0xf9 0x00 0x00)
    assert_eq!(
        decode_canonical(&[0xf9, 0x00, 0x00]),
        Err(CborError::UnsupportedType { byte: 0xf9 })
    );
    // Semantic tag 0 (0xc0 0x60)
    assert_eq!(
        decode_canonical(&[0xc0, 0x60]),
        Err(CborError::UnsupportedType { byte: 0xc0 })
    );
}
