//! Property-based tests for `id_sync::bridge` core wire codec and helpers:
//! `encode_batch` / `decode_batch` round-trips and boundary/truncation errors,
//! `body_hash_hex`, `auth_transcript`, `BridgeDialer` config/redaction, and
//! `summarize_outcomes` count conservation.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_store::event_types::{Ingest, Refusal};
use id_sync::bridge::{
    BridgeDialer, BridgeLimits, OutcomeSummary, auth_transcript, body_hash_hex, decode_batch,
    encode_batch, summarize_outcomes,
};
use proptest::prelude::*;

proptest! {
    #[test]
    fn encode_decode_batch_round_trips_and_rejects_truncation_or_trailing_bytes(
        events in prop::collection::vec(prop::collection::vec(any::<u8>(), 0..=48), 0..=8),
        extra in any::<u8>(),
    ) {
        let limits = BridgeLimits::default();
        let wire = encode_batch(&events);
        let decoded = decode_batch(&wire, &limits).expect("decode valid batch");
        prop_assert_eq!(&decoded, &events);

        // Appending any trailing byte invalidates the batch frame.
        let mut with_trailing = wire.clone();
        with_trailing.push(extra);
        prop_assert!(decode_batch(&with_trailing, &limits).is_err());

        // Truncating any non-empty encoded batch invalidates it.
        if !wire.is_empty() {
            let truncated = &wire[..wire.len() - 1];
            prop_assert!(decode_batch(truncated, &limits).is_err());
        }
    }

    #[test]
    fn decode_batch_enforces_event_count_event_size_and_batch_size_limits(
        max_events in 1usize..=4,
        max_event_bytes in 2usize..=24,
    ) {
        let over_count: Vec<Vec<u8>> = (0..=max_events).map(|_| vec![1u8; 2]).collect();
        let limits = BridgeLimits {
            max_event_bytes: 64,
            max_batch_events: max_events,
            max_batch_bytes: 4096,
            max_want_ids: 16,
        };
        prop_assert!(decode_batch(&encode_batch(&over_count), &limits).is_err());

        let over_event = vec![vec![2u8; max_event_bytes + 1]];
        let event_limits = BridgeLimits {
            max_event_bytes,
            max_batch_events: 8,
            max_batch_bytes: 4096,
            max_want_ids: 16,
        };
        prop_assert!(decode_batch(&encode_batch(&over_event), &event_limits).is_err());

        let wire = encode_batch(&[vec![3u8; 8]]);
        let byte_limits = BridgeLimits {
            max_event_bytes: 64,
            max_batch_events: 8,
            max_batch_bytes: wire.len().saturating_sub(1),
            max_want_ids: 16,
        };
        prop_assert!(decode_batch(&wire, &byte_limits).is_err());
    }

    #[test]
    fn body_hash_hex_and_auth_transcript_are_deterministic_and_input_sensitive(
        body_a in prop::collection::vec(any::<u8>(), 0..=64),
        body_b in prop::collection::vec(any::<u8>(), 0..=64),
        binding_a in "[a-z0-9-]{1,12}",
        binding_b in "[a-z0-9-]{1,12}",
        nonce_a in "[a-f0-9]{8,16}",
        nonce_b in "[a-f0-9]{8,16}",
        ctx_a in "[a-z-]{1,12}",
        ctx_b in "[a-z-]{1,12}",
    ) {
        let hash_a = body_hash_hex(&body_a);
        let hash_b = body_hash_hex(&body_b);
        prop_assert_eq!(hash_a.len(), 64);
        prop_assert!(hash_a.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')));
        prop_assert_eq!(&hash_a, &body_hash_hex(&body_a));
        if body_a != body_b {
            prop_assert_ne!(&hash_a, &hash_b);
        }

        let t1 = auth_transcript(&binding_a, &nonce_a, &ctx_a, &hash_a);
        let t2 = auth_transcript(&binding_a, &nonce_a, &ctx_a, &hash_a);
        prop_assert_eq!(&t1, &t2);

        if binding_a != binding_b {
            prop_assert_ne!(&t1, &auth_transcript(&binding_b, &nonce_a, &ctx_a, &hash_a));
        }
        if nonce_a != nonce_b {
            prop_assert_ne!(&t1, &auth_transcript(&binding_a, &nonce_b, &ctx_a, &hash_a));
        }
        if ctx_a != ctx_b {
            prop_assert_ne!(&t1, &auth_transcript(&binding_a, &nonce_a, &ctx_b, &hash_a));
        }
        if hash_a != hash_b {
            prop_assert_ne!(&t1, &auth_transcript(&binding_a, &nonce_a, &ctx_a, &hash_b));
        }
    }

    #[test]
    fn bridge_dialer_token_round_trip_and_outcome_summary_conservation(
        seed in any::<[u8; 32]>(),
        binding_id in "[a-z0-9-]{1,16}",
        token in prop::option::of("[a-f0-9]{16,32}"),
        refusal_kinds in prop::collection::vec(0u8..3u8, 0..=16),
    ) {
        let mut dialer = BridgeDialer::new(binding_id.clone(), SigningKey::from_bytes(&seed))
            .with_paged_heads(true)
            .with_limits(BridgeLimits::default());
        prop_assert_eq!(dialer.resume_token(), None);
        dialer.set_resume_token(token.clone());
        prop_assert_eq!(dialer.resume_token(), token.as_deref());

        let dbg = format!("{dialer:?}");
        prop_assert!(dbg.contains(binding_id.as_str()));

        let outcomes: Vec<Ingest> = refusal_kinds
            .iter()
            .map(|k| match k {
                0 => Ingest::Refused(Refusal::Malformed("bad".to_owned())),
                1 => Ingest::Refused(Refusal::Frozen),
                _ => Ingest::Refused(Refusal::WaitingFull),
            })
            .collect();
        let summary = summarize_outcomes(&outcomes);
        let total = u64::try_from(outcomes.len()).expect("outcome count fits in u64");
        prop_assert_eq!(summary.refused, total);
        prop_assert_eq!(
            summary.accepted
                + summary.duplicate
                + summary.fork
                + summary.waiting
                + summary.refused
                + summary.voided,
            total
        );
        prop_assert_eq!(summarize_outcomes(&[]), OutcomeSummary::default());
    }
}
