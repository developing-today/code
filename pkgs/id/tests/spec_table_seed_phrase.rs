//! Spec-derived test table: `seed_phrase` BIP39 entropy lengths,
//! deterministic round-trip, paste normalization, strict rejection,
//! secret-word redaction, and 32-byte identity key helpers.
//!
//! Workstream: #20793 (Epic #20785; Refs #2381, #15629).
//! Source contract: `pkgs/id/crates/id-core/src/seed_phrase.rs:1-130`.
//!
//! Coverage statement:
//! - Covered: all five BIP39 entropy byte lengths (16, 20, 24, 28, 32) and
//!   their exact word counts (12, 15, 18, 21, 24), determinism, whitespace
//!   and case folding on decode, invalid entropy length rejection, invalid
//!   word count rejection, unknown word rejection with position-only error
//!   reporting (no secret word text leaked), checksum mismatch rejection,
//!   and `encode_key` / `decode_key` 32-byte contract.
//! - Not covered: memory-zeroization side-channel inspection at drop time.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::seed_phrase::{decode, decode_key, encode, encode_key};

#[test]
fn spec_table_seed_phrase_valid_lengths_and_normalization() {
    let table: [(&str, usize, usize); 5] = [
        ("128_bit_12_words", 16, 12),
        ("160_bit_15_words", 20, 15),
        ("192_bit_18_words", 24, 18),
        ("224_bit_21_words", 28, 21),
        ("256_bit_24_words", 32, 24),
    ];

    for (label, byte_len, expected_words) in table {
        let entropy: Vec<u8> = (0..byte_len)
            .map(|i| (i as u8).wrapping_mul(17).wrapping_add(3))
            .collect();
        let phrase = encode(&entropy).unwrap();
        let again = encode(&entropy).unwrap();
        assert_eq!(phrase, again, "{label}: deterministic encode");

        let words: Vec<&str> = phrase.split(' ').collect();
        assert_eq!(words.len(), expected_words, "{label}: word count");

        let decoded = decode(&phrase).unwrap();
        assert_eq!(
            decoded.as_slice(),
            entropy.as_slice(),
            "{label}: round trip"
        );

        // Mixed case and arbitrary whitespace runs normalize cleanly on decode.
        let messy = format!("  {}\n\t ", words.join("   \t ").to_uppercase());
        let decoded_messy = decode(&messy).unwrap();
        assert_eq!(
            decoded_messy.as_slice(),
            entropy.as_slice(),
            "{label}: messy paste round trip"
        );
    }
}

#[test]
fn spec_table_seed_phrase_invalid_entropy_lengths_rejected() {
    for bad_len in [0usize, 1, 15, 17, 19, 23, 31, 33, 64] {
        let entropy = vec![0x5a_u8; bad_len];
        assert!(
            encode(&entropy).is_err(),
            "length {bad_len} must be rejected"
        );
    }
}

#[test]
fn spec_table_seed_phrase_decode_refusals_and_redaction() {
    let valid_12 = encode(&[0x11_u8; 16]).unwrap();
    let valid_words: Vec<&str> = valid_12.split_whitespace().collect();

    // Invalid word counts are rejected.
    let bad_counts: Vec<(&str, String)> = vec![
        ("empty", String::new()),
        ("1_word", valid_words[0].to_owned()),
        ("11_words", valid_words[..11].join(" ")),
        ("13_words", format!("{valid_12} {}", valid_words[0])),
    ];
    for (label, phrase) in bad_counts {
        assert!(decode(&phrase).is_err(), "{label}: must reject");
    }

    // Unknown word error names 1-based position only, never the word text (#15629).
    let secret_typo = "notawordsecretxyz";
    let mut with_unknown: Vec<&str> = valid_words.clone();
    with_unknown[2] = secret_typo;
    let err_msg = decode(&with_unknown.join(" ")).unwrap_err().to_string();
    assert!(
        err_msg.contains("word 3"),
        "expected position 3 in error, got: {err_msg}"
    );
    assert!(
        !err_msg.contains(secret_typo),
        "error must not leak input word text: {err_msg}"
    );

    // Swapping two distinct words trips the trailing SHA-256 checksum.
    let distinct_entropy: Vec<u8> = (0..16_u8).map(|i| i.wrapping_mul(13)).collect();
    let distinct_phrase = encode(&distinct_entropy).unwrap();
    let mut swapped: Vec<&str> = distinct_phrase.split_whitespace().collect();
    let swap_idx = swapped
        .iter()
        .position(|w| *w != swapped[0])
        .expect("phrase has at least two distinct words");
    swapped.swap(0, swap_idx);
    let checksum_err = decode(&swapped.join(" ")).unwrap_err().to_string();
    assert!(
        checksum_err.contains("checksum"),
        "expected checksum mismatch, got: {checksum_err}"
    );
}

#[test]
fn spec_table_seed_phrase_identity_key_contract() {
    let mut key = [0u8; 32];
    for (i, slot) in key.iter_mut().enumerate() {
        *slot = (i as u8).wrapping_mul(7).wrapping_add(1);
    }
    let phrase_24 = encode_key(&key).unwrap();
    assert_eq!(phrase_24.split_whitespace().count(), 24);
    assert_eq!(*decode_key(&phrase_24).unwrap(), key);

    // A valid 12-word (16-byte) phrase is rejected by decode_key.
    let phrase_12 = encode(&[0x22_u8; 16]).unwrap();
    assert!(decode(&phrase_12).is_ok());
    assert!(decode_key(&phrase_12).is_err());
}
