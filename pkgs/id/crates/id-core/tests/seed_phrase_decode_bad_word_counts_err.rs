//! Integration oracle verifying that `seed_phrase::decode` rejects empty
//! input and word counts outside `{12, 15, 18, 21, 24}`.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_core::seed_phrase::decode;

#[test]
fn decode_rejects_empty_and_non_bip39_word_counts() {
    assert!(decode("").is_err());
    assert!(decode("   ").is_err());
    for count in [1_usize, 11, 13, 23, 25] {
        let phrase = std::iter::repeat_n("abandon", count)
            .collect::<Vec<_>>()
            .join(" ");
        assert!(decode(&phrase).is_err(), "count {count} must fail");
    }
}
