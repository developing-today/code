//! Contract tests for `WANTS_PROTOCOL.md` §2.2 (`Enforced Limits` — `http.fetch`,
//! `purity.fetch_allow`, `records.read`, session records, `device.info`, and `client.*` limits):
//! - All 7 `http.fetch` constants plus `fetch_policy::MAX_REDIRECT_HOPS` (`5`, distinct from
//!   `MAX_HTTP_FETCH_REDIRECTS = 3`) match §2.2 verbatim
//! - `records.read` (`RESULT_EVENT_ENVELOPE_BYTES`, `MAX_RECORDS_RESULT_PAGE_BYTES`), session
//!   records (`MAX_RECORDS_PAGE_BYTES`, `MAX_SELECTED_RECORDS`, `MAX_SELECTED_RECORD_ID_BYTES`),
//!   `DEVICE_MANIFEST_VERSION`, and `client.*` byte caps match §2.2 verbatim
//!
//! Refs #2341, #31813.

use id_caps::fetch_policy::MAX_REDIRECT_HOPS;
use id_caps::http_fetch_url::MAX_HTTP_FETCH_SOURCES;
use id_caps::world_caps::{
    DEVICE_MANIFEST_VERSION, HTTP_FETCH_RATE_WINDOW_MS, MAX_CLIENT_FILE_READ_BYTES,
    MAX_CLIENT_NOTIFY_RESPONSE_BYTES, MAX_EVENT_BYTES, MAX_HTTP_FETCH_BURST,
    MAX_HTTP_FETCH_REDIRECTS, MAX_HTTP_FETCH_RESPONSE_BYTES, MAX_HTTP_FETCH_TIMEOUT_MS,
    MAX_HTTP_FETCH_URL_BYTES, MAX_RECORDS_PAGE_BYTES, MAX_RECORDS_RESULT_PAGE_BYTES,
    MAX_SELECTED_RECORD_ID_BYTES, MAX_SELECTED_RECORDS, RESULT_EVENT_ENVELOPE_BYTES,
};

#[test]
fn http_fetch_records_device_and_client_limits_match_section_2_2() {
    assert_eq!(MAX_HTTP_FETCH_URL_BYTES, 2_048);
    assert_eq!(MAX_HTTP_FETCH_RESPONSE_BYTES, 32_768);
    assert_eq!(MAX_HTTP_FETCH_REDIRECTS, 3);
    assert_eq!(MAX_HTTP_FETCH_TIMEOUT_MS, 10_000);
    assert_eq!(MAX_HTTP_FETCH_BURST, 10);
    assert_eq!(HTTP_FETCH_RATE_WINDOW_MS, 60_000);
    assert_eq!(MAX_HTTP_FETCH_SOURCES, 64);
    assert_eq!(MAX_REDIRECT_HOPS, 5);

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
    assert_eq!(MAX_CLIENT_FILE_READ_BYTES, 32_768);
    assert_eq!(MAX_CLIENT_NOTIFY_RESPONSE_BYTES, 1_024);
}
