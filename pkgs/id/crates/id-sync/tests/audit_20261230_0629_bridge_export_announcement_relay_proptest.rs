//! Property-based tests for `bridge`, `bridge_export`, and `announcement_relay`
//! (`id-sync` crate audit, Refs #4406, Refs #25105).
//!
//! ABI.md Boundary Note (2026-12-31, Run 217):
//! - Audited against `pkgs/id/examples/roc-world/ABI.md`, `pkgs/id/examples/roc-world/platform.roc`,
//!   `pkgs/id/examples/roc-web-wasm/ABI.md`, `pkgs/id/examples/roc-web-wasm/platform.roc`,
//!   and `pkgs/id/examples/roc-stdio/platform.roc`.
//! - Pure Rust `id-sync` property-test suite; declares no FFI exports,
//!   host shims, or Roc platform bindings (zero ABI drift).
//! - Refs #20792, Refs #20785.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_sync::announcement_relay::{
    DEVELOPING_TODAY_RELAY, PublishReport, RelaySinks, SinkOutcome,
};
use id_sync::bridge::{
    BridgeLimits, Head, OutcomeSummary, Withholding, auth_transcript, body_hash_hex, decode_batch,
    encode_batch,
};
use id_sync::bridge_export::{
    EXPORT_RESTARTS, ExportBlobWire, ExportObjectWire, MAX_EXPORT_PAGE, export_page_limit,
};
use proptest::prelude::*;

fn arb_sink_outcome() -> impl Strategy<Value = SinkOutcome> {
    prop_oneof![
        Just(SinkOutcome::Accepted),
        Just(SinkOutcome::Stale),
        (400u16..600u16, "[a-z0-9 _-]{0,24}")
            .prop_map(|(status, message)| SinkOutcome::Refused { status, message }),
        "[a-z0-9 _-]{0,24}".prop_map(|error| SinkOutcome::Unreachable { error }),
    ]
}

#[test]
fn announcement_relay_default_url_and_export_constants_are_valid() {
    let sinks = RelaySinks::new([DEVELOPING_TODAY_RELAY]).expect("default relay must be valid");
    assert_eq!(sinks.bases(), &[DEVELOPING_TODAY_RELAY.to_owned()]);
    assert!(EXPORT_RESTARTS >= 1);
    assert!(MAX_EXPORT_PAGE >= 1);

    let empty_hash = body_hash_hex(b"");
    assert_eq!(empty_hash.len(), 64);
    assert!(empty_hash.starts_with("af1349b9"));
}

#[test]
fn announcement_relay_rejects_malformed_and_duplicate_urls() {
    let bad_cases = [
        "ftp://relay.example/pkarr",
        "https://",
        "https:///pkarr",
        "https://relay.example/pkarr?foo=bar",
        "https://relay.example/pkarr#frag",
        "https://relay.example\\pkarr",
        "https://relay.example/pkarr with space",
        "https://relay.example/pkarr\n",
        "https://user@relay.example/pkarr",
        "https://relay.example/./pkarr",
        "https://relay.example/../pkarr",
    ];
    for bad in bad_cases {
        assert!(
            RelaySinks::new([bad]).is_err(),
            "expected RelaySinks::new to reject {bad:?}"
        );
    }

    assert!(
        RelaySinks::new([
            "https://Relay.Example/pkarr/",
            "https://relay.example/pkarr",
        ])
        .is_err(),
        "expected case-insensitive duplicate authority to be rejected"
    );
}

