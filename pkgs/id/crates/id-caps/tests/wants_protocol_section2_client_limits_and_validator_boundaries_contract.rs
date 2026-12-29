//! Contract tests for `WANTS_PROTOCOL.md` Section 2 (`## 2. Enforced Limits`):
//! `client.*` and Section 2.2 provider/records/device constants (re-exported on
//! `id_caps::world_caps`) plus exact boundary enforcement on
//! `validate_schedule_recurrence`, `validate_schedule_id`, `validate_kv_key`,
//! and `validate_blob_hash`.

use id_caps::world_caps::{
    CLIENT_FILE_READ_NAME, CLIENT_NOTIFY_NAME, CLIENT_PROVIDER_NAMESPACE, DEVICE_MANIFEST_VERSION,
    HTTP_FETCH_RATE_WINDOW_MS, MAX_BLOB_BYTES, MAX_BLOB_ENCODED_BYTES, MAX_BLOB_ID_BYTES,
    MAX_CHAT_HISTORY_LINES, MAX_CLIENT_FILE_READ_BYTES, MAX_CLIENT_NOTIFY_RESPONSE_BYTES,
    MAX_EVENT_BYTES, MAX_HTTP_FETCH_BURST, MAX_HTTP_FETCH_REDIRECTS, MAX_HTTP_FETCH_RESPONSE_BYTES,
    MAX_HTTP_FETCH_TIMEOUT_MS, MAX_HTTP_FETCH_URL_BYTES, MAX_KV_KEY_BYTES, MAX_NOTIFY_BURST,
    MAX_RECORDS_PAGE_BYTES, MAX_RECORDS_RESULT_PAGE_BYTES, MAX_SCHEDULE_HORIZON_MS,
    MAX_SCHEDULE_ID_BYTES, MAX_SCHEDULE_RECURRENCES, MAX_SELECTED_RECORD_ID_BYTES,
    MAX_SELECTED_RECORDS, NOTIFY_RATE_WINDOW_MS, RESULT_EVENT_ENVELOPE_BYTES, validate_blob_hash,
    validate_kv_key, validate_schedule_id, validate_schedule_recurrence,
};

#[test]
fn section2_client_and_provider_constants_match_spec_values() {
    assert_eq!(CLIENT_PROVIDER_NAMESPACE, "client.");
    assert_eq!(CLIENT_FILE_READ_NAME, "client.file.read");
    assert_eq!(MAX_CLIENT_FILE_READ_BYTES, 32_768);
    assert_eq!(CLIENT_NOTIFY_NAME, "client.notify");
    assert_eq!(MAX_CLIENT_NOTIFY_RESPONSE_BYTES, 1_024);

    assert_eq!(MAX_CHAT_HISTORY_LINES, 64);
    assert_eq!(DEVICE_MANIFEST_VERSION, 1);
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
    assert_eq!(MAX_BLOB_ENCODED_BYTES, 4 * MAX_BLOB_BYTES.div_ceil(3));
    assert_eq!(MAX_BLOB_ENCODED_BYTES, 5_464);
}

#[test]
fn validate_schedule_recurrence_enforces_exact_pairing_and_bounds() {
    assert!(validate_schedule_recurrence(None, None).is_ok());
    assert!(validate_schedule_recurrence(None, Some(2)).is_err());
    assert!(validate_schedule_recurrence(Some(1), None).is_err());

    assert!(validate_schedule_recurrence(Some(0), Some(2)).is_err());
    assert!(validate_schedule_recurrence(Some(1), Some(1)).is_err());
    assert!(validate_schedule_recurrence(Some(1), Some(2)).is_ok());
    assert!(
        validate_schedule_recurrence(
            Some(MAX_SCHEDULE_HORIZON_MS),
            Some(MAX_SCHEDULE_RECURRENCES)
        )
        .is_ok()
    );
    assert!(validate_schedule_recurrence(Some(MAX_SCHEDULE_HORIZON_MS + 1), Some(2)).is_err());
    assert!(validate_schedule_recurrence(Some(1), Some(MAX_SCHEDULE_RECURRENCES + 1)).is_err());
}

#[test]
fn validate_schedule_id_and_kv_key_enforce_printable_ascii_and_length() {
    assert!(validate_schedule_id("").is_err());
    assert!(validate_schedule_id(" ~").is_ok());
    assert!(validate_schedule_id(&"a".repeat(MAX_SCHEDULE_ID_BYTES)).is_ok());
    assert!(validate_schedule_id(&"a".repeat(MAX_SCHEDULE_ID_BYTES + 1)).is_err());
    assert!(validate_schedule_id("bad\x1fid").is_err());
    assert!(validate_schedule_id("bad\x7fid").is_err());
    assert!(validate_schedule_id("bad\nid").is_err());

    assert!(validate_kv_key("").is_err());
    assert!(validate_kv_key(" ~").is_ok());
    assert!(validate_kv_key(&"k".repeat(MAX_KV_KEY_BYTES)).is_ok());
    assert!(validate_kv_key(&"k".repeat(MAX_KV_KEY_BYTES + 1)).is_err());
    assert!(validate_kv_key("bad\tkey").is_err());
    assert!(validate_kv_key("bad\x7fkey").is_err());
}

#[test]
fn validate_blob_hash_requires_exact_64_lowercase_hex_chars() {
    assert_eq!(MAX_BLOB_ID_BYTES, 64);
    let valid_lower = "0123456789abcdef".repeat(4);
    assert_eq!(valid_lower.len(), MAX_BLOB_ID_BYTES);
    assert!(validate_blob_hash(&valid_lower).is_ok());

    assert!(validate_blob_hash(&"a".repeat(MAX_BLOB_ID_BYTES - 1)).is_err());
    assert!(validate_blob_hash(&"a".repeat(MAX_BLOB_ID_BYTES + 1)).is_err());
    assert!(validate_blob_hash(&"A".repeat(MAX_BLOB_ID_BYTES)).is_err());
    assert!(validate_blob_hash(&format!("{}g", "a".repeat(MAX_BLOB_ID_BYTES - 1))).is_err());
}
