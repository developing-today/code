//! Property-based tests for `id_sync::bridge` and `id_sync::transfer`
//! (Refs #4973, #4975, #5191, #5345, #12911, #14644, #16360).
//!
//! Covers:
//! - Lossless round-trip and exact wire framing of `bridge::encode_batch` / `bridge::decode_batch`.
//! - Strict enforcement of `BridgeLimits` (total bytes, event count, per-event size), truncation, and trailing-byte rejection.
//! - Determinism, length, and empty-body BLAKE3 pinning of `bridge::body_hash_hex`, plus 5-line `bridge::auth_transcript` framing.
//! - Pairwise distinctness of wire frame `TAG_*` constants, `BridgeDialer` resume-token state transitions, and `BridgeError` display formatting.
//! - `transfer::TransferReceipt` structural invariants, clone/equality symmetry, and idempotency/replacement flag orthogonality.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use ed25519_dalek::SigningKey;
use id_sync::bridge::{
    BridgeDialer, BridgeError, BridgeLimits, TAG_ACK, TAG_AUTH, TAG_BATCH, TAG_CHALLENGE, TAG_DONE,
    TAG_ERROR, TAG_HELLO, TAG_RANGE, TAG_RESUME, TAG_RESUMED, TAG_TOKEN, TAG_WANT, TAG_WANT_END,
    auth_transcript, body_hash_hex, decode_batch, encode_batch,
};
use id_sync::transfer::TransferReceipt;
use iroh_base::SecretKey;
use iroh_blobs::Hash;
use proptest::prelude::*;
use std::collections::BTreeSet;

