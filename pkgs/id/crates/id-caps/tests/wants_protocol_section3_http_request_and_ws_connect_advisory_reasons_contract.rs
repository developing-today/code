//! Contract tests pinning `WANTS_PROTOCOL.md` Section 3 (lines 219-222)
//! advisory error reasons for `http.request`, `ws.connect`, `ws.send`,
//! `ws.close`, `net.connect`, `net.send`, and `net.close`.
//!
//! Covers all 10 `http_request` advisory reasons (`malformed_args`,
//! `malformed_url`, `method_not_allowed`, `too_many_headers`,
//! `header_not_allowed`, `header_value_invalid`, `duplicate_header`,
//! `body_not_allowed`, `body_too_large`, `response_too_large`) and all 13
//! `ws_connect` / `net_connect` advisory reasons (`malformed_args`,
//! `malformed_url`, `too_many_protocols`, `protocol_invalid`,
//! `duplicate_protocol`, `message_cap_out_of_range`,
//! `idle_timeout_out_of_range`, `port_invalid`, `protocol_not_allowed`,
//! `host_invalid`, `message_too_large`, `one_of_text_or_data`,
//! `protocol_not_offered`), plus their wire `result_event` serialization.

use std::collections::BTreeMap;

use id_caps::http_request::{
    HttpMethod, MAX_HTTP_REQUEST_BODY_BYTES, MAX_HTTP_REQUEST_HEADERS,
    MAX_HTTP_REQUEST_HEADER_VALUE_BYTES, http_request_result_value, validate_http_request,
};
use id_caps::world_caps::{CapError, MAX_EVENT_BYTES, result_event};
use id_caps::ws_connect::{
    MAX_NET_SEND_BYTES, MAX_WS_CLIENT_MESSAGE_BYTES, MAX_WS_CONNECT_PROTOCOLS,
    MAX_WS_IDLE_TIMEOUT_MS, MIN_WS_IDLE_TIMEOUT_MS, check_negotiated_protocol, validate_net_close,
    validate_net_connect, validate_net_send, validate_ws_close, validate_ws_connect,
    validate_ws_send,
};
use serde_json::json;

fn assert_wire_result_error(err: CapError, expected_code: &str, expected_reason: &str) {
    assert_eq!(err.code(), expected_code);
    assert_eq!(err.reason().map(String::as_str), Some(expected_reason));
    let wire = result_event("req-s3", Err(err));
    let parsed = serde_json::from_str::<serde_json::Value>(&wire);
    assert!(parsed.is_ok());
    if let Ok(value) = parsed {
        assert_eq!(value["cap"], "result");
        assert_eq!(value["id"], "req-s3");
        assert_eq!(value["ok"], false);
        assert_eq!(value["error"], expected_code);
        assert_eq!(value["reason"], expected_reason);
    }
}

#[test]
fn http_request_bad_args_advisory_reasons_match_section3() {
    // 1. malformed_args (missing url and unknown field rejected by deny_unknown_fields)
    let missing_url = validate_http_request(&json!({}));
    assert_eq!(missing_url, Err(CapError::bad_args_with("malformed_args")));
    let unknown_field = validate_http_request(&json!({
        "url": "https://example.com/",
        "extra": true
    }));
    assert_eq!(
        unknown_field,
        Err(CapError::bad_args_with("malformed_args"))
    );

    // 2. malformed_url
    let bad_url = validate_http_request(&json!({ "url": "ftp://example.com/file" }));
    assert_eq!(bad_url, Err(CapError::bad_args_with("malformed_url")));

    // 3. method_not_allowed
    assert_eq!(
        HttpMethod::parse("TRACE"),
        Err(CapError::bad_args_with("method_not_allowed"))
    );
    let bad_method = validate_http_request(&json!({
        "url": "https://example.com/",
        "method": "TRACE"
    }));
    assert_eq!(
        bad_method,
        Err(CapError::bad_args_with("method_not_allowed"))
    );

    // 4. too_many_headers
    let mut too_many = serde_json::Map::new();
    for idx in 0..=MAX_HTTP_REQUEST_HEADERS {
        too_many.insert(format!("x-header-{idx}"), json!("v"));
    }
    let too_many_err = validate_http_request(&json!({
        "url": "https://example.com/",
        "headers": too_many
    }));
    assert_eq!(
        too_many_err,
        Err(CapError::bad_args_with("too_many_headers"))
    );

    // 5. header_not_allowed
    let forbidden_header = validate_http_request(&json!({
        "url": "https://example.com/",
        "headers": { "authorization": "Bearer secret" }
    }));
    assert_eq!(
        forbidden_header,
        Err(CapError::bad_args_with("header_not_allowed"))
    );

    // 6. header_value_invalid (control char / CRLF and overlong value)
    let crlf_header = validate_http_request(&json!({
        "url": "https://example.com/",
        "headers": { "accept": "text/plain\r\nX-Injected: 1" }
    }));
    assert_eq!(
        crlf_header,
        Err(CapError::bad_args_with("header_value_invalid"))
    );
    let overlong_val = "a".repeat(MAX_HTTP_REQUEST_HEADER_VALUE_BYTES + 1);
    let overlong_header = validate_http_request(&json!({
        "url": "https://example.com/",
        "headers": { "accept": overlong_val }
    }));
    assert_eq!(
        overlong_header,
        Err(CapError::bad_args_with("header_value_invalid"))
    );

    // 7. duplicate_header (two case variants of a safe header)
    let dup_header = validate_http_request(&json!({
        "url": "https://example.com/",
        "headers": {
            "Accept": "application/json",
            "accept": "text/plain"
        }
    }));
    assert_eq!(
        dup_header,
        Err(CapError::bad_args_with("duplicate_header"))
    );

    // 8. body_not_allowed (GET with non-empty body)
    let get_with_body = validate_http_request(&json!({
        "url": "https://example.com/",
        "method": "GET",
        "body": "payload"
    }));
    assert_eq!(
        get_with_body,
        Err(CapError::bad_args_with("body_not_allowed"))
    );

    // 9. body_too_large (POST body exceeding MAX_HTTP_REQUEST_BODY_BYTES)
    let big_body = "x".repeat(MAX_HTTP_REQUEST_BODY_BYTES + 1);
    let too_big_body = validate_http_request(&json!({
        "url": "https://example.com/",
        "method": "POST",
        "body": big_body
    }));
    assert_eq!(
        too_big_body,
        Err(CapError::bad_args_with("body_too_large"))
    );
}

