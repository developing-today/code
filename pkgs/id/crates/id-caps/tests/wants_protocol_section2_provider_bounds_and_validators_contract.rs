//! Contract tests for `WANTS_PROTOCOL.md` Section 2:
//! all Section 2.1 and 2.2 enforced limit constants across `world_caps`,
//! `fetch_policy`, `http_request`, and `ws_connect`, plus exact boundary
//! behavior of `validate_schedule_recurrence`, `validate_schedule_id`,
//! `validate_kv_key`, and `validate_blob_hash`.

use id_caps::fetch_policy::{CREDENTIAL_HEADERS, MAX_REDIRECT_HOPS};
use id_caps::http_request::{
    MAX_HOST_HEADER_BINDINGS, MAX_HTTP_REQUEST_BODY_BYTES, MAX_HTTP_REQUEST_HEADER_VALUE_BYTES,
    MAX_HTTP_REQUEST_HEADERS, MAX_HTTP_REQUEST_RESPONSE_BYTES,
    MAX_HTTP_RESPONSE_HEADER_VALUE_BYTES, MAX_HTTP_RESPONSE_HEADERS, MAX_SECRET_NAME_BYTES,
};
use id_caps::world_caps::{
    CLIENT_PROVIDER_NAMESPACE, DEVICE_MANIFEST_VERSION, HTTP_FETCH_RATE_WINDOW_MS, MAX_ARGS_BYTES,
    MAX_BLOB_BYTES, MAX_BLOB_ENCODED_BYTES, MAX_BLOB_ID_BYTES, MAX_BLOB_TOTAL_BYTES, MAX_BLOBS,
    MAX_CHAT_HISTORY_LINES, MAX_CLIENT_FILE_READ_BYTES, MAX_CLIENT_NOTIFY_RESPONSE_BYTES,
    MAX_EVENT_BYTES, MAX_HTTP_FETCH_BURST, MAX_HTTP_FETCH_REDIRECTS, MAX_HTTP_FETCH_RESPONSE_BYTES,
    MAX_HTTP_FETCH_SOURCES, MAX_HTTP_FETCH_TIMEOUT_MS, MAX_HTTP_FETCH_URL_BYTES, MAX_KV_ENTRIES,
    MAX_KV_KEY_BYTES, MAX_KV_TOTAL_BYTES, MAX_KV_VALUE_BYTES, MAX_LOC_WATCHES, MAX_NAME_BYTES,
    MAX_NOTIFY_BURST, MAX_PENDING_FORMS, MAX_PENDING_SCHEDULES, MAX_RECORDS_PAGE_BYTES,
    MAX_RECORDS_RESULT_PAGE_BYTES, MAX_SCHEDULE_FIRES_PER_WAKEUP, MAX_SCHEDULE_HORIZON_DAYS,
    MAX_SCHEDULE_HORIZON_MS, MAX_SCHEDULE_ID_BYTES, MAX_SCHEDULE_RECURRENCES,
    MAX_SELECTED_RECORD_ID_BYTES, MAX_SELECTED_RECORDS, MAX_TICK_INTERVALS, MAX_WANTS_BYTES,
    MAX_WANTS_ENTRIES, MIN_LOC_WATCH_INTERVAL_MS, NOTIFY_RATE_WINDOW_MS,
    RESULT_EVENT_ENVELOPE_BYTES, UNKNOWN_CAP_USAGE_KEY, WANTS_VERSION, validate_blob_hash,
    validate_kv_key, validate_schedule_id, validate_schedule_recurrence,
};
use id_caps::ws_connect::{
    DEFAULT_WS_CLIENT_MESSAGE_BYTES, DEFAULT_WS_IDLE_TIMEOUT_MS, MAX_NET_READ_CHUNK_BYTES,
    MAX_NET_SEND_BYTES, MAX_OUTBOUND_SOCKETS_PER_WORLD, MAX_WS_CLIENT_MESSAGE_BYTES,
    MAX_WS_CONNECT_PROTOCOLS, MAX_WS_IDLE_TIMEOUT_MS, MAX_WS_PROTOCOL_BYTES,
    MIN_WS_IDLE_TIMEOUT_MS,
};

