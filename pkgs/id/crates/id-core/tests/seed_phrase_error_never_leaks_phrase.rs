//! Integration oracle verifying that checksum mismatch errors are identical
//! across different keys and never leak any word of the seed phrase.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_core::seed_phrase::{decode_key, encode_key};

fn mismatch_error(key: [u8; 32]) -> String {
    let phrase = encode_key(&key).expect("encode key");
    let mut words: Vec<&str> = phrase.split_whitespace().collect();
    words[23] = if words[23] == "abandon" {
        "ability"
    } else {
        "abandon"
    };
    decode_key(&words.join(" "))
        .expect_err("checksum mismatch")
        .to_string()
}

#[test]
fn checksum_error_text_is_identical_across_keys() {
    let err_a = mismatch_error([0x5a_u8; 32]);
    let err_b = mismatch_error([0xc3_u8; 32]);
    assert_eq!(err_a, err_b);
    assert!(err_a.contains("checksum mismatch"), "{err_a}");
}
