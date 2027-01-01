//! Edge property-based tests for `id_worlds::world_session::hex`.

use id_worlds::world_session::{MAX_FRAME_BYTES, decode_hex, encode_hex};
use proptest::prelude::*;

proptest! {
    #[test]
    fn encode_decode_roundtrip_and_mixed_case_invariance(
        bytes in proptest::collection::vec(any::<u8>(), 0..=512),
        flip_mask in proptest::collection::vec(any::<bool>(), 0..=1024),
    ) {
        let encoded = encode_hex(&bytes);
        prop_assert_eq!(encoded.len(), bytes.len().saturating_mul(2));
        prop_assert!(
            encoded
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        );
        prop_assert_eq!(decode_hex(&encoded), Some(bytes.clone()));

        let upper = encoded.to_ascii_uppercase();
        prop_assert_eq!(decode_hex(&upper), Some(bytes.clone()));

        let mixed: String = encoded
            .chars()
            .enumerate()
            .map(|(idx, ch)| {
                if flip_mask.get(idx).copied().unwrap_or(false) {
                    ch.to_ascii_uppercase()
                } else {
                    ch
                }
            })
            .collect();
        prop_assert_eq!(decode_hex(&mixed), Some(bytes));
    }

    #[test]
    fn encode_hex_concatenation_homomorphism(
        left in proptest::collection::vec(any::<u8>(), 0..=256),
        right in proptest::collection::vec(any::<u8>(), 0..=256),
    ) {
        let mut combined = Vec::with_capacity(left.len().saturating_add(right.len()));
        combined.extend_from_slice(&left);
        combined.extend_from_slice(&right);

        let expected = format!("{}{}", encode_hex(&left), encode_hex(&right));
        let actual = encode_hex(&combined);
        prop_assert_eq!(actual, expected);
        prop_assert_eq!(decode_hex(&encode_hex(&combined)), Some(combined));
    }

    #[test]
    fn decode_hex_rejects_odd_lengths_and_non_hex_characters(
        bytes in proptest::collection::vec(any::<u8>(), 0..=128),
        extra_nibble in prop::sample::select(vec!['0', '5', '9', 'a', 'f', 'A', 'F']),
        bad_char in "[g-zG-Z!@#$%^&*()_+=\\-]",
    ) {
        let base = encode_hex(&bytes);

        let mut odd = base.clone();
        odd.push(extra_nibble);
        prop_assert_eq!(decode_hex(&odd), None);

        let bad_hi = format!("{base}{bad_char}0");
        prop_assert_eq!(decode_hex(&bad_hi), None);

        let bad_lo = format!("{base}0{bad_char}");
        prop_assert_eq!(decode_hex(&bad_lo), None);
    }

    #[test]
    fn decode_hex_enforces_exact_max_frame_bytes_boundary(fill_byte in any::<u8>()) {
        prop_assert_eq!(decode_hex(""), Some(Vec::<u8>::new()));

        let pair = encode_hex(&[fill_byte]);
        let exact = pair.repeat(MAX_FRAME_BYTES);
        let decoded = decode_hex(&exact);
        prop_assert!(decoded.is_some());
        if let Some(buf) = decoded {
            prop_assert_eq!(buf.len(), MAX_FRAME_BYTES);
            prop_assert!(buf.iter().all(|&b| b == fill_byte));
        }

        let oversized = pair.repeat(MAX_FRAME_BYTES.saturating_add(1));
        prop_assert_eq!(decode_hex(&oversized), None);
    }
}
