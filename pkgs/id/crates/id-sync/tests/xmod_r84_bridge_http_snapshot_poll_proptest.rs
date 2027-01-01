//! Property-based tests for `id_sync::bridge_http` snapshot wire canonicalization,
//! publisher TTL/cadence bounds, `log_poll_max` sizing, header matching, and
//! JSON wire types (`PullPosition`, `PushOutcome`).
//!
//! Refs #4406

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_sync::bridge::{BridgeLimits, Head};
use id_sync::bridge_http::{
    B02_SNAPSHOT_DEFAULT_TTL_MS, B02_SNAPSHOT_MAX_BYTES, B02_SNAPSHOT_MAX_TTL_MS,
    B02SnapshotPublisher, HttpResponse, MAX_LOG_POLL, PullPosition, PushOutcome, b02_snapshot_wire,
    log_poll_max,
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

fn arb_subject() -> impl Strategy<Value = RevocationSubject> {
    prop_oneof![
        any::<[u8; 32]>().prop_map(RevocationSubject::Key),
        "[a-z0-9._-]{1,32}".prop_map(RevocationSubject::Peer),
    ]
}

fn arb_valid_record() -> impl Strategy<Value = RevocationRecord> {
    (
        "[a-z0-9_-]{1,24}",
        arb_subject(),
        0u64..1_000_000_000u64,
        prop::option::of(1u64..1_000_000u64),
        arb_reason(),
        0u64..1_000_000_000u64,
    )
        .prop_map(
            |(record_id, subject, effective_from, span, reason, recorded_at)| RevocationRecord {
                record_id,
                subject,
                effective_from,
                effective_until: span.map(|delta| effective_from.saturating_add(delta)),
                reason,
                recorded_at,
            },
        )
}

proptest! {
    #[test]
    fn b02_snapshot_wire_canonicalizes_record_order_and_fields(
        binding_id in "[a-z0-9._-]{1,32}",
        mut records in prop::collection::vec(arb_valid_record(), 0..12),
        sequence in 1u64..10_000u64,
        issued_at_ms in 0u64..(u64::MAX - B02_SNAPSHOT_MAX_TTL_MS),
        ttl_ms in 1u64..=B02_SNAPSHOT_MAX_TTL_MS,
    ) {
        let expires_at_ms = issued_at_ms + ttl_ms;
        let forward = b02_snapshot_wire(&binding_id, &records, sequence, issued_at_ms, expires_at_ms)
            .expect("valid snapshot inputs must serialize");
        prop_assert!(forward.len() <= B02_SNAPSHOT_MAX_BYTES);

        records.reverse();
        let reversed = b02_snapshot_wire(&binding_id, &records, sequence, issued_at_ms, expires_at_ms)
            .expect("reversed valid snapshot inputs must serialize");

        let parsed_fwd: serde_json::Value = serde_json::from_slice(&forward)
            .expect("wire body must be valid JSON");
        let parsed_rev: serde_json::Value = serde_json::from_slice(&reversed)
            .expect("reversed wire body must be valid JSON");

        prop_assert_eq!(parsed_fwd["version"].as_u64(), Some(1));
        prop_assert_eq!(parsed_fwd["binding_id"].as_str(), Some(binding_id.as_str()));
        prop_assert_eq!(parsed_fwd["sequence"].as_u64(), Some(sequence));
        prop_assert_eq!(parsed_fwd["issued_at_ms"].as_u64(), Some(issued_at_ms));
        prop_assert_eq!(parsed_fwd["expires_at_ms"].as_u64(), Some(expires_at_ms));

        let arr_fwd = parsed_fwd["records"].as_array().expect("records array");
        let arr_rev = parsed_rev["records"].as_array().expect("reversed records array");
        prop_assert_eq!(arr_fwd.len(), records.len());
        prop_assert_eq!(arr_rev.len(), records.len());

        let ids_fwd: Vec<&str> = arr_fwd
            .iter()
            .map(|item| item["record_id"].as_str().expect("record_id string"))
            .collect();
        let ids_rev: Vec<&str> = arr_rev
            .iter()
            .map(|item| item["record_id"].as_str().expect("record_id string"))
            .collect();
        prop_assert_eq!(&ids_fwd, &ids_rev);
        for pair in ids_fwd.windows(2) {
            prop_assert!(pair[0] <= pair[1]);
        }

        for item in arr_fwd {
            let kind = item["subject"]["kind"].as_str().expect("subject.kind");
            let value = item["subject"]["value"].as_str().expect("subject.value");
            match kind {
                "key" => {
                    prop_assert_eq!(value.len(), 64);
                    prop_assert!(value.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')));
                }
                "peer" => {
                    prop_assert!(!value.is_empty());
                }
                other => prop_assert!(false, "unexpected subject.kind: {}", other),
            }
            let reason = item["reason"].as_str().expect("reason string");
            prop_assert!(matches!(
                reason,
                "key_compromise" | "peer_compromise" | "administrative_disable"
            ));
        }
    }

    #[test]
    fn b02_snapshot_wire_rejects_invalid_sequence_ttl_and_inverted_intervals(
        binding_id in "[a-z0-9._-]{1,16}",
        issued_at_ms in 100u64..10_000_000u64,
        over_ttl in 1u64..1_000_000u64,
        effective_from in 10u64..10_000u64,
        back_delta in 0u64..10u64,
    ) {
        // sequence == 0 rejected
        prop_assert!(b02_snapshot_wire(&binding_id, &[], 0, issued_at_ms, issued_at_ms + 1).is_err());
        // expires_at_ms <= issued_at_ms rejected
        prop_assert!(b02_snapshot_wire(&binding_id, &[], 1, issued_at_ms, issued_at_ms).is_err());
        prop_assert!(b02_snapshot_wire(&binding_id, &[], 1, issued_at_ms, issued_at_ms - 1).is_err());
        // validity > B02_SNAPSHOT_MAX_TTL_MS rejected
        let too_long = issued_at_ms + B02_SNAPSHOT_MAX_TTL_MS + over_ttl;
        prop_assert!(b02_snapshot_wire(&binding_id, &[], 1, issued_at_ms, too_long).is_err());

        // inverted or zero-width record interval (effective_until <= effective_from) rejected
        let bad_record = RevocationRecord {
            record_id: "bad-interval".to_owned(),
            subject: RevocationSubject::Peer("peer-a".to_owned()),
            effective_from,
            effective_until: Some(effective_from.saturating_sub(back_delta)),
            reason: RevocationReason::AdministrativeDisable,
            recorded_at: 0,
        };
        prop_assert!(b02_snapshot_wire(&binding_id, &[bad_record], 1, issued_at_ms, issued_at_ms + 1000).is_err());
    }

    #[test]
    fn b02_snapshot_publisher_ttl_validation_and_initial_refresh_due(
        valid_ttl in 1u64..=B02_SNAPSHOT_MAX_TTL_MS,
        excess_ttl in 1u64..1_000_000u64,
        now_ms in any::<u64>(),
    ) {
        prop_assert!(B02SnapshotPublisher::new(0).is_err());
        prop_assert!(B02SnapshotPublisher::new(B02_SNAPSHOT_MAX_TTL_MS + excess_ttl).is_err());

        let pub_custom = B02SnapshotPublisher::new(valid_ttl)
            .expect("ttl in 1..=B02_SNAPSHOT_MAX_TTL_MS must succeed");
        prop_assert_eq!(pub_custom.refresh_due_at_ms(), None);
        prop_assert!(pub_custom.refresh_due(now_ms));

        let pub_default = B02SnapshotPublisher::with_default_ttl();
        let pub_same = B02SnapshotPublisher::new(B02_SNAPSHOT_DEFAULT_TTL_MS)
            .expect("default ttl must be valid");
        prop_assert_eq!(&pub_default, &pub_same);
        prop_assert!(pub_default.refresh_due(now_ms));
    }

    #[test]
    fn log_poll_max_clamped_and_monotonic(
        event_a in 0usize..2_000_000usize,
        event_b in 0usize..2_000_000usize,
        resp_a in 0usize..16_000_000usize,
        resp_b in 0usize..16_000_000usize,
    ) {
        let mut limits_lo = BridgeLimits::default();
        let mut limits_hi = BridgeLimits::default();
        let (e_small, e_large) = if event_a <= event_b { (event_a, event_b) } else { (event_b, event_a) };
        let (r_small, r_large) = if resp_a <= resp_b { (resp_a, resp_b) } else { (resp_b, resp_a) };

        limits_lo.max_event_bytes = e_small;
        limits_hi.max_event_bytes = e_large;

        let n_small_resp = log_poll_max(&limits_lo, r_small);
        let n_large_resp = log_poll_max(&limits_lo, r_large);
        let n_large_event = log_poll_max(&limits_hi, r_small);

        prop_assert!((1..=MAX_LOG_POLL).contains(&n_small_resp));
        prop_assert!((1..=MAX_LOG_POLL).contains(&n_large_resp));
        prop_assert!((1..=MAX_LOG_POLL).contains(&n_large_event));
        // Larger response cap allows at least as many entries
        prop_assert!(n_large_resp >= n_small_resp);
        // Larger event size allows at most as many entries
        prop_assert!(n_large_event <= n_small_resp);

        // Extreme usize::MAX bounds never panic or divide by zero
        let mut limits_max = BridgeLimits::default();
        limits_max.max_event_bytes = usize::MAX;
        prop_assert_eq!(log_poll_max(&limits_max, usize::MAX), 1);
    }

    #[test]
    fn http_response_header_lookup_is_ascii_case_insensitive(
        val_first in "[a-zA-Z0-9._-]{0,32}",
        val_second in "[a-zA-Z0-9._-]{0,32}",
        status in 100u16..600u16,
    ) {
        let resp = HttpResponse {
            status,
            headers: vec![
                ("X-Id-Next-Nonce".to_owned(), val_first.clone()),
                ("x-id-next-nonce".to_owned(), val_second),
            ],
            body: Vec::new(),
        };
        prop_assert_eq!(resp.header("x-id-next-nonce"), Some(val_first.as_str()));
        prop_assert_eq!(resp.header("X-ID-NEXT-NONCE"), Some(val_first.as_str()));
        prop_assert_eq!(resp.header("x-missing-header"), None);
    }

    #[test]
    fn pull_position_json_roundtrip_and_from_head(
        author in "[0-9a-f]{64}",
        next_seq in any::<u64>(),
        head in prop::option::of("[0-9a-f]{64}"),
    ) {
        let h = Head {
            author: author.clone(),
            next_seq,
            head,
        };
        let pos = PullPosition::from(&h);
        prop_assert_eq!(&pos.author, &author);
        prop_assert_eq!(pos.next_seq, next_seq);

        let wire = serde_json::to_vec(&pos).expect("PullPosition serializes");
        let decoded: PullPosition = serde_json::from_slice(&wire).expect("PullPosition deserializes");
        prop_assert_eq!(decoded, pos);
    }

    #[test]
    fn push_outcome_deserializes_all_variants_and_rejects_unknown_kind(
        id in "[0-9a-f]{1,32}",
        released in prop::collection::vec("[0-9a-f]{1,16}", 0..6),
        author in "[0-9a-f]{1,32}",
        seq in any::<u64>(),
        reason in "[a-z_]{1,24}",
        message in ".*",
        bad_kind in "[a-z]{1,16}".prop_filter("must not match known variants", |k| {
            !matches!(k.as_str(), "accepted" | "duplicate" | "fork" | "waiting" | "refused")
        }),
    ) {
        let accepted: PushOutcome = serde_json::from_value(serde_json::json!({
            "kind": "accepted",
            "id": id,
            "released": released,
        }))
        .expect("accepted deserializes");
        prop_assert_eq!(accepted, PushOutcome::Accepted { id: id.clone(), released });

        let duplicate: PushOutcome = serde_json::from_value(serde_json::json!({
            "kind": "duplicate",
            "id": id,
        }))
        .expect("duplicate deserializes");
        prop_assert_eq!(duplicate, PushOutcome::Duplicate { id: id.clone() });

        let fork: PushOutcome = serde_json::from_value(serde_json::json!({
            "kind": "fork",
            "author": author,
            "seq": seq,
        }))
        .expect("fork deserializes");
        prop_assert_eq!(fork, PushOutcome::Fork { author, seq });

        let waiting: PushOutcome = serde_json::from_value(serde_json::json!({
            "kind": "waiting",
            "id": id,
        }))
        .expect("waiting deserializes");
        prop_assert_eq!(waiting, PushOutcome::Waiting { id });

        let refused: PushOutcome = serde_json::from_value(serde_json::json!({
            "kind": "refused",
            "reason": reason,
            "message": message,
        }))
        .expect("refused deserializes");
        prop_assert_eq!(refused, PushOutcome::Refused { reason, message });

        let unknown = serde_json::from_value::<PushOutcome>(serde_json::json!({
            "kind": bad_kind,
            "id": "deadbeef",
        }));
        prop_assert!(unknown.is_err());
    }
}
