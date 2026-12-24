//! Integration oracle verifying that an unknown word fails `decode_key` by
//! naming its 1-based position only and never echoing the supplied token.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_core::seed_phrase::{decode_key, encode_key};

#[test]
fn unknown_word_error_names_position_and_redacts_token() {
    let phrase = encode_key(&[0x5a_u8; 32]).expect("encode key");
    let mut words: Vec<&str> = phrase.split_whitespace().collect();
    words[5] = "notawordtoken";
    let err = decode_key(&words.join(" "))
        .expect_err("unknown word must fail")
        .to_string();
    assert!(err.contains("word 6"), "{err}");
    assert!(!err.contains("notawordtoken"), "{err}");
}
