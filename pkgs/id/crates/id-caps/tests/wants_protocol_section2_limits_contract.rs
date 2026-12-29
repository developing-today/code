//! Contract tests pinning `WANTS_PROTOCOL.md` Section 2 limits alongside
//! the catalog-imported bounds from `id_caps::http_request`,
//! `id_caps::ws_connect`, and `id_caps::portal`.
//!
//! Drift-check anchor: `WANTS_PROTOCOL.md` (`## 2. Enforced Limits`) vs
//! `pkgs/id/crates/id-caps/src/world_caps.rs`,
//! `pkgs/id/crates/id-caps/src/world_caps/catalog.rs`,
//! `pkgs/id/crates/id-caps/src/world_caps/client.rs`,
//! `pkgs/id/crates/id-caps/src/http_request.rs`,
//! `pkgs/id/crates/id-caps/src/ws_connect.rs`, and
//! `pkgs/id/crates/id-caps/src/portal.rs`.
//!
//! Refs #20792, #20785, #21547, #1068.

use id_caps::http_request::MAX_HTTP_REQUEST_RESPONSE_BYTES;
use id_caps::portal::MAX_PORTAL_MESSAGE_BYTES;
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
    PRODUCTION_CATALOG_ENTRIES, ProviderBound, RESULT_EVENT_ENVELOPE_BYTES, UNKNOWN_CAP_USAGE_KEY,
    WANTS_VERSION, parse_wants,
};
use id_caps::ws_connect::{
    MAX_NET_SEND_BYTES, MAX_OUTBOUND_SOCKETS_PER_WORLD, MAX_WS_CLIENT_MESSAGE_BYTES,
};

#[test]
fn wants_protocol_section_2_1_document_and_framing_limits_are_pinned() {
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
fn wants_protocol_section_2_2_provider_specific_limits_are_pinned() {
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
    assert_eq!(MAX_HTTP_FETCH_URL_BYTES, 2_048);
    assert_eq!(MAX_HTTP_FETCH_RESPONSE_BYTES, 32_768);
    assert_eq!(MAX_HTTP_FETCH_REDIRECTS, 3);
    assert_eq!(MAX_HTTP_FETCH_TIMEOUT_MS, 10_000);
    assert_eq!(MAX_HTTP_FETCH_BURST, 10);
    assert_eq!(HTTP_FETCH_RATE_WINDOW_MS, 60_000);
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
}

#[test]
fn catalog_imported_network_and_portal_bounds_match_module_constants() {
    assert_eq!(MAX_HTTP_REQUEST_RESPONSE_BYTES, 32_768);
    assert_eq!(MAX_OUTBOUND_SOCKETS_PER_WORLD, 8);
    assert_eq!(MAX_WS_CLIENT_MESSAGE_BYTES, 1_048_576);
    assert_eq!(MAX_NET_SEND_BYTES, 65_536);
    assert_eq!(MAX_PORTAL_MESSAGE_BYTES, 16_384);

    let ws_msg_usize = usize::try_from(MAX_WS_CLIENT_MESSAGE_BYTES);
    assert!(ws_msg_usize.is_ok());
    if let Ok(ws_bytes) = ws_msg_usize {
        let http_req = PRODUCTION_CATALOG_ENTRIES
            .iter()
            .find(|entry| entry.name == "http.request");
        assert!(http_req.is_some());
        if let Some(manifest) = http_req {
            assert!(manifest.bounds.contains(&ProviderBound::ResponseBytes(
                MAX_HTTP_REQUEST_RESPONSE_BYTES
            )));
        }

        let ws_connect = PRODUCTION_CATALOG_ENTRIES
            .iter()
            .find(|entry| entry.name == "ws.connect");
        assert!(ws_connect.is_some());
        if let Some(manifest) = ws_connect {
            assert!(
                manifest
                    .bounds
                    .contains(&ProviderBound::Items(MAX_OUTBOUND_SOCKETS_PER_WORLD))
            );
            assert!(
                manifest
                    .bounds
                    .contains(&ProviderBound::ResponseBytes(ws_bytes))
            );
        }

        let ws_send = PRODUCTION_CATALOG_ENTRIES
            .iter()
            .find(|entry| entry.name == "ws.send");
        assert!(ws_send.is_some());
        if let Some(manifest) = ws_send {
            assert!(
                manifest
                    .bounds
                    .contains(&ProviderBound::ArgsBytes(2 * ws_bytes))
            );
        }

        let net_send = PRODUCTION_CATALOG_ENTRIES
            .iter()
            .find(|entry| entry.name == "net.send");
        assert!(net_send.is_some());
        if let Some(manifest) = net_send {
            assert!(
                manifest
                    .bounds
                    .contains(&ProviderBound::ArgsBytes(2 * MAX_NET_SEND_BYTES))
            );
        }

        let portal_send = PRODUCTION_CATALOG_ENTRIES
            .iter()
            .find(|entry| entry.name == "portal.send");
        assert!(portal_send.is_some());
        if let Some(manifest) = portal_send {
            assert!(
                manifest
                    .bounds
                    .contains(&ProviderBound::ResponseBytes(MAX_PORTAL_MESSAGE_BYTES))
            );
        }
    }
}

#[test]
fn parse_wants_enforces_max_args_bytes_even_for_ws_send_and_net_send() {
    let oversized_text = "x".repeat(MAX_ARGS_BYTES);
    let doc = format!(
        r#"{{"v":1,"requests":[{{"id":"ws-1","cap":"ws.send","args":{{"socket":1,"text":"{oversized_text}"}}}}]}}"#
    );
    assert!(doc.len() < MAX_WANTS_BYTES);
    assert!(parse_wants(&doc).is_err());
}
