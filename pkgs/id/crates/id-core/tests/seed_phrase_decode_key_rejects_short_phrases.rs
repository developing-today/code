//! Integration oracle verifying that valid 12-, 15-, 18-, and 21-word BIP39
//! phrases pass `decode` but are rejected by `decode_key`.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_core::seed_phrase::{decode, decode_key, encode};

#[test]
fn sub_32_byte_phrases_decode_as_entropy_but_fail_decode_key() {
    for len in [16_usize, 20, 24, 28] {
        let entropy = vec![0x3c_u8; len];
        let phrase = encode(&entropy).expect("encode short entropy");
        assert!(decode(&phrase).is_ok());
        assert!(
            decode_key(&phrase).is_err(),
            "{len}-byte phrase must not decode as key"
        );
    }
}
