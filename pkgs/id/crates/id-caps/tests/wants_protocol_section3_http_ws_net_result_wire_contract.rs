//! Contract tests pinning `WANTS_PROTOCOL.md` §3 `result_event` framing and
//! stable `CapError` wire-code reuse across `http_request` and `ws_connect`
//! (`http_request_result_value` `MAX_EVENT_BYTES` trimming + `response_too_large`,
//! `validate_http_request`, `check_negotiated_protocol`, `validate_ws_send`,
//! `validate_net_send`, `validate_ws_close`, `validate_net_close`).

use std::collections::BTreeMap;

use id_caps::http_request::{
    HttpMethod, MAX_HTTP_REQUEST_BODY_BYTES, http_request_result_value, validate_http_request,
};
use id_caps::world_caps::{CapError, MAX_EVENT_BYTES, result_event};
use id_caps::ws_connect::{
    MAX_NET_SEND_BYTES, MAX_WS_CLIENT_MESSAGE_BYTES, check_negotiated_protocol, validate_net_close,
    validate_net_send, validate_ws_close, validate_ws_send,
};
use serde_json::{Map, Value, json};

fn parse_object(raw: &str, context: &str) -> Result<Map<String, Value>, String> {
    let parsed: Value =
        serde_json::from_str(raw).map_err(|err| format!("{context}: invalid JSON: {err}"))?;
    match parsed {
        Value::Object(map) => Ok(map),
        other => Err(format!("{context}: expected JSON object, got {other}")),
    }
}

#[test]
fn section3_http_request_result_value_trims_headers_to_max_event_bytes_and_fails_cleanly()
-> Result<(), String> {
    let mut headers = BTreeMap::new();
    headers.insert(String::from("content-type"), String::from("text/plain"));
    headers.insert(String::from("etag"), String::from("\"v1\""));

    let ok_val =
        http_request_result_value("req-1", "https://example.com/", 200, headers, "aGk=", 2)
            .map_err(|err| format!("expected small response to fit: {err:?}"))?;
    let wire = result_event("req-1", Ok(ok_val));
    assert!(wire.len() <= MAX_EVENT_BYTES);
    let obj = parse_object(&wire, "http_request_result_value small")?;
    assert_eq!(obj.get("ok"), Some(&json!(true)));
    assert_eq!(obj.get("id"), Some(&json!("req-1")));

    // When a response with large headers exceeds MAX_EVENT_BYTES, lexicographically
    // largest header names are trimmed first until the serialized result_event fits.
    let mut large_headers = BTreeMap::new();
    large_headers.insert(String::from("a-keep"), String::from("short"));
    large_headers.insert(String::from("z-drop"), "x".repeat(40_000));
    let body_b64 = "A".repeat(30_000);

    let trimmed = http_request_result_value(
        "req-trim",
        "https://example.com/big",
        200,
        large_headers,
        &body_b64,
        22_500,
    )
    .map_err(|err| format!("expected trimmed response to fit: {err:?}"))?;
    let trimmed_wire = result_event("req-trim", Ok(trimmed.clone()));
    assert!(trimmed_wire.len() <= MAX_EVENT_BYTES);
    let trimmed_headers = trimmed.get("headers").and_then(Value::as_object);
    assert!(trimmed_headers.is_some());
    if let Some(map) = trimmed_headers {
        assert!(map.contains_key("a-keep"));
        assert!(!map.contains_key("z-drop"));
    }

    // Even with zero headers, a body that overflows MAX_EVENT_BYTES returns failed/response_too_large.
    let impossible_body = "A".repeat(MAX_EVENT_BYTES);
    let overflow = http_request_result_value(
        "req-overflow",
        "https://example.com/huge",
        200,
        BTreeMap::new(),
        &impossible_body,
        MAX_EVENT_BYTES,
    );
    assert_eq!(overflow, Err(CapError::failed_with("response_too_large")));
    if let Err(err) = overflow {
        let err_wire = result_event("req-overflow", Err(err));
        let err_obj = parse_object(&err_wire, "response_too_large wire")?;
        assert_eq!(err_obj.len(), 5);
        assert_eq!(err_obj.get("ok"), Some(&json!(false)));
        assert_eq!(err_obj.get("error"), Some(&json!("failed")));
        assert_eq!(err_obj.get("reason"), Some(&json!("response_too_large")));
    }

    Ok(())
}

