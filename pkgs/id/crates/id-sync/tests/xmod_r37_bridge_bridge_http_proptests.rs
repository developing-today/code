//! Run 37 property-based tests for `bridge` and `bridge_http` (Refs #4406).

use id_sync::bridge::{
    BridgeLimits, Head, OutcomeSummary, Withholding, auth_transcript, body_hash_hex, decode_batch,
    encode_batch,
};
use id_sync::bridge_http::{
    B02_SNAPSHOT_DEFAULT_TTL_MS, B02_SNAPSHOT_MAX_TTL_MS, B02SnapshotPublisher, HttpResponse,
    b02_snapshot_wire,
};
use id_sync::federation::slices::b02_key_revocation::{
    RevocationReason, RevocationRecord, RevocationSubject,
};
use proptest::prelude::*;

fn arb_reason() -> impl Strategy<Value = RevocationReason> {
    prop_oneof![
        Just(RevocationReason::KeyCompromise),
        Just(RevocationReason::PeerCompromise),
        Just(RevocationReason::AdministrativeDisable),
    ]
}

proptest! {
    /// `encode_batch` / `decode_batch` round-trip exactly within `BridgeLimits`,
    /// and trailing bytes or truncation are always rejected.
    #[test]
    fn prop_bridge_batch_codec_roundtrip_and_framing(
        events in prop::collection::vec(prop::collection::vec(any::<u8>(), 0..64), 0..16),
        extra in prop::collection::vec(any::<u8>(), 1..8),
    ) {
        let limits = BridgeLimits::default();
        let encoded = encode_batch(&events);
        let expected_len: usize = 4 + events.iter().map(|e| 4 + e.len()).sum::<usize>();
        prop_assert_eq!(encoded.len(), expected_len);

        let decoded = decode_batch(&encoded, &limits);
        prop_assert!(decoded.is_ok());
        if let Ok(out) = decoded {
            prop_assert_eq!(out, events);
        }

        // Trailing bytes are always refused.
        let mut with_trailing = encoded.clone();
        with_trailing.extend_from_slice(&extra);
        prop_assert!(decode_batch(&with_trailing, &limits).is_err());

        // Truncating any non-empty prefix (at least 1 byte) is always refused.
        let truncated = &encoded[..encoded.len() - 1];
        prop_assert!(decode_batch(truncated, &limits).is_err());
    }

    /// `decode_batch` enforces `max_batch_bytes`, `max_batch_events`, and
    /// `max_event_bytes` bounds strictly.
    #[test]
    fn prop_bridge_batch_decode_enforces_limits(
        events in prop::collection::vec(prop::collection::vec(any::<u8>(), 1..32), 1..8),
    ) {
        let encoded = encode_batch(&events);
        let max_ev = events.iter().map(|e| e.len()).max().unwrap_or(0);

        // Tight max_batch_bytes fails.
        let lim_bytes = BridgeLimits {
            max_batch_bytes: encoded.len() - 1,
            ..BridgeLimits::default()
        };
        prop_assert!(decode_batch(&encoded, &lim_bytes).is_err());

        // Tight max_batch_events fails.
        let lim_events = BridgeLimits {
            max_batch_events: events.len() - 1,
            ..BridgeLimits::default()
        };
        prop_assert!(decode_batch(&encoded, &lim_events).is_err());

        // Tight max_event_bytes fails.
        if max_ev > 0 {
            let lim_ev = BridgeLimits {
                max_event_bytes: max_ev - 1,
                ..BridgeLimits::default()
            };
            prop_assert!(decode_batch(&encoded, &lim_ev).is_err());
        }
    }

    /// `auth_transcript` formats the 5-line `id.bridge-auth.v1` transcript
    /// deterministically, and `body_hash_hex` returns a 64-char lowercase hex
    /// BLAKE3 digest matching `blake3::hash`.
    #[test]
    fn prop_bridge_auth_transcript_and_body_hash_hex(
        binding_id in "[a-z0-9_-]{1,16}",
        nonce_hex in "[0-9a-f]{8,32}",
        context in "[a-z0-9/._-]{1,24}",
        body in prop::collection::vec(any::<u8>(), 0..128),
    ) {
        let hash_hex = body_hash_hex(&body);
        prop_assert_eq!(hash_hex.len(), 64);
        prop_assert!(hash_hex.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)));
        let expected_hex = blake3::hash(&body).to_hex().to_string();
        prop_assert_eq!(hash_hex.as_str(), expected_hex.as_str());

        let transcript = auth_transcript(&binding_id, &nonce_hex, &context, &hash_hex);
        let text = String::from_utf8(transcript);
        prop_assert!(text.is_ok());
        if let Ok(s) = text {
            let lines: Vec<&str> = s.split('\n').collect();
            prop_assert_eq!(lines.len(), 5);
            prop_assert_eq!(lines[0], "id.bridge-auth.v1");
            prop_assert_eq!(lines[1], binding_id.as_str());
            prop_assert_eq!(lines[2], nonce_hex.as_str());
            prop_assert_eq!(lines[3], context.as_str());
            prop_assert_eq!(lines[4], hash_hex.as_str());
        }
    }

    /// `Head`, `Withholding`, and `OutcomeSummary` JSON serialization round-trips;
    /// `OutcomeSummary::voided` is skipped on serialization and defaults to 0 on decode.
    #[test]
    fn prop_bridge_wire_structs_serde_roundtrip(
        author in "[0-9a-f]{8,16}",
        next_seq in any::<u64>(),
        head in prop::option::of("[0-9a-f]{8,16}"),
        received in any::<u64>(),
        accepted in any::<u64>(),
        voided in any::<u64>(),
    ) {
        let h = Head {
            author: author.clone(),
            next_seq,
            head: head.clone(),
        };
        let h_json = serde_json::to_vec(&h);
        prop_assert!(h_json.is_ok());
        if let Ok(bytes) = h_json {
            let back: Result<Head, _> = serde_json::from_slice(&bytes);
            prop_assert_eq!(back.ok(), Some(h));
        }

        let w = Withholding {
            author,
            announced_next_seq: next_seq,
            announced_head: head,
            actual_next_seq: next_seq.saturating_sub(1),
            undelivered: vec!["aa".to_string(), "bb".to_string()],
        };
        let w_json = serde_json::to_vec(&w);
        prop_assert!(w_json.is_ok());
        if let Ok(bytes) = w_json {
            let back: Result<Withholding, _> = serde_json::from_slice(&bytes);
            prop_assert_eq!(back.ok(), Some(w));
        }

        let summary = OutcomeSummary {
            received,
            accepted,
            duplicate: 0,
            fork: 0,
            waiting: 0,
            refused: 0,
            voided,
        };
        let s_json = serde_json::to_vec(&summary);
        prop_assert!(s_json.is_ok());
        if let Ok(bytes) = s_json {
            let back: Result<OutcomeSummary, _> = serde_json::from_slice(&bytes);
            prop_assert!(back.is_ok());
            if let Ok(dec) = back {
                prop_assert_eq!(dec.received, received);
                prop_assert_eq!(dec.accepted, accepted);
                prop_assert_eq!(dec.voided, 0);
            }
        }
    }

    /// `HttpResponse::header` matches ASCII header names case-insensitively.
    #[test]
    fn prop_bridge_http_response_header_case_insensitive(
        val in "[a-zA-Z0-9._-]{1,32}",
        status in 100u16..600,
    ) {
        let resp = HttpResponse {
            status,
            headers: vec![("X-Bridge-Token".to_string(), val.clone())],
            body: Vec::new(),
        };
        prop_assert_eq!(resp.header("x-bridge-token"), Some(val.as_str()));
        prop_assert_eq!(resp.header("X-BRIDGE-TOKEN"), Some(val.as_str()));
        prop_assert_eq!(resp.header("x-missing"), None);
    }

    /// `b02_snapshot_wire` validates sequence >= 1, strictly positive TTL <=
    /// `B02_SNAPSHOT_MAX_TTL_MS`, valid record intervals, and canonicalizes
    /// records in ascending `record_id` order regardless of input permutation.
    #[test]
    fn prop_bridge_http_b02_snapshot_wire_canonical_and_bounds(
        binding_id in "[a-z0-9_-]{1,16}",
        seq in 1u64..10_000,
        issued in 1_000u64..100_000,
        ttl in 1u64..=B02_SNAPSHOT_MAX_TTL_MS,
        key in any::<[u8; 32]>(),
        reason in arb_reason(),
    ) {
        // Sequence 0 rejected
        prop_assert!(b02_snapshot_wire(&binding_id, &[], 0, issued, issued + ttl).is_err());
        // Empty or inverted TTL rejected
        prop_assert!(b02_snapshot_wire(&binding_id, &[], seq, issued, issued).is_err());
        // Excess TTL rejected
        prop_assert!(
            b02_snapshot_wire(&binding_id, &[], seq, issued, issued + B02_SNAPSHOT_MAX_TTL_MS + 1)
                .is_err()
        );

        let r_b = RevocationRecord {
            record_id: "rev-b".to_string(),
            subject: RevocationSubject::Key(key),
            effective_from: 100,
            effective_until: Some(500),
            reason,
            recorded_at: 100,
        };
        let r_a = RevocationRecord {
            record_id: "rev-a".to_string(),
            subject: RevocationSubject::Peer("peer-x".to_string()),
            effective_from: 50,
            effective_until: None,
            reason,
            recorded_at: 50,
        };

        let wire_ba = b02_snapshot_wire(&binding_id, &[r_b.clone(), r_a.clone()], seq, issued, issued + ttl);
        let wire_ab = b02_snapshot_wire(&binding_id, &[r_a, r_b], seq, issued, issued + ttl);
        prop_assert!(wire_ba.is_ok() && wire_ab.is_ok());
        prop_assert_eq!(wire_ba.ok(), wire_ab.ok());

        // Publisher TTL bounds check
        prop_assert!(B02SnapshotPublisher::new(0).is_err());
        prop_assert!(B02SnapshotPublisher::new(B02_SNAPSHOT_MAX_TTL_MS + 1).is_err());
        let pub_ok = B02SnapshotPublisher::new(ttl);
        prop_assert!(pub_ok.is_ok());
        if let Ok(p) = pub_ok {
            prop_assert_eq!(p.refresh_due_at_ms(), None);
            prop_assert!(p.refresh_due(issued));
        }
        let def_pub = B02SnapshotPublisher::with_default_ttl();
        prop_assert_eq!(def_pub.refresh_due_at_ms(), None);
        prop_assert!(B02_SNAPSHOT_DEFAULT_TTL_MS <= B02_SNAPSHOT_MAX_TTL_MS);
    }
}
