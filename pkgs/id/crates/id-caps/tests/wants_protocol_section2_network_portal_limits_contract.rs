//! Contract tests pinning `WANTS_PROTOCOL.md` Section 2.2 omitted provider-family
//! limits and boundary validators across `id_caps::http_fetch_url`,
//! `id_caps::http_request`, `id_caps::ws_connect`, and `id_caps::portal`
//! (`Refs #21545`, `Refs #21547`, `Refs #20792`, `Refs #1068`).

use id_caps::http_fetch_url::MAX_HTTP_FETCH_SOURCES;
use id_caps::http_request::{
    HTTP_REQUEST_CAP, MAX_HOST_HEADER_BINDINGS, MAX_HTTP_REQUEST_BODY_BYTES,
    MAX_HTTP_REQUEST_HEADER_VALUE_BYTES, MAX_HTTP_REQUEST_HEADERS,
    MAX_HTTP_REQUEST_RESPONSE_BYTES, MAX_HTTP_RESPONSE_HEADER_VALUE_BYTES,
    MAX_HTTP_RESPONSE_HEADERS, MAX_SECRET_NAME_BYTES, SAFE_REQUEST_HEADERS, SAFE_RESPONSE_HEADERS,
    validate_http_request,
};
use id_caps::portal::{
    MAX_PORTAL_MESSAGE_BYTES, PORTAL_DELIVER_ACTION, PORTAL_RATE_LIMIT, PORTAL_RATE_WINDOW_MS,
    PORTAL_SEND_ACTION,
};
use id_caps::world_caps::{CapError, MAX_ARGS_BYTES, MAX_HTTP_FETCH_RESPONSE_BYTES};
use id_caps::ws_connect::{
    DEFAULT_WS_CLIENT_MESSAGE_BYTES, DEFAULT_WS_IDLE_TIMEOUT_MS, MAX_NET_READ_CHUNK_BYTES,
    MAX_NET_SEND_BYTES, MAX_OUTBOUND_SOCKETS_PER_WORLD, MAX_WS_CLIENT_MESSAGE_BYTES,
    MAX_WS_CONNECT_PROTOCOLS, MAX_WS_IDLE_TIMEOUT_MS, MAX_WS_PROTOCOL_BYTES,
    MIN_WS_IDLE_TIMEOUT_MS, NET_CLOSE_CAP, NET_SEND_CAP, WS_CLOSE_CAP, WS_CONNECT_CAP,
    WS_SEND_CAP, validate_ws_connect,
};
use serde_json::json;

#[test]
fn http_request_and_http_fetch_url_omitted_section22_limits_are_pinned() {
    assert_eq!(HTTP_REQUEST_CAP, "http.request");
    assert_eq!(MAX_HTTP_FETCH_SOURCES, 64);
    assert_eq!(MAX_HTTP_REQUEST_HEADERS, 16);
    assert_eq!(MAX_HTTP_REQUEST_HEADER_VALUE_BYTES, 1_024);
    assert_eq!(MAX_HTTP_REQUEST_BODY_BYTES, MAX_ARGS_BYTES / 2);
    assert_eq!(MAX_HTTP_REQUEST_BODY_BYTES, 4_096);
    assert_eq!(
        MAX_HTTP_REQUEST_RESPONSE_BYTES,
        MAX_HTTP_FETCH_RESPONSE_BYTES
    );
    assert_eq!(MAX_HTTP_RESPONSE_HEADERS, 32);
    assert_eq!(MAX_HTTP_RESPONSE_HEADER_VALUE_BYTES, 2_048);
    assert_eq!(MAX_HOST_HEADER_BINDINGS, 64);
    assert_eq!(MAX_SECRET_NAME_BYTES, 64);
    assert_eq!(SAFE_REQUEST_HEADERS.len(), 11);
    assert_eq!(SAFE_RESPONSE_HEADERS.len(), 21);

    // Exact body-size boundary on `validate_http_request`.
    let at_body_limit = json!({
        "url": "https://example.com/api",
        "method": "POST",
        "body": "x".repeat(MAX_HTTP_REQUEST_BODY_BYTES),
    });
    assert!(validate_http_request(&at_body_limit).is_ok());

    let over_body_limit = json!({
        "url": "https://example.com/api",
        "method": "POST",
        "body": "x".repeat(MAX_HTTP_REQUEST_BODY_BYTES + 1),
    });
    assert_eq!(
        validate_http_request(&over_body_limit),
        Err(CapError::bad_args_with("body_too_large"))
    );

    // Exact header-value byte boundary on `validate_http_request`.
    let at_hdr_limit = json!({
        "url": "https://example.com/api",
        "headers": {
            "accept": "a".repeat(MAX_HTTP_REQUEST_HEADER_VALUE_BYTES),
        },
    });
    assert!(validate_http_request(&at_hdr_limit).is_ok());

    let over_hdr_limit = json!({
        "url": "https://example.com/api",
        "headers": {
            "accept": "a".repeat(MAX_HTTP_REQUEST_HEADER_VALUE_BYTES + 1),
        },
    });
    assert_eq!(
        validate_http_request(&over_hdr_limit),
        Err(CapError::bad_args_with("header_value_invalid"))
    );
}

