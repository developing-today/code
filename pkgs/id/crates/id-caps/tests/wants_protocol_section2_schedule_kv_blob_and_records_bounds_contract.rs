//! Contract tests locking Section 2.2 (`Provider-Specific Limits`, lines 111-146)
//! of `pkgs/id/crates/id-caps/WANTS_PROTOCOL.md` against `id_caps::world_caps`:
//! - `schedule.*`, `kv.*`, `blob.*`, `chat.history`, `http.fetch`, `notify`,
//!   `records.read`, session records, and `device.info` numeric constants
//! - Exact documented algebraic relationships (`MAX_SCHEDULE_HORIZON_MS`,
//!   `MAX_BLOB_ENCODED_BYTES`, `MAX_RECORDS_RESULT_PAGE_BYTES`) and cross-limit
//!   ordering invariants.

use id_caps::world_caps::{
    DEVICE_MANIFEST_VERSION, HTTP_FETCH_RATE_WINDOW_MS, MAX_ARGS_BYTES, MAX_BLOB_BYTES,
    MAX_BLOB_ENCODED_BYTES, MAX_BLOB_ID_BYTES, MAX_BLOB_TOTAL_BYTES, MAX_BLOBS,
    MAX_CHAT_HISTORY_LINES, MAX_EVENT_BYTES, MAX_HTTP_FETCH_BURST, MAX_HTTP_FETCH_REDIRECTS,
    MAX_HTTP_FETCH_RESPONSE_BYTES, MAX_HTTP_FETCH_TIMEOUT_MS, MAX_HTTP_FETCH_URL_BYTES,
    MAX_KV_ENTRIES, MAX_KV_KEY_BYTES, MAX_KV_TOTAL_BYTES, MAX_KV_VALUE_BYTES, MAX_NOTIFY_BURST,
    MAX_PENDING_FORMS, MAX_PENDING_SCHEDULES, MAX_RECORDS_PAGE_BYTES,
    MAX_RECORDS_RESULT_PAGE_BYTES, MAX_SCHEDULE_FIRES_PER_WAKEUP, MAX_SCHEDULE_HORIZON_DAYS,
    MAX_SCHEDULE_HORIZON_MS, MAX_SCHEDULE_ID_BYTES, MAX_SCHEDULE_RECURRENCES,
    MAX_SELECTED_RECORD_ID_BYTES, MAX_SELECTED_RECORDS, MAX_WANTS_BYTES, NOTIFY_RATE_WINDOW_MS,
    RESULT_EVENT_ENVELOPE_BYTES,
};

#[test]
fn section2_schedule_and_chat_limits_and_horizon_formula_match_spec() {
    assert_eq!(MAX_CHAT_HISTORY_LINES, 64);
    assert_eq!(MAX_PENDING_FORMS, 64);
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
}

#[test]
fn section2_kv_and_blob_limits_and_base64_formula_match_spec() {
    assert_eq!(MAX_KV_KEY_BYTES, 256);
    assert_eq!(MAX_KV_VALUE_BYTES, 8_192);
    assert_eq!(MAX_KV_VALUE_BYTES, MAX_ARGS_BYTES);
    assert_eq!(MAX_KV_ENTRIES, 1_024);
    assert_eq!(MAX_KV_TOTAL_BYTES, 65_536);
    assert_eq!(MAX_KV_TOTAL_BYTES, MAX_WANTS_BYTES);

    assert_eq!(MAX_BLOB_ID_BYTES, 64);
    assert_eq!(MAX_BLOB_BYTES, 4_096);
    assert_eq!(MAX_BLOB_ENCODED_BYTES, 5_464);
    assert_eq!(MAX_BLOB_ENCODED_BYTES, 4 * ((MAX_BLOB_BYTES + 2) / 3));
    assert_eq!(MAX_BLOBS, 256);
    assert_eq!(MAX_BLOB_TOTAL_BYTES, 262_144);

    const {
        assert!(MAX_KV_KEY_BYTES < MAX_KV_VALUE_BYTES);
        assert!(MAX_KV_VALUE_BYTES < MAX_KV_TOTAL_BYTES);
        assert!(MAX_BLOB_BYTES < MAX_BLOB_ENCODED_BYTES);
        assert!(MAX_BLOB_ENCODED_BYTES < MAX_BLOB_TOTAL_BYTES);
    }
}

#[test]
fn section2_http_fetch_notify_records_and_device_limits_match_spec() {
    assert_eq!(MAX_HTTP_FETCH_URL_BYTES, 2_048);
    assert_eq!(MAX_HTTP_FETCH_RESPONSE_BYTES, 32_768);
    assert_eq!(MAX_HTTP_FETCH_REDIRECTS, 3);
    assert_eq!(MAX_HTTP_FETCH_TIMEOUT_MS, 10_000);
    assert_eq!(MAX_HTTP_FETCH_BURST, 10);
    assert_eq!(HTTP_FETCH_RATE_WINDOW_MS, 60_000);

    assert_eq!(MAX_NOTIFY_BURST, 5);
    assert_eq!(NOTIFY_RATE_WINDOW_MS, 60_000);
    assert_eq!(HTTP_FETCH_RATE_WINDOW_MS, NOTIFY_RATE_WINDOW_MS);

    assert_eq!(RESULT_EVENT_ENVELOPE_BYTES, 1_024);
    assert_eq!(MAX_RECORDS_RESULT_PAGE_BYTES, 64_512);
    assert_eq!(
        MAX_RECORDS_RESULT_PAGE_BYTES,
        MAX_EVENT_BYTES - RESULT_EVENT_ENVELOPE_BYTES
    );
    assert_eq!(MAX_RECORDS_PAGE_BYTES, 786_432);
    assert_eq!(MAX_SELECTED_RECORDS, 64);
    assert_eq!(MAX_SELECTED_RECORD_ID_BYTES, 256);
    assert_eq!(DEVICE_MANIFEST_VERSION, 1);

    const {
        assert!(MAX_NOTIFY_BURST < MAX_HTTP_FETCH_BURST);
        assert!(MAX_RECORDS_RESULT_PAGE_BYTES < MAX_EVENT_BYTES);
        assert!(MAX_EVENT_BYTES < MAX_RECORDS_PAGE_BYTES);
    }
}
