//! Integration oracle verifying that `decode_key` folds ASCII uppercase and
//! collapses mixed tabs, newlines, and repeated spaces.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_core::seed_phrase::{decode_key, encode_key};

#[test]
fn decode_key_accepts_uppercase_and_irregular_whitespace() {
    let key = [0x2b_u8; 32];
    let phrase = encode_key(&key).expect("encode key");
    let messy = format!("\n  \t{}  \r\n", phrase.to_uppercase().replace(' ', " \t "));
    assert_eq!(&decode_key(&messy).expect("decode messy")[..], &key[..]);
}
