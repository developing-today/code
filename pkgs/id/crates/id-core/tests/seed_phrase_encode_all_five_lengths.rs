//! Integration oracle verifying `seed_phrase::encode` and `decode` across
//! all five BIP39 entropy lengths (16, 20, 24, 28, 32 bytes).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_core::seed_phrase::{decode, encode};

#[test]
fn all_five_bip39_lengths_round_trip_with_expected_word_counts() {
    for (byte_len, expected_words) in [(16_usize, 12_usize), (20, 15), (24, 18), (28, 21), (32, 24)]
    {
        let entropy: Vec<u8> = (0..byte_len)
            .map(|i| u8::try_from(i).unwrap().wrapping_mul(7))
            .collect();
        let phrase = encode(&entropy).expect("encode entropy");
        assert_eq!(phrase.split_whitespace().count(), expected_words);
        assert_eq!(&decode(&phrase).expect("decode entropy")[..], &entropy[..]);
    }
}
