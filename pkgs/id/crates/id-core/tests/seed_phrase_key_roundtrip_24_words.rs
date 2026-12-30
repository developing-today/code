//! Integration oracle verifying that `encode_key` produces a 24-word phrase
//! and `decode_key` recovers the exact 32-byte identity key.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_core::seed_phrase::{decode_key, encode_key};

#[test]
fn identity_key_round_trips_through_24_word_phrase() {
    let mut key = [0_u8; 32];
    for (i, slot) in key.iter_mut().enumerate() {
        *slot = u8::try_from(i).unwrap().wrapping_mul(13).wrapping_add(5);
    }
    let phrase = encode_key(&key).expect("encode key");
    assert_eq!(phrase.split_whitespace().count(), 24);
    assert_eq!(&decode_key(&phrase).expect("decode key")[..], &key[..]);
}
