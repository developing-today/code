//! Contract tests for `WANTS_PROTOCOL.md` §2.2 (`Enforced Limits` — `http.request`,
//! `ws.connect`, and `ws.*` / `net.*` constants):
//! - All 8 `http_request` constants match §2.2 verbatim (including derived relationships to
//!   `MAX_ARGS_BYTES / 2` and `MAX_HTTP_FETCH_RESPONSE_BYTES`)
//! - All `ws_connect` / `net.*` bounds and defaults match §2.2 verbatim
//!
//! Refs #2341, #31813.

use id_caps::http_request::{
    MAX_HOST_HEADER_BINDINGS, MAX_HTTP_REQUEST_BODY_BYTES, MAX_HTTP_REQUEST_HEADER_VALUE_BYTES,
    MAX_HTTP_REQUEST_HEADERS, MAX_HTTP_REQUEST_RESPONSE_BYTES, MAX_HTTP_RESPONSE_HEADERS,
    MAX_HTTP_RESPONSE_HEADER_VALUE_BYTES, MAX_SECRET_NAME_BYTES,
};
use id_caps::world_caps::{MAX_ARGS_BYTES, MAX_HTTP_FETCH_RESPONSE_BYTES};
use id_caps::ws_connect::{
    DEFAULT_WS_CLIENT_MESSAGE_BYTES, DEFAULT_WS_IDLE_TIMEOUT_MS, MAX_NET_READ_CHUNK_BYTES,
    MAX_NET_SEND_BYTES, MAX_OUTBOUND_SOCKETS_PER_WORLD, MAX_WS_CLIENT_MESSAGE_BYTES,
    MAX_WS_CONNECT_PROTOCOLS, MAX_WS_IDLE_TIMEOUT_MS, MAX_WS_PROTOCOL_BYTES,
    MIN_WS_IDLE_TIMEOUT_MS,
};

#[test]
fn http_request_and_ws_net_limits_match_section_2_2() {
    assert_eq!(MAX_HTTP_REQUEST_HEADERS, 16);
    assert_eq!(MAX_HTTP_REQUEST_HEADER_VALUE_BYTES, 1024);
    assert_eq!(MAX_HTTP_REQUEST_BODY_BYTES, 4096);
    assert_eq!(MAX_HTTP_REQUEST_BODY_BYTES, MAX_ARGS_BYTES / 2);
    assert_eq!(MAX_HTTP_REQUEST_RESPONSE_BYTES, 32_768);
    assert_eq!(
        MAX_HTTP_REQUEST_RESPONSE_BYTES,
        MAX_HTTP_FETCH_RESPONSE_BYTES
    );
    assert_eq!(MAX_HTTP_RESPONSE_HEADERS, 32);
    assert_eq!(MAX_HTTP_RESPONSE_HEADER_VALUE_BYTES, 2048);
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
