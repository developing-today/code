//! Contract tests for `WANTS_PROTOCOL.md` Section 2 (Enforced Limits):
//! §2.1 framing/subscription limits and protocol constants, plus §2.2
//! `records.read`, session records, `device.info`, `notify`, `http.fetch`,
//! `blob.*`, `schedule.*`, `kv.*`, and `client.*` bounds and identities.

use id_caps::world_caps::{
    CLIENT_FILE_READ_NAME, CLIENT_NOTIFY_NAME, CLIENT_PROVIDER_NAMESPACE, DEVICE_MANIFEST_VERSION,
    HTTP_FETCH_RATE_WINDOW_MS, MAX_ARGS_BYTES, MAX_BLOB_BYTES, MAX_BLOB_ENCODED_BYTES,
    MAX_BLOB_ID_BYTES, MAX_BLOB_TOTAL_BYTES, MAX_BLOBS, MAX_CHAT_HISTORY_LINES,
    MAX_CLIENT_FILE_READ_BYTES, MAX_CLIENT_NOTIFY_RESPONSE_BYTES, MAX_EVENT_BYTES,
    MAX_HTTP_FETCH_BURST, MAX_HTTP_FETCH_REDIRECTS, MAX_HTTP_FETCH_RESPONSE_BYTES,
    MAX_HTTP_FETCH_TIMEOUT_MS, MAX_HTTP_FETCH_URL_BYTES, MAX_KV_ENTRIES, MAX_KV_KEY_BYTES,
    MAX_KV_TOTAL_BYTES, MAX_KV_VALUE_BYTES, MAX_LOC_WATCHES, MAX_NAME_BYTES, MAX_NOTIFY_BURST,
    MAX_PENDING_FORMS, MAX_PENDING_SCHEDULES, MAX_RECORDS_PAGE_BYTES,
    MAX_RECORDS_RESULT_PAGE_BYTES, MAX_SCHEDULE_FIRES_PER_WAKEUP, MAX_SCHEDULE_HORIZON_DAYS,
    MAX_SCHEDULE_HORIZON_MS, MAX_SCHEDULE_ID_BYTES, MAX_SCHEDULE_RECURRENCES, MAX_SELECTED_RECORDS,
    MAX_SELECTED_RECORD_ID_BYTES, MAX_TICK_INTERVALS, MAX_WANTS_BYTES, MAX_WANTS_ENTRIES,
    MIN_LOC_WATCH_INTERVAL_MS, NOTIFY_RATE_WINDOW_MS, PROVIDER_REGISTRY, ProviderBound,
    RESULT_EVENT_ENVELOPE_BYTES, UNKNOWN_CAP_USAGE_KEY, WANTS_VERSION,
};

#[test]
fn section2_1_framing_subscription_and_protocol_constants_match_spec() {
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
fn section2_2_records_device_notify_http_and_client_limits_and_identities() {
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

    assert_eq!(DEVICE_MANIFEST_VERSION, 1);
    assert_eq!(MAX_NOTIFY_BURST, 5);
    assert_eq!(NOTIFY_RATE_WINDOW_MS, 60_000);

    assert_eq!(MAX_HTTP_FETCH_URL_BYTES, 2_048);
    assert_eq!(MAX_HTTP_FETCH_RESPONSE_BYTES, 32_768);
    assert_eq!(MAX_HTTP_FETCH_REDIRECTS, 3);
    assert_eq!(MAX_HTTP_FETCH_TIMEOUT_MS, 10_000);
    assert_eq!(MAX_HTTP_FETCH_BURST, 10);
    assert_eq!(HTTP_FETCH_RATE_WINDOW_MS, 60_000);

    assert_eq!(MAX_CLIENT_FILE_READ_BYTES, 32_768);
    assert_eq!(MAX_CLIENT_NOTIFY_RESPONSE_BYTES, 1_024);

    assert_eq!(MAX_CHAT_HISTORY_LINES, 64);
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
}

#[test]
fn section2_2_registry_manifests_reflect_enforced_response_and_item_bounds() {
    let checks: [(&str, ProviderBound); 6] = [
        (
            "records.read",
            ProviderBound::ResponseBytes(MAX_RECORDS_RESULT_PAGE_BYTES),
        ),
        (
            "http.fetch",
            ProviderBound::ResponseBytes(MAX_HTTP_FETCH_RESPONSE_BYTES),
        ),
        (
            "chat.history",
            ProviderBound::Items(MAX_CHAT_HISTORY_LINES),
        ),
        (
            "schedule.at",
            ProviderBound::HorizonMillis(MAX_SCHEDULE_HORIZON_MS),
        ),
        (
            CLIENT_FILE_READ_NAME,
            ProviderBound::ResponseBytes(MAX_CLIENT_FILE_READ_BYTES),
        ),
        (
            CLIENT_NOTIFY_NAME,
            ProviderBound::ResponseBytes(MAX_CLIENT_NOTIFY_RESPONSE_BYTES),
        ),
    ];

    for (provider_name, expected_bound) in checks {
        let manifest = PROVIDER_REGISTRY.get(provider_name);
        assert!(manifest.is_some());
        if let Some(entry) = manifest {
            assert!(entry.bounds.contains(&expected_bound));
        }
    }
}
