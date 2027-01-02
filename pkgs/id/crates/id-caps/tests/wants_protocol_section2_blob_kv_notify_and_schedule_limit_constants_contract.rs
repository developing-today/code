//! Contract tests for `WANTS_PROTOCOL.md` Section 2.2 (Provider-Specific Limits):
//! exact constant values and validator edge boundaries for `schedule.*`, `kv.*`,
//! `blob.*`, and `notify`.
//!
//! Refs #31813

use id_caps::world_caps::{
    MAX_BLOB_BYTES, MAX_BLOB_ENCODED_BYTES, MAX_BLOB_ID_BYTES, MAX_BLOB_TOTAL_BYTES, MAX_BLOBS,
    MAX_KV_ENTRIES, MAX_KV_KEY_BYTES, MAX_KV_TOTAL_BYTES, MAX_KV_VALUE_BYTES, MAX_NOTIFY_BURST,
    MAX_PENDING_SCHEDULES, MAX_SCHEDULE_FIRES_PER_WAKEUP, MAX_SCHEDULE_HORIZON_DAYS,
    MAX_SCHEDULE_HORIZON_MS, MAX_SCHEDULE_ID_BYTES, MAX_SCHEDULE_RECURRENCES,
    NOTIFY_RATE_WINDOW_MS, validate_blob_hash, validate_kv_key, validate_schedule_id,
    validate_schedule_recurrence,
};

#[test]
fn schedule_kv_blob_and_notify_constants_match_section2_table() {
    assert_eq!(MAX_PENDING_SCHEDULES, 64);
    assert_eq!(MAX_SCHEDULE_ID_BYTES, 64);
    assert_eq!(MAX_SCHEDULE_HORIZON_DAYS, 30);
    assert_eq!(MAX_SCHEDULE_HORIZON_MS, 2_592_000_000);
    assert_eq!(
        MAX_SCHEDULE_HORIZON_MS,
        MAX_SCHEDULE_HORIZON_DAYS * 86_400_000
    );
    assert_eq!(MAX_SCHEDULE_FIRES_PER_WAKEUP, 64);
    assert_eq!(MAX_SCHEDULE_RECURRENCES, 1_024);

    assert_eq!(MAX_KV_KEY_BYTES, 256);
    assert_eq!(MAX_KV_VALUE_BYTES, 8_192);
    assert_eq!(MAX_KV_ENTRIES, 1_024);
    assert_eq!(MAX_KV_TOTAL_BYTES, 65_536);

    assert_eq!(MAX_BLOB_ID_BYTES, 64);
    assert_eq!(MAX_BLOB_BYTES, 4_096);
    assert_eq!(MAX_BLOB_ENCODED_BYTES, 5_464);
    assert_eq!(MAX_BLOB_ENCODED_BYTES, 4 * ((MAX_BLOB_BYTES + 2) / 3));
    assert_eq!(MAX_BLOBS, 256);
    assert_eq!(MAX_BLOB_TOTAL_BYTES, 262_144);

    assert_eq!(MAX_NOTIFY_BURST, 5);
    assert_eq!(NOTIFY_RATE_WINDOW_MS, 60_000);
}

#[test]
fn validate_schedule_recurrence_enforces_pairing_and_exact_bounds() {
    assert!(validate_schedule_recurrence(None, None).is_ok());
    assert!(validate_schedule_recurrence(None, Some(2)).is_err());
    assert!(validate_schedule_recurrence(Some(1_000), None).is_err());

    assert!(validate_schedule_recurrence(Some(1), Some(2)).is_ok());
    assert!(
        validate_schedule_recurrence(
            Some(MAX_SCHEDULE_HORIZON_MS),
            Some(MAX_SCHEDULE_RECURRENCES)
        )
        .is_ok()
    );

    assert!(validate_schedule_recurrence(Some(0), Some(2)).is_err());
    assert!(validate_schedule_recurrence(Some(MAX_SCHEDULE_HORIZON_MS + 1), Some(2)).is_err());
    assert!(validate_schedule_recurrence(Some(1), Some(0)).is_err());
    assert!(validate_schedule_recurrence(Some(1), Some(1)).is_err());
    assert!(validate_schedule_recurrence(Some(1), Some(MAX_SCHEDULE_RECURRENCES + 1)).is_err());
}

#[test]
fn validate_schedule_id_enforces_length_and_printable_ascii_bounds() {
    assert!(validate_schedule_id("").is_err());
    assert!(validate_schedule_id(" ").is_ok());
    assert!(validate_schedule_id("~").is_ok());

    let exact = "s".repeat(MAX_SCHEDULE_ID_BYTES);
    assert!(validate_schedule_id(&exact).is_ok());

    let over = "s".repeat(MAX_SCHEDULE_ID_BYTES + 1);
    assert!(validate_schedule_id(&over).is_err());

    assert!(validate_schedule_id("bad\x1fid").is_err());
    assert!(validate_schedule_id("bad\x7fid").is_err());
    assert!(validate_schedule_id("bad\nid").is_err());
    assert!(validate_schedule_id("bad\tid").is_err());
    assert!(validate_schedule_id("café").is_err());
}

#[test]
fn validate_kv_key_enforces_length_and_printable_ascii_bounds() {
    assert!(validate_kv_key("").is_err());
    assert!(validate_kv_key(" ").is_ok());
    assert!(validate_kv_key("~").is_ok());

    let exact = "k".repeat(MAX_KV_KEY_BYTES);
    assert!(validate_kv_key(&exact).is_ok());

    let over = "k".repeat(MAX_KV_KEY_BYTES + 1);
    assert!(validate_kv_key(&over).is_err());

    assert!(validate_kv_key("bad\x1fkey").is_err());
    assert!(validate_kv_key("bad\x7fkey").is_err());
    assert!(validate_kv_key("bad\nkey").is_err());
    assert!(validate_kv_key("clé").is_err());
}

#[test]
fn validate_blob_hash_enforces_64_lowercase_hex_chars() {
    let valid_zeros = "0".repeat(MAX_BLOB_ID_BYTES);
    let valid_mixed = "0123456789abcdef".repeat(4);
    assert_eq!(valid_mixed.len(), MAX_BLOB_ID_BYTES);
    assert!(validate_blob_hash(&valid_zeros).is_ok());
    assert!(validate_blob_hash(&valid_mixed).is_ok());

    let short = "a".repeat(MAX_BLOB_ID_BYTES - 1);
    let long = "a".repeat(MAX_BLOB_ID_BYTES + 1);
    let uppercase = format!("A{}", "a".repeat(MAX_BLOB_ID_BYTES - 1));
    let non_hex = format!("g{}", "a".repeat(MAX_BLOB_ID_BYTES - 1));
    assert!(validate_blob_hash("").is_err());
    assert!(validate_blob_hash(&short).is_err());
    assert!(validate_blob_hash(&long).is_err());
    assert!(validate_blob_hash(&uppercase).is_err());
    assert!(validate_blob_hash(&non_hex).is_err());
}
