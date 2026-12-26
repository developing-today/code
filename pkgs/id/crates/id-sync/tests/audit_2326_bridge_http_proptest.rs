//! Property-based audit suite for `id_sync::bridge_http` (#4406, #25105).
//!
//! Covers case-insensitive header lookup, `PullPosition` conversion and JSON
//! round-trip, `log_poll_max` bounds/monotonicity/overflow safety,
//! `b02_snapshot_wire` envelope validation and canonical record sorting,
//! `B02SnapshotPublisher` TTL bounds and refresh-due invariants, and
//! `BridgeHttpError::Refused` formatting.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_sync::bridge::{BridgeLimits, Head};
use id_sync::bridge_http::{
    B02_SNAPSHOT_DEFAULT_TTL_MS, B02_SNAPSHOT_MAX_BYTES, B02_SNAPSHOT_MAX_TTL_MS,
    B02SnapshotPublisher, BridgeHttpError, DEFAULT_MAX_RESPONSE_BYTES, HttpResponse, MAX_LOG_POLL,
    PullPosition, b02_snapshot_wire, log_poll_max,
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
        "[a-z0-9_-]{1,24}".prop_map(RevocationSubject::Peer),
    ]
}

fn arb_valid_record() -> impl Strategy<Value = RevocationRecord> {
    (
        "[a-z0-9_-]{1,20}",
        arb_subject(),
        0_u64..=1_000_000_000_u64,
        prop::option::of(1_u64..=1_000_000_u64),
        arb_reason(),
        any::<u64>(),
    )
        .prop_map(
            |(record_id, subject, effective_from, span_opt, reason, recorded_at)| {
                let effective_until = span_opt.map(|span| effective_from.saturating_add(span));
                RevocationRecord {
                    record_id,
                    subject,
                    effective_from,
                    effective_until,
                    reason,
                    recorded_at,
                }
            },
        )
}

