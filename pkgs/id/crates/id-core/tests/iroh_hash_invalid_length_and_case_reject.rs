#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::error::Error;

use id_core::iroh_hash::{BASE32_LEN, HEX_LEN, ParseHashError, parse_hash};
use iroh_blobs::Hash;

#[test]
fn parse_hash_rejects_bad_lengths_uppercase_hex_and_invalid_alphabets_without_panicking() {
    let hex = Hash::new(b"abc").to_string();
    let over_hex = format!("{hex}0");
    let bad_hex_chars = "g".repeat(HEX_LEN);
    let bad_b32_chars = "1".repeat(BASE32_LEN);

    for bad in [
        "",
        "short",
        &hex[..63],
        over_hex.as_str(),
        &hex.to_ascii_uppercase(),
        bad_hex_chars.as_str(),
        bad_b32_chars.as_str(),
    ] {
        assert_eq!(parse_hash(bad), Err(ParseHashError), "{bad:?}");
    }

    let err = ParseHashError;
    assert!(err.to_string().contains("64 hex"), "{err}");
    assert!(err.to_string().contains("52 base32"), "{err}");
    assert!(err.source().is_none());
}
