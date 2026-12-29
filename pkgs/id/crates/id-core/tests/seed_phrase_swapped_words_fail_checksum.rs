//! Integration oracle verifying that swapping two distinct words in a 24-word
//! identity key phrase fails checksum verification.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_core::seed_phrase::{decode_key, encode_key};

#[test]
fn swapping_two_distinct_words_fails_decode_key() {
    let mut key = [0_u8; 32];
    for (i, b) in key.iter_mut().enumerate() {
        *b = u8::try_from(i).unwrap().wrapping_mul(19).wrapping_add(1);
    }
    let phrase = encode_key(&key).expect("encode key");
    let mut words: Vec<&str> = phrase.split_whitespace().collect();
    let other = (1..words.len())
        .find(|&idx| words[idx] != words[0])
        .expect("distinct word exists");
    words.swap(0, other);
    assert!(decode_key(&words.join(" ")).is_err());
}
