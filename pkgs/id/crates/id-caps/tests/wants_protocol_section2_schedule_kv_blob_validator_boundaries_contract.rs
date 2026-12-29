//! Contract tests for `WANTS_PROTOCOL.md` §2.2 ("Provider-Specific Limits"):
//! - `validate_schedule_recurrence` pairing, interval horizon, and finite count boundaries
//! - `validate_schedule_id` length and printable-ASCII (`0x20..=0x7e`) boundaries
//! - `validate_kv_key` length and printable-ASCII (`0x20..=0x7e`) boundaries
//! - `validate_blob_hash` exact 64-byte lowercase-hex boundaries
//!
//! Refs #2341, #31813.

use id_caps::world_caps::{
    MAX_BLOB_ID_BYTES, MAX_KV_ENTRIES, MAX_KV_KEY_BYTES, MAX_KV_TOTAL_BYTES, MAX_KV_VALUE_BYTES,
    MAX_SCHEDULE_HORIZON_DAYS, MAX_SCHEDULE_HORIZON_MS, MAX_SCHEDULE_ID_BYTES,
    MAX_SCHEDULE_RECURRENCES, validate_blob_hash, validate_kv_key, validate_schedule_id,
    validate_schedule_recurrence,
};

type TestResult = Result<(), Box<dyn std::error::Error>>;

#[test]
fn schedule_recurrence_validator_enforces_pairing_horizon_and_count_bounds() -> TestResult {
    assert_eq!(MAX_SCHEDULE_HORIZON_DAYS, 30);
    assert_eq!(MAX_SCHEDULE_HORIZON_MS, 2_592_000_000);
    assert_eq!(MAX_SCHEDULE_RECURRENCES, 1_024);

    // One-shot and boundary recurring pairs succeed.
    validate_schedule_recurrence(None, None)?;
    validate_schedule_recurrence(Some(1), Some(2))?;
    validate_schedule_recurrence(
        Some(MAX_SCHEDULE_HORIZON_MS),
        Some(MAX_SCHEDULE_RECURRENCES),
    )?;

    let Err(err) = validate_schedule_recurrence(None, Some(2)) else {
        return Err("expected count without interval_ms to fail".into());
    };
    assert!(
        err.to_string()
            .contains("schedule count requires interval_ms"),
        "unexpected diagnostic: {err}"
    );

    let Err(err) = validate_schedule_recurrence(Some(1_000), None) else {
        return Err("expected interval_ms without count to fail".into());
    };
    assert!(
        err.to_string()
            .contains("a recurring schedule requires a finite count"),
        "unexpected diagnostic: {err}"
    );

    for bad_interval in [0, MAX_SCHEDULE_HORIZON_MS + 1] {
        let Err(err) = validate_schedule_recurrence(Some(bad_interval), Some(2)) else {
            return Err(format!("expected interval_ms={bad_interval} to fail").into());
        };
        assert!(
            err.to_string().contains(&format!(
                "schedule interval_ms must be 1 to {MAX_SCHEDULE_HORIZON_MS}"
            )),
            "unexpected diagnostic for interval_ms={bad_interval}: {err}"
        );
    }

    for bad_count in [0, 1, MAX_SCHEDULE_RECURRENCES + 1] {
        let Err(err) = validate_schedule_recurrence(Some(1_000), Some(bad_count)) else {
            return Err(format!("expected count={bad_count} to fail").into());
        };
        assert!(
            err.to_string().contains(&format!(
                "schedule count must be 2 to {MAX_SCHEDULE_RECURRENCES}"
            )),
            "unexpected diagnostic for count={bad_count}: {err}"
        );
    }
    Ok(())
}

