//! Contract tests pinning `WANTS_PROTOCOL.md` Section 2 (`Enforced Limits`):
//! - `validate_schedule_recurrence` 4-quadrant contract and exact horizon/recurrence bounds
//! - `validate_schedule_id` and `validate_kv_key` printable ASCII (`0x20..=0x7e`) and length boundaries
//! - `validate_blob_hash` exact `MAX_BLOB_ID_BYTES` lowercase-hex enforcement
//! - Derived Section 2.1 and 2.2 arithmetic and framing constants on `id_caps::world_caps`

use id_caps::world_caps::{
    CLIENT_PROVIDER_NAMESPACE, DEVICE_MANIFEST_VERSION, HTTP_FETCH_RATE_WINDOW_MS, MAX_ARGS_BYTES,
    MAX_BLOB_BYTES, MAX_BLOB_ENCODED_BYTES, MAX_BLOB_ID_BYTES, MAX_BLOB_TOTAL_BYTES, MAX_BLOBS,
    MAX_CHAT_HISTORY_LINES, MAX_CLIENT_FILE_READ_BYTES, MAX_CLIENT_NOTIFY_RESPONSE_BYTES,
    MAX_EVENT_BYTES, MAX_HTTP_FETCH_BURST, MAX_HTTP_FETCH_REDIRECTS,
    MAX_HTTP_FETCH_RESPONSE_BYTES, MAX_HTTP_FETCH_TIMEOUT_MS, MAX_HTTP_FETCH_URL_BYTES,
    MAX_KV_ENTRIES, MAX_KV_KEY_BYTES, MAX_KV_TOTAL_BYTES, MAX_KV_VALUE_BYTES, MAX_LOC_WATCHES,
    MAX_NAME_BYTES, MAX_NOTIFY_BURST, MAX_PENDING_FORMS, MAX_PENDING_SCHEDULES,
    MAX_RECORDS_PAGE_BYTES, MAX_RECORDS_RESULT_PAGE_BYTES, MAX_SCHEDULE_FIRES_PER_WAKEUP,
    MAX_SCHEDULE_HORIZON_DAYS, MAX_SCHEDULE_HORIZON_MS, MAX_SCHEDULE_ID_BYTES,
    MAX_SCHEDULE_RECURRENCES, MAX_SELECTED_RECORD_ID_BYTES, MAX_SELECTED_RECORDS,
    MAX_TICK_INTERVALS, MAX_WANTS_BYTES, MAX_WANTS_ENTRIES, MIN_LOC_WATCH_INTERVAL_MS,
    NOTIFY_RATE_WINDOW_MS, RESULT_EVENT_ENVELOPE_BYTES, UNKNOWN_CAP_USAGE_KEY, WANTS_VERSION,
    validate_blob_hash, validate_kv_key, validate_schedule_id, validate_schedule_recurrence,
};

#[test]
fn schedule_recurrence_enforces_four_quadrants_and_exact_bounds() {
    assert!(validate_schedule_recurrence(None, None).is_ok());
    assert!(validate_schedule_recurrence(None, Some(2)).is_err());
    assert!(validate_schedule_recurrence(Some(1), None).is_err());

    assert!(validate_schedule_recurrence(Some(0), Some(2)).is_err());
    assert!(validate_schedule_recurrence(Some(1), Some(2)).is_ok());
    assert!(validate_schedule_recurrence(Some(MAX_SCHEDULE_HORIZON_MS), Some(2)).is_ok());
    assert!(validate_schedule_recurrence(Some(MAX_SCHEDULE_HORIZON_MS + 1), Some(2)).is_err());

    assert!(validate_schedule_recurrence(Some(1_000), Some(1)).is_err());
    assert!(validate_schedule_recurrence(Some(1_000), Some(MAX_SCHEDULE_RECURRENCES)).is_ok());
    assert!(validate_schedule_recurrence(Some(1_000), Some(MAX_SCHEDULE_RECURRENCES + 1)).is_err());
}

#[test]
fn schedule_id_and_kv_key_enforce_printable_ascii_and_exact_byte_limits() {
    assert!(validate_schedule_id("").is_err());
    assert!(validate_kv_key("").is_err());

    let max_sched = " ~".repeat(MAX_SCHEDULE_ID_BYTES / 2);
    assert_eq!(max_sched.len(), MAX_SCHEDULE_ID_BYTES);
    assert!(validate_schedule_id(&max_sched).is_ok());
    assert!(validate_schedule_id(&format!("{max_sched}a")).is_err());

    let max_kv = " ~".repeat(MAX_KV_KEY_BYTES / 2);
    assert_eq!(max_kv.len(), MAX_KV_KEY_BYTES);
    assert!(validate_kv_key(&max_kv).is_ok());
    assert!(validate_kv_key(&format!("{max_kv}a")).is_err());

    for bad in ["\x1f", "\x7f", "line\nbreak", "tab\there", "caf\u{00e9}"] {
        assert!(validate_schedule_id(bad).is_err());
        assert!(validate_kv_key(bad).is_err());
    }
}

