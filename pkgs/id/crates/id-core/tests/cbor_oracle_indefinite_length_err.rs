#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_core::canonical_cbor::{CborError, decode_canonical};

#[test]
fn decode_canonical_rejects_indefinite_length_items() {
    // Indefinite array: 0x9f ... 0xff
    assert_eq!(
        decode_canonical(&[0x9f, 0xff]),
        Err(CborError::IndefiniteLength)
    );
    // Indefinite map: 0xbf ... 0xff
    assert_eq!(
        decode_canonical(&[0xbf, 0xff]),
        Err(CborError::IndefiniteLength)
    );
    // Indefinite byte string: 0x5f ... 0xff
    assert_eq!(
        decode_canonical(&[0x5f, 0xff]),
        Err(CborError::IndefiniteLength)
    );
}
