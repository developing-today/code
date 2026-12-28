//! Spec-derived test table: Panic-free Iroh hash text parsing (issue #20793).
//!
//! Contract source: `pkgs/id/crates/id-core/src/iroh_hash.rs`.
//!
//! - `HEX_LEN == 64` and `BASE32_LEN == 52`.
//! - `parse_hash(text)` rejects any input whose byte length is neither 64 nor
//!   52 with `Err(ParseHashError)` without panicking (avoiding the base32
//!   decoder panic in `iroh_blobs::Hash::from_str`).
//! - Valid 64-character lowercase hex strings parse cleanly and round-trip
//!   via `to_hex()`.
//! - Invalid characters at length 64 or length 52 return `Err(ParseHashError)`.
//!
//! Coverage statement: covers length constants, `ParseHashError` display text,
//! valid 64-char hex parsing/roundtrip, panic-free rejection across boundary
//! and non-standard lengths, and invalid-alphabet refusal at exact lengths.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::iroh_hash::{BASE32_LEN, HEX_LEN, ParseHashError, parse_hash};

#[test]
fn iroh_hash_constants_and_valid_hex_table() {
    assert_eq!(HEX_LEN, 64);
    assert_eq!(BASE32_LEN, 52);
    assert_eq!(
        ParseHashError.to_string(),
        "not a hash: expected 64 hex or 52 base32 characters"
    );

    let valid_hex = [
        "0".repeat(64),
        "f".repeat(64),
        "0123456789abcdef".repeat(4),
    ];

    for hex in &valid_hex {
        let hash = parse_hash(hex).expect("valid 64-char lowercase hex");
        assert_eq!(hash.to_hex().as_str(), hex.as_str());
    }
}

#[test]
fn iroh_hash_panic_free_refusal_table() {
    let invalid_lengths: &[usize] = &[0, 1, 7, 32, 51, 53, 63, 65, 128];
    for &len in invalid_lengths {
        let s = "a".repeat(len);
        assert_eq!(
            parse_hash(&s),
            Err(ParseHashError),
            "length {len} must fail cleanly without panicking"
        );
    }

    let invalid_content = [
        ("g".repeat(64), "64 chars with non-hex 'g'"),
        ("!".repeat(52), "52 chars with non-base32 '!'"),
        (format!("{}z", "0".repeat(63)), "64 chars with trailing 'z'"),
    ];

    for (input, note) in &invalid_content {
        assert_eq!(parse_hash(input), Err(ParseHashError), "{note}");
    }
}
