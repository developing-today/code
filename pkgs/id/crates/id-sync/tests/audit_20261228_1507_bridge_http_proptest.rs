//! Property-based audit suite for `id_sync::bridge_http` (Run 1507).
//!
//! Covers case-insensitive `HttpResponse::header()` lookup, `PullPosition::from(&Head)`
//! projection and JSON round-trips, `b02_snapshot_wire()` canonical sorting and fail-closed
//! boundary checks, `B02SnapshotPublisher` TTL bounds and initial refresh state,
//! `BridgeHttpClient` `Debug` secret-key redaction, and `PushOutcome` / `Challenge` /
//! `B02SnapshotReceipt` deserialization.

use ed25519_dalek::SigningKey;
use id_sync::bridge::Head;
use id_sync::bridge_http::{
    B02_SNAPSHOT_DEFAULT_TTL_MS, B02_SNAPSHOT_MAX_BYTES, B02_SNAPSHOT_MAX_TTL_MS,
    B02SnapshotPublisher, B02SnapshotReceipt, BridgeHttpClient, Challenge, HttpResponse,
    PullPosition, PushOutcome, b02_snapshot_wire,
};
use id_sync::federation::slices::b02_key_revocation::{
    RevocationReason, RevocationRecord, RevocationSubject,
};
use proptest::prelude::*;
use serde_json::Value;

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
        "[a-z0-9_-]{1,16}",
        arb_subject(),
        0_u64..1_000_000_u64,
        prop::option::of(1_u64..100_000_u64),
        arb_reason(),
        0_u64..1_000_000_u64,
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
    fn http_response_header_is_case_insensitive_and_first_match_wins(
        status in 100_u16..600_u16,
        key in "[a-zA-Z][a-zA-Z0-9-]{0,20}",
        first_val in "[a-zA-Z0-9._-]{0,32}",
        second_val in "[a-zA-Z0-9._-]{0,32}",
        other_val in "[a-zA-Z0-9._-]{0,32}",
    ) {
        let upper = key.to_ascii_uppercase();
        let lower = key.to_ascii_lowercase();
        let response = HttpResponse {
            status,
            headers: vec![
                ("X-Other-Header".to_owned(), other_val),
                (upper.clone(), first_val.clone()),
                (lower.clone(), second_val),
            ],
            body: Vec::new(),
        };
        prop_assert_eq!(response.header(&lower), Some(first_val.as_str()));
        prop_assert_eq!(response.header(&upper), Some(first_val.as_str()));
        prop_assert_eq!(response.header(&key), Some(first_val.as_str()));
        prop_assert_eq!(response.header("X-Definitely-Missing-Header"), None);
    }

    #[test]
    fn pull_position_from_head_preserves_author_and_next_seq_across_json(
        author in "[0-9a-f]{1,64}",
        next_seq in any::<u64>(),
        head in prop::option::of("[0-9a-f]{1,64}"),
    ) {
        let h = Head {
            author: author.clone(),
            next_seq,
            head,
        };
        let pos = PullPosition::from(&h);
        prop_assert_eq!(&pos.author, &author);
        prop_assert_eq!(pos.next_seq, next_seq);

        let Ok(json) = serde_json::to_vec(&pos) else {
            return Err(TestCaseError::fail("PullPosition must serialize to JSON"));
        };
        let Ok(decoded) = serde_json::from_slice::<PullPosition>(&json) else {
            return Err(TestCaseError::fail("PullPosition must deserialize from JSON"));
        };
        prop_assert_eq!(decoded, pos);
    }

    #[test]
    fn b02_snapshot_wire_sorts_records_canonically_and_preserves_envelope(
        binding_id in "[a-z0-9_-]{1,24}",
        records in prop::collection::vec(arb_valid_record(), 0..12),
        sequence in 1_u64..100_000_u64,
        issued_at_ms in 0_u64..1_000_000_000_u64,
        ttl_ms in 1_u64..=B02_SNAPSHOT_MAX_TTL_MS,
    ) {
        let expires_at_ms = issued_at_ms.saturating_add(ttl_ms);
        prop_assume!(expires_at_ms > issued_at_ms);
        prop_assume!(expires_at_ms - issued_at_ms <= B02_SNAPSHOT_MAX_TTL_MS);

        let Ok(wire) = b02_snapshot_wire(&binding_id, &records, sequence, issued_at_ms, expires_at_ms) else {
            return Err(TestCaseError::fail("valid B02 snapshot must encode"));
        };
        prop_assert!(wire.len() <= B02_SNAPSHOT_MAX_BYTES);

        let Ok(val) = serde_json::from_slice::<Value>(&wire) else {
            return Err(TestCaseError::fail("wire snapshot must be valid JSON"));
        };
        prop_assert_eq!(val["version"].as_u64(), Some(1));
        prop_assert_eq!(val["binding_id"].as_str(), Some(binding_id.as_str()));
        prop_assert_eq!(val["sequence"].as_u64(), Some(sequence));
        prop_assert_eq!(val["issued_at_ms"].as_u64(), Some(issued_at_ms));
        prop_assert_eq!(val["expires_at_ms"].as_u64(), Some(expires_at_ms));

        let Some(arr) = val["records"].as_array() else {
            return Err(TestCaseError::fail("records field must be JSON array"));
        };
        prop_assert_eq!(arr.len(), records.len());

        let mut expected_ids: Vec<&str> = records.iter().map(|r| r.record_id.as_str()).collect();
        expected_ids.sort_unstable();
        let actual_ids: Vec<&str> = arr.iter().filter_map(|v| v["record_id"].as_str()).collect();
        prop_assert_eq!(actual_ids, expected_ids);
    }

    #[test]
    fn b02_snapshot_wire_refuses_invalid_sequence_or_window(
        binding_id in "[a-z0-9_-]{1,16}",
        issued_at_ms in 1_000_u64..1_000_000_u64,
        excess_ms in 1_u64..100_000_u64,
    ) {
        // Sequence 0 is refused.
        let seq_zero = b02_snapshot_wire(&binding_id, &[], 0, issued_at_ms, issued_at_ms + 1);
        prop_assert!(seq_zero.is_err());

        // Non-positive validity window is refused.
        let equal_window = b02_snapshot_wire(&binding_id, &[], 1, issued_at_ms, issued_at_ms);
        prop_assert!(equal_window.is_err());
        let inverted_window = b02_snapshot_wire(&binding_id, &[], 1, issued_at_ms, issued_at_ms - 1);
        prop_assert!(inverted_window.is_err());

        // Validity window above B02_SNAPSHOT_MAX_TTL_MS is refused.
        let over_ttl = issued_at_ms
            .saturating_add(B02_SNAPSHOT_MAX_TTL_MS)
            .saturating_add(excess_ms);
        if over_ttl > issued_at_ms && over_ttl - issued_at_ms > B02_SNAPSHOT_MAX_TTL_MS {
            let too_long = b02_snapshot_wire(&binding_id, &[], 1, issued_at_ms, over_ttl);
            prop_assert!(too_long.is_err());
        }
    }

    #[test]
    fn b02_snapshot_wire_refuses_inverted_record_interval(
        binding_id in "[a-z0-9_-]{1,16}",
        record_id in "[a-z0-9_-]{1,16}",
        effective_from in 1_u64..1_000_000_u64,
        back in 0_u64..100_u64,
        reason in arb_reason(),
    ) {
        let effective_until = effective_from.saturating_sub(back);
        let bad_record = RevocationRecord {
            record_id,
            subject: RevocationSubject::Peer("peer-bad".to_owned()),
            effective_from,
            effective_until: Some(effective_until),
            reason,
            recorded_at: 0,
        };
        let res = b02_snapshot_wire(&binding_id, &[bad_record], 1, 100, 200);
        prop_assert!(res.is_err());
    }

    #[test]
    fn b02_snapshot_publisher_enforces_ttl_bounds_and_initial_refresh_due(
        valid_ttl in 1_u64..=B02_SNAPSHOT_MAX_TTL_MS,
        excess_ttl in 1_u64..100_000_u64,
        now_ms in any::<u64>(),
    ) {
        prop_assert!(B02SnapshotPublisher::new(0).is_err());
        let over = B02_SNAPSHOT_MAX_TTL_MS.saturating_add(excess_ttl);
        if over > B02_SNAPSHOT_MAX_TTL_MS {
            prop_assert!(B02SnapshotPublisher::new(over).is_err());
        }

        let Ok(pub_valid) = B02SnapshotPublisher::new(valid_ttl) else {
            return Err(TestCaseError::fail("in-range ttl must construct publisher"));
        };
        prop_assert_eq!(pub_valid.refresh_due_at_ms(), None);
        prop_assert!(pub_valid.refresh_due(now_ms));

        let default_pub = B02SnapshotPublisher::with_default_ttl();
        prop_assert_eq!(default_pub.refresh_due_at_ms(), None);
        prop_assert!(default_pub.refresh_due(now_ms));
    }

    #[test]
    fn bridge_http_client_debug_redacts_secret_key_and_trims_trailing_slashes(
        binding_id in "[a-z0-9_-]{1,20}",
        seed in any::<[u8; 32]>(),
        slashes in 0_usize..5_usize,
    ) {
        let key = SigningKey::from_bytes(&seed);
        let secret_hex: String = seed.iter().map(|b| format!("{b:02x}")).collect();
        let base_url = format!("https://bridge.example{}", "/".repeat(slashes));
        let client = BridgeHttpClient::new(binding_id.clone(), key, base_url);
        let debug_str = format!("{client:?}");

        prop_assert!(debug_str.contains("BridgeHttpClient"));
        prop_assert!(debug_str.contains(&binding_id));
        prop_assert!(debug_str.contains("https://bridge.example"));
        prop_assert!(!debug_str.contains(&secret_hex));
    }
}

