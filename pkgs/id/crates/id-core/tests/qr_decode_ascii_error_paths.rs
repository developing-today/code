#![cfg(feature = "web")]
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::qr::decode_ascii;

#[test]
fn decode_ascii_rejects_malformed_inputs() {
    assert!(decode_ascii("").is_err());
    // Odd byte length.
    assert!(decode_ascii("###").is_err());
    // Ragged line widths.
    assert!(decode_ascii("####\n##").is_err());
    // Invalid cell pair.
    assert!(decode_ascii("#   ").is_err());
    assert!(decode_ascii("XX  ").is_err());
    // No dark modules.
    assert!(decode_ascii("    \n    ").is_err());
    // Non-square dark bounding box (2x1).
    assert!(decode_ascii("####").is_err());
}