#[test]
fn section_2_1_framing_and_protocol_constants_match_spec() {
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
fn section_2_2_provider_specific_limits_match_spec_across_all_modules() {
    // chat, schedule, kv, blob
    assert_eq!(MAX_CHAT_HISTORY_LINES, 64);
    assert_eq!(MAX_PENDING_SCHEDULES, 64);
    assert_eq!(MAX_SCHEDULE_ID_BYTES, 64);
    assert_eq!(MAX_SCHEDULE_HORIZON_DAYS, 30);
    assert_eq!(MAX_SCHEDULE_HORIZON_MS, 2_592_000_000);
    assert_eq!(MAX_SCHEDULE_FIRES_PER_WAKEUP, 64);
    assert_eq!(MAX_SCHEDULE_RECURRENCES, 1_024);

    assert_eq!(MAX_KV_KEY_BYTES, 256);
    assert_eq!(MAX_KV_VALUE_BYTES, 8_192);
    assert_eq!(MAX_KV_ENTRIES, 1_024);
    assert_eq!(MAX_KV_TOTAL_BYTES, 65_536);

    assert_eq!(MAX_BLOB_ID_BYTES, 64);
    assert_eq!(MAX_BLOB_BYTES, 4_096);
    assert_eq!(MAX_BLOB_ENCODED_BYTES, 5_464);
    assert_eq!(MAX_BLOBS, 256);
    assert_eq!(MAX_BLOB_TOTAL_BYTES, 262_144);

    // http.fetch, purity.fetch_allow, notify, records, device, client
    assert_eq!(MAX_HTTP_FETCH_URL_BYTES, 2_048);
    assert_eq!(MAX_HTTP_FETCH_RESPONSE_BYTES, 32_768);
    assert_eq!(MAX_HTTP_FETCH_REDIRECTS, 3);
    assert_eq!(MAX_HTTP_FETCH_TIMEOUT_MS, 10_000);
    assert_eq!(MAX_HTTP_FETCH_BURST, 10);
    assert_eq!(HTTP_FETCH_RATE_WINDOW_MS, 60_000);
    assert_eq!(MAX_HTTP_FETCH_SOURCES, 64);

    assert_eq!(MAX_REDIRECT_HOPS, 5);
    assert_eq!(
        CREDENTIAL_HEADERS,
        &[
            "authorization",
            "cookie",
            "proxy-authorization",
            "x-api-key",
            "x-auth-token",
        ]
    );

    assert_eq!(MAX_NOTIFY_BURST, 5);
    assert_eq!(NOTIFY_RATE_WINDOW_MS, 60_000);

    assert_eq!(RESULT_EVENT_ENVELOPE_BYTES, 1_024);
    assert_eq!(MAX_RECORDS_RESULT_PAGE_BYTES, 64_512);
    assert_eq!(MAX_RECORDS_PAGE_BYTES, 786_432);
    assert_eq!(MAX_SELECTED_RECORDS, 64);
    assert_eq!(MAX_SELECTED_RECORD_ID_BYTES, 256);

    assert_eq!(DEVICE_MANIFEST_VERSION, 1);
    assert_eq!(MAX_CLIENT_FILE_READ_BYTES, 32_768);
    assert_eq!(MAX_CLIENT_NOTIFY_RESPONSE_BYTES, 1_024);

    // http.request
    assert_eq!(MAX_HTTP_REQUEST_HEADERS, 16);
    assert_eq!(MAX_HTTP_REQUEST_HEADER_VALUE_BYTES, 1_024);
    assert_eq!(MAX_HTTP_REQUEST_BODY_BYTES, 4_096);
    assert_eq!(MAX_HTTP_REQUEST_RESPONSE_BYTES, 32_768);
    assert_eq!(MAX_HTTP_RESPONSE_HEADERS, 32);
    assert_eq!(MAX_HTTP_RESPONSE_HEADER_VALUE_BYTES, 2_048);
    assert_eq!(MAX_HOST_HEADER_BINDINGS, 64);
    assert_eq!(MAX_SECRET_NAME_BYTES, 64);

    // ws.connect / net.*
    assert_eq!(MAX_WS_CONNECT_PROTOCOLS, 8);
    assert_eq!(MAX_WS_PROTOCOL_BYTES, 64);
    assert_eq!(MAX_WS_CLIENT_MESSAGE_BYTES, 1_048_576);
    assert_eq!(DEFAULT_WS_CLIENT_MESSAGE_BYTES, 65_536);
    assert_eq!(MIN_WS_IDLE_TIMEOUT_MS, 1_000);
    assert_eq!(MAX_WS_IDLE_TIMEOUT_MS, 300_000);
    assert_eq!(DEFAULT_WS_IDLE_TIMEOUT_MS, 60_000);
    assert_eq!(MAX_OUTBOUND_SOCKETS_PER_WORLD, 8);
    assert_eq!(MAX_NET_SEND_BYTES, 65_536);
    assert_eq!(MAX_NET_READ_CHUNK_BYTES, 16_384);
}

#[test]
fn schedule_recurrence_validator_enforces_exact_bounds() {
    assert!(validate_schedule_recurrence(None, None).is_ok());
    assert!(validate_schedule_recurrence(None, Some(2)).is_err());
    assert!(validate_schedule_recurrence(Some(1_000), None).is_err());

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
    assert!(validate_schedule_recurrence(Some(1_000), Some(1)).is_err());
    assert!(validate_schedule_recurrence(Some(1_000), Some(MAX_SCHEDULE_RECURRENCES + 1)).is_err());
}

#[test]
fn schedule_id_kv_key_and_blob_hash_validators_enforce_ascii_and_hex_bounds() {
    // validate_schedule_id: 1..=64 printable ASCII (0x20..=0x7e)
    assert!(validate_schedule_id("").is_err());
    assert!(validate_schedule_id(" ").is_ok());
    assert!(validate_schedule_id("~").is_ok());
    assert!(validate_schedule_id(&"s".repeat(MAX_SCHEDULE_ID_BYTES)).is_ok());
    assert!(validate_schedule_id(&"s".repeat(MAX_SCHEDULE_ID_BYTES + 1)).is_err());
    assert!(validate_schedule_id("bad\nid").is_err());
    assert!(validate_schedule_id("bad\x7fid").is_err());

    // validate_kv_key: 1..=256 printable ASCII (0x20..=0x7e)
    assert!(validate_kv_key("").is_err());
    assert!(validate_kv_key(&"k".repeat(MAX_KV_KEY_BYTES)).is_ok());
    assert!(validate_kv_key(&"k".repeat(MAX_KV_KEY_BYTES + 1)).is_err());
    assert!(validate_kv_key("tab\tkey").is_err());

    // validate_blob_hash: exactly 64 lowercase hex chars
    let valid_hash = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
    assert_eq!(valid_hash.len(), MAX_BLOB_ID_BYTES);
    assert!(validate_blob_hash(valid_hash).is_ok());
    assert!(validate_blob_hash(&valid_hash[..MAX_BLOB_ID_BYTES - 1]).is_err());
    assert!(validate_blob_hash(&format!("{valid_hash}0")).is_err());
    assert!(validate_blob_hash(&valid_hash.to_ascii_uppercase()).is_err());
    assert!(validate_blob_hash(&"g".repeat(MAX_BLOB_ID_BYTES)).is_err());
}
