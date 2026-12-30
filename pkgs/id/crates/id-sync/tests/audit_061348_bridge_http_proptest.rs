//! Property-based audit suite for `id_sync::bridge_http` (Refs #4406, #25105).
//!
//! Covers `HttpResponse::header` ASCII case-insensitivity and first-match
//! precedence, `log_poll_max` bounds and monotonicity across budget and
//! event-size extremes, and `b02_snapshot_wire` permutation-invariant canonical
//! record ordering plus fail-closed sequence, TTL-window, and interval guards.

use id_sync::bridge::BridgeLimits;
use id_sync::bridge_http::{
    B02_SNAPSHOT_MAX_TTL_MS, HttpResponse, MAX_LOG_POLL, b02_snapshot_wire, log_poll_max,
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

fn arb_valid_record() -> impl Strategy<Value = RevocationRecord> {
    (
        "[a-z0-9_-]{1,16}",
        prop_oneof![
            any::<[u8; 32]>().prop_map(RevocationSubject::Key),
            "[a-z0-9_-]{1,16}".prop_map(RevocationSubject::Peer),
        ],
        1_u64..=100_000_u64,
        prop::option::of(1_u64..=50_000_u64),
        arb_reason(),
        1_u64..=100_000_u64,
    )
        .prop_map(
            |(record_id, subject, effective_from, delta, reason, recorded_at)| RevocationRecord {
                record_id,
                subject,
                effective_from,
                effective_until: delta.map(|d| effective_from.saturating_add(d)),
                reason,
                recorded_at,
            },
        )
}

proptest! {
    #[test]
    fn http_response_header_lookup_is_case_insensitive_and_returns_first_match(
        name in "[a-zA-Z]{1,16}",
        first_val in "[a-zA-Z0-9._-]{1,20}",
        second_val in "[a-zA-Z0-9._-]{1,20}",
        status in 100_u16..600_u16,
    ) {
        let lower = name.to_ascii_lowercase();
        let upper = name.to_ascii_uppercase();
        let resp = HttpResponse {
            status,
            headers: vec![
                (upper.clone(), first_val.clone()),
                (lower.clone(), second_val),
            ],
            body: Vec::new(),
        };

        prop_assert_eq!(resp.header(&lower), Some(first_val.as_str()));
        prop_assert_eq!(resp.header(&upper), Some(first_val.as_str()));
        prop_assert_eq!(resp.header("x-absent-audit-061348"), None);
    }

    #[test]
    fn log_poll_max_clamps_within_bounds_and_is_monotonic(
        max_event_a in 1_usize..=262_144_usize,
        max_event_b in 1_usize..=262_144_usize,
        budget_a in 0_usize..=4_194_304_usize,
        budget_b in 0_usize..=4_194_304_usize,
    ) {
        let lo_budget = budget_a.min(budget_b);
        let hi_budget = budget_a.max(budget_b);
        let lo_ev = max_event_a.min(max_event_b);
        let hi_ev = max_event_a.max(max_event_b);

        let mut limits_lo_ev = BridgeLimits::default();
        limits_lo_ev.max_event_bytes = lo_ev;
        let mut limits_hi_ev = BridgeLimits::default();
        limits_hi_ev.max_event_bytes = hi_ev;

        // Monotonic non-decreasing in response budget.
        let p_lo_b = log_poll_max(&limits_lo_ev, lo_budget);
        let p_hi_b = log_poll_max(&limits_lo_ev, hi_budget);
        prop_assert!((1..=MAX_LOG_POLL).contains(&p_lo_b));
        prop_assert!((1..=MAX_LOG_POLL).contains(&p_hi_b));
        prop_assert!(p_lo_b <= p_hi_b);

        // Monotonic non-increasing in max_event_bytes for fixed budget.
        let p_hi_ev = log_poll_max(&limits_hi_ev, hi_budget);
        prop_assert!((1..=MAX_LOG_POLL).contains(&p_hi_ev));
        prop_assert!(p_hi_ev <= p_hi_b);
    }

    #[test]
    fn b02_snapshot_wire_sorts_canonically_regardless_of_input_order(
        binding_id in "[a-z0-9_-]{1,20}",
        records in prop::collection::vec(arb_valid_record(), 0..=8),
        sequence in 1_u64..=1_000_000_u64,
        issued_at_ms in 1_u64..=1_000_000_000_u64,
        ttl_ms in 1_u64..=B02_SNAPSHOT_MAX_TTL_MS,
    ) {
        let expires_at_ms = issued_at_ms.saturating_add(ttl_ms);
        prop_assume!(expires_at_ms > issued_at_ms);
        prop_assume!(expires_at_ms - issued_at_ms <= B02_SNAPSHOT_MAX_TTL_MS);

        let mut reversed = records.clone();
        reversed.reverse();

        let wire_fwd = b02_snapshot_wire(&binding_id, &records, sequence, issued_at_ms, expires_at_ms);
        let wire_rev = b02_snapshot_wire(&binding_id, &reversed, sequence, issued_at_ms, expires_at_ms);
        prop_assert!(wire_fwd.is_ok());
        prop_assert!(wire_rev.is_ok());

        if let (Ok(bytes_fwd), Ok(bytes_rev)) = (wire_fwd, wire_rev) {
            let val_fwd: Result<serde_json::Value, _> = serde_json::from_slice(&bytes_fwd);
            let val_rev: Result<serde_json::Value, _> = serde_json::from_slice(&bytes_rev);
            prop_assert!(val_fwd.is_ok());
            prop_assert!(val_rev.is_ok());
            if let (Ok(vf), Ok(vr)) = (val_fwd, val_rev) {
                prop_assert_eq!(vf["binding_id"].as_str(), Some(binding_id.as_str()));
                prop_assert_eq!(vf["sequence"].as_u64(), Some(sequence));
                if let (Some(af), Some(ar)) = (vf["records"].as_array(), vr["records"].as_array()) {
                    let ids_f: Vec<&str> = af.iter().filter_map(|v| v["record_id"].as_str()).collect();
                    let ids_r: Vec<&str> = ar.iter().filter_map(|v| v["record_id"].as_str()).collect();
                    prop_assert_eq!(&ids_f, &ids_r);
                    for pair in ids_f.windows(2) {
                        prop_assert!(pair[0] <= pair[1]);
                    }
                }
            }
        }
    }

    #[test]
    fn b02_snapshot_wire_rejects_boundary_violations_and_inverted_intervals(
        binding_id in "[a-z0-9_-]{1,16}",
        record_id in "[a-z0-9_-]{1,16}",
        issued_at_ms in 10_u64..=1_000_000_u64,
        over_ttl in 1_u64..=100_000_u64,
        effective_from in 2_u64..=100_000_u64,
        delta in 0_u64..=1_000_u64,
    ) {
        let valid_exp = issued_at_ms.saturating_add(1_000);
        prop_assert!(b02_snapshot_wire(&binding_id, &[], 0, issued_at_ms, valid_exp).is_err());
        prop_assert!(b02_snapshot_wire(&binding_id, &[], 1, issued_at_ms, issued_at_ms).is_err());
        prop_assert!(
            b02_snapshot_wire(&binding_id, &[], 1, issued_at_ms, issued_at_ms.saturating_sub(1))
                .is_err()
        );
        let too_far = issued_at_ms
            .saturating_add(B02_SNAPSHOT_MAX_TTL_MS)
            .saturating_add(over_ttl);
        prop_assert!(b02_snapshot_wire(&binding_id, &[], 1, issued_at_ms, too_far).is_err());

        let bad_record = RevocationRecord {
            record_id,
            subject: RevocationSubject::Key([5_u8; 32]),
            effective_from,
            effective_until: Some(effective_from.saturating_sub(delta)),
            reason: RevocationReason::KeyCompromise,
            recorded_at: effective_from,
        };
        prop_assert!(b02_snapshot_wire(&binding_id, &[bad_record], 1, 100, 10_000).is_err());
    }
}
