//! Integration contract tests for `id_worlds::world_session` (Batch 78, Refs #10192).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use id_worlds::world_session::{MAX_FRAME_BYTES, decode_hex, encode_hex};

#[test]
fn hex_encode_decode_roundtrip_and_bounds() {
    assert!(MAX_FRAME_BYTES > 0);
    assert_eq!(encode_hex(&[]), "");
    assert_eq!(decode_hex(""), Some(Vec::new()));

    let bytes = [0x00u8, 0x0f, 0xab, 0xcd, 0xff];
    let encoded = encode_hex(&bytes);
    assert_eq!(encoded, "000fabcdff");
    assert_eq!(decode_hex(&encoded), Some(bytes.to_vec()));
    assert_eq!(decode_hex("000FABCDFF"), Some(bytes.to_vec()));

    // Odd length and invalid hex digits must return None.
    assert_eq!(decode_hex("abc"), None);
    assert_eq!(decode_hex("zzzz"), None);
    assert_eq!(decode_hex("0g"), None);
}
