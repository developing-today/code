//! Property-based tests for `bridge` batch framing, `BridgeLimits`
//! enforcement, `auth_transcript` / `body_hash_hex` determinism, and wire
//! metadata serde round-trips.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_sync::bridge::{
    BridgeDialer, BridgeLimits, Head, OutcomeSummary, Withholding, auth_transcript, body_hash_hex,
    decode_batch, encode_batch,
};
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// `encode_batch` / `decode_batch` round-trips faithfully when within
    /// `BridgeLimits`, rejects batches exceeding `max_batch_events`,
    /// `max_event_bytes`, or `max_batch_bytes`, and rejects truncated inputs.
    #[test]
    fn bridge_batch_codec_round_trip_and_limits_invariants(
        events in prop::collection::vec(prop::collection::vec(any::<u8>(), 0..96), 0..12),
    ) {
        let encoded = encode_batch(&events);
        let generous = BridgeLimits {
            max_event_bytes: 1_024,
            max_batch_events: 64,
            max_batch_bytes: 65_536,
            max_want_ids: 64,
        };
        let decoded = decode_batch(&encoded, &generous).unwrap();
        prop_assert_eq!(decoded, events.clone());

        // Truncating any non-empty encoded batch must fail cleanly without panicking.
        if !encoded.is_empty() {
            prop_assert!(decode_batch(&encoded[..encoded.len() - 1], &generous).is_err());
        }

        // Tight max_batch_events rejects when events.len() > limit.
        if !events.is_empty() {
            let tight_count = BridgeLimits {
                max_batch_events: events.len() - 1,
                ..generous.clone()
            };
            prop_assert!(decode_batch(&encoded, &tight_count).is_err());
        }

        // Tight max_event_bytes rejects when any event exceeds it.
        if let Some(max_len) = events.iter().map(Vec::len).max() {
            if max_len > 0 {
                let tight_event = BridgeLimits {
                    max_event_bytes: max_len - 1,
                    ..generous.clone()
                };
                prop_assert!(decode_batch(&encoded, &tight_event).is_err());
            }
        }

        // Tight max_batch_bytes rejects when encoded length exceeds it.
        if !encoded.is_empty() {
            let tight_bytes = BridgeLimits {
                max_batch_bytes: encoded.len() - 1,
                ..generous
            };
            prop_assert!(decode_batch(&encoded, &tight_bytes).is_err());
        }
    }

    /// `body_hash_hex` produces deterministic 64-char lowercase hex digests and
    /// `auth_transcript` binds domain, binding_id, nonce, context, and body hash.
    #[test]
    fn bridge_auth_transcript_and_body_hash_invariants(
        body in prop::collection::vec(any::<u8>(), 0..128),
        binding_id in "[a-z0-9_-]{1,16}",
        nonce_hex in "[0-9a-f]{8,16}",
        context in "[a-z0-9_.-]{1,16}",
    ) {
        let h1 = body_hash_hex(&body);
        let h2 = body_hash_hex(&body);
        prop_assert_eq!(&h1, &h2);
        prop_assert_eq!(h1.len(), 64);
        prop_assert!(h1.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')));

        let mut flipped = body.clone();
        flipped.push(0x42);
        prop_assert_ne!(body_hash_hex(&flipped), h1.clone());

        let t1 = auth_transcript(&binding_id, &nonce_hex, &context, &h1);
        let t2 = auth_transcript(&binding_id, &nonce_hex, &context, &h1);
        prop_assert_eq!(&t1, &t2);
        prop_assert!(t1.starts_with(b"id.bridge-auth.v1\n"));

        let t_other = auth_transcript(&binding_id, &nonce_hex, "other-ctx", &h1);
        if context != "other-ctx" {
            prop_assert_ne!(t1, t_other);
        }
    }

    /// `Head`, `Withholding`, and `OutcomeSummary` JSON round-trips preserve
    /// wire fields (with `OutcomeSummary::voided` omitted on wire and
    /// defaulting to 0), and `BridgeDialer` tracks resume token updates.
    #[test]
    fn bridge_wire_types_and_dialer_resume_token_invariants(
        next_seq in 0u64..100_000,
        actual_seq in 0u64..100_000,
        accepted in 0u64..1_000,
        duplicate in 0u64..1_000,
        fork in 0u64..100,
        waiting in 0u64..100,
        refused in 0u64..100,
        voided in 1u64..100,
        token_opt in proptest::option::of("[a-z0-9]{4,16}"),
    ) {
        let head = Head {
            author: "aa".repeat(32),
            next_seq,
            head: Some("bb".repeat(32)),
        };
        let head_json = serde_json::to_string(&head).unwrap();
        let head_back: Head = serde_json::from_str(&head_json).unwrap();
        prop_assert_eq!(head_back.author, head.author);
        prop_assert_eq!(head_back.next_seq, head.next_seq);
        prop_assert_eq!(head_back.head, head.head);

        let withholding = Withholding {
            author: "cc".repeat(32),
            announced_next_seq: next_seq,
            announced_head: None,
            actual_next_seq: actual_seq,
            undelivered: vec!["dd".repeat(32)],
        };
        let w_json = serde_json::to_string(&withholding).unwrap();
        let w_back: Withholding = serde_json::from_str(&w_json).unwrap();
        prop_assert_eq!(w_back.announced_next_seq, withholding.announced_next_seq);
        prop_assert_eq!(w_back.actual_next_seq, withholding.actual_next_seq);
        prop_assert_eq!(w_back.undelivered, withholding.undelivered);

        let summary = OutcomeSummary {
            received: accepted + duplicate + fork + waiting + refused + voided,
            accepted,
            duplicate,
            fork,
            waiting,
            refused,
            voided,
        };
        let s_json = serde_json::to_string(&summary).unwrap();
        prop_assert!(!s_json.contains("voided"));
        let s_back: OutcomeSummary = serde_json::from_str(&s_json).unwrap();
        prop_assert_eq!(s_back.received, summary.received);
        prop_assert_eq!(s_back.accepted, summary.accepted);
        prop_assert_eq!(s_back.voided, 0);

        let mut dialer = BridgeDialer::new("bind-1", SigningKey::from_bytes(&[7u8; 32]));
        prop_assert_eq!(dialer.resume_token(), None);
        dialer.set_resume_token(token_opt.clone());
        prop_assert_eq!(dialer.resume_token(), token_opt.as_deref());
    }
}