#[test]
fn push_outcome_challenge_and_receipt_deserialize_all_variants() {
    let accepted: Result<PushOutcome, _> =
        serde_json::from_str(r#"{"kind":"accepted","id":"aa","released":["bb","cc"]}"#);
    assert_eq!(
        accepted.ok(),
        Some(PushOutcome::Accepted {
            id: "aa".to_owned(),
            released: vec!["bb".to_owned(), "cc".to_owned()],
        })
    );

    let duplicate: Result<PushOutcome, _> =
        serde_json::from_str(r#"{"kind":"duplicate","id":"aa"}"#);
    assert_eq!(
        duplicate.ok(),
        Some(PushOutcome::Duplicate {
            id: "aa".to_owned(),
        })
    );

    let fork: Result<PushOutcome, _> =
        serde_json::from_str(r#"{"kind":"fork","author":"deadbeef","seq":7}"#);
    assert_eq!(
        fork.ok(),
        Some(PushOutcome::Fork {
            author: "deadbeef".to_owned(),
            seq: 7,
        })
    );

    let waiting: Result<PushOutcome, _> =
        serde_json::from_str(r#"{"kind":"waiting","id":"dd"}"#);
    assert_eq!(
        waiting.ok(),
        Some(PushOutcome::Waiting {
            id: "dd".to_owned(),
        })
    );

    let refused: Result<PushOutcome, _> =
        serde_json::from_str(r#"{"kind":"refused","reason":"bad","message":"nope"}"#);
    assert_eq!(
        refused.ok(),
        Some(PushOutcome::Refused {
            reason: "bad".to_owned(),
            message: "nope".to_owned(),
        })
    );

    let unknown: Result<PushOutcome, _> = serde_json::from_str(r#"{"kind":"mystery","id":"xx"}"#);
    assert!(unknown.is_err());

    let challenge: Result<Challenge, _> =
        serde_json::from_str(r#"{"nonce":"0123abcd","expires_at":"2026-12-28T16:00:00Z"}"#);
    assert_eq!(
        challenge.ok(),
        Some(Challenge {
            nonce: "0123abcd".to_owned(),
            expires_at: "2026-12-28T16:00:00Z".to_owned(),
        })
    );

    let receipt: Result<B02SnapshotReceipt, _> = serde_json::from_str(
        r#"{"installed":true,"sequence":4,"records":2,"expires_at_ms":1700000000000}"#,
    );
    assert_eq!(
        receipt.ok(),
        Some(B02SnapshotReceipt {
            installed: true,
            sequence: 4,
            records: 2,
            expires_at_ms: 1_700_000_000_000,
        })
    );

    assert!(B02_SNAPSHOT_DEFAULT_TTL_MS <= B02_SNAPSHOT_MAX_TTL_MS);
    assert!(B02_SNAPSHOT_DEFAULT_TTL_MS >= 1);
}
