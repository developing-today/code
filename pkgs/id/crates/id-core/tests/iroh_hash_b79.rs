#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_core::iroh_hash::{BASE32_LEN, HEX_LEN, parse_hash};
use iroh_blobs::Hash;

/// RFC 4648 base32 (unpadded, uppercase) of `bytes` — the base32 text
/// form of a hash, which Iroh's `Hash` no longer renders itself (its
/// `Display` is the hex form; see the `iroh_hash` module tests).
fn base32_nopad(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 32] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ234567";
    let mut out = String::new();
    for chunk in bytes.chunks(5) {
        let mut buf = [0u8; 5];
        buf[..chunk.len()].copy_from_slice(chunk);
        let n = u64::from_be_bytes([0, 0, 0, buf[0], buf[1], buf[2], buf[3], buf[4]]);
        let chars = (chunk.len() * 8).div_ceil(5);
        for i in 0..chars {
            out.push(ALPHABET[((n >> (35 - 5 * i)) & 31) as usize] as char);
        }
    }
    out
}

#[test]
fn parses_hex_and_base32_representations_equivalently() {
    let expected = Hash::new(b"batch79-hash-payload");
    let hex_str = expected.to_string();
    let b32_str = base32_nopad(expected.as_bytes());

    assert_eq!(hex_str.len(), HEX_LEN);
    assert_eq!(b32_str.len(), BASE32_LEN);

    assert_eq!(parse_hash(&hex_str).unwrap(), expected);
    assert_eq!(parse_hash(&b32_str).unwrap(), expected);
    // No trimming: only the two exact lengths parse, by design.
    assert!(parse_hash(&format!("  {hex_str}\n")).is_err());
}

#[test]
fn rejects_empty_and_malformed_hashes() {
    assert!(parse_hash("").is_err());
    assert!(parse_hash("not-a-hash").is_err());
    assert!(parse_hash(&"0".repeat(HEX_LEN - 1)).is_err());
    assert!(parse_hash(&"z".repeat(HEX_LEN)).is_err());
}
