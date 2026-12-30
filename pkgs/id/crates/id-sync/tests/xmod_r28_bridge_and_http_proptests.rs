#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

//! Property-based tests for `bridge` and `bridge_http`.
//!
//! Covers:
//! - `encode_batch` / `decode_batch` exact round-trip, receipt bound enforcement
//!   (`max_batch_bytes`, `max_batch_events`, `max_event_bytes`), truncation rejection,
//!   and trailing-byte rejection.
//! - `auth_transcript` 5-line domain-separated format and `body_hash_hex` BLAKE3 hex
//!   determinism (including pinned empty-body prefix `af1349b9`).
//! - `Head`, `Withholding`, and `OutcomeSummary` JSON round-trips (including `voided`
//!   wire-omission/defaulting invariant).
//! - `HttpResponse::header` case-insensitive lookup and `BridgeHttpError::Refused`
//!   Display formatting invariants.

use id_sync::bridge::{
    BridgeLimits, Head, OutcomeSummary, Withholding, auth_transcript, body_hash_hex, decode_batch,
    encode_batch,
};
use id_sync::bridge_http::{
    B02_SNAPSHOT_DEFAULT_TTL_MS, B02_SNAPSHOT_MAX_TTL_MS, BridgeHttpError,
    DEFAULT_MAX_RESPONSE_BYTES, HttpResponse,
};
use proptest::prelude::*;

