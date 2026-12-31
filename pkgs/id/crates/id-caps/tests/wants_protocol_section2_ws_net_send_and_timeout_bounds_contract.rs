//! Contract tests locking Section 2.2 (`ws.connect`, `ws.send`, `net.send`,
//! and `net.*` limits, lines 155-162) of `pkgs/id/crates/id-caps/WANTS_PROTOCOL.md`
//! against `id_caps::ws_connect`:
//! - `MAX_WS_CONNECT_PROTOCOLS` (`8`), `MAX_WS_PROTOCOL_BYTES` (`64`)
//! - `DEFAULT_WS_CLIENT_MESSAGE_BYTES` (`65536`), `MAX_WS_CLIENT_MESSAGE_BYTES` (`1048576`)
//! - `MIN_WS_IDLE_TIMEOUT_MS` (`1000`), `DEFAULT_WS_IDLE_TIMEOUT_MS` (`60000`),
//!   `MAX_WS_IDLE_TIMEOUT_MS` (`300000`)
//! - `MAX_OUTBOUND_SOCKETS_PER_WORLD` (`8`), `MAX_NET_SEND_BYTES` (`65536`),
//!   `MAX_NET_READ_CHUNK_BYTES` (`16384`) and runtime validator enforcement.

use id_caps::ws_connect::{
    DEFAULT_WS_CLIENT_MESSAGE_BYTES, DEFAULT_WS_IDLE_TIMEOUT_MS, MAX_NET_READ_CHUNK_BYTES,
    MAX_NET_SEND_BYTES, MAX_OUTBOUND_SOCKETS_PER_WORLD, MAX_WS_CLIENT_MESSAGE_BYTES,
    MAX_WS_CONNECT_PROTOCOLS, MAX_WS_IDLE_TIMEOUT_MS, MAX_WS_PROTOCOL_BYTES,
    MIN_WS_IDLE_TIMEOUT_MS, validate_net_send, validate_ws_connect, validate_ws_send,
};
use serde_json::json;

#[test]
fn section2_ws_connect_defaults_and_protocol_limits_are_enforced() {
    assert_eq!(MAX_WS_CONNECT_PROTOCOLS, 8);
    assert_eq!(MAX_WS_PROTOCOL_BYTES, 64);
    assert_eq!(DEFAULT_WS_CLIENT_MESSAGE_BYTES, 65_536);
    assert_eq!(MAX_WS_CLIENT_MESSAGE_BYTES, 1_048_576);
    assert_eq!(MIN_WS_IDLE_TIMEOUT_MS, 1_000);
    assert_eq!(DEFAULT_WS_IDLE_TIMEOUT_MS, 60_000);
    assert_eq!(MAX_WS_IDLE_TIMEOUT_MS, 300_000);
    assert_eq!(MAX_OUTBOUND_SOCKETS_PER_WORLD, 8);

    let defaults = validate_ws_connect(&json!({"url": "wss://example.com/ws"}));
    assert!(defaults.is_ok());
    if let Ok(conn) = defaults {
        assert_eq!(conn.max_message_bytes, DEFAULT_WS_CLIENT_MESSAGE_BYTES);
        assert_eq!(conn.idle_timeout_ms, DEFAULT_WS_IDLE_TIMEOUT_MS);
    }

    let ok_protocols: Vec<String> = (0..MAX_WS_CONNECT_PROTOCOLS)
        .map(|i| format!("proto-{i}"))
        .collect();
    assert!(
        validate_ws_connect(&json!({"url": "wss://example.com/ws", "protocols": ok_protocols}))
            .is_ok()
    );

    let too_many_protocols: Vec<String> = (0..=MAX_WS_CONNECT_PROTOCOLS)
        .map(|i| format!("proto-{i}"))
        .collect();
    let err = validate_ws_connect(
        &json!({"url": "wss://example.com/ws", "protocols": too_many_protocols}),
    );
    assert!(err.is_err());
    if let Err(cap_err) = err {
        assert_eq!(
            cap_err.reason().map(String::as_str),
            Some("too_many_protocols")
        );
    }

    let proto_at_cap = "p".repeat(MAX_WS_PROTOCOL_BYTES);
    assert!(
        validate_ws_connect(&json!({"url": "wss://example.com/ws", "protocols": [proto_at_cap]}))
            .is_ok()
    );

    let proto_over_cap = "p".repeat(MAX_WS_PROTOCOL_BYTES + 1);
    let proto_err =
        validate_ws_connect(&json!({"url": "wss://example.com/ws", "protocols": [proto_over_cap]}));
    assert!(proto_err.is_err());
    if let Err(cap_err) = proto_err {
        assert_eq!(
            cap_err.reason().map(String::as_str),
            Some("protocol_invalid")
        );
    }
}

