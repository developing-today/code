//! Contract tests for `WANTS_PROTOCOL.md` Section 2 (`## 2. Enforced Limits`):
//! - `schedule.*` constants and exact boundary behavior of `validate_schedule_id`
//!   and `validate_schedule_recurrence`.
//! - `kv.*` and `blob.*` constants and exact boundary behavior of `validate_kv_key`
//!   and `validate_blob_hash`.
//! - `chat.history`, `records.read`, session records, and `UNKNOWN_CAP_USAGE_KEY`
//!   framing constants.

use id_caps::world_caps::{
    MAX_BLOB_BYTES, MAX_BLOB_ENCODED_BYTES, MAX_BLOB_ID_BYTES, MAX_BLOB_TOTAL_BYTES, MAX_BLOBS,
    MAX_CHAT_HISTORY_LINES, MAX_EVENT_BYTES, MAX_KV_ENTRIES, MAX_KV_KEY_BYTES, MAX_KV_TOTAL_BYTES,
    MAX_KV_VALUE_BYTES, MAX_PENDING_FORMS, MAX_PENDING_SCHEDULES, MAX_RECORDS_PAGE_BYTES,
    MAX_RECORDS_RESULT_PAGE_BYTES, MAX_SCHEDULE_FIRES_PER_WAKEUP, MAX_SCHEDULE_HORIZON_DAYS,
    MAX_SCHEDULE_HORIZON_MS, MAX_SCHEDULE_ID_BYTES, MAX_SCHEDULE_RECURRENCES,
    MAX_SELECTED_RECORD_ID_BYTES, MAX_SELECTED_RECORDS, RESULT_EVENT_ENVELOPE_BYTES,
    UNKNOWN_CAP_USAGE_KEY, validate_blob_hash, validate_kv_key, validate_schedule_id,
    validate_schedule_recurrence,
};

#[test]
fn section_2_2_schedule_validators_and_horizon_recurrence_bounds() {
    assert_eq!(MAX_PENDING_SCHEDULES, 64);
    assert_eq!(MAX_SCHEDULE_ID_BYTES, 64);
    assert_eq!(MAX_SCHEDULE_HORIZON_DAYS, 30);
    assert_eq!(MAX_SCHEDULE_HORIZON_MS, 2_592_000_000);
    assert_eq!(MAX_SCHEDULE_FIRES_PER_WAKEUP, 64);
    assert_eq!(MAX_SCHEDULE_RECURRENCES, 1024);

    // Printable ASCII 0x20..=0x7e, length 1..=64.
    assert!(validate_schedule_id(" ").is_ok());
    assert!(validate_schedule_id("~").is_ok());
    assert!(validate_schedule_id(&"s".repeat(MAX_SCHEDULE_ID_BYTES)).is_ok());
    assert!(validate_schedule_id("").is_err());
    assert!(validate_schedule_id(&"s".repeat(MAX_SCHEDULE_ID_BYTES + 1)).is_err());
    assert!(validate_schedule_id("bad\x1fid").is_err());
    assert!(validate_schedule_id("bad\x7fid").is_err());

    // Recurrence pairing and exact interval/count bounds.
    assert!(validate_schedule_recurrence(None, None).is_ok());
    assert!(validate_schedule_recurrence(None, Some(2)).is_err());
    assert!(validate_schedule_recurrence(Some(1000), None).is_err());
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
    assert!(validate_schedule_recurrence(Some(1000), Some(1)).is_err());
    assert!(validate_schedule_recurrence(Some(1000), Some(MAX_SCHEDULE_RECURRENCES + 1)).is_err());
}

#[test]
fn section_2_2_kv_and_blob_validators_and_byte_limits() {
    assert_eq!(MAX_KV_KEY_BYTES, 256);
    assert_eq!(MAX_KV_VALUE_BYTES, 8192);
    assert_eq!(MAX_KV_ENTRIES, 1024);
    assert_eq!(MAX_KV_TOTAL_BYTES, 65_536);

    assert!(validate_kv_key(" ").is_ok());
    assert!(validate_kv_key("~").is_ok());
    assert!(validate_kv_key(&"k".repeat(MAX_KV_KEY_BYTES)).is_ok());
    assert!(validate_kv_key("").is_err());
    assert!(validate_kv_key(&"k".repeat(MAX_KV_KEY_BYTES + 1)).is_err());
    assert!(validate_kv_key("bad\x1fkey").is_err());
    assert!(validate_kv_key("bad\x7fkey").is_err());

    assert_eq!(MAX_BLOB_ID_BYTES, 64);
    assert_eq!(MAX_BLOB_BYTES, 4096);
    assert_eq!(MAX_BLOB_ENCODED_BYTES, 5464);
    assert_eq!(MAX_BLOBS, 256);
    assert_eq!(MAX_BLOB_TOTAL_BYTES, 262_144);

    let valid_hex = "0123456789abcdef".repeat(4);
    assert_eq!(valid_hex.len(), MAX_BLOB_ID_BYTES);
    assert!(validate_blob_hash(&valid_hex).is_ok());
    assert!(validate_blob_hash(&valid_hex[..MAX_BLOB_ID_BYTES - 1]).is_err());
    assert!(validate_blob_hash(&format!("{valid_hex}0")).is_err());
    assert!(validate_blob_hash(&valid_hex.to_uppercase()).is_err());
    assert!(validate_blob_hash(&format!("{}g", &valid_hex[..MAX_BLOB_ID_BYTES - 1])).is_err());
}

#[test]
fn section_2_2_records_and_session_framing_constants_are_pinned() {
    assert_eq!(MAX_CHAT_HISTORY_LINES, 64);
    assert_eq!(MAX_PENDING_FORMS, 64);
    assert_eq!(UNKNOWN_CAP_USAGE_KEY, "<unknown>");
    assert_eq!(RESULT_EVENT_ENVELOPE_BYTES, 1024);
    assert_eq!(
        MAX_RECORDS_RESULT_PAGE_BYTES,
        MAX_EVENT_BYTES - RESULT_EVENT_ENVELOPE_BYTES
    );
    assert_eq!(MAX_RECORDS_RESULT_PAGE_BYTES, 64_512);
    assert_eq!(MAX_RECORDS_PAGE_BYTES, 786_432);
    assert_eq!(MAX_SELECTED_RECORDS, 64);
    assert_eq!(MAX_SELECTED_RECORD_ID_BYTES, 256);
}