fn safe_line_token() -> impl Strategy<Value = String> {
    "[a-zA-Z0-9._:/-]{1,40}"
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// Any batch of events within `BridgeLimits::default()` encodes via `encode_batch`
    /// with exact wire length `4 + sum(4 + e.len())` and decodes back identically.
    #[test]
    fn prop_encode_decode_batch_roundtrip(
        events in prop::collection::vec(prop::collection::vec(any::<u8>(), 0..128), 0..24),
    ) {
        let encoded = encode_batch(&events);
        let expected_len: usize = 4 + events.iter().map(|e| 4 + e.len()).sum::<usize>();
        prop_assert_eq!(encoded.len(), expected_len);

        let limits = BridgeLimits::default();
        let decoded = decode_batch(&encoded, &limits).expect("default limits accept small batch");
        prop_assert_eq!(decoded, events);
    }

    /// `decode_batch` rejects batches exceeding `max_batch_bytes`, `max_batch_events`,
    /// or `max_event_bytes`, as well as any truncated prefix or trailing byte(s).
    #[test]
    fn prop_decode_batch_enforces_limits_truncation_and_trailing(
        events in prop::collection::vec(prop::collection::vec(any::<u8>(), 1..64), 1..12),
        extra in prop::collection::vec(any::<u8>(), 1..16),
        cut_ratio in 0usize..100usize,
    ) {
        let encoded = encode_batch(&events);
        let max_ev = events.iter().map(Vec::len).max().unwrap_or(0);

        // Tight max_batch_bytes fails.
        let tight_bytes = BridgeLimits {
            max_batch_bytes: encoded.len().saturating_sub(1),
            ..BridgeLimits::default()
        };
        prop_assert!(decode_batch(&encoded, &tight_bytes).is_err());

        // Tight max_batch_events fails.
        let tight_count = BridgeLimits {
            max_batch_events: events.len().saturating_sub(1),
            ..BridgeLimits::default()
        };
        prop_assert!(decode_batch(&encoded, &tight_count).is_err());

        // Tight max_event_bytes fails.
        let tight_event = BridgeLimits {
            max_event_bytes: max_ev.saturating_sub(1),
            ..BridgeLimits::default()
        };
        prop_assert!(decode_batch(&encoded, &tight_event).is_err());

        // Any strict prefix is rejected as truncated.
        let cut = cut_ratio % encoded.len();
        prop_assert!(decode_batch(&encoded[..cut], &BridgeLimits::default()).is_err());

        // Trailing bytes are rejected.
        let mut with_trailing = encoded;
        with_trailing.extend_from_slice(&extra);
        prop_assert!(decode_batch(&with_trailing, &BridgeLimits::default()).is_err());
    }

    /// `body_hash_hex` is deterministic, always 64 lowercase hex characters, and matches
    /// the pinned empty-body BLAKE3 prefix `af1349b9`. `auth_transcript` always formats
    /// exactly 5 newline-separated lines beginning with `id.bridge-auth.v1`.
    #[test]
    fn prop_auth_transcript_and_body_hash_hex(
        binding_id in safe_line_token(),
        nonce_hex in "[0-9a-f]{16,64}",
        context in safe_line_token(),
        body in prop::collection::vec(any::<u8>(), 0..256),
    ) {
        let h1 = body_hash_hex(&body);
        let h2 = body_hash_hex(&body);
        prop_assert_eq!(&h1, &h2);
        prop_assert_eq!(h1.len(), 64);
        prop_assert!(h1.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')));

        let empty_hash = body_hash_hex(&[]);
        prop_assert!(empty_hash.starts_with("af1349b9"));

        let transcript = auth_transcript(&binding_id, &nonce_hex, &context, &h1);
        let text = String::from_utf8(transcript).expect("transcript is valid UTF-8");
        let lines: Vec<&str> = text.split('\n').collect();
        prop_assert_eq!(lines.len(), 5);
        prop_assert_eq!(lines[0], "id.bridge-auth.v1");
        prop_assert_eq!(lines[1], binding_id.as_str());
        prop_assert_eq!(lines[2], nonce_hex.as_str());
        prop_assert_eq!(lines[3], context.as_str());
        prop_assert_eq!(lines[4], h1.as_str());
    }

    /// All 13 bridge wire tags are pairwise distinct; `BridgeDialer` starts with no
    /// resume token and faithfully stores/clears arbitrary resume tokens; `BridgeError`
    /// variants render non-empty diagnostic strings.
    #[test]
    fn prop_bridge_dialer_resume_token_and_error_display(
        key_bytes in any::<[u8; 32]>(),
        binding_id in safe_line_token(),
        token in prop::option::of(safe_line_token()),
        code in safe_line_token(),
        message in safe_line_token(),
        expected_tag in any::<u8>(),
        got_tag in any::<u8>(),
    ) {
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
            TAG_ERROR,
        ];
        let unique: BTreeSet<u8> = tags.into_iter().collect();
        prop_assert_eq!(unique.len(), tags.len());

        let signing_key = SigningKey::from_bytes(&key_bytes);
        let mut dialer = BridgeDialer::new(binding_id, signing_key).with_limits(BridgeLimits::default());
        prop_assert_eq!(dialer.resume_token(), None);

        dialer.set_resume_token(token.clone());
        prop_assert_eq!(dialer.resume_token(), token.as_deref());

        dialer.set_resume_token(None);
        prop_assert_eq!(dialer.resume_token(), None);

        let err_session = BridgeError::Session { code: code.clone(), message: message.clone() };
        let s_session = err_session.to_string();
        prop_assert!(s_session.contains(&code));
        prop_assert!(s_session.contains(&message));

        let s_closed = BridgeError::Closed.to_string();
        prop_assert!(!s_closed.is_empty());

        let err_tag = BridgeError::UnexpectedTag { expected: expected_tag, got: got_tag };
        let s_tag = err_tag.to_string();
        prop_assert!(s_tag.contains(&expected_tag.to_string()));
        prop_assert!(s_tag.contains(&got_tag.to_string()));
    }

    /// `TransferReceipt` preserves content hash, endpoint identity, names, and
    /// `already_present`/`replaced` flags cleanly across `Clone`, `PartialEq`, and `Debug`.
    #[test]
    fn prop_transfer_receipt_clone_eq_and_flags(
        payload in prop::collection::vec(any::<u8>(), 0..128),
        dest_seed in any::<[u8; 32]>(),
        source_name in safe_line_token(),
        dest_name in safe_line_token(),
        already_present in any::<bool>(),
        replaced in any::<bool>(),
    ) {
        let hash = Hash::new(&payload);
        let dest = SecretKey::from_bytes(&dest_seed).public();
        let receipt = TransferReceipt {
            hash,
            source_name: source_name.clone(),
            dest_name: dest_name.clone(),
            dest,
            already_present,
            replaced,
        };
        let cloned = receipt.clone();
        prop_assert_eq!(&receipt, &cloned);
        prop_assert_eq!(receipt.hash, hash);
        prop_assert_eq!(receipt.dest, dest);
        prop_assert_eq!(receipt.source_name.as_str(), source_name.as_str());
        prop_assert_eq!(receipt.dest_name.as_str(), dest_name.as_str());
        prop_assert_eq!(receipt.already_present, already_present);
        prop_assert_eq!(receipt.replaced, replaced);
        prop_assert!(!format!("{receipt:?}").is_empty(), "condition must hold");

        let mut flipped = cloned;
        flipped.already_present = !already_present;
        prop_assert_ne!(receipt, flipped);
    }
}
