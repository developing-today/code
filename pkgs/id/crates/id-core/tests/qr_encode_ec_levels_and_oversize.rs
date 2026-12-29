#![cfg(feature = "web")]
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::qr::{EcLevel, decode_matrix, encode, encode_with_ec};

#[test]
fn encode_defaults_to_ec_m_and_supports_all_ec_levels() {
    let m_default = encode("ec-test").unwrap();
    let m_m = encode_with_ec("ec-test", EcLevel::M).unwrap();
    assert_eq!(m_default, m_m);
    assert_eq!(m_default.ec, EcLevel::M);

    for ec in [EcLevel::L, EcLevel::M, EcLevel::Q, EcLevel::H] {
        let m = encode_with_ec("payload-123", ec).unwrap();
        assert_eq!(m.ec, ec);
        assert_eq!(m.size, 17 + 4 * usize::from(m.version));
        assert_eq!(decode_matrix(&m.modules, m.size).unwrap(), "payload-123");
    }

    let empty = encode("").unwrap();
    assert_eq!(decode_matrix(&empty.modules, empty.size).unwrap(), "");
}

#[test]
fn encode_rejects_payload_exceeding_version_40_capacity() {
    let huge = "x".repeat(4096);
    assert!(encode(&huge).is_err());
    assert!(encode_with_ec(&huge, EcLevel::L).is_err());
}