proptest! {
    #[test]
    fn bridge_batch_encode_decode_roundtrip_and_error_paths(
        events in prop::collection::vec(prop::collection::vec(any::<u8>(), 0..64), 0..12),
        trailing_byte in any::<u8>(),
    ) {
        let encoded = encode_batch(&events);
        let limits = BridgeLimits::default();
        let decoded = decode_batch(&encoded, &limits).expect("valid batch must decode");
        prop_assert_eq!(decoded, events.clone());

        // Trailing bytes are always rejected.
        let mut with_trailing = encoded.clone();
        with_trailing.push(trailing_byte);
        prop_assert!(decode_batch(&with_trailing, &limits).is_err());

        // Any strict truncation is rejected.
        if !encoded.is_empty() {
            let truncated = &encoded[..encoded.len() - 1];
            prop_assert!(decode_batch(truncated, &limits).is_err());
        }

        // Tighter byte bound is rejected.
        if !encoded.is_empty() {
            let tight_bytes = BridgeLimits {
                max_batch_bytes: encoded.len() - 1,
                ..limits
            };
            prop_assert!(decode_batch(&encoded, &tight_bytes).is_err());
        }

        // Tighter count bound is rejected when non-empty.
        if !events.is_empty() {
            let tight_count = BridgeLimits {
                max_batch_events: events.len() - 1,
                ..limits
            };
            prop_assert!(decode_batch(&encoded, &tight_count).is_err());
        }

        // Tighter per-event byte bound is rejected when any event is non-empty.
        if let Some(max_len) = events.iter().map(Vec::len).max() && max_len > 0 {
            let tight_event = BridgeLimits {
                max_event_bytes: max_len - 1,
                ..limits
            };
            prop_assert!(decode_batch(&encoded, &tight_event).is_err());
        }
    }

    #[test]
    fn bridge_wire_types_and_auth_transcript_invariants(
        author in "[0-9a-f]{64}",
        next_seq in any::<u64>(),
        head in prop::option::of("[0-9a-f]{64}"),
        actual_next_seq in any::<u64>(),
        undelivered in prop::collection::vec("[0-9a-f]{64}", 0..6),
        received in any::<u64>(),
        accepted in any::<u64>(),
        duplicate in any::<u64>(),
        fork in any::<u64>(),
        waiting in any::<u64>(),
        refused in any::<u64>(),
        voided in any::<u64>(),
        binding_id in "[a-z0-9_-]{1,24}",
        nonce_hex in "[0-9a-f]{16}",
        context in "[a-z0-9/._-]{1,24}",
        body in prop::collection::vec(any::<u8>(), 0..128),
    ) {
        let head_val = Head {
            author: author.clone(),
            next_seq,
            head: head.clone(),
        };
        let head_json = serde_json::to_string(&head_val).expect("serialize Head");
        let head_back: Head = serde_json::from_str(&head_json).expect("deserialize Head");
        prop_assert_eq!(head_back, head_val);

        let wh = Withholding {
            author,
            announced_next_seq: next_seq,
            announced_head: head,
            actual_next_seq,
            undelivered,
        };
        let wh_json = serde_json::to_string(&wh).expect("serialize Withholding");
        let wh_back: Withholding = serde_json::from_str(&wh_json).expect("deserialize Withholding");
        prop_assert_eq!(wh_back, wh);

        let summary = OutcomeSummary {
            received,
            accepted,
            duplicate,
            fork,
            waiting,
            refused,
            voided,
        };
        let summary_json = serde_json::to_string(&summary).expect("serialize OutcomeSummary");
        prop_assert!(!summary_json.contains("voided"));
        let summary_back: OutcomeSummary =
            serde_json::from_str(&summary_json).expect("deserialize OutcomeSummary");
        prop_assert_eq!(summary_back.received, received);
        prop_assert_eq!(summary_back.accepted, accepted);
        prop_assert_eq!(summary_back.duplicate, duplicate);
        prop_assert_eq!(summary_back.fork, fork);
        prop_assert_eq!(summary_back.waiting, waiting);
        prop_assert_eq!(summary_back.refused, refused);
        prop_assert_eq!(summary_back.voided, 0);

        let hash_hex = body_hash_hex(&body);
        prop_assert_eq!(hash_hex.len(), 64);
        prop_assert!(hash_hex.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')));
        prop_assert_eq!(hash_hex.clone(), body_hash_hex(&body));

        let transcript = auth_transcript(&binding_id, &nonce_hex, &context, &hash_hex);
        let expected = format!("id.bridge-auth.v1\n{binding_id}\n{nonce_hex}\n{context}\n{hash_hex}");
        prop_assert_eq!(transcript, expected.into_bytes());
    }

    #[test]
    fn bridge_export_page_limit_and_wire_serde_invariants(
        max_event_bytes in 0usize..=(1024 * 1024),
        resp_a in any::<usize>(),
        resp_b in any::<usize>(),
        hash in "[0-9a-f]{64}",
        signer in "[0-9a-f]{64}",
        signature in "[0-9a-f]{128}",
        blob_refs in prop::collection::vec("[0-9a-f]{64}", 0..4),
        bytes in prop::collection::vec(any::<u8>(), 0..64),
    ) {
        let limits = BridgeLimits {
            max_event_bytes,
            ..BridgeLimits::default()
        };
        let lo = resp_a.min(resp_b);
        let hi = resp_a.max(resp_b);
        let limit_lo = export_page_limit(&limits, lo);
        let limit_hi = export_page_limit(&limits, hi);

        prop_assert!((1..=MAX_EXPORT_PAGE).contains(&limit_lo));
        prop_assert!((1..=MAX_EXPORT_PAGE).contains(&limit_hi));
        prop_assert!(limit_lo <= limit_hi);

        let obj = ExportObjectWire {
            hash: hash.clone(),
            signer,
            signature,
            blob_refs,
            bytes: bytes.clone(),
        };
        let obj_json = serde_json::to_string(&obj).expect("serialize ExportObjectWire");
        let obj_back: ExportObjectWire =
            serde_json::from_str(&obj_json).expect("deserialize ExportObjectWire");
        prop_assert_eq!(obj_back, obj);

        let blob = ExportBlobWire { hash, bytes };
        let blob_json = serde_json::to_string(&blob).expect("serialize ExportBlobWire");
        let blob_back: ExportBlobWire =
            serde_json::from_str(&blob_json).expect("deserialize ExportBlobWire");
        prop_assert_eq!(blob_back, blob);

        // `deny_unknown_fields` rejects injected extra keys.
        let mut val: serde_json::Value =
            serde_json::from_str(&blob_json).expect("parse ExportBlobWire json");
        if let Some(map) = val.as_object_mut() {
            map.insert("unexpected_extra".to_owned(), serde_json::Value::Bool(true));
        }
        prop_assert!(serde_json::from_value::<ExportBlobWire>(val).is_err());
    }

    #[test]
    fn announcement_relay_sinks_normalization_and_publish_report(
        hosts in prop::collection::btree_set("[a-z]{3,10}\\.example", 0..6),
        use_https in any::<bool>(),
        trailing_slashes in 0usize..4,
        outcomes in prop::collection::vec(("[a-z]{3,8}", arb_sink_outcome()), 0..10),
    ) {
        let scheme = if use_https { "https" } else { "http" };
        let suffix = "/".repeat(trailing_slashes);
        let inputs: Vec<String> = hosts
            .iter()
            .map(|h| format!("{scheme}://{h}/pkarr{suffix}"))
            .collect();
        let expected: Vec<String> = hosts
            .iter()
            .map(|h| format!("{scheme}://{h}/pkarr"))
            .collect();

        let sinks = RelaySinks::new(inputs).expect("distinct valid relay URLs must succeed");
        prop_assert_eq!(sinks.bases(), expected.as_slice());

        let any_accepted = outcomes
            .iter()
            .any(|(_, outcome)| *outcome == SinkOutcome::Accepted);
        let any_stale = outcomes
            .iter()
            .any(|(_, outcome)| *outcome == SinkOutcome::Stale);
        let report = PublishReport { outcomes };
        prop_assert_eq!(report.succeeded(), any_accepted);
        prop_assert_eq!(report.contested(), any_stale);
    }
}