#[test]
fn ws_connect_and_net_omitted_section22_limits_and_boundaries_are_pinned() {
    assert_eq!(WS_CONNECT_CAP, "ws.connect");
    assert_eq!(WS_SEND_CAP, "ws.send");
    assert_eq!(WS_CLOSE_CAP, "ws.close");
    assert_eq!(NET_SEND_CAP, "net.send");
    assert_eq!(NET_CLOSE_CAP, "net.close");

    assert_eq!(MAX_WS_CONNECT_PROTOCOLS, 8);
    assert_eq!(MAX_WS_PROTOCOL_BYTES, 64);
    assert_eq!(DEFAULT_WS_CLIENT_MESSAGE_BYTES, 65_536);
    assert_eq!(MAX_WS_CLIENT_MESSAGE_BYTES, 1_048_576);
    assert_eq!(MIN_WS_IDLE_TIMEOUT_MS, 1_000);
    assert_eq!(MAX_WS_IDLE_TIMEOUT_MS, 300_000);
    assert_eq!(DEFAULT_WS_IDLE_TIMEOUT_MS, 60_000);
    assert_eq!(MAX_OUTBOUND_SOCKETS_PER_WORLD, 8);
    assert_eq!(MAX_NET_SEND_BYTES, 65_536);
    assert_eq!(MAX_NET_READ_CHUNK_BYTES, 16_384);

    // Omitted optional bounds resolve to documented defaults.
    let defaults = validate_ws_connect(&json!({ "url": "wss://example.com/ws" }));
    assert!(defaults.is_ok());
    if let Ok(parsed) = defaults {
        assert_eq!(parsed.max_message_bytes, DEFAULT_WS_CLIENT_MESSAGE_BYTES);
        assert_eq!(parsed.idle_timeout_ms, DEFAULT_WS_IDLE_TIMEOUT_MS);
    }

    // `max_message_bytes` lower/upper boundaries.
    assert_eq!(
        validate_ws_connect(&json!({
            "url": "wss://example.com/ws",
            "max_message_bytes": 0,
        })),
        Err(CapError::bad_args_with("message_cap_out_of_range"))
    );
    assert_eq!(
        validate_ws_connect(&json!({
            "url": "wss://example.com/ws",
            "max_message_bytes": MAX_WS_CLIENT_MESSAGE_BYTES + 1,
        })),
        Err(CapError::bad_args_with("message_cap_out_of_range"))
    );

    // `idle_timeout_ms` lower/upper boundaries.
    assert_eq!(
        validate_ws_connect(&json!({
            "url": "wss://example.com/ws",
            "idle_timeout_ms": MIN_WS_IDLE_TIMEOUT_MS - 1,
        })),
        Err(CapError::bad_args_with("idle_timeout_out_of_range"))
    );
    assert_eq!(
        validate_ws_connect(&json!({
            "url": "wss://example.com/ws",
            "idle_timeout_ms": MAX_WS_IDLE_TIMEOUT_MS + 1,
        })),
        Err(CapError::bad_args_with("idle_timeout_out_of_range"))
    );

    // `protocols` count and token-length boundaries.
    let exact_protocols: Vec<String> = (0..MAX_WS_CONNECT_PROTOCOLS)
        .map(|idx| format!("proto-{idx}"))
        .collect();
    assert!(
        validate_ws_connect(&json!({
            "url": "wss://example.com/ws",
            "protocols": exact_protocols,
        }))
        .is_ok()
    );

    let too_many_protocols: Vec<String> = (0..=MAX_WS_CONNECT_PROTOCOLS)
        .map(|idx| format!("proto-{idx}"))
        .collect();
    assert_eq!(
        validate_ws_connect(&json!({
            "url": "wss://example.com/ws",
            "protocols": too_many_protocols,
        })),
        Err(CapError::bad_args_with("too_many_protocols"))
    );

    assert!(
        validate_ws_connect(&json!({
            "url": "wss://example.com/ws",
            "protocols": ["p".repeat(MAX_WS_PROTOCOL_BYTES)],
        }))
        .is_ok()
    );
    assert_eq!(
        validate_ws_connect(&json!({
            "url": "wss://example.com/ws",
            "protocols": ["p".repeat(MAX_WS_PROTOCOL_BYTES + 1)],
        })),
        Err(CapError::bad_args_with("protocol_invalid"))
    );
}

#[test]
fn portal_omitted_section22_limits_and_action_names_are_pinned() {
    assert_eq!(MAX_PORTAL_MESSAGE_BYTES, 16_384);
    assert_eq!(PORTAL_RATE_LIMIT, 32);
    assert_eq!(PORTAL_RATE_WINDOW_MS, 60_000);
    assert_eq!(PORTAL_SEND_ACTION, "portal.send");
    assert_eq!(PORTAL_DELIVER_ACTION, "portal.deliver");
}
