#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::missing_panics_doc,
    missing_docs
)]
//! Property-based tests for `id_sync::bridge_http`: `b02_snapshot_wire`
//! canonical ordering and validation bounds, `log_poll_max` clamping and
//! monotonicity, `HttpResponse::header` case-insensitive lookup, and
//! `PullPosition::from(&Head)`.

use id_sync::bridge::{BridgeLimits, Head};
use id_sync::bridge_http::{
    B02_SNAPSHOT_MAX_BYTES, B02_SNAPSHOT_MAX_TTL_MS, HttpResponse, MAX_LOG_POLL, PullPosition,
    b02_snapshot_wire, log_poll_max,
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
        r"[a-z0-9_\-]{1,24}".prop_map(RevocationSubject::Peer),
    ]
}

fn arb_valid_record() -> impl Strategy<Value = RevocationRecord> {
    (
        r"[a-z0-9_\-]{1,16}",
        arb_subject(),
        0u64..1_000_000,
        prop::option::of(1u64..1_000_000),
        arb_reason(),
        0u64..2_000_000,
    )
        .prop_map(
            |(record_id, subject, effective_from, span, reason, recorded_at)| {
                let effective_until = span.map(|d| effective_from.saturating_add(d));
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
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn log_poll_max_clamped_and_monotone(
        max_event_a in 0usize..=2_000_000,
        max_event_b in 0usize..=2_000_000,
        resp_a in 0usize..=16_000_000,
        resp_b in 0usize..=16_000_000,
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

        let p_lo_lo = log_poll_max(&limits_lo, r_lo);
        let p_lo_hi = log_poll_max(&limits_lo, r_hi);
        let p_hi_hi = log_poll_max(&limits_hi, r_hi);

        prop_assert!((1..=MAX_LOG_POLL).contains(&p_lo_lo));
        prop_assert!((1..=MAX_LOG_POLL).contains(&p_lo_hi));
        prop_assert!((1..=MAX_LOG_POLL).contains(&p_hi_hi));

        // Larger response budget never reduces the poll count.
        prop_assert!(p_lo_hi >= p_lo_lo);
        // Larger per-event bound never increases the poll count.
        prop_assert!(p_hi_hi <= p_lo_hi);

        // Extreme usize::MAX boundaries never panic or overflow.
        let extreme_limits = BridgeLimits {
            max_event_bytes: usize::MAX,
            ..BridgeLimits::default()
        };
        let p_extreme = log_poll_max(&extreme_limits, usize::MAX);
        prop_assert!((1..=MAX_LOG_POLL).contains(&p_extreme));
    }

    #[test]
    fn http_response_header_case_insensitive_first_match(
        raw_name in r"[a-zA-Z][a-zA-Z0-9\-]{0,20}",
        val1 in r"[a-zA-Z0-9 _:/\-]{0,32}",
        val2 in r"[a-zA-Z0-9 _:/\-]{0,32}",
    ) {
        prop_assume!(raw_name.to_ascii_lowercase() != "x-other");
        let upper = raw_name.to_ascii_uppercase();
        let lower = raw_name.to_ascii_lowercase();
        let resp = HttpResponse {
            status: 200,
            headers: vec![
                ("x-other".to_owned(), "ignored".to_owned()),
                (upper.clone(), val1.clone()),
                (lower.clone(), val2),
            ],
            body: Vec::new(),
        };
        prop_assert_eq!(resp.header(&lower), Some(val1.as_str()));
        prop_assert_eq!(resp.header(&upper), Some(val1.as_str()));
        prop_assert_eq!(resp.header("x-definitely-absent-header-zzz"), None);
    }

    #[test]
    fn pull_position_from_head_preserves_author_and_next_seq(
        author in "[0-9a-f]{64}",
        next_seq in any::<u64>(),
        head_id in prop::option::of("[0-9a-f]{64}"),
    ) {
        let head = Head {
            author: author.clone(),
            next_seq,
            head: head_id,
        };
        let pos = PullPosition::from(&head);
        prop_assert_eq!(pos.author, author);
        prop_assert_eq!(pos.next_seq, next_seq);
    }

    #[test]
    fn b02_snapshot_wire_sorts_records_and_enforces_bounds(
        binding_id in r"[a-z0-9_\-]{1,24}",
        records in prop::collection::vec(arb_valid_record(), 0..=8),
        sequence in 1u64..10_000,
        issued_at_ms in 0u64..10_000_000_000,
        ttl_ms in 1u64..=B02_SNAPSHOT_MAX_TTL_MS,
    ) {
        // Canonical sort is by record_id only (stable), so reversal
        // invariance needs distinct ids.
        let mut ids: Vec<&str> = records.iter().map(|r| r.record_id.as_str()).collect();
        ids.sort_unstable();
        prop_assume!(ids.windows(2).all(|pair| pair[0] != pair[1]));
        let expires_at_ms = issued_at_ms + ttl_ms;
        let bytes = b02_snapshot_wire(&binding_id, &records, sequence, issued_at_ms, expires_at_ms)
            .map_err(|err| TestCaseError::fail(format!("valid b02_snapshot_wire failed: {err}")))?;
        prop_assert!(bytes.len() <= B02_SNAPSHOT_MAX_BYTES);

        // Reversing input records yields identical canonical bytes.
        let mut reversed = records.clone();
        reversed.reverse();
        let bytes_rev =
            b02_snapshot_wire(&binding_id, &reversed, sequence, issued_at_ms, expires_at_ms)
                .map_err(|err| {
                    TestCaseError::fail(format!("reversed b02_snapshot_wire failed: {err}"))
                })?;
        prop_assert_eq!(&bytes, &bytes_rev);

        let parsed: serde_json::Value = serde_json::from_slice(&bytes)
            .map_err(|err| TestCaseError::fail(format!("snapshot JSON parse failed: {err}")))?;
        prop_assert_eq!(parsed["version"].as_u64(), Some(1));
        prop_assert_eq!(parsed["binding_id"].as_str(), Some(binding_id.as_str()));
        prop_assert_eq!(parsed["sequence"].as_u64(), Some(sequence));
        prop_assert_eq!(parsed["issued_at_ms"].as_u64(), Some(issued_at_ms));
        prop_assert_eq!(parsed["expires_at_ms"].as_u64(), Some(expires_at_ms));

        let arr = parsed["records"]
            .as_array()
            .ok_or_else(|| TestCaseError::fail("records field is not an array"))?;
        prop_assert_eq!(arr.len(), records.len());
        for pair in arr.windows(2) {
            let a = pair[0]["record_id"].as_str().unwrap_or_default();
            let b = pair[1]["record_id"].as_str().unwrap_or_default();
            prop_assert!(a <= b);
        }

        // Error paths: sequence 0, non-increasing expiry, and TTL > B02_SNAPSHOT_MAX_TTL_MS.
        prop_assert!(
            b02_snapshot_wire(&binding_id, &records, 0, issued_at_ms, expires_at_ms).is_err()
        );
        prop_assert!(
            b02_snapshot_wire(&binding_id, &records, sequence, issued_at_ms, issued_at_ms)
                .is_err()
        );
        prop_assert!(
            b02_snapshot_wire(
                &binding_id,
                &records,
                sequence,
                issued_at_ms,
                issued_at_ms + B02_SNAPSHOT_MAX_TTL_MS + 1,
            )
            .is_err()
        );
    }

    #[test]
    fn b02_snapshot_wire_rejects_inverted_interval(
        binding_id in r"[a-z0-9_\-]{1,16}",
        subject in arb_subject(),
        reason in arb_reason(),
        effective_from in 1u64..1_000_000,
    ) {
        let inverted = RevocationRecord {
            record_id: "inv-1".to_owned(),
            subject,
            effective_from,
            effective_until: Some(effective_from),
            reason,
            recorded_at: 0,
        };
        prop_assert!(b02_snapshot_wire(&binding_id, &[inverted], 1, 1000, 2000).is_err());
    }
}
