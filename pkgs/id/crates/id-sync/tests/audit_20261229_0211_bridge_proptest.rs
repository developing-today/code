//! Property-based integration tests for `id_sync::bridge` (Crate Audit 1A).
//!
//! Covers `encode_batch`/`decode_batch` round-trips, `BridgeLimits` enforcement
//! (total bytes, event count, per-event bytes), truncation and trailing-byte
//! rejection, `auth_transcript` 5-line wire format, `body_hash_hex` BLAKE3
//! determinism and empty digest, `Head`/`Withholding`/`OutcomeSummary` JSON
//! round-trips (including `voided` wire omission), and `BridgeError` display.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_sync::bridge::{
    BridgeError, BridgeLimits, Head, OutcomeSummary, TAG_ACK, TAG_AUTH, TAG_BATCH, TAG_CHALLENGE,
    TAG_DONE, TAG_ERROR, TAG_HEADS, TAG_HELLO, TAG_HELLO_PAGED, TAG_RANGE, TAG_RESUME,
    TAG_RESUME_PAGED, TAG_RESUMED, TAG_TOKEN, TAG_WANT, TAG_WANT_END, Withholding,
    auth_transcript, body_hash_hex, decode_batch, encode_batch,
};
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig { cases: 128, ..ProptestConfig::default() })]

    /// `encode_batch` followed by `decode_batch` round-trips arbitrary event
    /// batches within `BridgeLimits`, while any truncation or trailing byte is
    /// rejected fail-closed.
    #[test]
    fn batch_codec_round_trip_truncation_and_trailing_bytes(
        events in prop::collection::vec(prop::collection::vec(any::<u8>(), 0..64), 0..16),
        extra in prop::collection::vec(any::<u8>(), 1..8),
    ) {
        let limits = BridgeLimits::default();
        let encoded = encode_batch(&events);

        // Exact length invariant: 4-byte count + sum(4 + event.len()).
        let expected_len: usize = 4 + events.iter().map(|e| 4 + e.len()).sum::<usize>();
        prop_assert_eq!(encoded.len(), expected_len);

        // Clean round-trip.
        let decoded = decode_batch(&encoded, &limits).unwrap();
        prop_assert_eq!(&decoded, &events);

        // Any proper prefix is rejected as truncated.
        for cut in [0usize, 1, 3, encoded.len() - 1] {
            if cut < encoded.len() {
                prop_assert!(decode_batch(&encoded[..cut], &limits).is_err());
            }
        }

        // Any trailing byte(s) after the batch are rejected.
        let mut with_trailing = encoded;
        with_trailing.extend_from_slice(&extra);
        prop_assert!(decode_batch(&with_trailing, &limits).is_err());
    }

    /// `decode_batch` strictly enforces `max_batch_bytes`, `max_batch_events`,
    /// and `max_event_bytes` boundaries.
    #[test]
    fn decode_batch_enforces_all_three_bridge_limits(
        payload in prop::collection::vec(any::<u8>(), 1..64),
        count in 1usize..12,
    ) {
        let batch: Vec<Vec<u8>> = vec![payload.clone(); count];
        let wire = encode_batch(&batch);

        // Exact tight limits succeed.
        let exact = BridgeLimits {
            max_event_bytes: payload.len(),
            max_batch_events: count,
            max_batch_bytes: wire.len(),
            max_want_ids: 1,
        };
        prop_assert_eq!(decode_batch(&wire, &exact).unwrap(), batch);

        // Shrinking max_batch_bytes by 1 fails.
        let tight_bytes = BridgeLimits {
            max_batch_bytes: wire.len() - 1,
            ..exact
        };
        prop_assert!(decode_batch(&wire, &tight_bytes).is_err());

        // Shrinking max_batch_events by 1 fails.
        let tight_count = BridgeLimits {
            max_batch_events: count - 1,
            ..exact
        };
        prop_assert!(decode_batch(&wire, &tight_count).is_err());

        // Shrinking max_event_bytes by 1 fails.
        let tight_event = BridgeLimits {
            max_event_bytes: payload.len() - 1,
            ..exact
        };
        prop_assert!(decode_batch(&wire, &tight_event).is_err());
    }

    /// `auth_transcript` formats exactly five newline-delimited lines starting
    /// with `id.bridge-auth.v1`, and `body_hash_hex` is deterministic 64-char
    /// lowercase hex matching BLAKE3.
    #[test]
    fn auth_transcript_and_body_hash_hex_invariants(
        binding in "[a-z0-9_-]{1,24}",
        nonce in "[a-f0-9]{16,32}",
        context in "[a-z0-9./_-]{1,24}",
        body in prop::collection::vec(any::<u8>(), 0..128),
    ) {
        let h1 = body_hash_hex(&body);
        let h2 = body_hash_hex(&body);
        prop_assert_eq!(&h1, &h2);
        prop_assert_eq!(h1.len(), 64);
        prop_assert!(h1.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)));

        let transcript = auth_transcript(&binding, &nonce, &context, &h1);
        let text = String::from_utf8(transcript).unwrap();
        let lines: Vec<&str> = text.split('\n').collect();
        prop_assert_eq!(lines.as_slice(), ["id.bridge-auth.v1", &binding, &nonce, &context, &h1]);
    }

    /// `Head`, `Withholding`, and `OutcomeSummary` JSON round-trips preserve
    /// wire fields, and `OutcomeSummary::voided` is omitted on the wire and
    /// defaults to 0 on deserialization.
    #[test]
    fn wire_json_structs_round_trip_and_omit_voided(
        author in "[a-f0-9]{64}",
        next_seq in any::<u64>(),
        actual_next_seq in any::<u64>(),
        head in prop::option::of("[a-f0-9]{64}"),
        undelivered in prop::collection::vec("[a-f0-9]{64}", 0..4),
        counts in (any::<u64>(), any::<u64>(), any::<u64>(), any::<u64>(), any::<u64>(), any::<u64>(), any::<u64>()),
    ) {
        let h = Head {
            author: author.clone(),
            next_seq,
            head: head.clone(),
        };
        let h_rt: Head = serde_json::from_str(&serde_json::to_string(&h).unwrap()).unwrap();
        prop_assert_eq!(h_rt, h);

        let w = Withholding {
            author,
            announced_next_seq: next_seq,
            announced_head: head,
            actual_next_seq,
            undelivered,
        };
        let w_rt: Withholding = serde_json::from_str(&serde_json::to_string(&w).unwrap()).unwrap();
        prop_assert_eq!(w_rt, w);

        let summary = OutcomeSummary {
            received: counts.0,
            accepted: counts.1,
            duplicate: counts.2,
            fork: counts.3,
            waiting: counts.4,
            refused: counts.5,
            voided: counts.6,
        };
        let json = serde_json::to_string(&summary).unwrap();
        prop_assert!(!json.contains("voided"));
        let decoded: OutcomeSummary = serde_json::from_str(&json).unwrap();
        prop_assert_eq!(decoded.received, summary.received);
        prop_assert_eq!(decoded.accepted, summary.accepted);
        prop_assert_eq!(decoded.duplicate, summary.duplicate);
        prop_assert_eq!(decoded.fork, summary.fork);
        prop_assert_eq!(decoded.waiting, summary.waiting);
        prop_assert_eq!(decoded.refused, summary.refused);
        prop_assert_eq!(decoded.voided, 0);
    }
}

