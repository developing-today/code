#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use id_core::hex::hex_encode;

#[test]
fn hex_encode_produces_lowercase_fixed_width_pairs() {
    assert_eq!(hex_encode(&[]), "");
    assert_eq!(
        hex_encode(&[0x00, 0x09, 0x0a, 0x0f, 0x10, 0xff]),
        "00090a0f10ff"
    );
    assert_eq!(hex_encode(b"id"), "6964");
}

#[test]
fn hex_encode_output_length_is_always_double_input() {
    let bytes: Vec<u8> = (0u8..=255).collect();
    let encoded = hex_encode(&bytes);
    assert_eq!(encoded.len(), 512);
    assert!(
        encoded
            .bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
    );
}
