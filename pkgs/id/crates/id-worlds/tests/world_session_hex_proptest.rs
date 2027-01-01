//! Property-based tests for `id_worlds::world_session::{encode_hex, decode_hex}`.

use id_worlds::world_session::{MAX_FRAME_BYTES, decode_hex, encode_hex};
use proptest::prelude::*;

proptest! {
    #[test]
    fn encode_decode_roundtrip_and_canonical_lowercase(
        bytes in prop::collection::vec(any::<u8>(), 0..=512),
    ) {
        let encoded = encode_hex(&bytes);
        prop_assert_eq!(encoded.len(), bytes.len() * 2);
        prop_assert!(
            encoded
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)),
            "encode_hex must emit lowercase ASCII hex only"
        );
        prop_assert_eq!(decode_hex(&encoded), Some(bytes));
    }

    #[test]
    fn decode_hex_is_case_insensitive(
        bytes in prop::collection::vec(any::<u8>(), 0..=256),
        upper_mask in prop::collection::vec(any::<bool>(), 0..=512),
    ) {
        let encoded = encode_hex(&bytes);
        let mixed: String = encoded
            .chars()
            .enumerate()
            .map(|(idx, ch)| {
                let make_upper = upper_mask.get(idx).copied().unwrap_or(false);
                if make_upper {
                    ch.to_ascii_uppercase()
                } else {
                    ch
                }
            })
            .collect();
        prop_assert_eq!(decode_hex(&mixed), Some(bytes));
    }

    #[test]
    fn decode_hex_rejects_odd_length(
        bytes in prop::collection::vec(any::<u8>(), 0..=128),
        extra_nibble in prop::sample::select(vec![
            '0', '1', '2', '3', '4', '5', '6', '7', '8', '9', 'a', 'b', 'c', 'd', 'e', 'f',
            'A', 'B', 'C', 'D', 'E', 'F',
        ]),
    ) {
        let mut encoded = encode_hex(&bytes);
        encoded.push(extra_nibble);
        prop_assert_eq!(decode_hex(&encoded), None);
    }

    #[test]
    fn decode_hex_rejects_non_hex_ascii(
        prefix in prop::collection::vec(any::<u8>(), 0..=64),
        suffix in prop::collection::vec(any::<u8>(), 0..=64),
        bad_byte in (0u8..=127u8).prop_filter("non-hex ASCII", |b| !b.is_ascii_hexdigit()),
        flip_second in any::<bool>(),
    ) {
        let bad_char = char::from(bad_byte);
        let mut encoded = encode_hex(&prefix);
        if flip_second {
            encoded.push('0');
            encoded.push(bad_char);
        } else {
            encoded.push(bad_char);
            encoded.push('0');
        }
        encoded.push_str(&encode_hex(&suffix));
        prop_assert_eq!(decode_hex(&encoded), None);
    }

    #[test]
    fn encode_hex_is_injective(
        left in prop::collection::vec(any::<u8>(), 0..=128),
        right in prop::collection::vec(any::<u8>(), 0..=128),
    ) {
        prop_assert_eq!(encode_hex(&left) == encode_hex(&right), left == right);
    }

    #[test]
    fn decode_hex_rejects_above_max_frame_bytes(excess_bytes in 1usize..=16) {
        let over_limit = "00".repeat(MAX_FRAME_BYTES.saturating_add(excess_bytes));
        prop_assert_eq!(decode_hex(&over_limit), None);
    }
}

#[test]
fn decode_hex_accepts_exact_max_frame_bytes_boundary() {
    let at_limit = "ab".repeat(MAX_FRAME_BYTES);
    let decoded = decode_hex(&at_limit);
    assert_eq!(decoded, Some(vec![0xab; MAX_FRAME_BYTES]));
}
