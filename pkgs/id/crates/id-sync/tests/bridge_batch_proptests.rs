//! Property-based tests for `id_sync::bridge` batch codec and auth transcript helpers.
//!
//! Covers `encode_batch` / `decode_batch` round-trips, `BridgeLimits` enforcement
//! (`max_batch_events`, `max_event_bytes`, `max_batch_bytes`), truncation and
//! trailing-byte rejection, `body_hash_hex`, and `auth_transcript` framing.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_sync::bridge::{BridgeLimits, auth_transcript, body_hash_hex, decode_batch, encode_batch};
use proptest::prelude::*;

proptest! {
    #[test]
    fn prop_encode_decode_batch_roundtrip_and_limits_enforced(
        events in prop::collection::vec(prop::collection::vec(any::<u8>(), 0..64), 0..16),
        extra_byte in any::<u8>(),
    ) {
        let encoded = encode_batch(&events);
        let generous = BridgeLimits {
            max_event_bytes: 128,
            max_batch_events: 32,
            max_batch_bytes: encoded.len() + 64,
            max_want_ids: 64,
        };

        let decoded = decode_batch(&encoded, &generous).unwrap();
        prop_assert_eq!(&decoded, &events);

        // Trailing byte must be rejected.
        let mut with_trailing = encoded.clone();
        with_trailing.push(extra_byte);
        let generous_plus = BridgeLimits {
            max_batch_bytes: with_trailing.len() + 64,
            ..generous.clone()
        };
        prop_assert!(decode_batch(&with_trailing, &generous_plus).is_err());

        // Truncating any non-empty batch must be rejected.
        if !encoded.is_empty() {
            let truncated = &encoded[..encoded.len() - 1];
            prop_assert!(decode_batch(truncated, &generous).is_err());
        }

        // Violating max_batch_events must be rejected when non-empty.
        if !events.is_empty() {
            let tight_count = BridgeLimits {
                max_batch_events: events.len() - 1,
                ..generous.clone()
            };
            prop_assert!(decode_batch(&encoded, &tight_count).is_err());
        }

        // Violating max_event_bytes must be rejected when any event is non-empty.
        if let Some(max_len) = events.iter().map(Vec::len).max().filter(|&l| l > 0) {
            let tight_ev = BridgeLimits {
                max_event_bytes: max_len - 1,
                ..generous.clone()
            };
            prop_assert!(decode_batch(&encoded, &tight_ev).is_err());
        }

        // Violating max_batch_bytes must be rejected when encoded is non-empty.
        if !encoded.is_empty() {
            let tight_bytes = BridgeLimits {
                max_batch_bytes: encoded.len() - 1,
                ..generous
            };
            prop_assert!(decode_batch(&encoded, &tight_bytes).is_err());
        }
    }

    #[test]
    fn prop_body_hash_hex_and_auth_transcript_format_invariants(
        binding_id in "[a-z0-9_-]{1,24}",
        nonce_hex in "[a-f0-9]{16,64}",
        context in "[a-z0-9./_-]{1,24}",
        body in prop::collection::vec(any::<u8>(), 0..128),
    ) {
        let hash1 = body_hash_hex(&body);
        let hash2 = body_hash_hex(&body);
        prop_assert_eq!(&hash1, &hash2);
        prop_assert_eq!(hash1.len(), 64);
        prop_assert!(hash1.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')));

        // Empty body has the pinned BLAKE3 empty-input digest prefix.
        prop_assert!(body_hash_hex(&[]).starts_with("af1349b9"));

        let transcript = auth_transcript(&binding_id, &nonce_hex, &context, &hash1);
        let text = std::str::from_utf8(&transcript).unwrap();
        let lines: Vec<&str> = text.split('\n').collect();
        prop_assert_eq!(lines.len(), 5);
        prop_assert_eq!(lines[0], "id.bridge-auth.v1");
        prop_assert_eq!(lines[1], binding_id.as_str());
        prop_assert_eq!(lines[2], nonce_hex.as_str());
        prop_assert_eq!(lines[3], context.as_str());
        prop_assert_eq!(lines[4], hash1.as_str());
    }
}
