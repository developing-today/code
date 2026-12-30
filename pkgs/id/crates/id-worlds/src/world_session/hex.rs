//! Bounded hex encoding for world session frames.
//!
//! Split from the session module (#12671) to keep it under the
//! production line limit; `world_session` re-exports both functions,
//! so callers keep their `world_session::` paths.

use super::MAX_FRAME_BYTES;

/// Decode a bounded hex string.
#[must_use]
pub fn decode_hex(encoded: &str) -> Option<Vec<u8>> {
    if !encoded.len().is_multiple_of(2) || encoded.len() > MAX_FRAME_BYTES.saturating_mul(2) {
        return None;
    }
    encoded
        .as_bytes()
        .as_chunks::<2>()
        .0
        .iter()
        .map(|pair| Some((hex_nibble(pair[0])? << 4) | hex_nibble(pair[1])?))
        .collect()
}

/// Encode bytes as lowercase hex.
#[must_use]
pub fn encode_hex(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut result = String::with_capacity(bytes.len().saturating_mul(2));
    for byte in bytes {
        result.push(char::from(HEX[usize::from(byte >> 4)]));
        result.push(char::from(HEX[usize::from(byte & 0x0f)]));
    }
    result
}

const fn hex_nibble(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    #[test]
    fn decode_hex_rejects_input_exceeding_max_frame_bytes_bound() {
        let oversized = "aa".repeat(MAX_FRAME_BYTES.saturating_add(1));
        assert_eq!(decode_hex(&oversized), None);
    }

    proptest! {
        #[test]
        fn prop_encode_decode_round_trips_and_is_lowercase_ascii(
            bytes in proptest::collection::vec(any::<u8>(), 0..512),
        ) {
            let encoded = encode_hex(&bytes);
            prop_assert_eq!(encoded.len(), bytes.len() * 2);
            prop_assert!(
                encoded
                    .bytes()
                    .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
            );
            prop_assert_eq!(decode_hex(&encoded), Some(bytes));
        }

        #[test]
        fn prop_decode_hex_is_case_insensitive(
            bytes in proptest::collection::vec(any::<u8>(), 0..256),
        ) {
            let upper = encode_hex(&bytes).to_ascii_uppercase();
            prop_assert_eq!(decode_hex(&upper), Some(bytes));
        }

        #[test]
        fn prop_decode_hex_rejects_odd_length_and_non_hex(
            bytes in proptest::collection::vec(any::<u8>(), 0..64),
            extra_nibble in prop::sample::select(vec!['0', '9', 'a', 'f', 'A', 'F']),
            bad_char in "[g-zG-Z!@#$%^&*()_+=\\-]",
        ) {
            let mut odd = encode_hex(&bytes);
            odd.push(extra_nibble);
            prop_assert_eq!(decode_hex(&odd), None);

            let with_bad = format!("{}{bad_char}0", encode_hex(&bytes));
            prop_assert_eq!(decode_hex(&with_bad), None);
        }

        #[test]
        fn prop_decode_hex_never_panics_on_arbitrary_strings(
            raw in r"\PC{0,256}",
        ) {
            let _ = decode_hex(&raw);
        }
    }
}
