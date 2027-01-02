//! Defensive offline-replay verification tests for `id_core::seed_phrase`.
//!
//! Covers deterministic round-trip replay across all five BIP39 entropy lengths,
//! Unicode whitespace and case-folding normalization, strict rejection of
//! homoglyphs/zero-width/punctuation tampering, deterministic 1-based position
//! reporting without secret leakage across all error paths, and strict 32-byte
//! identity-key enforcement in `decode_key`.

use id_core::seed_phrase::{decode, decode_key, encode, encode_key};

fn deterministic_bytes(len: usize, seed: u8) -> Vec<u8> {
    (0..len)
        .map(|i| {
            let offset = u8::try_from(i % 251).unwrap_or(0);
            seed.wrapping_mul(31).wrapping_add(offset)
        })
        .collect()
}

#[test]
fn offline_replay_encode_and_decode_are_bit_deterministic_across_all_bip39_lengths()
-> Result<(), String> {
    let cases: [(usize, usize); 5] = [(16, 12), (20, 15), (24, 18), (28, 21), (32, 24)];

    for (byte_len, expected_words) in cases {
        let entropy = deterministic_bytes(byte_len, 7);
        let phrase_a = encode(&entropy)
            .map_err(|err| format!("encode failed for {byte_len} bytes: {err:?}"))?;
        let phrase_b = encode(&entropy)
            .map_err(|err| format!("second encode failed for {byte_len} bytes: {err:?}"))?;
        assert_eq!(phrase_a, phrase_b);
        assert_eq!(phrase_a.split_whitespace().count(), expected_words);

        let decoded_a = decode(&phrase_a)
            .map_err(|err| format!("decode failed for {byte_len} bytes: {err:?}"))?;
        let decoded_b = decode(&phrase_b)
            .map_err(|err| format!("second decode failed for {byte_len} bytes: {err:?}"))?;
        assert_eq!(&decoded_a[..], &entropy[..]);
        assert_eq!(&decoded_b[..], &entropy[..]);
    }

    Ok(())
}

#[test]
fn decode_key_normalizes_mixed_unicode_whitespace_and_case_deterministically() -> Result<(), String>
{
    let key = [0xA5u8; 32];
    let canonical = encode_key(&key).map_err(|err| format!("encode_key failed: {err:?}"))?;
    let words: Vec<&str> = canonical.split_whitespace().collect();
    assert_eq!(words.len(), 24);

    // Interleave tabs, CRLF, NBSP (U+00A0), and ideographic space (U+3000) with mixed case.
    let separators = [" ", "\t", "\r\n", "\u{00A0}", "\u{3000}", "   \n\t "];
    let mut messy = String::from("\u{3000} \t");
    for (idx, word) in words.iter().enumerate() {
        if idx > 0 {
            messy.push_str(separators[idx % separators.len()]);
        }
        if idx % 3 == 0 {
            messy.push_str(&word.to_uppercase());
        } else if idx % 3 == 1 {
            let mut chars = word.chars();
            if let Some(first) = chars.next() {
                messy.push_str(&first.to_uppercase().collect::<String>());
                messy.push_str(chars.as_str());
            }
        } else {
            messy.push_str(word);
        }
    }
    messy.push_str("\r\n\u{00A0}");

    let restored = decode_key(&messy).map_err(|err| format!("messy decode_key failed: {err:?}"))?;
    assert_eq!(&restored[..], &key[..]);

    Ok(())
}

#[test]
fn homoglyphs_zero_width_and_punctuation_fail_closed_without_leaking_tokens() -> Result<(), String>
{
    let key = [0x3Cu8; 32];
    let canonical = encode_key(&key).map_err(|err| format!("encode_key failed: {err:?}"))?;
    let base_words: Vec<&str> = canonical.split_whitespace().collect();

    // Tampered tokens at distinct 1-based positions: Cyrillic 'а' homoglyph, zero-width space,
    // trailing comma, and full-width ASCII.
    let tampered_cases: [(usize, &str); 4] = [
        (0, "ab\u{0430}ndon"),
        (7, "abandon\u{200B}"),
        (15, "abandon,"),
        (
            23,
            "\u{FF41}\u{FF42}\u{FF41}\u{FF4E}\u{FF44}\u{FF4F}\u{FF4E}",
        ),
    ];

    for (idx, bad_token) in tampered_cases {
        let mut words = base_words.clone();
        words[idx] = bad_token;
        let Err(err) = decode_key(&words.join(" ")) else {
            return Err(format!(
                "expected refusal for tampered token at index {idx}"
            ));
        };
        let msg = format!("{err}");
        let expected_pos = format!("word {}", idx + 1);
        assert!(msg.contains(&expected_pos), "missing position in {msg:?}");
        assert!(
            !msg.contains(bad_token),
            "error leaked tampered token: {msg:?}"
        );
        for original_word in &base_words {
            assert!(
                !msg.contains(original_word),
                "error leaked original word {original_word:?}: {msg:?}"
            );
        }
    }

    // Multiple unknown words deterministically report the first offending 1-based position.
    let mut multi_bad = base_words;
    multi_bad[4] = "notawordone";
    multi_bad[19] = "notawordtwo";
    let Err(err) = decode(&multi_bad.join(" ")) else {
        return Err("expected refusal for multiple unknown words".to_owned());
    };
    let msg = format!("{err}");
    assert!(
        msg.contains("word 5"),
        "expected first position word 5, got {msg:?}"
    );
    assert!(!msg.contains("notawordone"));
    assert!(!msg.contains("notawordtwo"));

    Ok(())
}

