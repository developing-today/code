#![cfg(feature = "web")]
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::qr::{EcLevel, decode_matrix, encode_with_ec};

#[test]
fn decode_matrix_handles_numeric_alnum_byte_and_high_version_blocks() {
    let long_byte = "0123456789abcdef".repeat(16); // 256 bytes -> Version >= 10
    let long_alnum = "ABC123-./:$%*+ ".repeat(20); // 300 chars -> Version >= 10
    let samples = [
        "7",
        "42",
        "123",
        "01234567890123",
        "A",
        "AB",
        "HELLO $%*+-./:",
        "UTF-8 🚀 café 日本語",
        long_byte.as_str(),
        long_alnum.as_str(),
    ];
    for sample in samples {
        for ec in [EcLevel::L, EcLevel::M, EcLevel::Q, EcLevel::H] {
            let m = encode_with_ec(sample, ec).unwrap();
            assert_eq!(decode_matrix(&m.modules, m.size).unwrap(), sample);
        }
    }
}
