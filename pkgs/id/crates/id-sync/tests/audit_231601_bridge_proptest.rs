//! Property-based tests for `id_sync::bridge` (Crate Audit 1A, Run 231601).
//!
//! Covers wire tag uniqueness, `BridgeLimits` defaults, `encode_batch`/`decode_batch`
//! round-trips and boundary/truncation/trailing-byte enforcement, `auth_transcript`
//! formatting and domain separation, `body_hash_hex` determinism and pinned empty
//! digest, `Head`/`Withholding`/`OutcomeSummary` JSON invariants, `BridgeError`
//! formatting, and `BridgeDialer` resume-token state transitions.
//!
//! Refs #12915, #4406.

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_sync::bridge::{
    BridgeDialer, BridgeError, BridgeLimits, Head, OutcomeSummary, TAG_ACK, TAG_AUTH, TAG_BATCH,
    TAG_CHALLENGE, TAG_DONE, TAG_ERROR, TAG_HEADS, TAG_HELLO, TAG_HELLO_PAGED, TAG_RANGE,
    TAG_RESUME, TAG_RESUME_PAGED, TAG_RESUMED, TAG_TOKEN, TAG_WANT, TAG_WANT_END, Withholding,
    auth_transcript, body_hash_hex, decode_batch, encode_batch, summarize_outcomes,
};
use proptest::prelude::*;

#[test]
fn wire_tags_are_distinct_and_default_limits_match_contract() {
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
    let unique: BTreeSet<u8> = tags.into_iter().collect();
    assert_eq!(unique.len(), tags.len());
    assert_eq!(TAG_TOKEN, TAG_RESUMED.saturating_add(1));

    let limits = BridgeLimits::default();
    assert_eq!(limits.max_event_bytes, 64 * 1024);
    assert_eq!(limits.max_batch_events, 64);
    assert_eq!(limits.max_batch_bytes, 1024 * 1024);
    assert_eq!(limits.max_want_ids, 512);

    assert_eq!(summarize_outcomes(&[]), OutcomeSummary::default());
    let empty_hash = body_hash_hex(&[]);
    assert_eq!(empty_hash.len(), 64);
    assert!(empty_hash.starts_with("af1349b9"));
}