#[test]
fn adjacent_word_swap_and_word_count_drift_fail_closed_with_zero_phrase_leakage()
-> Result<(), String> {
    let key: [u8; 32] = core::array::from_fn(|i| u8::try_from(i.wrapping_mul(9) + 1).unwrap_or(0));
    let canonical = encode_key(&key).map_err(|err| format!("encode_key failed: {err:?}"))?;
    let words: Vec<&str> = canonical.split_whitespace().collect();

    // Find the first adjacent pair of distinct words and swap them: checksum must catch it.
    let swap_idx = words
        .windows(2)
        .position(|pair| pair[0] != pair[1])
        .ok_or_else(|| "expected at least one distinct adjacent word pair".to_owned())?;
    let mut swapped = words.clone();
    swapped.swap(swap_idx, swap_idx + 1);
    let Err(swap_err) = decode_key(&swapped.join(" ")) else {
        return Err("expected checksum failure after adjacent word swap".to_owned());
    };
    let swap_msg = format!("{swap_err}");
    assert!(
        swap_msg.contains("checksum mismatch"),
        "unexpected error: {swap_msg:?}"
    );
    for word in &words {
        assert!(
            !swap_msg.contains(word),
            "checksum error leaked word {word:?}"
        );
    }

    // Truncating to 23 words or duplicating to 25 words must fail word-count check without leakage.
    let truncated = words[..23].join(" ");
    let Err(trunc_err) = decode(&truncated) else {
        return Err("expected refusal for 23-word phrase".to_owned());
    };
    let trunc_msg = format!("{trunc_err}");
    assert!(
        trunc_msg.contains("got 23"),
        "unexpected error: {trunc_msg:?}"
    );

    let mut extended = words.clone();
    extended.push(words[0]);
    let Err(ext_err) = decode(&extended.join(" ")) else {
        return Err("expected refusal for 25-word phrase".to_owned());
    };
    let ext_msg = format!("{ext_err}");
    assert!(ext_msg.contains("got 25"), "unexpected error: {ext_msg:?}");

    Ok(())
}

#[test]
fn decode_key_rejects_every_sub_32_byte_bip39_length_without_leaking_words() -> Result<(), String> {
    for short_len in [16usize, 20, 24, 28] {
        let entropy = deterministic_bytes(short_len, 19);
        let phrase = encode(&entropy)
            .map_err(|err| format!("encode failed for {short_len} bytes: {err:?}"))?;
        let words: Vec<&str> = phrase.split_whitespace().collect();

        // Generic `decode` accepts it, while `decode_key` strictly refuses it.
        let decoded = decode(&phrase)
            .map_err(|err| format!("decode failed for {short_len} bytes: {err:?}"))?;
        assert_eq!(decoded.len(), short_len);

        let Err(key_err) = decode_key(&phrase) else {
            return Err(format!(
                "decode_key unexpectedly accepted {short_len}-byte phrase"
            ));
        };
        let msg = format!("{key_err}");
        let expected_bytes = format!("{short_len} bytes");
        assert!(msg.contains(&expected_bytes), "unexpected error: {msg:?}");
        for word in &words {
            assert!(!msg.contains(word), "decode_key error leaked word {word:?}");
        }
    }

    Ok(())
}

#[test]
fn encode_rejects_invalid_entropy_lengths_around_every_bip39_boundary() {
    for invalid_len in [0usize, 1, 15, 17, 19, 21, 23, 25, 27, 29, 31, 33, 64] {
        let buf = vec![0x11u8; invalid_len];
        assert!(
            encode(&buf).is_err(),
            "encode unexpectedly accepted {invalid_len}-byte entropy"
        );
    }
}
