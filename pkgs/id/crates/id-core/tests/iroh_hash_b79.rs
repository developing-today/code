#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_core::iroh_hash::{BASE32_LEN, HEX_LEN, parse_hash};
use iroh_blobs::Hash;

#[test]
fn parses_hex_and_base32_representations_equivalently() {
    let expected = Hash::new(b"batch79-hash-payload");
    let hex_str = expected.to_hex();
    let b32_str = expected.to_string();

    assert_eq!(hex_str.len(), HEX_LEN);
    assert_eq!(b32_str.len(), BASE32_LEN);

    assert_eq!(parse_hash(&hex_str).unwrap(), expected);
    assert_eq!(parse_hash(&b32_str).unwrap(), expected);
    assert_eq!(parse_hash(&format!("  {hex_str}\n")).unwrap(), expected);
}

#[test]
fn rejects_empty_and_malformed_hashes() {
    assert!(parse_hash("").is_err());
    assert!(parse_hash("not-a-hash").is_err());
    assert!(parse_hash(&"0".repeat(HEX_LEN - 1)).is_err());
    assert!(parse_hash(&"z".repeat(HEX_LEN)).is_err());
}
