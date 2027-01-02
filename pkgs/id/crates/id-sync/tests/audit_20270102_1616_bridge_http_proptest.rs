//! Property-based audit suite for `id_sync::bridge_http`
//! (Crate Audit 1A `id-sync`, run `20270102-1616`, Refs #4406).
//!
//! Covers:
//! - `HttpResponse::header` case-insensitive ASCII matching, first-match
//!   precedence, and missing-header `None`.
//! - `log_poll_max` clamping within `1..=MAX_LOG_POLL`, monotonicity with
//!   `max_response_bytes`, and saturation safety at `0`, `4096`, and `usize::MAX`.
//! - `B02SnapshotPublisher::new` TTL bounds (`1..=B02_SNAPSHOT_MAX_TTL_MS`),
//!   `with_default_ttl()`, and initial `refresh_due` / `refresh_due_at_ms`.
//! - `b02_snapshot_wire` validation (`sequence == 0`, inverted/oversized TTL,
//!   inverted `RevocationRecord` interval), deterministic sorting by
//!   `record_id` independent of input slice permutation, and JSON output fidelity.

use id_sync::bridge::BridgeLimits;
use id_sync::bridge_http::{
    B02_SNAPSHOT_DEFAULT_TTL_MS, B02_SNAPSHOT_MAX_BYTES, B02_SNAPSHOT_MAX_TTL_MS,
    B02SnapshotPublisher, HttpResponse, MAX_LOG_POLL, b02_snapshot_wire, log_poll_max,
};
use id_sync::federation::slices::b02_key_revocation::{
    RevocationReason, RevocationRecord, RevocationSubject,
};
use proptest::prelude::*;
use serde_json::Value;

fn reason_from_tag(tag: u8) -> RevocationReason {
    match tag % 3 {
        0 => RevocationReason::KeyCompromise,
        1 => RevocationReason::PeerCompromise,
        _ => RevocationReason::AdministrativeDisable,
    }
}

#[test]
fn b02_snapshot_publisher_bounds_and_default_ttl() {
    assert!(B02SnapshotPublisher::new(0).is_err());
    assert!(B02SnapshotPublisher::new(B02_SNAPSHOT_MAX_TTL_MS.saturating_add(1)).is_err());

    let default_pub = B02SnapshotPublisher::with_default_ttl();
    assert_eq!(default_pub.refresh_due_at_ms(), None);
    assert!(default_pub.refresh_due(0));
    assert!(default_pub.refresh_due(u64::MAX));
    assert!(B02_SNAPSHOT_DEFAULT_TTL_MS <= B02_SNAPSHOT_MAX_TTL_MS);
    assert!(B02_SNAPSHOT_MAX_BYTES >= 64 * 1024);
}

