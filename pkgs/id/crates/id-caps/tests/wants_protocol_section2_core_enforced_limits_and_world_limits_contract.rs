//! Contract tests pinning `WANTS_PROTOCOL.md` Section 2 (lines 86-168):
//! all Section 2.1 document/subscription/event framing limits, Section 2.2
//! provider-specific limits and algebraic invariants across `world_caps`
//! (including re-exported `world_caps::client` limits), `http_fetch_url`,
//! `fetch_policy`, `http_request`, and `ws_connect`, plus `world_limits`
//! baseline bounds.

use id_caps::fetch_policy::{CREDENTIAL_HEADERS, MAX_REDIRECT_HOPS};
use id_caps::http_fetch_url::MAX_HTTP_FETCH_SOURCES;
use id_caps::http_request::{
    MAX_HOST_HEADER_BINDINGS, MAX_HTTP_REQUEST_BODY_BYTES, MAX_HTTP_REQUEST_HEADER_VALUE_BYTES,
    MAX_HTTP_REQUEST_HEADERS, MAX_HTTP_REQUEST_RESPONSE_BYTES, MAX_HTTP_RESPONSE_HEADER_VALUE_BYTES,
    MAX_HTTP_RESPONSE_HEADERS, MAX_SECRET_NAME_BYTES,
};
use id_caps::world_caps::{
    CLIENT_PROVIDER_NAMESPACE, DEVICE_MANIFEST_VERSION, HTTP_FETCH_RATE_WINDOW_MS,
    MAX_ARGS_BYTES, MAX_BLOB_BYTES, MAX_BLOB_ENCODED_BYTES, MAX_BLOB_ID_BYTES,
    MAX_BLOB_TOTAL_BYTES, MAX_BLOBS, MAX_CHAT_HISTORY_LINES, MAX_CLIENT_FILE_READ_BYTES,
    MAX_CLIENT_NOTIFY_RESPONSE_BYTES, MAX_EVENT_BYTES, MAX_HTTP_FETCH_BURST,
    MAX_HTTP_FETCH_REDIRECTS, MAX_HTTP_FETCH_RESPONSE_BYTES, MAX_HTTP_FETCH_TIMEOUT_MS,
    MAX_HTTP_FETCH_URL_BYTES, MAX_KV_ENTRIES, MAX_KV_KEY_BYTES, MAX_KV_TOTAL_BYTES,
    MAX_KV_VALUE_BYTES, MAX_LOC_WATCHES, MAX_NAME_BYTES, MAX_NOTIFY_BURST, MAX_PENDING_FORMS,
    MAX_PENDING_SCHEDULES, MAX_RECORDS_PAGE_BYTES, MAX_RECORDS_RESULT_PAGE_BYTES,
    MAX_SCHEDULE_FIRES_PER_WAKEUP, MAX_SCHEDULE_HORIZON_DAYS, MAX_SCHEDULE_HORIZON_MS,
    MAX_SCHEDULE_ID_BYTES, MAX_SCHEDULE_RECURRENCES, MAX_SELECTED_RECORD_ID_BYTES,
    MAX_SELECTED_RECORDS, MAX_TICK_INTERVALS, MAX_WANTS_BYTES, MAX_WANTS_ENTRIES,
    MIN_LOC_WATCH_INTERVAL_MS, NOTIFY_RATE_WINDOW_MS, RESULT_EVENT_ENVELOPE_BYTES,
    UNKNOWN_CAP_USAGE_KEY, WANTS_VERSION,
};
use id_caps::world_limits::{
    DEFAULT_WORLD_TOTAL_MEMORY_BYTES, JOURNAL_ENTRY_OVERHEAD_BYTES, MAX_WORLD_MODULE_BYTES,
    WORLD_MEMORY_BASE_BYTES,
};
use id_caps::ws_connect::{
    DEFAULT_WS_CLIENT_MESSAGE_BYTES, DEFAULT_WS_IDLE_TIMEOUT_MS, MAX_NET_READ_CHUNK_BYTES,
    MAX_NET_SEND_BYTES, MAX_OUTBOUND_SOCKETS_PER_WORLD, MAX_WS_CLIENT_MESSAGE_BYTES,
    MAX_WS_CONNECT_PROTOCOLS, MAX_WS_IDLE_TIMEOUT_MS, MAX_WS_PROTOCOL_BYTES,
    MIN_WS_IDLE_TIMEOUT_MS,
};

#[test]
fn section2_1_document_subscription_and_event_framing_limits() {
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
fn section2_2_core_world_caps_provider_limits_and_algebraic_invariants() {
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

    assert_eq!(MAX_NOTIFY_BURST, 5);
    assert_eq!(NOTIFY_RATE_WINDOW_MS, 60_000);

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

#[test]
fn section2_2_http_fetch_policy_http_request_and_ws_net_limits() {
    assert_eq!(MAX_HTTP_FETCH_URL_BYTES, 2_048);
    assert_eq!(MAX_HTTP_FETCH_RESPONSE_BYTES, 32_768);
    assert_eq!(MAX_HTTP_FETCH_REDIRECTS, 3);
    assert_eq!(MAX_HTTP_FETCH_TIMEOUT_MS, 10_000);
    assert_eq!(MAX_HTTP_FETCH_BURST, 10);
    assert_eq!(HTTP_FETCH_RATE_WINDOW_MS, 60_000);
    assert_eq!(MAX_HTTP_FETCH_SOURCES, 64);

    // Documented divergence: Level 5 fetch_policy allows 5 redirects vs http.fetch's 3.
    assert_eq!(MAX_REDIRECT_HOPS, 5);
    assert_ne!(MAX_REDIRECT_HOPS, MAX_HTTP_FETCH_REDIRECTS);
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

    assert_eq!(MAX_HTTP_REQUEST_HEADERS, 16);
    assert_eq!(MAX_HTTP_REQUEST_HEADER_VALUE_BYTES, 1_024);
    assert_eq!(MAX_HTTP_REQUEST_BODY_BYTES, 4_096);
    assert_eq!(MAX_HTTP_REQUEST_BODY_BYTES, MAX_ARGS_BYTES / 2);
    assert_eq!(MAX_HTTP_REQUEST_RESPONSE_BYTES, 32_768);
    assert_eq!(
        MAX_HTTP_REQUEST_RESPONSE_BYTES,
        MAX_HTTP_FETCH_RESPONSE_BYTES
    );
    assert_eq!(MAX_HTTP_RESPONSE_HEADERS, 32);
    assert_eq!(MAX_HTTP_RESPONSE_HEADER_VALUE_BYTES, 2_048);
    assert_eq!(MAX_HOST_HEADER_BINDINGS, 64);
    assert_eq!(MAX_SECRET_NAME_BYTES, 64);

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
fn world_limits_baseline_memory_and_module_bounds() {
    assert_eq!(MAX_WORLD_MODULE_BYTES, 16 * 1024 * 1024);
    assert_eq!(DEFAULT_WORLD_TOTAL_MEMORY_BYTES, 64 * 1024 * 1024);
    assert_eq!(WORLD_MEMORY_BASE_BYTES, 4 * 1024);
    assert_eq!(JOURNAL_ENTRY_OVERHEAD_BYTES, 64);
}
