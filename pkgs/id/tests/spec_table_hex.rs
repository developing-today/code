//! Spec-derived test table: Lower-case hex encoding (issue #20793).
//!
//! Contract source: `pkgs/id/crates/id-core/src/hex.rs` (#3447, #4409).
//!
//! - `hex_encode(bytes)` produces lower-case ASCII hexadecimal (`0-9`, `a-f`),
//!   two characters per input byte, high nibble first then low nibble.
//!
//! Coverage statement: covers empty input, all 16 nibble symbols (`0..=f`),
//! boundary bytes (`0x00`, `0x0f`, `0x10`, `0x7f`, `0x80`, `0xff`), multi-byte
//! sequences, exact `2 * bytes.len()` output length, and strict lowercase
//! ASCII hex character invariants.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::hex::hex_encode;

#[test]
fn hex_encode_known_vectors_table() {
    let rows: &[(&[u8], &str, &str)] = &[
        (b"", "", "empty slice"),
        (&[0x00], "00", "zero byte"),
        (&[0x0f], "0f", "max low nibble"),
        (&[0x10], "10", "min nonzero high nibble"),
        (&[0x7f], "7f", "max signed i8"),
        (&[0x80], "80", "min high-bit byte"),
        (&[0xff], "ff", "max byte"),
        (
            &[0x01, 0x23, 0x45, 0x67, 0x89, 0xab, 0xcd, 0xef],
            "0123456789abcdef",
            "all 16 lowercase hex digits in order",
        ),
        (
            &[0xfe, 0xdc, 0xba, 0x98, 0x76, 0x54, 0x32, 0x10],
            "fedcba9876543210",
            "all 16 lowercase hex digits reversed",
        ),
    ];

    for &(input, expected, note) in rows {
        let got = hex_encode(input);
        assert_eq!(got, expected, "{note}");
        assert_eq!(got.len(), input.len() * 2, "{note}: exact 2x length");
        assert!(
            got.bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)),
            "{note}: strictly lowercase ASCII hex"
        );
    }
}

#[test]
fn hex_encode_all_256_byte_values_table() {
    let all: Vec<u8> = (0u8..=255).collect();
    let encoded = hex_encode(&all);
    assert_eq!(encoded.len(), 512);
    for byte in 0u8..=255 {
        let start = usize::from(byte) * 2;
        assert_eq!(&encoded[start..start + 2], format!("{byte:02x}"));
    }
}
