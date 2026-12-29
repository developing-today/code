//! Property-based tests for `id_sync::bridge` and `id_sync::bridge_export`.
//!
//! Covers wire batch encoding/decoding round-trips, receipt bound enforcement,
//! bridge-auth transcripts and BLAKE3 body hashes, serde round-trips for wire
//! structs, and `export_page_limit` monotonicity and clamping invariants.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_sync::bridge::{
    BridgeLimits, Head, OutcomeSummary, Withholding, auth_transcript, body_hash_hex, decode_batch,
    encode_batch,
};
use id_sync::bridge_export::{
    ExportBlobWire, ExportObjectWire, MAX_EXPORT_PAGE, export_page_limit,
};
use proptest::prelude::*;

proptest! {
    #[test]
    fn encode_decode_batch_roundtrip_and_exact_wire_length(
        events in prop::collection::vec(prop::collection::vec(any::<u8>(), 0..64), 0..16)
    ) {
        let wire = encode_batch(&events);
        let expected_len: usize = 4 + events.iter().map(|e| 4 + e.len()).sum::<usize>();
        prop_assert_eq!(wire.len(), expected_len);

        let limits = BridgeLimits::default();
        let decoded = decode_batch(&wire, &limits).expect("valid batch decodes");
        prop_assert_eq!(decoded, events);
    }

    #[test]
    fn decode_batch_rejects_trailing_bytes(
        events in prop::collection::vec(prop::collection::vec(any::<u8>(), 0..32), 0..8),
        trailing in prop::collection::vec(any::<u8>(), 1..16)
    ) {
        let mut wire = encode_batch(&events);
        wire.extend_from_slice(&trailing);
        let limits = BridgeLimits::default();
        prop_assert!(decode_batch(&wire, &limits).is_err());
    }

    #[test]
    fn decode_batch_rejects_truncated_wire(
        events in prop::collection::vec(prop::collection::vec(any::<u8>(), 1..32), 1..8),
        cut in 1usize..64
    ) {
        let wire = encode_batch(&events);
        let truncated_len = wire.len().saturating_sub(cut).min(wire.len() - 1);
        let limits = BridgeLimits::default();
        prop_assert!(decode_batch(&wire[..truncated_len], &limits).is_err());
    }

    #[test]
    fn decode_batch_enforces_event_and_batch_bounds(
        events in prop::collection::vec(prop::collection::vec(any::<u8>(), 1..32), 2..10)
    ) {
        let wire = encode_batch(&events);
        let tight_events = BridgeLimits {
            max_batch_events: events.len() - 1,
            ..BridgeLimits::default()
        };
        prop_assert!(decode_batch(&wire, &tight_events).is_err());

        let tight_bytes = BridgeLimits {
            max_batch_bytes: wire.len() - 1,
            ..BridgeLimits::default()
        };
        prop_assert!(decode_batch(&wire, &tight_bytes).is_err());

        let max_ev = events.iter().map(Vec::len).max().unwrap_or(1);
        let tight_event_size = BridgeLimits {
            max_event_bytes: max_ev - 1,
            ..BridgeLimits::default()
        };
        prop_assert!(decode_batch(&wire, &tight_event_size).is_err());
    }

    #[test]
    fn auth_transcript_and_body_hash_format(
        binding in "[a-zA-Z0-9_-]{1,24}",
        nonce in "[0-9a-f]{1,32}",
        context in "[a-zA-Z0-9._/-]{1,24}",
        body in prop::collection::vec(any::<u8>(), 0..128)
    ) {
        let digest = body_hash_hex(&body);
        prop_assert_eq!(digest.len(), 64);
        prop_assert!(digest.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')));
        prop_assert_eq!(digest.clone(), body_hash_hex(&body));

        let transcript = auth_transcript(&binding, &nonce, &context, &digest);
        let as_str = String::from_utf8(transcript).expect("UTF-8 transcript");
        let lines: Vec<&str> = as_str.split('\n').collect();
        prop_assert_eq!(lines.len(), 5);
        prop_assert_eq!(lines[0], "id.bridge-auth.v1");
        prop_assert_eq!(lines[1], binding.as_str());
        prop_assert_eq!(lines[2], nonce.as_str());
        prop_assert_eq!(lines[3], context.as_str());
        prop_assert_eq!(lines[4], digest.as_str());
    }

    #[test]
    fn bridge_and_export_wire_structs_json_roundtrip(
        author in "[0-9a-f]{64}",
        next_seq in any::<u64>(),
        head in prop::option::of("[0-9a-f]{64}"),
        actual_next_seq in any::<u64>(),
        undelivered in prop::collection::vec("[0-9a-f]{64}", 0..4),
        received in any::<u64>(),
        accepted in any::<u64>(),
        duplicate in any::<u64>(),
        fork in any::<u64>(),
        waiting in any::<u64>(),
        refused in any::<u64>(),
        voided in any::<u64>(),
        blob_bytes in prop::collection::vec(any::<u8>(), 0..32)
    ) {
        let h = Head {
            author: author.clone(),
            next_seq,
            head: head.clone(),
        };
        let h_rt: Head = serde_json::from_str(&serde_json::to_string(&h).unwrap()).unwrap();
        prop_assert_eq!(h_rt, h);

        let w = Withholding {
            author: author.clone(),
            announced_next_seq: next_seq,
            announced_head: head,
            actual_next_seq,
            undelivered: undelivered.clone(),
        };
        let w_rt: Withholding = serde_json::from_str(&serde_json::to_string(&w).unwrap()).unwrap();
        prop_assert_eq!(w_rt, w);

        let summary = OutcomeSummary {
            received,
            accepted,
            duplicate,
            fork,
            waiting,
            refused,
            voided,
        };
        let summary_json = serde_json::to_string(&summary).unwrap();
        prop_assert!(!summary_json.contains("voided"));
        let summary_rt: OutcomeSummary = serde_json::from_str(&summary_json).unwrap();
        prop_assert_eq!(summary_rt.voided, 0);
        prop_assert_eq!(summary_rt.received, received);
        prop_assert_eq!(summary_rt.accepted, accepted);
        prop_assert_eq!(summary_rt.duplicate, duplicate);
        prop_assert_eq!(summary_rt.fork, fork);
        prop_assert_eq!(summary_rt.waiting, waiting);
        prop_assert_eq!(summary_rt.refused, refused);

        let obj = ExportObjectWire {
            hash: author.clone(),
            signer: author.clone(),
            signature: author.clone(),
            blob_refs: undelivered,
            bytes: blob_bytes.clone(),
        };
        let obj_rt: ExportObjectWire =
            serde_json::from_str(&serde_json::to_string(&obj).unwrap()).unwrap();
        prop_assert_eq!(obj_rt, obj);

        let blob = ExportBlobWire {
            hash: author,
            bytes: blob_bytes,
        };
        let blob_rt: ExportBlobWire =
            serde_json::from_str(&serde_json::to_string(&blob).unwrap()).unwrap();
        prop_assert_eq!(blob_rt, blob);
    }

    #[test]
    fn export_page_limit_clamped_and_monotone(
        max_event_a in any::<usize>(),
        max_event_b in any::<usize>(),
        max_resp_a in any::<usize>(),
        max_resp_b in any::<usize>()
    ) {
        let (ev_lo, ev_hi) = if max_event_a <= max_event_b {
            (max_event_a, max_event_b)
        } else {
            (max_event_b, max_event_a)
        };
        let (resp_lo, resp_hi) = if max_resp_a <= max_resp_b {
            (max_resp_a, max_resp_b)
        } else {
            (max_resp_b, max_resp_a)
        };

        let limits_lo = BridgeLimits {
            max_event_bytes: ev_lo,
            ..BridgeLimits::default()
        };
        let limits_hi = BridgeLimits {
            max_event_bytes: ev_hi,
            ..BridgeLimits::default()
        };

        let page_lo_resp = export_page_limit(&limits_lo, resp_lo);
        let page_hi_resp = export_page_limit(&limits_lo, resp_hi);
        let page_hi_ev = export_page_limit(&limits_hi, resp_hi);

        prop_assert!((1..=MAX_EXPORT_PAGE).contains(&page_lo_resp));
        prop_assert!((1..=MAX_EXPORT_PAGE).contains(&page_hi_resp));
        prop_assert!((1..=MAX_EXPORT_PAGE).contains(&page_hi_ev));
        prop_assert!(page_lo_resp <= page_hi_resp);
        prop_assert!(page_hi_ev <= page_hi_resp);
    }
}

#[test]
fn empty_body_hash_matches_pinned_blake3_prefix() {
    let empty_hash = body_hash_hex(&[]);
    assert_eq!(empty_hash.len(), 64);
    assert!(empty_hash.starts_with("af1349b9"));
}
