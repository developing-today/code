//! Section 2 (`Enforced Limits`) validator and derived-formula contract tests
//! binding `pkgs/id/crates/id-caps/WANTS_PROTOCOL.md` to `id_caps::world_caps`.
//!
//! Covers Section 2.1 and 2.2 behaviors not exercised by
//! `wants_protocol_section2_limits_contract.rs`,
//! `wants_protocol_section2_provider_limits_contract.rs`, or
//! `wants_protocol_section2_network_portal_limits_contract.rs`:
//! - derived arithmetic relationships explicitly documented in Section 2.2
//!   (`MAX_SCHEDULE_HORIZON_MS`, `MAX_BLOB_ENCODED_BYTES`,
//!   `MAX_RECORDS_RESULT_PAGE_BYTES`),
//! - Section 2.1 protocol constants (`UNKNOWN_CAP_USAGE_KEY`,
//!   `CLIENT_PROVIDER_NAMESPACE`) and bounded unknown-capability aggregation in
//!   `CapLedger::usage()`,
//! - `validate_schedule_id` printable ASCII (`0x20..=0x7e`) and length bounds,
//! - `validate_schedule_recurrence` one-shot vs paired recurrence bounds,
//! - `validate_kv_key` printable ASCII (`0x20..=0x7e`) and `MAX_KV_KEY_BYTES`
//!   bounds,
//! - `validate_blob_hash` exact `MAX_BLOB_ID_BYTES` lowercase-hex validation.

use std::collections::BTreeSet;

use id_caps::world_caps::{
    CLIENT_PROVIDER_NAMESPACE, CapError, CapLedger, CapUsage, Decision, MAX_BLOB_BYTES,
    MAX_BLOB_ENCODED_BYTES, MAX_BLOB_ID_BYTES, MAX_EVENT_BYTES, MAX_KV_KEY_BYTES,
    MAX_RECORDS_RESULT_PAGE_BYTES, MAX_SCHEDULE_HORIZON_DAYS, MAX_SCHEDULE_HORIZON_MS,
    MAX_SCHEDULE_ID_BYTES, MAX_SCHEDULE_RECURRENCES, RESULT_EVENT_ENVELOPE_BYTES,
    UNKNOWN_CAP_USAGE_KEY, validate_blob_hash, validate_kv_key, validate_schedule_id,
    validate_schedule_recurrence,
};

#[test]
fn section2_derived_limit_formulas_and_protocol_constants_hold() {
    assert_eq!(UNKNOWN_CAP_USAGE_KEY, "<unknown>");
    assert_eq!(CLIENT_PROVIDER_NAMESPACE, "client.");

    // Section 2.2 documented formulas.
    assert_eq!(
        MAX_SCHEDULE_HORIZON_MS,
        MAX_SCHEDULE_HORIZON_DAYS * 86_400_000
    );
    assert_eq!(MAX_BLOB_ENCODED_BYTES, 4 * MAX_BLOB_BYTES.div_ceil(3));
    assert_eq!(
        MAX_RECORDS_RESULT_PAGE_BYTES,
        MAX_EVENT_BYTES - RESULT_EVENT_ENVELOPE_BYTES
    );
}

#[test]
fn validate_schedule_id_enforces_length_and_printable_ascii_bounds() {
    let min_printable = String::from(" ~!09AZaz");
    assert!(validate_schedule_id(&min_printable).is_ok());

    let exact_max = "s".repeat(MAX_SCHEDULE_ID_BYTES);
    assert!(validate_schedule_id(&exact_max).is_ok());

    let over_max = "s".repeat(MAX_SCHEDULE_ID_BYTES + 1);
    for invalid in [
        "",
        over_max.as_str(),
        "bad\x1fid",
        "bad\x7fid",
        "bad\nid",
        "bad\tid",
        "non-ascii-é",
    ] {
        assert!(
            validate_schedule_id(invalid).is_err(),
            "schedule id {invalid:?} must be rejected"
        );
    }
}