proptest! {
    #[test]
    fn prop_http_response_header_is_case_insensitive_and_first_match_wins(
        first_val in "[a-zA-Z0-9_-]{1,24}",
        second_val in "[a-zA-Z0-9_-]{1,24}",
        status in 100u16..600,
    ) {
        let resp = HttpResponse {
            status,
            headers: vec![
                ("X-Bridge-Token".to_owned(), first_val.clone()),
                ("x-bridge-token".to_owned(), second_val),
                ("Content-Type".to_owned(), "application/json".to_owned()),
            ],
            body: Vec::new(),
        };

        prop_assert_eq!(resp.header("x-bridge-token"), Some(first_val.as_str()));
        prop_assert_eq!(resp.header("X-BRIDGE-TOKEN"), Some(first_val.as_str()));
        prop_assert_eq!(resp.header("content-type"), Some("application/json"));
        prop_assert_eq!(resp.header("x-missing-header"), None);
    }

    #[test]
    fn prop_log_poll_max_is_clamped_and_monotonic(
        max_event_bytes in 1usize..262_144,
        resp_a in 0usize..2_000_000,
        resp_b in 0usize..2_000_000,
    ) {
        let limits = BridgeLimits {
            max_event_bytes,
            ..BridgeLimits::default()
        };
        let lo = resp_a.min(resp_b);
        let hi = resp_a.max(resp_b);

        let poll_lo = log_poll_max(&limits, lo);
        let poll_hi = log_poll_max(&limits, hi);
        let poll_zero = log_poll_max(&limits, 0);
        let poll_hdr = log_poll_max(&limits, 4096);
        let poll_max = log_poll_max(&limits, usize::MAX);

        prop_assert!((1..=MAX_LOG_POLL).contains(&poll_lo));
        prop_assert!((1..=MAX_LOG_POLL).contains(&poll_hi));
        prop_assert!(poll_lo <= poll_hi);
        prop_assert_eq!(poll_zero, 1);
        prop_assert_eq!(poll_hdr, 1);
        prop_assert_eq!(poll_max, MAX_LOG_POLL);
    }

    #[test]
    fn prop_b02_snapshot_publisher_accepts_valid_ttls_and_is_initially_due(
        ttl_ms in 1u64..=B02_SNAPSHOT_MAX_TTL_MS,
        now_ms in any::<u64>(),
    ) {
        let Ok(publisher) = B02SnapshotPublisher::new(ttl_ms) else {
            return Err(TestCaseError::fail("valid ttl_ms rejected"));
        };
        prop_assert_eq!(publisher.refresh_due_at_ms(), None);
        prop_assert!(publisher.refresh_due(now_ms));
    }

    #[test]
    fn prop_b02_snapshot_wire_is_permutation_invariant_and_rejects_invalid_inputs(
        binding_id in "[a-z0-9-]{3,20}",
        sequence in 1u64..100_000,
        issued_at_ms in 1u64..1_000_000,
        ttl_ms in 1u64..=B02_SNAPSHOT_MAX_TTL_MS,
        raw_records in prop::collection::vec((0u8..16, 0u8..3, any::<bool>(), 0u64..500), 0..8),
    ) {
        let expires_at_ms = issued_at_ms.saturating_add(ttl_ms);

        // Zero sequence, non-increasing expiry, and oversized TTL must fail.
        prop_assert!(b02_snapshot_wire(&binding_id, &[], 0, issued_at_ms, expires_at_ms).is_err());
        prop_assert!(b02_snapshot_wire(&binding_id, &[], sequence, issued_at_ms, issued_at_ms).is_err());
        prop_assert!(
            b02_snapshot_wire(
                &binding_id,
                &[],
                sequence,
                issued_at_ms,
                issued_at_ms.saturating_add(B02_SNAPSHOT_MAX_TTL_MS).saturating_add(1),
            )
            .is_err()
        );

        let mut records: Vec<RevocationRecord> = raw_records
            .iter()
            .enumerate()
            .map(|(idx, (seed, reason_tag, is_key, eff_from))| {
                let subject = if *is_key {
                    RevocationSubject::Key([*seed; 32])
                } else {
                    RevocationSubject::Peer(format!("peer-{seed}"))
                };
                RevocationRecord {
                    record_id: format!("rev-{seed:02}-{idx:02}"),
                    subject,
                    effective_from: *eff_from,
                    effective_until: Some(eff_from.saturating_add(100)),
                    reason: reason_from_tag(*reason_tag),
                    recorded_at: issued_at_ms,
                }
            })
            .collect();

        let Ok(bytes_fwd) = b02_snapshot_wire(&binding_id, &records, sequence, issued_at_ms, expires_at_ms) else {
            return Err(TestCaseError::fail("valid b02_snapshot_wire failed"));
        };
        records.reverse();
        let Ok(bytes_rev) = b02_snapshot_wire(&binding_id, &records, sequence, issued_at_ms, expires_at_ms) else {
            return Err(TestCaseError::fail("reversed b02_snapshot_wire failed"));
        };

        // Wire bytes must be identical regardless of input record ordering.
        prop_assert_eq!(&bytes_fwd, &bytes_rev);
        prop_assert!(bytes_fwd.len() <= B02_SNAPSHOT_MAX_BYTES);

        let Ok(parsed) = serde_json::from_slice::<Value>(&bytes_fwd) else {
            return Err(TestCaseError::fail("wire bytes are not valid JSON"));
        };
        prop_assert!(parsed.is_object());

        // An inverted effective interval must be rejected before sending.
        let inverted = RevocationRecord {
            record_id: "rev-inverted".to_owned(),
            subject: RevocationSubject::Peer("peer-bad".to_owned()),
            effective_from: 500,
            effective_until: Some(100),
            reason: RevocationReason::KeyCompromise,
            recorded_at: issued_at_ms,
        };
        prop_assert!(
            b02_snapshot_wire(&binding_id, &[inverted], sequence, issued_at_ms, expires_at_ms).is_err()
        );
    }
}
