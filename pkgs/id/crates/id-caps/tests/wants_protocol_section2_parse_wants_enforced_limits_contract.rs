//! Contract tests locking `WANTS_PROTOCOL.md` Section 2 (Enforced Limits,
//! lines 86–168): `parse_wants` runtime enforcement of Section 2.1 limits and
//! the newly-documented Section 2.2 `http.request`, `ws.connect`, and `net.*`
//! constants in `id_caps::http_request` and `id_caps::ws_connect`.

use id_caps::http_request::{
    MAX_HOST_HEADER_BINDINGS, MAX_HTTP_REQUEST_BODY_BYTES, MAX_HTTP_REQUEST_HEADER_VALUE_BYTES,
    MAX_HTTP_REQUEST_HEADERS, MAX_HTTP_REQUEST_RESPONSE_BYTES,
    MAX_HTTP_RESPONSE_HEADER_VALUE_BYTES, MAX_HTTP_RESPONSE_HEADERS, MAX_SECRET_NAME_BYTES,
};
use id_caps::world_caps::{
    MAX_ARGS_BYTES, MAX_HTTP_FETCH_RESPONSE_BYTES, MAX_NAME_BYTES, MAX_WANTS_BYTES,
    MAX_WANTS_ENTRIES, WANTS_VERSION, parse_wants,
};
use id_caps::ws_connect::{
    DEFAULT_WS_CLIENT_MESSAGE_BYTES, DEFAULT_WS_IDLE_TIMEOUT_MS, MAX_NET_READ_CHUNK_BYTES,
    MAX_NET_SEND_BYTES, MAX_OUTBOUND_SOCKETS_PER_WORLD, MAX_WS_CLIENT_MESSAGE_BYTES,
    MAX_WS_CONNECT_PROTOCOLS, MAX_WS_IDLE_TIMEOUT_MS, MAX_WS_PROTOCOL_BYTES,
    MIN_WS_IDLE_TIMEOUT_MS,
};

#[test]
fn section2_1_parse_wants_enforces_version_size_entries_and_name_bounds()
-> Result<(), Box<dyn std::error::Error>> {
    // Supported version passes; unsupported version fails.
    let ok_doc = format!(r#"{{"v":{WANTS_VERSION}}}"#);
    parse_wants(&ok_doc)?;
    let bad_ver = format!(r#"{{"v":{}}}"#, WANTS_VERSION + 1);
    assert!(parse_wants(&bad_ver).is_err());

    // Document exceeding MAX_WANTS_BYTES is rejected.
    let over_doc = " ".repeat(MAX_WANTS_BYTES + 1);
    assert!(parse_wants(&over_doc).is_err());

    // Exactly MAX_WANTS_ENTRIES subscriptions pass; MAX_WANTS_ENTRIES + 1 fails.
    let ok_subs: Vec<String> = (0..MAX_WANTS_ENTRIES).map(|i| format!("sub.{i}")).collect();
    let ok_subs_doc = serde_json::to_string(&serde_json::json!({ "subscribe": ok_subs }))?;
    parse_wants(&ok_subs_doc)?;

    let too_many_subs: Vec<String> = (0..=MAX_WANTS_ENTRIES)
        .map(|i| format!("sub.{i}"))
        .collect();
    let bad_subs_doc = serde_json::to_string(&serde_json::json!({ "subscribe": too_many_subs }))?;
    assert!(parse_wants(&bad_subs_doc).is_err());

    // Subscription spec length bounds: 1..=MAX_NAME_BYTES passes; 0 or > MAX_NAME_BYTES fails.
    let max_spec = "s".repeat(MAX_NAME_BYTES);
    let ok_spec_doc = serde_json::to_string(&serde_json::json!({ "subscribe": [max_spec] }))?;
    parse_wants(&ok_spec_doc)?;

    let empty_spec_doc = serde_json::to_string(&serde_json::json!({ "subscribe": [""] }))?;
    assert!(parse_wants(&empty_spec_doc).is_err());

    let over_spec = "s".repeat(MAX_NAME_BYTES + 1);
    let over_spec_doc = serde_json::to_string(&serde_json::json!({ "subscribe": [over_spec] }))?;
    assert!(parse_wants(&over_spec_doc).is_err());
    Ok(())
}

#[test]
fn section2_1_parse_wants_enforces_request_id_cap_and_args_bounds()
-> Result<(), Box<dyn std::error::Error>> {
    // Request id length 1..=MAX_NAME_BYTES without control chars passes.
    let max_id = "r".repeat(MAX_NAME_BYTES);
    let ok_req = serde_json::to_string(&serde_json::json!({
        "requests": [{ "id": max_id, "cap": "kv.get", "args": { "key": "k" } }]
    }))?;
    parse_wants(&ok_req)?;

    // Control char in request id fails.
    let ctrl_id = serde_json::to_string(&serde_json::json!({
        "requests": [{ "id": "bad\nid", "cap": "kv.get" }]
    }))?;
    assert!(parse_wants(&ctrl_id).is_err());

    // Request id > MAX_NAME_BYTES fails.
    let over_id = serde_json::to_string(&serde_json::json!({
        "requests": [{ "id": "r".repeat(MAX_NAME_BYTES + 1), "cap": "kv.get" }]
    }))?;
    assert!(parse_wants(&over_id).is_err());

    // Duplicate request ids fail.
    let dup_id = serde_json::to_string(&serde_json::json!({
        "requests": [
            { "id": "dup", "cap": "kv.get" },
            { "id": "dup", "cap": "kv.get" }
        ]
    }))?;
    assert!(parse_wants(&dup_id).is_err());

    // Serialized args exceeding MAX_ARGS_BYTES fails.
    let big_args = serde_json::to_string(&serde_json::json!({
        "requests": [{
            "id": "big-args",
            "cap": "kv.set",
            "args": { "payload": "x".repeat(MAX_ARGS_BYTES) }
        }]
    }))?;
    assert!(parse_wants(&big_args).is_err());
    Ok(())
}

#[test]
fn section2_2_http_request_ws_connect_and_net_limits() {
    // http.request (http_request.rs)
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

    // ws.connect & net.* (ws_connect.rs)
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
