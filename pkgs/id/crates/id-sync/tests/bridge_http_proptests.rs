//! Property-based tests for `id_sync::bridge_http` covering `HttpResponse::header`
//! case-insensitive lookup, `b02_snapshot_wire` canonical sorting and fail-closed
//! bounds, and `B02SnapshotPublisher` TTL validation and refresh cadence
//! (Refs #4406, Refs #20785).

use id_sync::bridge_http::{
    B02_SNAPSHOT_DEFAULT_TTL_MS, B02_SNAPSHOT_MAX_BYTES, B02_SNAPSHOT_MAX_TTL_MS,
    B02SnapshotPublisher, HttpResponse, b02_snapshot_wire,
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
        any::<bool>(),
        any::<[u8; 32]>(),
        "[a-z0-9_-]{1,16}",
        0_u64..100_000_u64,
        prop::option::of(1_u64..100_000_u64),
        arb_reason(),
        0_u64..100_000_u64,
    )
        .prop_map(
            |(
                record_id,
                is_key,
                key_bytes,
                peer_id,
                effective_from,
                ttl_opt,
                reason,
                recorded_at,
            )| {
                let subject = if is_key {
                    RevocationSubject::Key(key_bytes)
                } else {
                    RevocationSubject::Peer(peer_id)
                };
                let effective_until = ttl_opt.map(|d| effective_from.saturating_add(d));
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
    fn http_response_header_lookup_is_case_insensitive_and_first_match_wins(
        status in 100_u16..600_u16,
        first_val in "[a-zA-Z0-9._-]{1,24}",
        second_val in "[a-zA-Z0-9._-]{1,24}",
    ) {
        let resp = HttpResponse {
            status,
            headers: vec![
                (String::from("Content-Type"), first_val.clone()),
                (String::from("content-type"), second_val),
                (String::from("X-Custom"), String::from("ok")),
            ],
            body: Vec::new(),
        };
        prop_assert_eq!(resp.header("content-type"), Some(first_val.as_str()));
        prop_assert_eq!(resp.header("CONTENT-TYPE"), Some(first_val.as_str()));
        prop_assert_eq!(resp.header("x-custom"), Some("ok"));
        prop_assert_eq!(resp.header("x-missing"), None);
    }

    #[test]
    fn b02_snapshot_wire_is_invariant_to_record_order_and_respects_size_bound(
        binding_id in "[a-z0-9_-]{1,24}",
        records in prop::collection::vec(arb_valid_record(), 0..12),
        sequence in 1_u64..1_000_000_u64,
        issued_at_ms in 0_u64..1_000_000_000_u64,
        ttl_ms in 1_u64..=B02_SNAPSHOT_MAX_TTL_MS,
    ) {
        // Production b02_snapshot_wire sorts by record_id only (stable
        // sort, bridge_http.rs:437); a real registry keys records by
        // record_id, so make the generated ids unique by construction.
        let records: Vec<RevocationRecord> = records
            .into_iter()
            .enumerate()
            .map(|(i, r)| RevocationRecord { record_id: format!("{}-{i}", r.record_id), ..r })
            .collect();
        let expires_at_ms = issued_at_ms.saturating_add(ttl_ms);
        prop_assume!(expires_at_ms > issued_at_ms && expires_at_ms - issued_at_ms <= B02_SNAPSHOT_MAX_TTL_MS);

        let wire_forward = match b02_snapshot_wire(&binding_id, &records, sequence, issued_at_ms, expires_at_ms) {
            Ok(b) => b,
            Err(err) => {
                prop_assert!(false, "b02_snapshot_wire failed: {err}");
                unreachable!()
            }
        };
        prop_assert!(wire_forward.len() <= B02_SNAPSHOT_MAX_BYTES);

        // Reversing input record order produces byte-identical canonical wire JSON.
        let mut reversed = records.clone();
        reversed.reverse();
        let wire_reversed = match b02_snapshot_wire(&binding_id, &reversed, sequence, issued_at_ms, expires_at_ms) {
            Ok(b) => b,
            Err(err) => {
                prop_assert!(false, "b02_snapshot_wire (reversed) failed: {err}");
                unreachable!()
            }
        };
        prop_assert_eq!(&wire_forward, &wire_reversed);

        // Decoded JSON contains version=1, matching binding_id, sequence, and sorted record_ids.
        let parsed: serde_json::Value = match serde_json::from_slice(&wire_forward) {
            Ok(v) => v,
            Err(err) => {
                prop_assert!(false, "JSON parse failed: {err}");
                unreachable!()
            }
        };
        prop_assert_eq!(parsed["version"].as_u64(), Some(1));
        prop_assert_eq!(parsed["binding_id"].as_str(), Some(binding_id.as_str()));
        prop_assert_eq!(parsed["sequence"].as_u64(), Some(sequence));
        if let Some(arr) = parsed["records"].as_array() {
            prop_assert_eq!(arr.len(), records.len());
            let ids: Vec<&str> = arr.iter().filter_map(|r| r["record_id"].as_str()).collect();
            for pair in ids.windows(2) {
                prop_assert!(pair[0] <= pair[1]);
            }
        } else {
            prop_assert!(false, "records field was not a JSON array");
        }
    }

    #[test]
    fn b02_snapshot_wire_rejects_invalid_sequence_window_or_inverted_record(
        binding_id in "[a-z0-9_-]{1,16}",
        issued_at_ms in 100_u64..1_000_000_u64,
        over_ttl in 1_u64..10_000_u64,
    ) {
        // Sequence 0 is rejected.
        prop_assert!(b02_snapshot_wire(&binding_id, &[], 0, issued_at_ms, issued_at_ms + 1_000).is_err());

        // Empty or inverted validity window is rejected.
        prop_assert!(b02_snapshot_wire(&binding_id, &[], 1, issued_at_ms, issued_at_ms).is_err());
        prop_assert!(b02_snapshot_wire(&binding_id, &[], 1, issued_at_ms, issued_at_ms - 1).is_err());

        // Validity exceeding B02_SNAPSHOT_MAX_TTL_MS is rejected.
        let too_late = issued_at_ms
            .saturating_add(B02_SNAPSHOT_MAX_TTL_MS)
            .saturating_add(over_ttl);
        if too_late > issued_at_ms && too_late - issued_at_ms > B02_SNAPSHOT_MAX_TTL_MS {
            prop_assert!(b02_snapshot_wire(&binding_id, &[], 1, issued_at_ms, too_late).is_err());
        }

        // Record with inverted effective interval (effective_until <= effective_from) is rejected.
        let inverted = RevocationRecord {
            record_id: String::from("rev-bad"),
            subject: RevocationSubject::Peer(String::from("peer-1")),
            effective_from: 500,
            effective_until: Some(500),
            reason: RevocationReason::AdministrativeDisable,
            recorded_at: 400,
        };
        prop_assert!(b02_snapshot_wire(&binding_id, &[inverted], 1, issued_at_ms, issued_at_ms + 1_000).is_err());
    }

    #[test]
    fn b02_snapshot_publisher_ttl_bounds_and_initial_refresh_due(
        ttl_ms in any::<u64>(),
        now_ms in any::<u64>(),
    ) {
        let valid_ttl = (1..=B02_SNAPSHOT_MAX_TTL_MS).contains(&ttl_ms);
        let res = B02SnapshotPublisher::new(ttl_ms);
        prop_assert_eq!(res.is_ok(), valid_ttl);
        if let Ok(pub_state) = res {
            prop_assert_eq!(pub_state.refresh_due_at_ms(), None);
            prop_assert!(pub_state.refresh_due(now_ms));
        }

        let default_pub = B02SnapshotPublisher::with_default_ttl();
        prop_assert_eq!(default_pub.refresh_due_at_ms(), None);
        prop_assert!(default_pub.refresh_due(now_ms));
        prop_assert!(B02_SNAPSHOT_DEFAULT_TTL_MS <= B02_SNAPSHOT_MAX_TTL_MS);
    }
}