#[test]
fn schedule_id_validator_enforces_exact_length_and_printable_ascii_edges() -> TestResult {
    assert_eq!(MAX_SCHEDULE_ID_BYTES, 64);

    validate_schedule_id(" ")?;
    validate_schedule_id("~")?;
    validate_schedule_id(&"a".repeat(MAX_SCHEDULE_ID_BYTES))?;

    for bad_len in [String::new(), "a".repeat(MAX_SCHEDULE_ID_BYTES + 1)] {
        let Err(err) = validate_schedule_id(&bad_len) else {
            return Err(format!("expected schedule id len {} to fail", bad_len.len()).into());
        };
        assert!(
            err.to_string().contains(&format!(
                "schedule id must be 1 to {MAX_SCHEDULE_ID_BYTES} bytes"
            )),
            "unexpected length diagnostic: {err}"
        );
    }

    for non_printable in ["\x1f", "\x7f", "ok\n", "café"] {
        let Err(err) = validate_schedule_id(non_printable) else {
            return Err(format!("expected schedule id {non_printable:?} to fail").into());
        };
        assert!(
            err.to_string()
                .contains("schedule id must be printable ASCII"),
            "unexpected printable-ASCII diagnostic: {err}"
        );
    }
    Ok(())
}

#[test]
fn kv_key_validator_and_kv_constants_match_section_2_2_bounds() -> TestResult {
    assert_eq!(MAX_KV_KEY_BYTES, 256);
    assert_eq!(MAX_KV_VALUE_BYTES, 8_192);
    assert_eq!(MAX_KV_ENTRIES, 1_024);
    assert_eq!(MAX_KV_TOTAL_BYTES, 65_536);

    validate_kv_key(" ")?;
    validate_kv_key("~")?;
    validate_kv_key(&"k".repeat(MAX_KV_KEY_BYTES))?;

    for bad_len in [String::new(), "k".repeat(MAX_KV_KEY_BYTES + 1)] {
        let Err(err) = validate_kv_key(&bad_len) else {
            return Err(format!("expected kv key len {} to fail", bad_len.len()).into());
        };
        assert!(
            err.to_string()
                .contains(&format!("kv key must be 1 to {MAX_KV_KEY_BYTES} bytes")),
            "unexpected length diagnostic: {err}"
        );
    }

    for non_printable in ["\x1f", "\x7f", "bad\tkey", "clé"] {
        let Err(err) = validate_kv_key(non_printable) else {
            return Err(format!("expected kv key {non_printable:?} to fail").into());
        };
        assert!(
            err.to_string().contains("kv key must be printable ASCII"),
            "unexpected printable-ASCII diagnostic: {err}"
        );
    }
    Ok(())
}

#[test]
fn blob_hash_validator_enforces_exact_64_lowercase_hex_chars() -> TestResult {
    assert_eq!(MAX_BLOB_ID_BYTES, 64);

    let canonical = "0123456789abcdef".repeat(4);
    assert_eq!(canonical.len(), MAX_BLOB_ID_BYTES);
    validate_blob_hash(&canonical)?;

    for bad_len in [
        "0".repeat(MAX_BLOB_ID_BYTES - 1),
        "0".repeat(MAX_BLOB_ID_BYTES + 1),
    ] {
        let Err(err) = validate_blob_hash(&bad_len) else {
            return Err(format!("expected blob hash len {} to fail", bad_len.len()).into());
        };
        assert!(
            err.to_string().contains(&format!(
                "blob hash must be {MAX_BLOB_ID_BYTES} hex characters"
            )),
            "unexpected length diagnostic: {err}"
        );
    }

    let uppercase = format!("A{}", "0".repeat(MAX_BLOB_ID_BYTES - 1));
    let non_hex = format!("g{}", "0".repeat(MAX_BLOB_ID_BYTES - 1));
    for bad_hex in [uppercase, non_hex] {
        let Err(err) = validate_blob_hash(&bad_hex) else {
            return Err(format!("expected blob hash {bad_hex:?} to fail").into());
        };
        assert!(
            err.to_string().contains("blob hash must be lowercase hex"),
            "unexpected hex diagnostic: {err}"
        );
    }
    Ok(())
}
