//! Contract tests for `WANTS_PROTOCOL.md` Section 2 (`UNKNOWN_CAP_USAGE_KEY`,
//! `CLIENT_PROVIDER_NAMESPACE`, and Section 2.2 provider-family limit constants
//! across `chat.history`, `schedule.*`, `kv.*`, `blob.*`, `http.fetch`,
//! `notify`, and `records.*`).

use id_caps::world_caps::{
    CLIENT_PROVIDER_NAMESPACE, MAX_BLOB_BYTES, MAX_BLOB_ENCODED_BYTES, MAX_BLOB_ID_BYTES,
    MAX_BLOB_TOTAL_BYTES, MAX_BLOBS, MAX_CHAT_HISTORY_LINES, MAX_EVENT_BYTES,
    MAX_HTTP_FETCH_BURST, MAX_HTTP_FETCH_REDIRECTS, MAX_HTTP_FETCH_RESPONSE_BYTES,
    MAX_HTTP_FETCH_TIMEOUT_MS, MAX_HTTP_FETCH_URL_BYTES, MAX_KV_ENTRIES, MAX_KV_KEY_BYTES,
    MAX_KV_TOTAL_BYTES, MAX_KV_VALUE_BYTES, MAX_NOTIFY_BURST, MAX_PENDING_SCHEDULES,
    MAX_RECORDS_PAGE_BYTES, MAX_RECORDS_RESULT_PAGE_BYTES, MAX_SCHEDULE_FIRES_PER_WAKEUP,
    MAX_SCHEDULE_HORIZON_DAYS, MAX_SCHEDULE_HORIZON_MS, MAX_SCHEDULE_ID_BYTES,
    MAX_SCHEDULE_RECURRENCES, MAX_SELECTED_RECORD_ID_BYTES, MAX_SELECTED_RECORDS,
    UNKNOWN_CAP_USAGE_KEY,
};

#[test]
fn protocol_namespace_and_unknown_usage_key_match_section2_1() {
    assert_eq!(UNKNOWN_CAP_USAGE_KEY, "<unknown>");
    assert_eq!(CLIENT_PROVIDER_NAMESPACE, "client.");
}

#[test]
fn chat_schedule_kv_and_blob_family_limits_match_section2_2() {
    assert_eq!(MAX_CHAT_HISTORY_LINES, 64);

    assert_eq!(MAX_PENDING_SCHEDULES, 64);
    assert_eq!(MAX_SCHEDULE_ID_BYTES, 64);
    assert_eq!(MAX_SCHEDULE_HORIZON_DAYS, 30);
    assert_eq!(MAX_SCHEDULE_HORIZON_MS, 30 * 24 * 60 * 60 * 1000);
    assert_eq!(MAX_SCHEDULE_FIRES_PER_WAKEUP, 64);
    assert_eq!(MAX_SCHEDULE_RECURRENCES, 1024);

    assert_eq!(MAX_KV_KEY_BYTES, 256);
    assert_eq!(MAX_KV_VALUE_BYTES, 8 * 1024);
    assert_eq!(MAX_KV_ENTRIES, 1024);
    assert_eq!(MAX_KV_TOTAL_BYTES, 64 * 1024);

    assert_eq!(MAX_BLOB_ID_BYTES, 64);
    assert_eq!(MAX_BLOB_BYTES, 4 * 1024);
    assert_eq!(MAX_BLOB_ENCODED_BYTES, 4 * ((MAX_BLOB_BYTES + 2) / 3));
    assert_eq!(MAX_BLOBS, 256);
    assert_eq!(MAX_BLOB_TOTAL_BYTES, 256 * 1024);
}

#[test]
fn http_fetch_notify_and_records_family_limits_match_section2_2() {
    assert_eq!(MAX_HTTP_FETCH_URL_BYTES, 2048);
    assert_eq!(MAX_HTTP_FETCH_RESPONSE_BYTES, 32 * 1024);
    assert_eq!(MAX_HTTP_FETCH_REDIRECTS, 3);
    assert_eq!(MAX_HTTP_FETCH_TIMEOUT_MS, 10_000);
    assert_eq!(MAX_HTTP_FETCH_BURST, 10);

    assert_eq!(MAX_NOTIFY_BURST, 5);

    assert_eq!(MAX_RECORDS_PAGE_BYTES, 768 * 1024);
    assert_eq!(MAX_SELECTED_RECORDS, 64);
    assert_eq!(MAX_SELECTED_RECORD_ID_BYTES, 256);
    assert!(MAX_RECORDS_RESULT_PAGE_BYTES < MAX_EVENT_BYTES);
    assert!(MAX_RECORDS_RESULT_PAGE_BYTES > 0);
}