proptest! {
    #[test]
    fn encode_decode_batch_roundtrip_and_strict_limit_boundaries(
        events in proptest::collection::vec(proptest::collection::vec(any::<u8>(), 0..96), 0..16),
    ) {
        let encoded = encode_batch(&events);
        let expected_len: usize = events
            .iter()
            .fold(4usize, |acc, e| acc.saturating_add(4).saturating_add(e.len()));
        prop_assert_eq!(encoded.len(), expected_len);

        let max_event = events.iter().map(Vec::len).max().unwrap_or(0);
        let exact_limits = BridgeLimits {
            max_batch_bytes: encoded.len(),
            max_batch_events: events.len(),
            max_event_bytes: max_event,
            max_want_ids: 512,
        };
        let Ok(decoded) = decode_batch(&encoded, &exact_limits) else {
            return Err(TestCaseError::fail("decode_batch failed at exact limits"));
        };
        prop_assert_eq!(decoded, events.clone());

        let tight_bytes = BridgeLimits {
            max_batch_bytes: encoded.len().saturating_sub(1),
            ..exact_limits
        };
        prop_assert!(decode_batch(&encoded, &tight_bytes).is_err());

        if !events.is_empty() {
            let tight_count = BridgeLimits {
                max_batch_events: events.len().saturating_sub(1),
                ..exact_limits
            };
            prop_assert!(decode_batch(&encoded, &tight_count).is_err());
        }

        if max_event > 0 {
            let tight_event = BridgeLimits {
                max_event_bytes: max_event.saturating_sub(1),
                ..exact_limits
            };
            prop_assert!(decode_batch(&encoded, &tight_event).is_err());
        }
    }

    #[test]
    fn decode_batch_rejects_truncation_and_trailing_bytes(
        events in proptest::collection::vec(proptest::collection::vec(any::<u8>(), 1..48), 1..8),
        cut_ratio in 0usize..100,
        trailing in proptest::collection::vec(any::<u8>(), 1..16),
    ) {
        let encoded = encode_batch(&events);
        let limits = BridgeLimits::default();

        let cut = cut_ratio % encoded.len();
        if let Some(truncated) = encoded.get(..cut) {
            prop_assert!(decode_batch(truncated, &limits).is_err());
        }

        let mut extended = encoded;
        extended.extend_from_slice(&trailing);
        prop_assert!(decode_batch(&extended, &limits).is_err());
    }

    #[test]
    fn auth_transcript_and_body_hash_hex_domain_separation(
        binding_id in "[a-z0-9_-]{1,32}",
        nonce_hex in "[0-9a-f]{16,64}",
        context in "[a-z0-9._-]{1,32}",
        body_a in proptest::collection::vec(any::<u8>(), 0..128),
        body_b in proptest::collection::vec(any::<u8>(), 0..128),
    ) {
        let hash_a = body_hash_hex(&body_a);
        let hash_b = body_hash_hex(&body_b);
        prop_assert_eq!(hash_a.len(), 64);
        prop_assert!(hash_a.bytes().all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase()));
        prop_assert_eq!(hash_a.clone(), body_hash_hex(&body_a));
        if body_a != body_b {
            prop_assert_ne!(hash_a.clone(), hash_b.clone());
        }

        let tx_a = auth_transcript(&binding_id, &nonce_hex, &context, &hash_a);
        let Ok(tx_str) = std::str::from_utf8(&tx_a) else {
            return Err(TestCaseError::fail("auth_transcript produced non-UTF-8"));
        };
        let lines: Vec<&str> = tx_str.split(char::from(10)).collect();
        prop_assert_eq!(
            lines,
            vec![
                "id.bridge-auth.v1",
                binding_id.as_str(),
                nonce_hex.as_str(),
                context.as_str(),
                hash_a.as_str(),
            ]
        );

        let alt_tx = auth_transcript(&format!("{binding_id}_x"), &nonce_hex, &context, &hash_a);
        prop_assert_ne!(tx_a, alt_tx);
    }

    #[test]
    fn head_withholding_and_outcome_summary_json_invariants(
        author in "[0-9a-f]{64}",
        next_seq in any::<u64>(),
        actual_seq in any::<u64>(),
        head_opt in prop::option::of("[0-9a-f]{64}"),
        undelivered in proptest::collection::vec("[0-9a-f]{64}", 0..6),
        received in any::<u64>(),
        accepted in any::<u64>(),
        duplicate in any::<u64>(),
        fork in any::<u64>(),
        waiting in any::<u64>(),
        refused in any::<u64>(),
        voided in 1u64..1000,
    ) {
        let head = Head {
            author: author.clone(),
            next_seq,
            head: head_opt.clone(),
        };
        let Ok(head_json) = serde_json::to_string(&head) else {
            return Err(TestCaseError::fail("Head serialize failed"));
        };
        let Ok(head_rt) = serde_json::from_str::<Head>(&head_json) else {
            return Err(TestCaseError::fail("Head deserialize failed"));
        };
        prop_assert_eq!(head_rt, head);

        let withholding = Withholding {
            author,
            announced_next_seq: next_seq,
            announced_head: head_opt,
            actual_next_seq: actual_seq,
            undelivered,
        };
        let Ok(w_json) = serde_json::to_string(&withholding) else {
            return Err(TestCaseError::fail("Withholding serialize failed"));
        };
        let Ok(w_rt) = serde_json::from_str::<Withholding>(&w_json) else {
            return Err(TestCaseError::fail("Withholding deserialize failed"));
        };
        prop_assert_eq!(w_rt, withholding);

        let summary = OutcomeSummary {
            received,
            accepted,
            duplicate,
            fork,
            waiting,
            refused,
            voided,
        };
        let Ok(sum_val) = serde_json::to_value(summary) else {
            return Err(TestCaseError::fail("OutcomeSummary to_value failed"));
        };
        prop_assert!(sum_val.get("voided").is_none());
        let Ok(sum_rt) = serde_json::from_value::<OutcomeSummary>(sum_val) else {
            return Err(TestCaseError::fail("OutcomeSummary from_value failed"));
        };
        prop_assert_eq!(sum_rt.voided, 0);
        prop_assert_eq!(sum_rt.received, received);
        prop_assert_eq!(sum_rt.accepted, accepted);
    }

    #[test]
    fn bridge_dialer_resume_token_and_error_display(
        key_bytes in any::<[u8; 32]>(),
        binding in "[a-z0-9_-]{1,24}",
        token in "[a-zA-Z0-9_-]{1,48}",
        paged in any::<bool>(),
        expected_tag in any::<u8>(),
        got_tag in any::<u8>(),
    ) {
        let key = SigningKey::from_bytes(&key_bytes);
        let mut dialer = BridgeDialer::new(binding, key)
            .with_paged_heads(paged)
            .with_limits(BridgeLimits::default());
        prop_assert_eq!(dialer.resume_token(), None);
        { let dialer_debug = format!("{dialer:?}"); prop_assert!(!dialer_debug.is_empty()); }

        dialer.set_resume_token(Some(token.clone()));
        prop_assert_eq!(dialer.resume_token(), Some(token.as_str()));

        dialer.set_resume_token(None);
        prop_assert_eq!(dialer.resume_token(), None);

        let err_session = BridgeError::Session {
            code: String::from("auth_failed"),
            message: String::from("denied"),
        };
        { let session_msg = format!("{err_session}"); prop_assert!(session_msg.contains("auth_failed")); }
        { let closed_msg = format!("{}", BridgeError::Closed); prop_assert!(closed_msg.contains("closed")); }
        let err_tag = BridgeError::UnexpectedTag {
            expected: expected_tag,
            got: got_tag,
        };
        let tag_msg = format!("{err_tag}");
        { let expected_msg = format!("{expected_tag}"); prop_assert!(tag_msg.contains(&expected_msg)); }
        { let got_msg = format!("{got_tag}"); prop_assert!(tag_msg.contains(&got_msg)); }
    }
}
