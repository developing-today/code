#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    missing_docs
)]

use id_core::iroh_hash::{BASE32_LEN, HEX_LEN, ParseHashError, parse_hash};
use iroh_blobs::Hash;

#[test]
fn parse_hash_accepts_hex_and_base32_and_rejects_malformed() {
    assert_eq!(HEX_LEN, 64);
    assert_eq!(BASE32_LEN, 52);

    let original = Hash::new(b"contract-payload");
    let hex_str = original.to_hex();
    let b32_str = original.to_string();

    assert_eq!(hex_str.len(), HEX_LEN);
    assert_eq!(b32_str.len(), BASE32_LEN);

    assert_eq!(parse_hash(&hex_str), Ok(original));
    assert_eq!(parse_hash(&b32_str), Ok(original));

    assert_eq!(parse_hash(""), Err(ParseHashError));
    assert_eq!(parse_hash("not-a-hash"), Err(ParseHashError));
}
