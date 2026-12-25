//! Property-based tests for `id_sync::bridge` wire codec, transcripts, and dialer state.
//!
//! Covers `encode_batch`/`decode_batch` round-trips and malformed/oversized/truncated
//! boundary rejections, `auth_transcript` domain separation, `body_hash_hex` determinism
//! and injectivity, `summarize_outcomes` baseline invariants, and `BridgeDialer`
//! resume-token state transitions.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_sync::bridge::{
    BridgeDialer, BridgeLimits, OutcomeSummary, auth_transcript, body_hash_hex, decode_batch,
    encode_batch, summarize_outcomes,
};
use proptest::prelude::*;

proptest! {
    #[test]
    fn encode_decode_batch_roundtrip_within_limits(
        events in proptest::collection::vec(proptest::collection::vec(any::<u8>(), 0..128), 0..24),
    ) {
        let encoded = encode_batch(&events);
        let max_event = events.iter().map(Vec::len).max().unwrap_or(0);
        let limits = BridgeLimits {
            max_batch_bytes: encoded.len(),
            max_batch_events: events.len(),
            max_event_bytes: max_event,
            ..BridgeLimits::default()
        };
        let decoded = decode_batch(&encoded, &limits).unwrap();
        prop_assert_eq!(decoded, events);
    }

    #[test]
    fn decode_batch_rejects_truncation_and_trailing_bytes(
        events in proptest::collection::vec(proptest::collection::vec(any::<u8>(), 1..64), 1..12),
        trailing in proptest::collection::vec(any::<u8>(), 1..16),
        cut_ratio in 1usize..100,
    ) {
        let encoded = encode_batch(&events);
        let limits = BridgeLimits {
            max_batch_bytes: encoded.len() + trailing.len() + 16,
            max_batch_events: events.len() + 4,
            max_event_bytes: 1024,
            ..BridgeLimits::default()
        };

        // Any strict prefix is rejected as truncated.
        let cut_len = (encoded.len() * cut_ratio) / 100;
        let cut_len = cut_len.min(encoded.len() - 1);
        prop_assert!(decode_batch(&encoded[..cut_len], &limits).is_err());

        // Trailing bytes after a complete batch are rejected.
        let mut with_trailing = encoded;
        with_trailing.extend_from_slice(&trailing);
        prop_assert!(decode_batch(&with_trailing, &limits).is_err());
    }

    #[test]
    fn decode_batch_enforces_byte_count_and_event_bounds(
        events in proptest::collection::vec(proptest::collection::vec(any::<u8>(), 1..64), 1..8),
    ) {
        let encoded = encode_batch(&events);
        let max_event = events.iter().map(Vec::len).max().unwrap_or(1);

        // Tight max_batch_bytes rejects.
        let tight_bytes = BridgeLimits {
            max_batch_bytes: encoded.len() - 1,
            max_batch_events: events.len() + 1,
            max_event_bytes: max_event + 1,
            ..BridgeLimits::default()
        };
        prop_assert!(decode_batch(&encoded, &tight_bytes).is_err());

        // Tight max_batch_events rejects.
        let tight_count = BridgeLimits {
            max_batch_bytes: encoded.len() + 1,
            max_batch_events: events.len() - 1,
            max_event_bytes: max_event + 1,
            ..BridgeLimits::default()
        };
        prop_assert!(decode_batch(&encoded, &tight_count).is_err());

        // Tight max_event_bytes rejects.
        let tight_event = BridgeLimits {
            max_batch_bytes: encoded.len() + 1,
            max_batch_events: events.len() + 1,
            max_event_bytes: max_event - 1,
            ..BridgeLimits::default()
        };
        prop_assert!(decode_batch(&encoded, &tight_event).is_err());
    }

    #[test]
    fn decode_batch_never_panics_on_arbitrary_bytes(
        raw in proptest::collection::vec(any::<u8>(), 0..256),
        max_batch_bytes in 0usize..512,
        max_batch_events in 0usize..32,
        max_event_bytes in 0usize..256,
    ) {
        let limits = BridgeLimits {
            max_batch_bytes,
            max_batch_events,
            max_event_bytes,
            ..BridgeLimits::default()
        };
        let _ = decode_batch(&raw, &limits);
    }

    #[test]
    fn auth_transcript_is_domain_prefixed_and_injective(
        binding_a in "[a-z0-9_-]{1,24}",
        binding_b in "[a-z0-9_-]{1,24}",
        nonce in "[0-9a-f]{16,32}",
        context in "[a-z0-9._-]{1,24}",
        body_a in proptest::collection::vec(any::<u8>(), 0..64),
        body_b in proptest::collection::vec(any::<u8>(), 0..64),
    ) {
        let hash_a = body_hash_hex(&body_a);
        let hash_b = body_hash_hex(&body_b);
        prop_assert_eq!(hash_a.len(), 64);
        prop_assert!(hash_a.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')));
        prop_assert!(body_hash_hex(&[]).starts_with("af1349b9"));

        let t_a = auth_transcript(&binding_a, &nonce, &context, &hash_a);
        let t_b = auth_transcript(&binding_b, &nonce, &context, &hash_b);
        let text_a = std::str::from_utf8(&t_a).unwrap();
        let lines: Vec<&str> = text_a.split('\n').collect();
        prop_assert_eq!(lines.len(), 5);
        prop_assert_eq!(lines[0], "id.bridge-auth.v1");
        prop_assert_eq!(lines[1], binding_a.as_str());
        prop_assert_eq!(lines[2], nonce.as_str());
        prop_assert_eq!(lines[3], context.as_str());
        prop_assert_eq!(lines[4], hash_a.as_str());

        if binding_a != binding_b || body_a != body_b {
            prop_assert_ne!(t_a, t_b);
        }
    }

    #[test]
    fn bridge_dialer_resume_token_and_empty_outcome_summary(
        seed in any::<[u8; 32]>(),
        binding_id in "[a-z0-9_-]{1,24}",
        token in proptest::option::of("[a-zA-Z0-9._-]{1,48}"),
    ) {
        let key = SigningKey::from_bytes(&seed);
        let mut dialer = BridgeDialer::new(binding_id, key);
        prop_assert_eq!(dialer.resume_token(), None);
        dialer.set_resume_token(token.clone());
        prop_assert_eq!(dialer.resume_token(), token.as_deref());
        dialer.set_resume_token(None);
        prop_assert_eq!(dialer.resume_token(), None);

        let empty = summarize_outcomes(&[]);
        prop_assert_eq!(empty, OutcomeSummary::default());
    }
}
