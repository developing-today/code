#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_core::canonical_cbor::{CborError, decode_canonical};

#[test]
fn decode_canonical_rejects_invalid_utf8_in_text_string() {
    // Text string of length 2 containing invalid UTF-8 bytes 0xff 0xfe
    let raw = [0x62, 0xff, 0xfe];
    assert_eq!(decode_canonical(&raw), Err(CborError::InvalidUtf8));
}