#[test]
fn blob_hash_enforces_exact_lowercase_hex_length() {
    let valid_hex = "0123456789abcdef".repeat(4);
    assert_eq!(valid_hex.len(), MAX_BLOB_ID_BYTES);
    assert!(validate_blob_hash(&valid_hex).is_ok());

    assert!(validate_blob_hash(&valid_hex[..MAX_BLOB_ID_BYTES - 1]).is_err());
    assert!(validate_blob_hash(&format!("{valid_hex}0")).is_err());
    assert!(validate_blob_hash(&valid_hex.to_ascii_uppercase()).is_err());

    let non_hex = format!("{}g", &valid_hex[..MAX_BLOB_ID_BYTES - 1]);
    assert!(validate_blob_hash(&non_hex).is_err());
}

#[test]
fn section2_constants_and_derived_invariants_match_wants_protocol() {
    assert_eq!(WANTS_VERSION, 1);
    assert_eq!(MAX_WANTS_BYTES, 65_536);
    assert_eq!(MAX_WANTS_ENTRIES, 64);
    assert_eq!(MAX_NAME_BYTES, 64);
    assert_eq!(MAX_ARGS_BYTES, 8_192);
    assert_eq!(MAX_EVENT_BYTES, 65_536);
    assert_eq!(MAX_PENDING_FORMS, 64);
    assert_eq!(MAX_TICK_INTERVALS, 4);
    assert_eq!(MAX_LOC_WATCHES, 4);
    assert_eq!(MIN_LOC_WATCH_INTERVAL_MS, 5_000);
    assert_eq!(UNKNOWN_CAP_USAGE_KEY, "<unknown>");
    assert_eq!(CLIENT_PROVIDER_NAMESPACE, "client.");

    assert_eq!(MAX_CHAT_HISTORY_LINES, 64);
    assert_eq!(MAX_PENDING_SCHEDULES, 64);
    assert_eq!(MAX_SCHEDULE_ID_BYTES, 64);
    assert_eq!(MAX_SCHEDULE_HORIZON_DAYS, 30);
    assert_eq!(
        MAX_SCHEDULE_HORIZON_MS,
        MAX_SCHEDULE_HORIZON_DAYS * 86_400_000
    );
    assert_eq!(MAX_SCHEDULE_HORIZON_MS, 2_592_000_000);
    assert_eq!(MAX_SCHEDULE_FIRES_PER_WAKEUP, 64);
    assert_eq!(MAX_SCHEDULE_RECURRENCES, 1_024);

    assert_eq!(MAX_KV_KEY_BYTES, 256);
    assert_eq!(MAX_KV_VALUE_BYTES, 8_192);
    assert_eq!(MAX_KV_ENTRIES, 1_024);
    assert_eq!(MAX_KV_TOTAL_BYTES, 65_536);

    assert_eq!(MAX_BLOB_ID_BYTES, 64);
    assert_eq!(MAX_BLOB_BYTES, 4_096);
    assert_eq!(MAX_BLOB_ENCODED_BYTES, 4 * MAX_BLOB_BYTES.div_ceil(3));
    assert_eq!(MAX_BLOB_ENCODED_BYTES, 5_464);
    assert_eq!(MAX_BLOBS, 256);
    assert_eq!(MAX_BLOB_TOTAL_BYTES, 262_144);

    assert_eq!(MAX_HTTP_FETCH_URL_BYTES, 2_048);
    assert_eq!(MAX_HTTP_FETCH_RESPONSE_BYTES, 32_768);
    assert_eq!(MAX_HTTP_FETCH_REDIRECTS, 3);
    assert_eq!(MAX_HTTP_FETCH_TIMEOUT_MS, 10_000);
    assert_eq!(MAX_HTTP_FETCH_BURST, 10);
    assert_eq!(HTTP_FETCH_RATE_WINDOW_MS, 60_000);
    assert_eq!(MAX_NOTIFY_BURST, 5);
    assert_eq!(NOTIFY_RATE_WINDOW_MS, 60_000);

    assert_eq!(RESULT_EVENT_ENVELOPE_BYTES, 1_024);
    assert_eq!(
        MAX_RECORDS_RESULT_PAGE_BYTES,
        MAX_EVENT_BYTES - RESULT_EVENT_ENVELOPE_BYTES
    );
    assert_eq!(MAX_RECORDS_RESULT_PAGE_BYTES, 64_512);
    assert_eq!(MAX_RECORDS_PAGE_BYTES, 786_432);
    assert_eq!(MAX_SELECTED_RECORDS, 64);
    assert_eq!(MAX_SELECTED_RECORD_ID_BYTES, 256);
    assert_eq!(DEVICE_MANIFEST_VERSION, 1);
    assert_eq!(MAX_CLIENT_FILE_READ_BYTES, 32_768);
    assert_eq!(MAX_CLIENT_NOTIFY_RESPONSE_BYTES, 1_024);
}
