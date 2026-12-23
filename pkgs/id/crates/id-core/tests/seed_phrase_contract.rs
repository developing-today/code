#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    missing_docs
)]

use id_core::seed_phrase::{decode, decode_key, encode, encode_key};

#[test]
fn seed_phrase_encode_decode_key_round_trip() {
    let key = [0x42u8; 32];
    let phrase = encode_key(&key).expect("encode 32-byte key");
    assert_eq!(phrase.split_whitespace().count(), 24);

    let decoded = decode_key(&phrase).expect("decode 24-word phrase");
    assert_eq!(*decoded, key);
}

#[test]
fn seed_phrase_entropy_round_trip_and_invalid_phrase_rejection() {
    let entropy = [0x13u8; 16];
    let phrase = encode(&entropy).expect("encode 16-byte entropy");
    let decoded = decode(&phrase).expect("decode 12-word phrase");
    assert_eq!(decoded.as_slice(), &entropy);

    assert!(decode("not-a-valid-word-list").is_err());
}