#[test]
fn section2_ws_message_cap_and_idle_timeout_boundaries_are_enforced() {
    for valid_cap in [
        1,
        DEFAULT_WS_CLIENT_MESSAGE_BYTES,
        MAX_WS_CLIENT_MESSAGE_BYTES,
    ] {
        assert!(
            validate_ws_connect(&json!({
                "url": "wss://example.com/ws",
                "max_message_bytes": valid_cap,
            }))
            .is_ok()
        );
    }

    for invalid_cap in [0, MAX_WS_CLIENT_MESSAGE_BYTES + 1] {
        let err = validate_ws_connect(&json!({
            "url": "wss://example.com/ws",
            "max_message_bytes": invalid_cap,
        }));
        assert!(err.is_err());
        if let Err(cap_err) = err {
            assert_eq!(
                cap_err.reason().map(String::as_str),
                Some("message_cap_out_of_range")
            );
        }
    }

    for valid_ms in [
        MIN_WS_IDLE_TIMEOUT_MS,
        DEFAULT_WS_IDLE_TIMEOUT_MS,
        MAX_WS_IDLE_TIMEOUT_MS,
    ] {
        assert!(
            validate_ws_connect(&json!({
                "url": "wss://example.com/ws",
                "idle_timeout_ms": valid_ms,
            }))
            .is_ok()
        );
    }

    for invalid_ms in [MIN_WS_IDLE_TIMEOUT_MS - 1, MAX_WS_IDLE_TIMEOUT_MS + 1] {
        let err = validate_ws_connect(&json!({
            "url": "wss://example.com/ws",
            "idle_timeout_ms": invalid_ms,
        }));
        assert!(err.is_err());
        if let Err(cap_err) = err {
            assert_eq!(
                cap_err.reason().map(String::as_str),
                Some("idle_timeout_out_of_range")
            );
        }
    }
}

#[test]
fn section2_ws_send_and_net_send_payload_caps_are_enforced() {
    assert_eq!(MAX_NET_SEND_BYTES, 65_536);
    assert_eq!(MAX_NET_READ_CHUNK_BYTES, 16_384);

    let ws_at_cap = "a".repeat(MAX_WS_CLIENT_MESSAGE_BYTES as usize);
    assert!(validate_ws_send(&json!({"socket": 1, "text": ws_at_cap})).is_ok());

    let ws_over_cap = "a".repeat(MAX_WS_CLIENT_MESSAGE_BYTES as usize + 1);
    let ws_err = validate_ws_send(&json!({"socket": 1, "text": ws_over_cap}));
    assert!(ws_err.is_err());
    if let Err(cap_err) = ws_err {
        assert_eq!(
            cap_err.reason().map(String::as_str),
            Some("message_too_large")
        );
    }

    let net_ok = "A".repeat((MAX_NET_SEND_BYTES / 3) * 4);
    assert!(validate_net_send(&json!({"socket": 1, "data": net_ok})).is_ok());

    let net_over = "A".repeat((MAX_NET_SEND_BYTES / 3 + 1) * 4);
    let net_err = validate_net_send(&json!({"socket": 1, "data": net_over}));
    assert!(net_err.is_err());
    if let Err(cap_err) = net_err {
        assert_eq!(
            cap_err.reason().map(String::as_str),
            Some("message_too_large")
        );
    }
}