proptest! {
    #[test]
    fn http_response_header_lookup_is_ascii_case_insensitive_and_first_match_wins(
        name in "[a-zA-Z0-9-]{1,24}",
        first_val in "[ -~]{0,32}",
        second_val in "[ -~]{0,32}",
        other_val in "[ -~]{0,32}",
    ) {
        let upper = name.to_ascii_uppercase();
        let lower = name.to_ascii_lowercase();
        let resp = HttpResponse {
            status: 200,
            headers: vec![
                ("x-unrelated-header".to_owned(), other_val),
                (upper, first_val.clone()),
                (lower.clone(), second_val),
            ],
            body: Vec::new(),
        };
        prop_assert_eq!(resp.header(&lower), Some(first_val.as_str()));
        prop_assert_eq!(resp.header(&name), Some(first_val.as_str()));
        prop_assert_eq!(resp.header("x-definitely-absent-header"), None);
    }

    #[test]
    fn pull_position_from_head_preserves_fields_and_round_trips_json(
        author in "[0-9a-f]{1,64}",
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

        let wire = serde_json::to_vec(&pos).unwrap();
        let decoded: PullPosition = serde_json::from_slice(&wire).unwrap();
        prop_assert_eq!(decoded, pos);
    }

    #[test]
    fn log_poll_max_is_clamped_overflow_safe_and_monotonic(
        max_event_a in any::<usize>(),
        max_event_b in any::<usize>(),
        resp_a in any::<usize>(),
        resp_b in any::<usize>(),
    ) {
        let (ev_lo, ev_hi) = if max_event_a <= max_event_b {
            (max_event_a, max_event_b)
        } else {
            (max_event_b, max_event_a)
        };
        let (r_lo, r_hi) = if resp_a <= resp_b {
            (resp_a, resp_b)
        } else {
            (resp_b, resp_a)
        };

        let limits_lo = BridgeLimits {
            max_event_bytes: ev_lo,
            ..BridgeLimits::default()
        };
        let limits_hi = BridgeLimits {
            max_event_bytes: ev_hi,
            ..BridgeLimits::default()
        };

        let n_lo_ev = log_poll_max(&limits_lo, r_lo);
        let n_hi_ev = log_poll_max(&limits_hi, r_lo);
        let n_hi_resp = log_poll_max(&limits_lo, r_hi);

        prop_assert!((1..=MAX_LOG_POLL).contains(&n_lo_ev));
        prop_assert!((1..=MAX_LOG_POLL).contains(&n_hi_ev));
        prop_assert!((1..=MAX_LOG_POLL).contains(&n_hi_resp));
        // Larger per-event bound cannot allow more entries in the same response budget.
        prop_assert!(n_hi_ev <= n_lo_ev);
        // Larger response budget cannot allow fewer entries for the same event bound.
        prop_assert!(n_hi_resp >= n_lo_ev);
    }

    #[test]
    fn b02_snapshot_wire_rejects_invalid_sequence_or_window(
        binding_id in "[a-z0-9-]{1,24}",
        issued_at_ms in 0_u64..=(u64::MAX - B02_SNAPSHOT_MAX_TTL_MS - 10),
        extra_over_ttl in 1_u64..=10_000_000_u64,
    ) {
        // sequence == 0 is always refused
        prop_assert!(b02_snapshot_wire(
            &binding_id,
            &[],
            0,
            issued_at_ms,
            issued_at_ms + 1,
        )
        .is_err());

        // expires_at_ms == issued_at_ms (empty window) is refused
        prop_assert!(b02_snapshot_wire(
            &binding_id,
            &[],
            1,
            issued_at_ms,
            issued_at_ms,
        )
        .is_err());

        // expires_at_ms < issued_at_ms is refused
        if issued_at_ms > 0 {
            prop_assert!(b02_snapshot_wire(
                &binding_id,
                &[],
                1,
                issued_at_ms,
                issued_at_ms - 1,
            )
            .is_err());
        }

        // TTL strictly exceeding B02_SNAPSHOT_MAX_TTL_MS is refused
        let over_expiry = issued_at_ms
            .saturating_add(B02_SNAPSHOT_MAX_TTL_MS)
            .saturating_add(extra_over_ttl);
        if over_expiry > issued_at_ms && over_expiry - issued_at_ms > B02_SNAPSHOT_MAX_TTL_MS {
            prop_assert!(b02_snapshot_wire(
                &binding_id,
                &[],
                1,
                issued_at_ms,
                over_expiry,
            )
            .is_err());
        }
    }

    #[test]
    fn b02_snapshot_wire_sorts_records_canonically_by_record_id(
        binding_id in "[a-z0-9-]{1,24}",
        sequence in 1_u64..=10_000_u64,
        issued_at_ms in 0_u64..=1_000_000_000_u64,
        ttl_ms in 1_u64..=B02_SNAPSHOT_MAX_TTL_MS,
        records in prop::collection::vec(arb_valid_record(), 0..8),
    ) {
        let mut reversed = records.clone();
        reversed.reverse();

        // Ensure unique record_ids so reverse permutation is strictly deterministic.
        let mut deduped = Vec::new();
        let mut seen = std::collections::BTreeSet::new();
        for rec in records {
            if seen.insert(rec.record_id.clone()) {
                deduped.push(rec);
            }
        }
        let mut deduped_rev = deduped.clone();
        deduped_rev.reverse();

        let expires_at_ms = issued_at_ms + ttl_ms;
        let wire_a = b02_snapshot_wire(&binding_id, &deduped, sequence, issued_at_ms, expires_at_ms).unwrap();
        let wire_b = b02_snapshot_wire(&binding_id, &deduped_rev, sequence, issued_at_ms, expires_at_ms).unwrap();
        prop_assert_eq!(&wire_a, &wire_b);
        prop_assert!(wire_a.len() <= B02_SNAPSHOT_MAX_BYTES);

        let parsed: serde_json::Value = serde_json::from_slice(&wire_a).unwrap();
        prop_assert_eq!(parsed["version"].as_u64(), Some(1));
        prop_assert_eq!(parsed["binding_id"].as_str(), Some(binding_id.as_str()));
        prop_assert_eq!(parsed["sequence"].as_u64(), Some(sequence));
        prop_assert_eq!(parsed["issued_at_ms"].as_u64(), Some(issued_at_ms));
        prop_assert_eq!(parsed["expires_at_ms"].as_u64(), Some(expires_at_ms));

        let arr = parsed["records"].as_array().unwrap();
        let ids: Vec<&str> = arr.iter().map(|v| v["record_id"].as_str().unwrap()).collect();
        let mut sorted_ids = ids.clone();
        sorted_ids.sort_unstable();
        prop_assert_eq!(ids, sorted_ids);
    }

    #[test]
    fn b02_snapshot_wire_rejects_inverted_record_intervals(
        record_id in "[a-z0-9_-]{1,16}",
        subject in arb_subject(),
        effective_until in 0_u64..=1_000_000_u64,
        extra in 0_u64..=10_000_u64,
        reason in arb_reason(),
    ) {
        let bad = RevocationRecord {
            record_id,
            subject,
            effective_from: effective_until + extra,
            effective_until: Some(effective_until),
            reason,
            recorded_at: 0,
        };
        prop_assert!(b02_snapshot_wire("tenant-a", &[bad], 1, 100, 200).is_err());
    }

    #[test]
    fn b02_snapshot_publisher_ttl_bounds_and_initial_refresh_due(
        ttl_ms in any::<u64>(),
        now_ms in any::<u64>(),
    ) {
        let res = B02SnapshotPublisher::new(ttl_ms);
        if (1..=B02_SNAPSHOT_MAX_TTL_MS).contains(&ttl_ms) {
            let publisher = res.unwrap();
            prop_assert_eq!(publisher.refresh_due_at_ms(), None);
            prop_assert!(publisher.refresh_due(now_ms));
        } else {
            prop_assert!(res.is_err());
        }
    }

    #[test]
    fn bridge_http_error_refused_display_preserves_status_code_and_message(
        status in 400_u16..=599_u16,
        code in "[a-z0-9_]{1,24}",
        message in "[ -~]{0,48}",
    ) {
        let err = BridgeHttpError::Refused {
            status,
            code: code.clone(),
            message: message.clone(),
        };
        let rendered = err.to_string();
        prop_assert!(rendered.contains(&status.to_string()));
        prop_assert!(rendered.contains(&code));
        prop_assert!(rendered.contains(&message));
    }
}

#[test]
fn bridge_http_boundary_constants_and_default_publisher_invariants() {
    let default_pub = B02SnapshotPublisher::with_default_ttl();
    let explicit_default = B02SnapshotPublisher::new(B02_SNAPSHOT_DEFAULT_TTL_MS).unwrap();
    assert_eq!(default_pub, explicit_default);
    assert_eq!(default_pub.refresh_due_at_ms(), None);
    assert!(default_pub.refresh_due(0));
    assert!(default_pub.refresh_due(u64::MAX));

    let default_poll = log_poll_max(&BridgeLimits::default(), DEFAULT_MAX_RESPONSE_BYTES);
    assert!((1..=MAX_LOG_POLL).contains(&default_poll));
    assert_eq!(log_poll_max(&BridgeLimits::default(), 0), 1);
    assert_eq!(
        log_poll_max(
            &BridgeLimits {
                max_event_bytes: usize::MAX,
                ..BridgeLimits::default()
            },
            usize::MAX,
        ),
        1
    );
}
