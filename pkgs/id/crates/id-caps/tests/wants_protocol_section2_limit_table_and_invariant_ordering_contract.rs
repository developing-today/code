//! Contract tests locking `WANTS_PROTOCOL.md` Section 2 (Enforced Limits,
//! lines 86–152) constant values and cross-limit algebraic invariants against
//! `id_caps::world_caps`.

use id_caps::world_caps::{
    CLIENT_PROVIDER_NAMESPACE, DEVICE_MANIFEST_VERSION, HTTP_FETCH_RATE_WINDOW_MS, MAX_ARGS_BYTES,
    MAX_BLOB_BYTES, MAX_BLOB_ENCODED_BYTES, MAX_BLOB_ID_BYTES, MAX_BLOB_TOTAL_BYTES, MAX_BLOBS,
    MAX_CHAT_HISTORY_LINES, MAX_CLIENT_FILE_READ_BYTES, MAX_CLIENT_NOTIFY_RESPONSE_BYTES,
    MAX_EVENT_BYTES, MAX_HTTP_FETCH_BURST, MAX_HTTP_FETCH_REDIRECTS, MAX_HTTP_FETCH_RESPONSE_BYTES,
    MAX_HTTP_FETCH_TIMEOUT_MS, MAX_HTTP_FETCH_URL_BYTES, MAX_KV_ENTRIES, MAX_KV_KEY_BYTES,
    MAX_KV_TOTAL_BYTES, MAX_KV_VALUE_BYTES, MAX_LOC_WATCHES, MAX_NAME_BYTES, MAX_NOTIFY_BURST,
    MAX_PENDING_FORMS, MAX_PENDING_SCHEDULES, MAX_RECORDS_PAGE_BYTES,
    MAX_RECORDS_RESULT_PAGE_BYTES, MAX_SCHEDULE_FIRES_PER_WAKEUP, MAX_SCHEDULE_HORIZON_DAYS,
    MAX_SCHEDULE_HORIZON_MS, MAX_SCHEDULE_ID_BYTES, MAX_SCHEDULE_RECURRENCES,
    MAX_SELECTED_RECORD_ID_BYTES, MAX_SELECTED_RECORDS, MAX_TICK_INTERVALS, MAX_WANTS_BYTES,
    MAX_WANTS_ENTRIES, MIN_LOC_WATCH_INTERVAL_MS, NOTIFY_RATE_WINDOW_MS,
    RESULT_EVENT_ENVELOPE_BYTES, UNKNOWN_CAP_USAGE_KEY, WANTS_VERSION,
};

#[test]
fn section2_1_document_subscription_event_and_protocol_constants() {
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
}

#[test]
fn section2_2_provider_specific_limits_table() {
    // chat.history
    assert_eq!(MAX_CHAT_HISTORY_LINES, 64);

    // schedule.*
    assert_eq!(MAX_PENDING_SCHEDULES, 64);
    assert_eq!(MAX_SCHEDULE_ID_BYTES, 64);
    assert_eq!(MAX_SCHEDULE_HORIZON_DAYS, 30);
    assert_eq!(MAX_SCHEDULE_HORIZON_MS, 2_592_000_000);
    assert_eq!(MAX_SCHEDULE_FIRES_PER_WAKEUP, 64);
    assert_eq!(MAX_SCHEDULE_RECURRENCES, 1_024);

    // kv.*
    assert_eq!(MAX_KV_KEY_BYTES, 256);
    assert_eq!(MAX_KV_VALUE_BYTES, 8_192);
    assert_eq!(MAX_KV_ENTRIES, 1_024);
    assert_eq!(MAX_KV_TOTAL_BYTES, 65_536);

    // blob.*
    assert_eq!(MAX_BLOB_ID_BYTES, 64);
    assert_eq!(MAX_BLOB_BYTES, 4_096);
    assert_eq!(MAX_BLOB_ENCODED_BYTES, 5_464);
    assert_eq!(MAX_BLOBS, 256);
    assert_eq!(MAX_BLOB_TOTAL_BYTES, 262_144);

    // http.fetch
    assert_eq!(MAX_HTTP_FETCH_URL_BYTES, 2_048);
    assert_eq!(MAX_HTTP_FETCH_RESPONSE_BYTES, 32_768);
    assert_eq!(MAX_HTTP_FETCH_REDIRECTS, 3);
    assert_eq!(MAX_HTTP_FETCH_TIMEOUT_MS, 10_000);
    assert_eq!(MAX_HTTP_FETCH_BURST, 10);
    assert_eq!(HTTP_FETCH_RATE_WINDOW_MS, 60_000);

    // notify
    assert_eq!(MAX_NOTIFY_BURST, 5);
    assert_eq!(NOTIFY_RATE_WINDOW_MS, 60_000);

    // records.read & session records
    assert_eq!(RESULT_EVENT_ENVELOPE_BYTES, 1_024);
    assert_eq!(MAX_RECORDS_RESULT_PAGE_BYTES, 64_512);
    assert_eq!(MAX_RECORDS_PAGE_BYTES, 786_432);
    assert_eq!(MAX_SELECTED_RECORDS, 64);
    assert_eq!(MAX_SELECTED_RECORD_ID_BYTES, 256);

    // device.info & client.*
    assert_eq!(DEVICE_MANIFEST_VERSION, 1);
    assert_eq!(MAX_CLIENT_FILE_READ_BYTES, 32_768);
    assert_eq!(MAX_CLIENT_NOTIFY_RESPONSE_BYTES, 1_024);
}

#[test]
fn section2_cross_limit_algebraic_and_ordering_invariants() {
    assert_eq!(
        MAX_SCHEDULE_HORIZON_MS,
        MAX_SCHEDULE_HORIZON_DAYS * 86_400_000
    );
    assert_eq!(MAX_BLOB_ENCODED_BYTES, 4 * MAX_BLOB_BYTES.div_ceil(3));
    assert_eq!(
        MAX_RECORDS_RESULT_PAGE_BYTES + RESULT_EVENT_ENVELOPE_BYTES,
        MAX_EVENT_BYTES
    );
    assert!(MAX_ARGS_BYTES < MAX_WANTS_BYTES);
    assert!(MAX_KV_KEY_BYTES < MAX_KV_VALUE_BYTES);
    assert!(MAX_KV_VALUE_BYTES < MAX_KV_TOTAL_BYTES);
    assert!(MAX_BLOB_BYTES < MAX_BLOB_ENCODED_BYTES);
    assert!(MAX_BLOB_ENCODED_BYTES < MAX_BLOB_TOTAL_BYTES);
    assert!(MAX_RECORDS_RESULT_PAGE_BYTES < MAX_RECORDS_PAGE_BYTES);
    assert!(MAX_CLIENT_NOTIFY_RESPONSE_BYTES < MAX_CLIENT_FILE_READ_BYTES);
    assert!(MAX_CLIENT_FILE_READ_BYTES <= MAX_EVENT_BYTES);
    assert!(MAX_HTTP_FETCH_RESPONSE_BYTES <= MAX_EVENT_BYTES);
    assert!(MAX_HTTP_FETCH_TIMEOUT_MS < HTTP_FETCH_RATE_WINDOW_MS);
}
