//! Cross-module property-based tests for `id_sync::bridge` and
//! `id_sync::bridge_export`.
//!
//! Covers `encode_batch` / `decode_batch` round-tripping, limit enforcement,
//! truncation/trailing-byte rejection, `export_page_limit` clamping and
//! monotonicity, `auth_transcript` line framing, and `body_hash_hex` stability.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_sync::bridge::{BridgeLimits, auth_transcript, body_hash_hex, decode_batch, encode_batch};
use id_sync::bridge_export::{MAX_EXPORT_PAGE, export_page_limit};
use proptest::prelude::*;

proptest! {
    #[test]
    fn bridge_batch_encode_decode_round_trips_and_rejects_mutations(
        events in prop::collection::vec(prop::collection::vec(any::<u8>(), 0..=256), 0..=16),
        trailing in prop::collection::vec(any::<u8>(), 1..=16),
    ) {
        let limits = BridgeLimits {
            max_event_bytes: 256,
            max_batch_events: 16,
            max_batch_bytes: 16 * 1024,
            max_want_ids: 64,
        };

        let wire = encode_batch(&events);
        let decoded = decode_batch(&wire, &limits).expect("valid batch decodes");
        prop_assert_eq!(decoded, events.clone());

        // Trailing bytes are rejected.
        let mut with_trailing = wire.clone();
        with_trailing.extend_from_slice(&trailing);
        prop_assert!(decode_batch(&with_trailing, &limits).is_err());

        // Truncated wire bytes are rejected.
        if !wire.is_empty() {
            prop_assert!(decode_batch(&wire[..wire.len() - 1], &limits).is_err());
        }

        // Tightening max_batch_bytes below wire.len() refuses the batch.
        if !wire.is_empty() {
            let tight_bytes = BridgeLimits {
                max_batch_bytes: wire.len() - 1,
                ..limits
            };
            prop_assert!(decode_batch(&wire, &tight_bytes).is_err());
        }

        // Tightening max_batch_events below events.len() refuses the batch.
        if !events.is_empty() {
            let tight_count = BridgeLimits {
                max_batch_events: events.len() - 1,
                ..limits
            };
            prop_assert!(decode_batch(&wire, &tight_count).is_err());
        }

        // Tightening max_event_bytes below max event length refuses the batch.
        if let Some(max_ev_len) = events.iter().map(Vec::len).max().filter(|&n| n > 0) {
            let tight_ev = BridgeLimits {
                max_event_bytes: max_ev_len - 1,
                ..limits
            };
            prop_assert!(decode_batch(&wire, &tight_ev).is_err());
        }
    }

    #[test]
    fn export_page_limit_is_bounded_and_monotone_in_response_budget(
        max_event_bytes in 0usize..=10_000_000,
        resp_a in 0usize..=100_000_000,
        resp_b in 0usize..=100_000_000,
    ) {
        let limits = BridgeLimits {
            max_event_bytes,
            ..BridgeLimits::default()
        };
        let lo = resp_a.min(resp_b);
        let hi = resp_a.max(resp_b);

        let limit_lo = export_page_limit(&limits, lo);
        let limit_hi = export_page_limit(&limits, hi);

        prop_assert!((1..=MAX_EXPORT_PAGE).contains(&limit_lo));
        prop_assert!((1..=MAX_EXPORT_PAGE).contains(&limit_hi));
        prop_assert!(limit_lo <= limit_hi);

        // Extreme usize::MAX boundaries never panic or overflow.
        let extreme = export_page_limit(
            &BridgeLimits {
                max_event_bytes: usize::MAX,
                ..limits
            },
            usize::MAX,
        );
        prop_assert!((1..=MAX_EXPORT_PAGE).contains(&extreme));
    }

    #[test]
    fn auth_transcript_and_body_hash_hex_are_deterministic(
        binding_id in "[a-z0-9_-]{1,24}",
        nonce_hex in "[0-9a-f]{16,32}",
        context in "[a-z0-9._-]{1,24}",
        body in prop::collection::vec(any::<u8>(), 0..=256),
    ) {
        let hash = body_hash_hex(&body);
        prop_assert_eq!(hash.len(), 64);
        prop_assert!(hash.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')));
        prop_assert_eq!(body_hash_hex(&[]), "af1349b9f5f9a1a6a0404dea36dcc9499bcb25c9adc112b7cc9a93cae41f3262");

        let transcript = auth_transcript(&binding_id, &nonce_hex, &context, &hash);
        let text = String::from_utf8(transcript).expect("transcript is valid UTF-8");
        let lines: Vec<&str> = text.split('\n').collect();
        prop_assert_eq!(lines.len(), 5);
        prop_assert_eq!(lines[0], "id.bridge-auth.v1");
        prop_assert_eq!(lines[1], binding_id.as_str());
        prop_assert_eq!(lines[2], nonce_hex.as_str());
        prop_assert_eq!(lines[3], context.as_str());
        prop_assert_eq!(lines[4], hash.as_str());
    }
}
