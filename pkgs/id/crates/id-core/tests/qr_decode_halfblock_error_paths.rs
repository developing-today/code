#![cfg(feature = "web")]
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::qr::decode_halfblock;

#[test]
fn decode_halfblock_rejects_malformed_inputs() {
    assert!(decode_halfblock("").is_err());
    assert!(decode_halfblock("\n").is_err());
    // Ragged row width.
    assert!(decode_halfblock("████\n██").is_err());
    // Unexpected character / ANSI escape.
    assert!(decode_halfblock("██A█").is_err());
    assert!(decode_halfblock("\x1b[0m").is_err());
    // No dark modules.
    assert!(decode_halfblock("    \n    ").is_err());
    // Non-square dark bounding box (3x2).
    assert!(decode_halfblock("███").is_err());
}
