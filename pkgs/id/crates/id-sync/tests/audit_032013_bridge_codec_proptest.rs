//! Property-based tests for `bridge` batch codec, receipt bounds, and auth transcript invariants.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_sync::bridge::{
    BridgeLimits, OutcomeSummary, auth_transcript, body_hash_hex, decode_batch, encode_batch,
};
use proptest::prelude::*;

fn arb_events() -> impl Strategy<Value = Vec<Vec<u8>>> {
    prop::collection::vec(prop::collection::vec(any::<u8>(), 0..128), 0..16)
}

proptest! {
    #[test]
    fn encode_decode_batch_roundtrips_within_limits(events in arb_events()) {
        let encoded = encode_batch(&events);
        let limits = BridgeLimits::default();
        let decoded = decode_batch(&encoded, &limits).expect("valid batch decodes");
        prop_assert_eq!(decoded, events);
    }

    #[test]
    fn decode_batch_rejects_trailing_bytes_and_truncation(
        events in arb_events(),
        trailing in prop::collection::vec(any::<u8>(), 1..16),
    ) {
        let limits = BridgeLimits::default();
        let encoded = encode_batch(&events);

        let mut with_trailing = encoded.clone();
        with_trailing.extend_from_slice(&trailing);
        prop_assert!(decode_batch(&with_trailing, &limits).is_err());

        let truncated = &encoded[..encoded.len() - 1];
        prop_assert!(decode_batch(truncated, &limits).is_err());
    }

    #[test]
    fn decode_batch_enforces_event_count_and_size_bounds(
        events in prop::collection::vec(prop::collection::vec(any::<u8>(), 1..32), 1..10),
    ) {
        let encoded = encode_batch(&events);

        let tight_bytes = BridgeLimits {
            max_batch_bytes: encoded.len() - 1,
            ..BridgeLimits::default()
        };
        prop_assert!(decode_batch(&encoded, &tight_bytes).is_err());

        let tight_count = BridgeLimits {
            max_batch_events: events.len() - 1,
            ..BridgeLimits::default()
        };
        prop_assert!(decode_batch(&encoded, &tight_count).is_err());

        let max_ev_len = events.iter().map(Vec::len).max().unwrap_or(1);
        let tight_event = BridgeLimits {
            max_event_bytes: max_ev_len - 1,
            ..BridgeLimits::default()
        };
        prop_assert!(decode_batch(&encoded, &tight_event).is_err());
    }

    #[test]
    fn body_hash_hex_is_64_lowercase_hex_and_deterministic(
        a in prop::collection::vec(any::<u8>(), 0..256),
        b in prop::collection::vec(any::<u8>(), 0..256),
    ) {
        let ha = body_hash_hex(&a);
        prop_assert_eq!(ha.len(), 64);
        prop_assert!(ha.bytes().all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c)));
        prop_assert_eq!(&ha, &body_hash_hex(&a));
        if a != b {
            prop_assert_ne!(ha, body_hash_hex(&b));
        }
    }

    #[test]
    fn auth_transcript_has_five_domain_separated_lines(
        binding in "[a-zA-Z0-9_-]{1,24}",
        nonce in "[0-9a-f]{8,32}",
        context in "[a-zA-Z0-9_/:.-]{1,24}",
        body in prop::collection::vec(any::<u8>(), 0..64),
    ) {
        let hash = body_hash_hex(&body);
        let raw = auth_transcript(&binding, &nonce, &context, &hash);
        let text = String::from_utf8(raw).expect("valid utf-8 transcript");
        let lines: Vec<&str> = text.split('\n').collect();
        prop_assert_eq!(lines.len(), 5);
        prop_assert_eq!(lines[0], "id.bridge-auth.v1");
        prop_assert_eq!(lines[1], binding.as_str());
        prop_assert_eq!(lines[2], nonce.as_str());
        prop_assert_eq!(lines[3], context.as_str());
        prop_assert_eq!(lines[4], hash.as_str());
    }

    #[test]
    fn outcome_summary_json_skips_voided_and_defaults_to_zero(
        received in any::<u64>(),
        accepted in any::<u64>(),
        duplicate in any::<u64>(),
        fork in any::<u64>(),
        waiting in any::<u64>(),
        refused in any::<u64>(),
        voided in any::<u64>(),
    ) {
        let summary = OutcomeSummary {
            received,
            accepted,
            duplicate,
            fork,
            waiting,
            refused,
            voided,
        };
        let json = serde_json::to_string(&summary).expect("serialize summary");
        prop_assert!(!json.contains("voided"));

        let decoded: OutcomeSummary = serde_json::from_str(&json).expect("deserialize summary");
        prop_assert_eq!(decoded.received, received);
        prop_assert_eq!(decoded.accepted, accepted);
        prop_assert_eq!(decoded.duplicate, duplicate);
        prop_assert_eq!(decoded.fork, fork);
        prop_assert_eq!(decoded.waiting, waiting);
        prop_assert_eq!(decoded.refused, refused);
        prop_assert_eq!(decoded.voided, 0);
    }
}

#[test]
fn bridge_codec_pinned_empty_hash_and_short_header_rejection() {
    assert!(body_hash_hex(b"").starts_with("af1349b9"));
    let limits = BridgeLimits::default();
    assert!(decode_batch(&[], &limits).is_err());
    assert!(decode_batch(&[0, 0, 0], &limits).is_err());
    assert_eq!(
        decode_batch(&[0, 0, 0, 0], &limits).expect("empty batch"),
        Vec::<Vec<u8>>::new()
    );
}
