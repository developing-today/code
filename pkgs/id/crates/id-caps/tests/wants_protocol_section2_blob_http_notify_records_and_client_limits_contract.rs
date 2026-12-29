//! Contract tests for `WANTS_PROTOCOL.md` §2 ("Enforced Limits" — §2.1 & §2.2):
//! - `blob.*` decoded/base64-encoded/count/total byte limits and derived base64 invariant
//! - `http.fetch` and `notify` size, redirect, timeout, burst, and rate-window limits
//! - `records.read` envelope/page budget invariant and session-record selection limits
//! - `device.info`, `client.*`, `chat.history`, `schedule.*` wakeup/pending, and framing constants
//!
//! Refs #2341, #31813.

use id_caps::world_caps::{
    CLIENT_PROVIDER_NAMESPACE, DEVICE_MANIFEST_VERSION, HTTP_FETCH_RATE_WINDOW_MS, MAX_BLOB_BYTES,
    MAX_BLOB_ENCODED_BYTES, MAX_BLOB_ID_BYTES, MAX_BLOB_TOTAL_BYTES, MAX_BLOBS,
    MAX_CHAT_HISTORY_LINES, MAX_CLIENT_FILE_READ_BYTES, MAX_CLIENT_NOTIFY_RESPONSE_BYTES,
    MAX_EVENT_BYTES, MAX_HTTP_FETCH_BURST, MAX_HTTP_FETCH_REDIRECTS, MAX_HTTP_FETCH_RESPONSE_BYTES,
    MAX_HTTP_FETCH_TIMEOUT_MS, MAX_HTTP_FETCH_URL_BYTES, MAX_NOTIFY_BURST, MAX_PENDING_FORMS,
    MAX_PENDING_SCHEDULES, MAX_RECORDS_PAGE_BYTES, MAX_RECORDS_RESULT_PAGE_BYTES,
    MAX_SCHEDULE_FIRES_PER_WAKEUP, MAX_SELECTED_RECORD_ID_BYTES, MAX_SELECTED_RECORDS,
    MAX_WANTS_ENTRIES, NOTIFY_RATE_WINDOW_MS, RESULT_EVENT_ENVELOPE_BYTES, UNKNOWN_CAP_USAGE_KEY,
    WANTS_VERSION,
};

#[test]
fn blob_limits_and_derived_base64_bound_match_section_2_2() {
    assert_eq!(MAX_BLOB_ID_BYTES, 64);
    assert_eq!(MAX_BLOB_BYTES, 4_096);
    assert_eq!(MAX_BLOB_ENCODED_BYTES, 5_464);
    assert_eq!(MAX_BLOB_ENCODED_BYTES, 4 * ((MAX_BLOB_BYTES + 2) / 3));
    assert_eq!(MAX_BLOBS, 256);
    assert_eq!(MAX_BLOB_TOTAL_BYTES, 262_144);
    assert!(MAX_BLOB_ENCODED_BYTES < MAX_EVENT_BYTES);
}

#[test]
fn http_fetch_and_notify_limits_match_section_2_2() {
    assert_eq!(MAX_HTTP_FETCH_URL_BYTES, 2_048);
    assert_eq!(MAX_HTTP_FETCH_RESPONSE_BYTES, 32_768);
    assert_eq!(MAX_HTTP_FETCH_REDIRECTS, 3);
    assert_eq!(MAX_HTTP_FETCH_TIMEOUT_MS, 10_000);
    assert_eq!(MAX_HTTP_FETCH_BURST, 10);
    assert_eq!(HTTP_FETCH_RATE_WINDOW_MS, 60_000);
    assert!(MAX_HTTP_FETCH_RESPONSE_BYTES < MAX_EVENT_BYTES);

    assert_eq!(MAX_NOTIFY_BURST, 5);
    assert_eq!(NOTIFY_RATE_WINDOW_MS, 60_000);
}

#[test]
fn records_read_and_session_records_limits_match_section_2_2() {
    assert_eq!(MAX_EVENT_BYTES, 65_536);
    assert_eq!(RESULT_EVENT_ENVELOPE_BYTES, 1_024);
    assert_eq!(MAX_RECORDS_RESULT_PAGE_BYTES, 64_512);
    assert_eq!(
        MAX_RECORDS_RESULT_PAGE_BYTES,
        MAX_EVENT_BYTES - RESULT_EVENT_ENVELOPE_BYTES
    );

    assert_eq!(MAX_RECORDS_PAGE_BYTES, 786_432);
    assert_eq!(MAX_SELECTED_RECORDS, 64);
    assert_eq!(MAX_SELECTED_RECORD_ID_BYTES, 256);
    assert!(MAX_RECORDS_PAGE_BYTES > MAX_EVENT_BYTES);
}

#[test]
fn framing_chat_schedule_device_and_client_limits_match_section_2() {
    assert_eq!(WANTS_VERSION, 1);
    assert_eq!(MAX_WANTS_ENTRIES, 64);
    assert_eq!(MAX_PENDING_FORMS, 64);
    assert_eq!(UNKNOWN_CAP_USAGE_KEY, "<unknown>");
    assert_eq!(CLIENT_PROVIDER_NAMESPACE, "client.");

    assert_eq!(MAX_CHAT_HISTORY_LINES, 64);
    assert_eq!(MAX_PENDING_SCHEDULES, 64);
    assert_eq!(MAX_SCHEDULE_FIRES_PER_WAKEUP, 64);

    assert_eq!(DEVICE_MANIFEST_VERSION, 1);
    assert_eq!(MAX_CLIENT_FILE_READ_BYTES, 32_768);
    assert_eq!(MAX_CLIENT_NOTIFY_RESPONSE_BYTES, 1_024);
    assert!(MAX_CLIENT_FILE_READ_BYTES < MAX_EVENT_BYTES);
    assert!(MAX_CLIENT_NOTIFY_RESPONSE_BYTES < MAX_EVENT_BYTES);
}
