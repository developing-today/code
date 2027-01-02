//! Contract tests for `WANTS_PROTOCOL.md` Section 2.2 (`http.fetch` and
//! `notify` rate windows, `records.read` envelope reservation,
//! `DEVICE_MANIFEST_VERSION`, and client-side provider response byte caps).

use id_caps::world_caps::{
    DEVICE_MANIFEST_VERSION, HTTP_FETCH_RATE_WINDOW_MS, MAX_CLIENT_FILE_READ_BYTES,
    MAX_CLIENT_NOTIFY_RESPONSE_BYTES, MAX_EVENT_BYTES, MAX_RECORDS_RESULT_PAGE_BYTES,
    NOTIFY_RATE_WINDOW_MS, RESULT_EVENT_ENVELOPE_BYTES,
};

#[test]
fn rate_windows_and_records_envelope_reservation_match_section2_2() {
    assert_eq!(HTTP_FETCH_RATE_WINDOW_MS, 60_000);
    assert_eq!(NOTIFY_RATE_WINDOW_MS, 60_000);
    assert_eq!(RESULT_EVENT_ENVELOPE_BYTES, 1024);
    assert_eq!(
        MAX_RECORDS_RESULT_PAGE_BYTES,
        MAX_EVENT_BYTES - RESULT_EVENT_ENVELOPE_BYTES
    );
    assert_eq!(MAX_RECORDS_RESULT_PAGE_BYTES, 64_512);
}

#[test]
fn device_manifest_version_and_client_provider_caps_match_section2_2() {
    assert_eq!(DEVICE_MANIFEST_VERSION, 1);
    assert_eq!(MAX_CLIENT_FILE_READ_BYTES, 32_768);
    assert_eq!(MAX_CLIENT_NOTIFY_RESPONSE_BYTES, 1024);
}