proptest! {
    #[test]
    fn bridge_batch_encode_decode_round_trip_and_tamper_rejection(
        events in proptest::collection::vec(proptest::collection::vec(any::<u8>(), 0..128), 0..16),
    ) {
        let limits = BridgeLimits::default();
        let encoded = encode_batch(&events);
        let decoded = decode_batch(&encoded, &limits).expect("decode_batch round-trip");
        prop_assert_eq!(decoded, events.clone());

        // Truncating any byte fails closed.
        prop_assert!(decode_batch(&encoded[..encoded.len() - 1], &limits).is_err());

        // Trailing bytes fail closed.
        let mut with_trailing = encoded.clone();
        with_trailing.push(0x42);
        prop_assert!(decode_batch(&with_trailing, &limits).is_err());

        // Tighter max_batch_bytes fails closed when exceeded.
        if !encoded.is_empty() {
            let tight_bytes = BridgeLimits {
                max_batch_bytes: encoded.len() - 1,
                ..limits
            };
            prop_assert!(decode_batch(&encoded, &tight_bytes).is_err());
        }

        // Tighter max_batch_events fails closed when exceeded.
        if !events.is_empty() {
            let tight_count = BridgeLimits {
                max_batch_events: events.len() - 1,
                ..limits
            };
            prop_assert!(decode_batch(&encoded, &tight_count).is_err());
        }

        // Tighter max_event_bytes fails closed when any event exceeds it.
        if let Some(max_len) = events.iter().map(Vec::len).max().filter(|&m| m > 0) {
            let tight_event = BridgeLimits {
                max_event_bytes: max_len - 1,
                ..limits
            };
            prop_assert!(decode_batch(&encoded, &tight_event).is_err());
        }
    }

    #[test]
    fn bridge_auth_transcript_and_body_hash_hex_invariants(
        binding_id in "[a-z0-9_-]{1,24}",
        nonce_hex in "[a-f0-9]{16,32}",
        context in "[a-z0-9./_-]{1,24}",
        body in proptest::collection::vec(any::<u8>(), 0..256),
    ) {
        let empty_hash = body_hash_hex(&[]);
        prop_assert_eq!(empty_hash.len(), 64);
        prop_assert!(empty_hash.starts_with("af1349b9"));

        let hash_hex = body_hash_hex(&body);
        prop_assert_eq!(hash_hex.len(), 64);
        prop_assert!(hash_hex.bytes().all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase()));

        let transcript = auth_transcript(&binding_id, &nonce_hex, &context, &hash_hex);
        let text = String::from_utf8(transcript).expect("ASCII/UTF-8 transcript");
        let lines: Vec<&str> = text.split('\n').collect();
        prop_assert_eq!(lines.len(), 5);
        prop_assert_eq!(lines[0], "id.bridge-auth.v1");
        prop_assert_eq!(lines[1], binding_id.as_str());
        prop_assert_eq!(lines[2], nonce_hex.as_str());
        prop_assert_eq!(lines[3], context.as_str());
        prop_assert_eq!(lines[4], hash_hex.as_str());
    }

    #[test]
    fn bridge_wire_types_json_round_trip_and_voided_skip_invariant(
        author in "[a-f0-9]{16}",
        next_seq in any::<u64>(),
        head_id in proptest::option::of("[a-f0-9]{16}"),
        actual_next_seq in any::<u64>(),
        undelivered in proptest::collection::vec("[a-f0-9]{16}", 0..6),
        received in 0u64..1000u64,
        accepted in 0u64..1000u64,
        duplicate in 0u64..1000u64,
        fork in 0u64..1000u64,
        waiting in 0u64..1000u64,
        refused in 0u64..1000u64,
        voided in 1u64..1000u64,
    ) {
        let head = Head {
            author: author.clone(),
            next_seq,
            head: head_id.clone(),
        };
        let head_rt: Head = serde_json::from_str(&serde_json::to_string(&head).unwrap()).unwrap();
        prop_assert_eq!(head_rt, head);

        let withholding = Withholding {
            author,
            announced_next_seq: next_seq,
            announced_head: head_id,
            actual_next_seq,
            undelivered,
        };
        let w_rt: Withholding =
            serde_json::from_str(&serde_json::to_string(&withholding).unwrap()).unwrap();
        prop_assert_eq!(w_rt, withholding);

        // OutcomeSummary skips serializing `voided` on the wire and defaults it to 0 on decode.
        let summary = OutcomeSummary {
            received,
            accepted,
            duplicate,
            fork,
            waiting,
            refused,
            voided,
        };
        let wire = serde_json::to_string(&summary).unwrap();
        prop_assert!(!wire.contains("voided"));
        let decoded: OutcomeSummary = serde_json::from_str(&wire).unwrap();
        prop_assert_eq!(decoded.received, received);
        prop_assert_eq!(decoded.accepted, accepted);
        prop_assert_eq!(decoded.duplicate, duplicate);
        prop_assert_eq!(decoded.fork, fork);
        prop_assert_eq!(decoded.waiting, waiting);
        prop_assert_eq!(decoded.refused, refused);
        prop_assert_eq!(decoded.voided, 0);
    }

    #[test]
    fn bridge_http_response_header_lookup_and_error_display(
        header_val in "[a-zA-Z0-9._/-]{1,32}",
        status in 400u16..600u16,
        code in "[a-z_]{3,24}",
        message in "[a-zA-Z0-9 ._-]{3,40}",
    ) {
        let resp = HttpResponse {
            status: 200,
            headers: vec![
                ("X-Id-Proof".to_owned(), header_val.clone()),
                ("Content-Type".to_owned(), "application/json".to_owned()),
            ],
            body: Vec::new(),
        };
        prop_assert_eq!(resp.header("x-id-proof"), Some(header_val.as_str()));
        prop_assert_eq!(resp.header("X-ID-PROOF"), Some(header_val.as_str()));
        prop_assert_eq!(resp.header("content-type"), Some("application/json"));
        prop_assert_eq!(resp.header("x-missing"), None);

        let err = BridgeHttpError::Refused {
            status,
            code: code.clone(),
            message: message.clone(),
        };
        let rendered = err.to_string();
        prop_assert!(rendered.contains(&status.to_string()));
        prop_assert!(rendered.contains(&code));
        prop_assert!(rendered.contains(&message));

        // Sanity bounds on exported constants.
        prop_assert!(DEFAULT_MAX_RESPONSE_BYTES >= BridgeLimits::default().max_batch_bytes);
        prop_assert!(B02_SNAPSHOT_DEFAULT_TTL_MS <= B02_SNAPSHOT_MAX_TTL_MS);
    }
}
