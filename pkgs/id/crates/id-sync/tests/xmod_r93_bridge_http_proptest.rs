//! Property-based tests for `id_sync::bridge_http` (`HttpResponse::header`
//! case-insensitive lookup, `log_poll_max` clamping and monotonicity, and
//! `b02_snapshot_wire` canonical record ordering, sequence/TTL bounds, and
//! inverted-interval rejection).
//!
//! ABI.md drift audit (2026-12-28T18:22:20Z, base 4b6a3aad2b58, Refs #20792, Refs #20785):
//! Pure Rust proptest suite exercising `pkgs/id/crates/id-sync/src/bridge_http.rs`.
//! Contains zero `extern "C"`, `#[no_mangle]`, `roc_fx_*`, or `#[repr(C)]` FFI symbols;
//! no drift against `pkgs/id/examples/roc-world/ABI.md` or `pkgs/id/examples/roc-web-wasm/ABI.md`.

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
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn http_response_header_lookup_is_ascii_case_insensitive(
        name in "[a-zA-Z]{1,16}",
        value in "[a-zA-Z0-9._-]{0,24}",
        status in 100_u16..600_u16,
    ) {
        let resp = HttpResponse {
            status,
            headers: vec![(name.clone(), value.clone())],
            body: Vec::new(),
        };
        let lower = name.to_ascii_lowercase();
        let upper = name.to_ascii_uppercase();
        prop_assert_eq!(resp.header(&lower), Some(value.as_str()));
        prop_assert_eq!(resp.header(&upper), Some(value.as_str()));
        prop_assert_eq!(resp.header("x-definitely-absent-header-r93"), None);
    }

    #[test]
    fn log_poll_max_clamps_to_bounds_and_is_monotonic_in_response_budget(
        max_event_bytes in 1_usize..=262_144_usize,
        budget_a in 0_usize..=4_194_304_usize,
        budget_b in 0_usize..=4_194_304_usize,
    ) {
        let mut limits = BridgeLimits::default();
        limits.max_event_bytes = max_event_bytes;

        let lo_budget = budget_a.min(budget_b);
        let hi_budget = budget_a.max(budget_b);

        let lo = log_poll_max(&limits, lo_budget);
        let hi = log_poll_max(&limits, hi_budget);

        prop_assert!((1..=MAX_LOG_POLL).contains(&lo));
        prop_assert!((1..=MAX_LOG_POLL).contains(&hi));
        prop_assert!(lo <= hi);
    }

    #[test]
    fn b02_snapshot_wire_is_order_independent_and_sorts_records_by_id(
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
            let parsed_fwd: Result<serde_json::Value, _> = serde_json::from_slice(&bytes_fwd);
            let parsed_rev: Result<serde_json::Value, _> = serde_json::from_slice(&bytes_rev);
            prop_assert!(parsed_fwd.is_ok());
            prop_assert!(parsed_rev.is_ok());
            if let (Ok(val_fwd), Ok(val_rev)) = (parsed_fwd, parsed_rev) {
                prop_assert_eq!(&val_fwd["binding_id"], &serde_json::Value::String(binding_id));
                prop_assert_eq!(val_fwd["sequence"].as_u64(), Some(sequence));
                if let (Some(arr_fwd), Some(arr_rev)) =
                    (val_fwd["records"].as_array(), val_rev["records"].as_array())
                {
                    let ids_fwd: Vec<&str> = arr_fwd
                        .iter()
                        .filter_map(|v| v["record_id"].as_str())
                        .collect();
                    let ids_rev: Vec<&str> = arr_rev
                        .iter()
                        .filter_map(|v| v["record_id"].as_str())
                        .collect();
                    prop_assert_eq!(&ids_fwd, &ids_rev);
                    for pair in ids_fwd.windows(2) {
                        prop_assert!(pair[0] <= pair[1]);
                    }
                }
            }
        }
    }

    #[test]
    fn b02_snapshot_wire_rejects_zero_sequence_and_invalid_windows(
        binding_id in "[a-z0-9_-]{1,16}",
        issued_at_ms in 10_u64..=1_000_000_u64,
        over_ttl in 1_u64..=100_000_u64,
    ) {
        let valid_exp = issued_at_ms.saturating_add(1_000);
        // Sequence 0 must be refused.
        prop_assert!(b02_snapshot_wire(&binding_id, &[], 0, issued_at_ms, valid_exp).is_err());
        // Empty window (expires_at_ms == issued_at_ms) must be refused.
        prop_assert!(b02_snapshot_wire(&binding_id, &[], 1, issued_at_ms, issued_at_ms).is_err());
        // Inverted window (expires_at_ms < issued_at_ms) must be refused.
        prop_assert!(
            b02_snapshot_wire(&binding_id, &[], 1, issued_at_ms, issued_at_ms - 1).is_err()
        );
        // Window exceeding B02_SNAPSHOT_MAX_TTL_MS must be refused.
        let too_far = issued_at_ms
            .saturating_add(B02_SNAPSHOT_MAX_TTL_MS)
            .saturating_add(over_ttl);
        prop_assert!(b02_snapshot_wire(&binding_id, &[], 1, issued_at_ms, too_far).is_err());
    }

    #[test]
    fn b02_snapshot_wire_rejects_inverted_revocation_interval(
        binding_id in "[a-z0-9_-]{1,16}",
        record_id in "[a-z0-9_-]{1,16}",
        effective_from in 2_u64..=100_000_u64,
        delta in 0_u64..=1_000_u64,
    ) {
        let effective_until = effective_from.saturating_sub(delta);
        let bad_record = RevocationRecord {
            record_id,
            subject: RevocationSubject::Key([3_u8; 32]),
            effective_from,
            effective_until: Some(effective_until),
            reason: RevocationReason::KeyCompromise,
            recorded_at: effective_from,
        };
        let res = b02_snapshot_wire(&binding_id, &[bad_record], 1, 100, 10_000);
        prop_assert!(res.is_err());
    }
}