#[test]
fn section3_http_request_validation_reuses_bad_args_with_exact_advisory_reasons()
-> Result<(), String> {
    assert_eq!(
        HttpMethod::parse("TRACE"),
        Err(CapError::bad_args_with("method_not_allowed"))
    );

    let oversized_body = "b".repeat(MAX_HTTP_REQUEST_BODY_BYTES + 1);
    let cases = [
        (json!({"unknown_field": 1}), "malformed_args"),
        (json!({"url": "not a url"}), "malformed_url"),
        (
            json!({"url": "https://example.com", "method": "CONNECT"}),
            "method_not_allowed",
        ),
        (
            json!({"url": "https://example.com", "method": "GET", "body": "nope"}),
            "body_not_allowed",
        ),
        (
            json!({"url": "https://example.com", "method": "POST", "body": oversized_body}),
            "body_too_large",
        ),
        (
            json!({"url": "https://example.com", "headers": {"Authorization": "secret"}}),
            "header_not_allowed",
        ),
        (
            json!({"url": "https://example.com", "headers": {"Accept": "text/plain\r\nX-Inject: 1"}}),
            "header_value_invalid",
        ),
        (
            json!({"url": "https://example.com", "headers": {"Accept": "a", "accept": "b"}}),
            "duplicate_header",
        ),
    ];

    for (args, expected_reason) in cases {
        let outcome = validate_http_request(&args);
        assert_eq!(outcome, Err(CapError::bad_args_with(expected_reason)));
        if let Err(err) = outcome {
            let wire = result_event("http-err", Err(err));
            let obj = parse_object(&wire, expected_reason)?;
            assert_eq!(obj.len(), 5);
            assert_eq!(obj.get("error"), Some(&json!("bad_args")));
            assert_eq!(obj.get("reason"), Some(&json!(expected_reason)));
        }
    }

    Ok(())
}

#[test]
fn section3_ws_negotiated_protocol_and_send_close_refusals_emit_stable_wire_envelopes()
-> Result<(), String> {
    let offered = vec![String::from("chat.v1"), String::from("chat.v2")];
    assert_eq!(check_negotiated_protocol(&offered, None), Ok(None));
    assert_eq!(
        check_negotiated_protocol(&offered, Some("chat.v2")),
        Ok(Some(String::from("chat.v2")))
    );
    let proto_err = check_negotiated_protocol(&offered, Some("unoffered.v9"));
    assert_eq!(
        proto_err,
        Err(CapError::failed_with("protocol_not_offered"))
    );
    if let Err(err) = proto_err {
        let wire = result_event("ws-proto", Err(err));
        let obj = parse_object(&wire, "protocol_not_offered")?;
        assert_eq!(obj.get("error"), Some(&json!("failed")));
        assert_eq!(obj.get("reason"), Some(&json!("protocol_not_offered")));
    }

    // ws.send requires exactly one of `text` or `data`, and bounds message size.
    assert_eq!(
        validate_ws_send(&json!({"socket": 1})),
        Err(CapError::bad_args_with("one_of_text_or_data"))
    );
    assert_eq!(
        validate_ws_send(&json!({"socket": 1, "text": "a", "data": "YQ=="})),
        Err(CapError::bad_args_with("one_of_text_or_data"))
    );
    let oversized_ws_text =
        "x".repeat(usize::try_from(MAX_WS_CLIENT_MESSAGE_BYTES).unwrap_or(usize::MAX) + 1);
    assert_eq!(
        validate_ws_send(&json!({"socket": 1, "text": oversized_ws_text})),
        Err(CapError::bad_args_with("message_too_large"))
    );

    // net.send bounds decoded base64 payload to MAX_NET_SEND_BYTES.
    let oversized_net_b64 = "A".repeat((MAX_NET_SEND_BYTES / 3 + 2) * 4);
    assert_eq!(
        validate_net_send(&json!({"socket": 2, "data": oversized_net_b64})),
        Err(CapError::bad_args_with("message_too_large"))
    );
    assert_eq!(
        validate_net_send(&json!({"socket": 2})),
        Err(CapError::bad_args_with("malformed_args"))
    );

    // ws.close and net.close accept `{ "socket": u64 }` and refuse malformed args with bad_args.
    assert_eq!(validate_ws_close(&json!({"socket": 7})), Ok(7));
    assert_eq!(validate_net_close(&json!({"socket": 9})), Ok(9));
    assert_eq!(
        validate_ws_close(&json!({"socket": "seven"})),
        Err(CapError::bad_args_with("malformed_args"))
    );
    assert_eq!(
        validate_net_close(&json!({"socket": 1, "extra": true})),
        Err(CapError::bad_args_with("malformed_args"))
    );

    Ok(())
}
