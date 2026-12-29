//! Property-based audit suite for `id_sync::bridge` (Run 66, Refs #4406).

use ed25519_dalek::SigningKey;
use id_sync::bridge::{
    BridgeDialer, BridgeLimits, Head, OutcomeSummary, Withholding, auth_transcript, body_hash_hex,
    decode_batch, encode_batch,
};
use proptest::prelude::*;

fn small_limits() -> BridgeLimits {
    BridgeLimits {
        max_event_bytes: 64,
        max_batch_events: 8,
        max_batch_bytes: 1024,
        max_want_ids: 32,
    }
}

proptest! {
    #[test]
    fn encode_decode_batch_roundtrips_within_limits(
        events in prop::collection::vec(prop::collection::vec(any::<u8>(), 0..=48), 0..=8)
    ) {
        let limits = small_limits();
        let encoded = encode_batch(&events);
        let decoded = decode_batch(&encoded, &limits);
        prop_assert!(decoded.is_ok(), "valid batch failed to decode: {decoded:?}");
        if let Ok(got) = decoded {
            prop_assert_eq!(got, events);
        }
    }

    #[test]
    fn decode_batch_rejects_oversized_total_bytes(
        events in prop::collection::vec(prop::collection::vec(any::<u8>(), 1..=32), 1..=6)
    ) {
        let encoded = encode_batch(&events);
        let tight = BridgeLimits {
            max_event_bytes: 64,
            max_batch_events: 16,
            max_batch_bytes: encoded.len().saturating_sub(1),
            max_want_ids: 32,
        };
        let err = decode_batch(&encoded, &tight);
        prop_assert!(err.is_err());
        if let Err(e) = err {
            prop_assert!(e.to_string().contains("byte bound"), "unexpected error: {e}");
        }
    }

    #[test]
    fn decode_batch_rejects_excess_event_count(
        events in prop::collection::vec(prop::collection::vec(any::<u8>(), 0..=16), 2..=8)
    ) {
        let encoded = encode_batch(&events);
        let tight = BridgeLimits {
            max_event_bytes: 64,
            max_batch_events: events.len().saturating_sub(1),
            max_batch_bytes: encoded.len().saturating_add(64),
            max_want_ids: 32,
        };
        let err = decode_batch(&encoded, &tight);
        prop_assert!(err.is_err());
        if let Err(e) = err {
            prop_assert!(e.to_string().contains("event bound"), "unexpected error: {e}");
        }
    }

    #[test]
    fn decode_batch_rejects_oversized_single_event(
        payload in prop::collection::vec(any::<u8>(), 1..=64)
    ) {
        let encoded = encode_batch(std::slice::from_ref(&payload));
        let tight = BridgeLimits {
            max_event_bytes: payload.len().saturating_sub(1),
            max_batch_events: 8,
            max_batch_bytes: encoded.len().saturating_add(64),
            max_want_ids: 32,
        };
        let err = decode_batch(&encoded, &tight);
        prop_assert!(err.is_err());
        if let Err(e) = err {
            prop_assert!(e.to_string().contains("byte bound"), "unexpected error: {e}");
        }
    }

    #[test]
    fn decode_batch_rejects_truncation_and_trailing_bytes(
        events in prop::collection::vec(prop::collection::vec(any::<u8>(), 0..=24), 0..=4),
        suffix in prop::collection::vec(any::<u8>(), 1..=16),
    ) {
        let limits = small_limits();
        let encoded = encode_batch(&events);
        for cut in 0..encoded.len() {
            let truncated = &encoded[..cut];
            prop_assert!(
                decode_batch(truncated, &limits).is_err(),
                "truncated prefix of len {cut} unexpectedly decoded"
            );
        }
        let mut extended = encoded.clone();
        extended.extend_from_slice(&suffix);
        let err = decode_batch(&extended, &limits);
        prop_assert!(err.is_err());
        if let Err(e) = err {
            prop_assert!(e.to_string().contains("trailing bytes"), "unexpected error: {e}");
        }
    }

    #[test]
    fn auth_transcript_and_body_hash_invariants(
        binding in "[a-f0-9]{1,32}",
        nonce in "[a-f0-9]{1,64}",
        context in "[a-z0-9_-]{1,16}",
        body in prop::collection::vec(any::<u8>(), 0..=256),
    ) {
        let hash = body_hash_hex(&body);
        prop_assert_eq!(hash.len(), 64);
        prop_assert!(hash.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')));
        let body_hex = body_hash_hex(&body);
        prop_assert_eq!(hash.as_str(), body_hex.as_str());
        if body.is_empty() {
            prop_assert!(hash.starts_with("af1349b9"));
        }

        let transcript = auth_transcript(&binding, &nonce, &context, &hash);
        let text = String::from_utf8(transcript);
        prop_assert!(text.is_ok());
        if let Ok(s) = text {
            let lines: Vec<&str> = s.split('\n').collect();
            prop_assert_eq!(lines.len(), 5);
            prop_assert_eq!(lines[0], "id.bridge-auth.v1");
            prop_assert_eq!(lines[1], binding.as_str());
            prop_assert_eq!(lines[2], nonce.as_str());
            prop_assert_eq!(lines[3], context.as_str());
            prop_assert_eq!(lines[4], hash.as_str());
        }
    }

    #[test]
    fn wire_summary_types_roundtrip_json(
        author in "[a-f0-9]{64}",
        next_seq in any::<u64>(),
        head_id in prop::option::of("[a-f0-9]{64}"),
        actual_next_seq in any::<u64>(),
        undelivered in prop::collection::vec("[a-f0-9]{64}", 0..=4),
        received in any::<u64>(),
        accepted in any::<u64>(),
        duplicate in any::<u64>(),
        fork in any::<u64>(),
        waiting in any::<u64>(),
        refused in any::<u64>(),
        voided in any::<u64>(),
    ) {
        let head = Head {
            author: author.clone(),
            next_seq,
            head: head_id.clone(),
        };
        let head_json = serde_json::to_string(&head);
        prop_assert!(head_json.is_ok());
        if let Ok(j) = head_json {
            let back: Result<Head, _> = serde_json::from_str(&j);
            prop_assert!(back.is_ok());
            if let Ok(b) = back {
                prop_assert_eq!(b, head);
            }
        }

        let withholding = Withholding {
            author,
            announced_next_seq: next_seq,
            announced_head: head_id,
            actual_next_seq,
            undelivered,
        };
        let wh_json = serde_json::to_string(&withholding);
        prop_assert!(wh_json.is_ok());
        if let Ok(j) = wh_json {
            let back: Result<Withholding, _> = serde_json::from_str(&j);
            prop_assert!(back.is_ok());
            if let Ok(b) = back {
                prop_assert_eq!(b, withholding);
            }
        }

        let summary = OutcomeSummary {
            received,
            accepted,
            duplicate,
            fork,
            waiting,
            refused,
            voided,
        };
        let sum_json = serde_json::to_string(&summary);
        prop_assert!(sum_json.is_ok());
        if let Ok(j) = sum_json {
            prop_assert!(!j.contains("voided"));
            let back: Result<OutcomeSummary, _> = serde_json::from_str(&j);
            prop_assert!(back.is_ok());
            if let Ok(b) = back {
                prop_assert_eq!(b.received, received);
                prop_assert_eq!(b.accepted, accepted);
                prop_assert_eq!(b.duplicate, duplicate);
                prop_assert_eq!(b.fork, fork);
                prop_assert_eq!(b.waiting, waiting);
                prop_assert_eq!(b.refused, refused);
                prop_assert_eq!(b.voided, 0);
            }
        }
    }

    #[test]
    fn dialer_debug_redacts_resume_token(
        binding in "[a-f0-9]{8,32}",
        secret_token in "tok_[a-zA-Z0-9]{12,40}",
        seed in any::<[u8; 32]>(),
    ) {
        let mut dialer = BridgeDialer::new(binding.clone(), SigningKey::from_bytes(&seed));
        prop_assert_eq!(dialer.resume_token(), None);
        dialer.set_resume_token(Some(secret_token.clone()));
        prop_assert_eq!(dialer.resume_token(), Some(secret_token.as_str()));

        let rendered = format!("{dialer:?}");
        prop_assert!(rendered.contains(&binding));
        prop_assert!(rendered.contains("<held>"));
        prop_assert!(!rendered.contains(&secret_token));

        dialer.set_resume_token(None);
        prop_assert_eq!(dialer.resume_token(), None);
    }
}
