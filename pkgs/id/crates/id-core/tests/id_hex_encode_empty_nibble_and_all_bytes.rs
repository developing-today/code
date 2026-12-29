#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::hex::hex_encode;

#[test]
fn hex_encode_handles_empty_nibbles_and_all_256_bytes() {
    assert_eq!(hex_encode(&[]), "");
    assert_eq!(
        hex_encode(&[0x00, 0x09, 0x0a, 0x0f, 0x10, 0xab, 0xff]),
        "00090a0f10abff"
    );

    let all: Vec<u8> = (0u8..=255u8).collect();
    let encoded = hex_encode(&all);
    assert_eq!(encoded.len(), 512);
    assert!(
        encoded
            .bytes()
            .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
    );
    assert!(encoded.starts_with("00010203"));
    assert!(encoded.ends_with("fcfdfeff"));
}
