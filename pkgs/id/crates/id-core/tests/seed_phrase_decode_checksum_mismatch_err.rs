//! Integration oracle verifying that substituting the final word with another
//! valid wordlist word fails `decode_key` with a checksum mismatch error.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_core::seed_phrase::{decode_key, encode_key};

#[test]
fn altered_final_word_fails_checksum_verification() {
    let phrase = encode_key(&[0x11_u8; 32]).expect("encode key");
    let mut words: Vec<&str> = phrase.split_whitespace().collect();
    words[23] = if words[23] == "abandon" {
        "ability"
    } else {
        "abandon"
    };
    let err = decode_key(&words.join(" ")).expect_err("checksum mismatch must fail");
    assert!(err.to_string().contains("checksum mismatch"), "{err}");
}
