#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    missing_docs
)]

use id_core::iroh_hash::{BASE32_LEN, HEX_LEN, ParseHashError, parse_hash};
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
fn parse_hash_accepts_hex_and_base32_and_rejects_malformed() {
    assert_eq!(HEX_LEN, 64);
    assert_eq!(BASE32_LEN, 52);

    let original = Hash::new(b"contract-payload");
    let hex_str = original.to_string();
    let b32_str = base32_nopad(original.as_bytes());

    assert_eq!(hex_str.len(), HEX_LEN);
    assert_eq!(b32_str.len(), BASE32_LEN);

    assert_eq!(parse_hash(&hex_str), Ok(original));
    assert_eq!(parse_hash(&b32_str), Ok(original));

    assert_eq!(parse_hash(""), Err(ParseHashError));
    assert_eq!(parse_hash("not-a-hash"), Err(ParseHashError));
}