#[test]
fn http_request_response_too_large_advisory_reason_matches_section3() {
    let oversized_body_b64 = "A".repeat(MAX_EVENT_BYTES);
    let res = http_request_result_value(
        "req-1",
        "https://example.com/resource",
        200,
        BTreeMap::new(),
        &oversized_body_b64,
        MAX_EVENT_BYTES,
    );
    assert_eq!(res, Err(CapError::failed_with("response_too_large")));
    if let Err(err) = res {
        assert_wire_result_error(err, "failed", "response_too_large");
    }
}

#[test]
fn ws_connect_advisory_reasons_match_section3() {
    // 1. malformed_args
    let malformed = validate_ws_connect(&json!({ "unknown": 1 }));
    assert_eq!(malformed, Err(CapError::bad_args_with("malformed_args")));

    // 2. malformed_url (non-ws scheme and fragment disallowed by RFC 6455)
    let bad_scheme = validate_ws_connect(&json!({ "url": "https://example.com/ws" }));
    assert_eq!(bad_scheme, Err(CapError::bad_args_with("malformed_url")));
    let with_fragment = validate_ws_connect(&json!({ "url": "wss://example.com/ws#frag" }));
    assert_eq!(with_fragment, Err(CapError::bad_args_with("malformed_url")));

    // 3. too_many_protocols
    let protocols: Vec<String> = (0..=MAX_WS_CONNECT_PROTOCOLS)
        .map(|i| format!("proto-{i}"))
        .collect();
    let too_many = validate_ws_connect(&json!({
        "url": "wss://example.com/ws",
        "protocols": protocols
    }));
    assert_eq!(
        too_many,
        Err(CapError::bad_args_with("too_many_protocols"))
    );

    // 4. protocol_invalid
    let invalid_proto = validate_ws_connect(&json!({
        "url": "wss://example.com/ws",
        "protocols": ["bad protocol"]
    }));
    assert_eq!(
        invalid_proto,
        Err(CapError::bad_args_with("protocol_invalid"))
    );

    // 5. duplicate_protocol
    let dup_proto = validate_ws_connect(&json!({
        "url": "wss://example.com/ws",
        "protocols": ["chat", "chat"]
    }));
    assert_eq!(
        dup_proto,
        Err(CapError::bad_args_with("duplicate_protocol"))
    );

    // 6. message_cap_out_of_range (0 and above MAX_WS_CLIENT_MESSAGE_BYTES)
    let zero_cap = validate_ws_connect(&json!({
        "url": "wss://example.com/ws",
        "max_message_bytes": 0
    }));
    assert_eq!(
        zero_cap,
        Err(CapError::bad_args_with("message_cap_out_of_range"))
    );
    let over_cap = validate_ws_connect(&json!({
        "url": "wss://example.com/ws",
        "max_message_bytes": MAX_WS_CLIENT_MESSAGE_BYTES + 1
    }));
    assert_eq!(
        over_cap,
        Err(CapError::bad_args_with("message_cap_out_of_range"))
    );

    // 7. idle_timeout_out_of_range (below MIN and above MAX)
    let low_idle = validate_ws_connect(&json!({
        "url": "wss://example.com/ws",
        "idle_timeout_ms": MIN_WS_IDLE_TIMEOUT_MS - 1
    }));
    assert_eq!(
        low_idle,
        Err(CapError::bad_args_with("idle_timeout_out_of_range"))
    );
    let high_idle = validate_ws_connect(&json!({
        "url": "wss://example.com/ws",
        "idle_timeout_ms": MAX_WS_IDLE_TIMEOUT_MS + 1
    }));
    assert_eq!(
        high_idle,
        Err(CapError::bad_args_with("idle_timeout_out_of_range"))
    );

    // 8. protocol_not_offered (failed)
    let offered = vec![String::from("chat")];
    let unoffered = check_negotiated_protocol(&offered, Some("other"));
    assert_eq!(unoffered, Err(CapError::failed_with("protocol_not_offered")));
    if let Err(err) = unoffered {
        assert_wire_result_error(err, "failed", "protocol_not_offered");
    }
    let unexpected = check_negotiated_protocol(&[], Some("chat"));
    assert_eq!(
        unexpected,
        Err(CapError::failed_with("protocol_not_offered"))
    );
}