#[test]
fn pinned_empty_body_hash_unique_tags_and_error_display() {
    // Empty body BLAKE3 pinned prefix.
    assert!(body_hash_hex(&[]).starts_with("af1349b9"));

    // All 16 wire tags are pairwise distinct.
    let tags = [
        TAG_CHALLENGE,
        TAG_AUTH,
        TAG_HELLO,
        TAG_RANGE,
        TAG_WANT,
        TAG_BATCH,
        TAG_DONE,
        TAG_RESUME,
        TAG_RESUMED,
        TAG_TOKEN,
        TAG_ACK,
        TAG_WANT_END,
        TAG_HELLO_PAGED,
        TAG_RESUME_PAGED,
        TAG_HEADS,
        TAG_ERROR,
    ];
    let unique: std::collections::HashSet<u8> = tags.into_iter().collect();
    assert_eq!(unique.len(), tags.len());

    // BridgeError Display formatting.
    let err_s = BridgeError::Session {
        code: "auth_failed".to_owned(),
        message: "bad sig".to_owned(),
    };
    assert!(err_s.to_string().contains("auth_failed"));
    assert!(BridgeError::Closed.to_string().contains("closed"));
    let err_t = BridgeError::UnexpectedTag {
        expected: TAG_ACK,
        got: TAG_ERROR,
    };
    assert!(err_t.to_string().contains(&TAG_ACK.to_string()));
}