#[test]
fn validate_schedule_recurrence_enforces_pairing_horizon_and_count_bounds() {
    // One-shot schedule (neither interval_ms nor count).
    assert!(validate_schedule_recurrence(None, None).is_ok());

    // Mismatched pairs are rejected.
    assert!(validate_schedule_recurrence(None, Some(2)).is_err());
    assert!(validate_schedule_recurrence(Some(1_000), None).is_err());

    // Exact valid boundaries: interval in 1..=MAX_SCHEDULE_HORIZON_MS, count in 2..=MAX_SCHEDULE_RECURRENCES.
    assert!(validate_schedule_recurrence(Some(1), Some(2)).is_ok());
    assert!(
        validate_schedule_recurrence(
            Some(MAX_SCHEDULE_HORIZON_MS),
            Some(MAX_SCHEDULE_RECURRENCES)
        )
        .is_ok()
    );

    // Out-of-range interval or count values are rejected.
    for (interval, count) in [
        (0, 2),
        (MAX_SCHEDULE_HORIZON_MS + 1, 2),
        (1_000, 0),
        (1_000, 1),
        (1_000, MAX_SCHEDULE_RECURRENCES + 1),
    ] {
        assert!(
            validate_schedule_recurrence(Some(interval), Some(count)).is_err(),
            "recurrence ({interval}, {count}) must be rejected"
        );
    }
}

#[test]
fn validate_kv_key_enforces_length_and_printable_ascii_bounds() {
    assert!(validate_kv_key(" ").is_ok());
    assert!(validate_kv_key("~").is_ok());

    let exact_max = "k".repeat(MAX_KV_KEY_BYTES);
    assert!(validate_kv_key(&exact_max).is_ok());

    let over_max = "k".repeat(MAX_KV_KEY_BYTES + 1);
    for invalid in [
        "",
        over_max.as_str(),
        "ctrl\x1fkey",
        "del\x7fkey",
        "line\nbreak",
        "utf8-🦀",
    ] {
        assert!(
            validate_kv_key(invalid).is_err(),
            "kv key {invalid:?} must be rejected"
        );
    }
}

#[test]
fn validate_blob_hash_enforces_exact_lowercase_hex_length() {
    let valid_zeros = "0".repeat(MAX_BLOB_ID_BYTES);
    let valid_mixed = "0123456789abcdef".repeat(MAX_BLOB_ID_BYTES / 16);
    assert_eq!(valid_mixed.len(), MAX_BLOB_ID_BYTES);
    assert!(validate_blob_hash(&valid_zeros).is_ok());
    assert!(validate_blob_hash(&valid_mixed).is_ok());

    let too_short = "a".repeat(MAX_BLOB_ID_BYTES - 1);
    let too_long = "a".repeat(MAX_BLOB_ID_BYTES + 1);
    let uppercase = "A".repeat(MAX_BLOB_ID_BYTES);
    let non_hex = format!("{}g", "f".repeat(MAX_BLOB_ID_BYTES - 1));
    let with_space = format!("{} ", "0".repeat(MAX_BLOB_ID_BYTES - 1));

    for invalid in [
        "",
        too_short.as_str(),
        too_long.as_str(),
        uppercase.as_str(),
        non_hex.as_str(),
        with_space.as_str(),
    ] {
        assert!(
            validate_blob_hash(invalid).is_err(),
            "blob hash {invalid:?} must be rejected"
        );
    }
}

#[test]
fn unknown_cap_usage_key_bounds_cap_ledger_usage_map() -> Result<(), String> {
    let mut ledger = CapLedger::new(BTreeSet::new(), true);
    let distinct_unknowns = [
        "unknown.alpha",
        "unknown.beta",
        "unknown.gamma",
        "unknown.delta",
        "unknown.epsilon",
    ];
    for name in distinct_unknowns {
        assert_eq!(ledger.decide(name), Decision::Deny(CapError::unknown()));
    }

    assert_eq!(ledger.usage().len(), 1);
    let bucket = ledger
        .usage()
        .get(UNKNOWN_CAP_USAGE_KEY)
        .ok_or_else(|| String::from("expected UNKNOWN_CAP_USAGE_KEY bucket"))?;
    let expected_denied =
        u64::try_from(distinct_unknowns.len()).map_err(|err| format!("len overflow: {err}"))?;
    assert_eq!(
        *bucket,
        CapUsage {
            allowed: 0,
            denied: expected_denied,
        }
    );
    Ok(())
}