#[test]
fn net_connect_and_socket_send_close_advisory_reasons_match_section3() {
    // net.connect: malformed_args, port_invalid, protocol_not_allowed, host_invalid
    assert_eq!(
        validate_net_connect(&json!({})),
        Err(CapError::bad_args_with("malformed_args"))
    );
    assert_eq!(
        validate_net_connect(&json!({ "host": "example.com", "port": 0 })),
        Err(CapError::bad_args_with("port_invalid"))
    );
    assert_eq!(
        validate_net_connect(&json!({ "host": "example.com", "port": 70_000 })),
        Err(CapError::bad_args_with("port_invalid"))
    );
    assert_eq!(
        validate_net_connect(&json!({
            "host": "example.com",
            "port": 443,
            "protocol": "udp"
        })),
        Err(CapError::bad_args_with("protocol_not_allowed"))
    );
    assert_eq!(
        validate_net_connect(&json!({ "host": "", "port": 443 })),
        Err(CapError::bad_args_with("host_invalid"))
    );
    assert_eq!(
        validate_net_connect(&json!({ "host": "2001:db8::bad::1", "port": 443 })),
        Err(CapError::bad_args_with("host_invalid"))
    );

    // net.send & net.close: malformed_args, message_too_large
    assert_eq!(
        validate_net_send(&json!({ "socket": 1 })),
        Err(CapError::bad_args_with("malformed_args"))
    );
    let oversized_net_b64 = "A".repeat((MAX_NET_SEND_BYTES / 3 + 2) * 4);
    assert_eq!(
        validate_net_send(&json!({ "socket": 1, "data": oversized_net_b64 })),
        Err(CapError::bad_args_with("message_too_large"))
    );
    assert_eq!(
        validate_net_close(&json!({})),
        Err(CapError::bad_args_with("malformed_args"))
    );

    // ws.send & ws.close: malformed_args, one_of_text_or_data, message_too_large
    assert_eq!(
        validate_ws_send(&json!({})),
        Err(CapError::bad_args_with("malformed_args"))
    );
    assert_eq!(
        validate_ws_send(&json!({ "socket": 1 })),
        Err(CapError::bad_args_with("one_of_text_or_data"))
    );
    assert_eq!(
        validate_ws_send(&json!({ "socket": 1, "text": "hi", "data": "aGk=" })),
        Err(CapError::bad_args_with("one_of_text_or_data"))
    );
    let oversized_ws_text = "x".repeat((MAX_WS_CLIENT_MESSAGE_BYTES as usize) + 1);
    assert_eq!(
        validate_ws_send(&json!({ "socket": 1, "text": oversized_ws_text })),
        Err(CapError::bad_args_with("message_too_large"))
    );
    let oversized_ws_b64 = "A".repeat(((MAX_WS_CLIENT_MESSAGE_BYTES as usize) / 3 + 2) * 4);
    assert_eq!(
        validate_ws_send(&json!({ "socket": 1, "data": oversized_ws_b64 })),
        Err(CapError::bad_args_with("message_too_large"))
    );
    assert_eq!(
        validate_ws_close(&json!({})),
        Err(CapError::bad_args_with("malformed_args"))
    );

    // Spot-check wire result_event serialization for bad_args advisory reason
    assert_wire_result_error(
        CapError::bad_args_with("one_of_text_or_data"),
        "bad_args",
        "one_of_text_or_data",
    );
}
