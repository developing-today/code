//! Contract tests for `WANTS_PROTOCOL.md` section 4f: `ws.connect`, `ws.send`,
//! `ws.close`, `net.connect`, `net.send`, and `net.close` wire validation,
//! allowlist matching, subprotocol negotiation, and catalog registration.
//!
//! Refs #20792, #20785, #28216.
//!
//! ABI.md drift audit (Run 20270101-121333, base 3b33e13af2aa):
//! Pure Rust `id-caps` contract test suite for `WANTS_PROTOCOL.md` §4f
//! (`ws.*` / `net.*` validation); no `extern "C"`, `#[no_mangle]`, or Roc
//! host/WASM linear-memory FFI surface is exercised or exposed here.
//! Verified against `pkgs/id/examples/roc-world/ABI.md`,
//! `pkgs/id/examples/roc-world/platform.roc`,
//! `pkgs/id/examples/roc-web-wasm/ABI.md`,
//! `pkgs/id/examples/roc-web-wasm/platform.roc`, and
//! `pkgs/id/examples/roc-stdio/platform.roc` (0 ABI drift; Refs #20792, #20785).

use id_caps::world_caps::{CapError, DefaultCeiling, PROVIDER_REGISTRY, ProviderKind};
use id_caps::ws_connect::{
    DEFAULT_WS_CLIENT_MESSAGE_BYTES, DEFAULT_WS_IDLE_TIMEOUT_MS, MAX_NET_SEND_BYTES,
    MAX_WS_CLIENT_MESSAGE_BYTES, MAX_WS_CONNECT_PROTOCOLS, MAX_WS_IDLE_TIMEOUT_MS,
    MAX_WS_PROTOCOL_BYTES, MIN_WS_IDLE_TIMEOUT_MS, NET_CLOSE_CAP, NET_SEND_CAP, NetProtocol,
    WS_CLOSE_CAP, WS_CONNECT_CAP, WS_SEND_CAP, WsPayload, check_negotiated_protocol,
    net_entry_admits, validate_net_close, validate_net_connect, validate_net_send,
    validate_ws_close, validate_ws_connect, validate_ws_send, validate_ws_url, ws_entry_admits,
};
use proptest::prelude::*;
use serde_json::json;

#[test]
fn ws_and_net_capabilities_are_registered_as_excluded_requests() {
    for cap in [
        WS_CONNECT_CAP,
        WS_SEND_CAP,
        WS_CLOSE_CAP,
        "net.connect",
        NET_SEND_CAP,
        NET_CLOSE_CAP,
    ] {
        let manifest = PROVIDER_REGISTRY.get(cap);
        assert!(manifest.is_some(), "missing manifest for '{cap}'");
        if let Some(entry) = manifest {
            assert_eq!(entry.kind, ProviderKind::Request);
            assert_eq!(entry.default_ceiling, DefaultCeiling::Excluded);
        }
    }
}

#[test]
fn validate_ws_connect_applies_defaults_and_enforces_all_refusal_reasons() -> Result<(), String> {
    let default_conn = validate_ws_connect(&json!({ "url": "wss://Example.COM/socket" }))
        .map_err(|err| format!("expected valid default ws.connect: {err:?}"))?;
    assert_eq!(default_conn.host, "example.com");
    assert!(default_conn.protocols.is_empty());
    assert_eq!(
        default_conn.max_message_bytes,
        DEFAULT_WS_CLIENT_MESSAGE_BYTES
    );
    assert_eq!(default_conn.idle_timeout_ms, DEFAULT_WS_IDLE_TIMEOUT_MS);

    // Case-distinct subprotocols are distinct per RFC 6455 §11.3.4.
    let cased = validate_ws_connect(&json!({
        "url": "ws://example.com/feed",
        "protocols": ["Chat", "chat"],
        "max_message_bytes": 1,
        "idle_timeout_ms": MIN_WS_IDLE_TIMEOUT_MS,
    }))
    .map_err(|err| format!("expected valid cased subprotocols: {err:?}"))?;
    assert_eq!(cased.protocols, vec!["Chat".to_owned(), "chat".to_owned()]);
    assert_eq!(cased.max_message_bytes, 1);
    assert_eq!(cased.idle_timeout_ms, MIN_WS_IDLE_TIMEOUT_MS);

    let max_conn = validate_ws_connect(&json!({
        "url": "wss://example.com/",
        "max_message_bytes": MAX_WS_CLIENT_MESSAGE_BYTES,
        "idle_timeout_ms": MAX_WS_IDLE_TIMEOUT_MS,
    }))
    .map_err(|err| format!("expected valid ceiling bounds: {err:?}"))?;
    assert_eq!(max_conn.max_message_bytes, MAX_WS_CLIENT_MESSAGE_BYTES);
    assert_eq!(max_conn.idle_timeout_ms, MAX_WS_IDLE_TIMEOUT_MS);

    let too_many_protocols: Vec<String> = (0..=MAX_WS_CONNECT_PROTOCOLS)
        .map(|i| format!("p{i}"))
        .collect();
    let overlong_protocol = "a".repeat(MAX_WS_PROTOCOL_BYTES + 1);

    let invalid_cases = [
        (
            json!({ "url": "wss://example.com/", "extra": true }),
            "malformed_args",
        ),
        (json!({ "url": "" }), "malformed_url"),
        (json!({ "url": "https://example.com/" }), "malformed_url"),
        (
            json!({ "url": "wss://user:pass@example.com/" }),
            "malformed_url",
        ),
        (
            json!({ "url": "wss://example.com/path#frag" }),
            "malformed_url",
        ),
        (
            json!({ "url": "wss://example.com/", "protocols": too_many_protocols }),
            "too_many_protocols",
        ),
        (
            json!({ "url": "wss://example.com/", "protocols": [""] }),
            "protocol_invalid",
        ),
        (
            json!({ "url": "wss://example.com/", "protocols": ["bad space"] }),
            "protocol_invalid",
        ),
        (
            json!({ "url": "wss://example.com/", "protocols": [overlong_protocol] }),
            "protocol_invalid",
        ),
        (
            json!({ "url": "wss://example.com/", "protocols": ["v1", "v1"] }),
            "duplicate_protocol",
        ),
        (
            json!({ "url": "wss://example.com/", "max_message_bytes": 0 }),
            "message_cap_out_of_range",
        ),
        (
            json!({ "url": "wss://example.com/", "max_message_bytes": MAX_WS_CLIENT_MESSAGE_BYTES + 1 }),
            "message_cap_out_of_range",
        ),
        (
            json!({ "url": "wss://example.com/", "idle_timeout_ms": MIN_WS_IDLE_TIMEOUT_MS - 1 }),
            "idle_timeout_out_of_range",
        ),
        (
            json!({ "url": "wss://example.com/", "idle_timeout_ms": MAX_WS_IDLE_TIMEOUT_MS + 1 }),
            "idle_timeout_out_of_range",
        ),
    ];

    for (args, expected_reason) in invalid_cases {
        assert_eq!(
            validate_ws_connect(&args),
            Err(CapError::bad_args_with(expected_reason)),
            "unexpected outcome for {args}"
        );
    }

    assert_eq!(
        validate_ws_url("wss://Example.COM:8443/live"),
        Some("example.com".to_owned())
    );
    assert_eq!(validate_ws_url("http://example.com/"), None);

    Ok(())
}

#[test]
fn ws_allowlist_and_negotiated_protocol_rules_hold() {
    assert!(ws_entry_admits("example.com", "wss://example.com/ws"));
    assert!(ws_entry_admits("example.com:443", "wss://example.com/ws"));
    assert!(!ws_entry_admits("example.com:80", "wss://example.com/ws"));

    assert!(ws_entry_admits("example.com", "ws://example.com/ws"));
    assert!(ws_entry_admits("example.com:80", "ws://example.com/ws"));
    assert!(!ws_entry_admits("example.com:443", "ws://example.com/ws"));
    assert!(!ws_entry_admits("example.com", "https://example.com/ws"));

    let offered = vec!["chat.v1".to_owned(), "chat.v2".to_owned()];
    assert_eq!(check_negotiated_protocol(&offered, None), Ok(None));
    assert_eq!(
        check_negotiated_protocol(&offered, Some("chat.v2")),
        Ok(Some("chat.v2".to_owned()))
    );
    assert_eq!(
        check_negotiated_protocol(&offered, Some("chat.v3")),
        Err(CapError::failed_with("protocol_not_offered"))
    );
    assert_eq!(
        check_negotiated_protocol(&[], Some("chat.v1")),
        Err(CapError::failed_with("protocol_not_offered"))
    );
}

#[test]
fn validate_ws_send_and_close_enforce_xor_payload_and_size_caps() -> Result<(), String> {
    let text_send = validate_ws_send(&json!({ "socket": 7, "text": "hello" }))
        .map_err(|err| format!("expected valid text ws.send: {err:?}"))?;
    assert_eq!(text_send.socket, 7);
    assert_eq!(text_send.payload, WsPayload::Text("hello".to_owned()));

    let bin_send = validate_ws_send(&json!({ "socket": 8, "data": "AQID" }))
        .map_err(|err| format!("expected valid base64 ws.send: {err:?}"))?;
    assert_eq!(bin_send.socket, 8);
    assert_eq!(bin_send.payload, WsPayload::Base64("AQID".to_owned()));

    assert_eq!(
        validate_ws_send(&json!({ "socket": 1 })),
        Err(CapError::bad_args_with("one_of_text_or_data"))
    );
    assert_eq!(
        validate_ws_send(&json!({ "socket": 1, "text": "a", "data": "AQ==" })),
        Err(CapError::bad_args_with("one_of_text_or_data"))
    );
    assert_eq!(
        validate_ws_send(&json!({ "socket": 1, "text": "a", "extra": 1 })),
        Err(CapError::bad_args_with("malformed_args"))
    );

    let oversize_text = "x".repeat(
        usize::try_from(MAX_WS_CLIENT_MESSAGE_BYTES)
            .map_err(|err| format!("u32->usize conversion failed: {err}"))?
            + 1,
    );
    assert_eq!(
        validate_ws_send(&json!({ "socket": 1, "text": oversize_text })),
        Err(CapError::bad_args_with("message_too_large"))
    );

    assert_eq!(validate_ws_close(&json!({ "socket": 42 })), Ok(42));
    assert_eq!(
        validate_ws_close(&json!({ "socket": 42, "extra": true })),
        Err(CapError::bad_args_with("malformed_args"))
    );

    Ok(())
}

#[test]
fn validate_net_connect_send_close_and_allowlist_require_explicit_port() -> Result<(), String> {
    let tls = validate_net_connect(&json!({ "host": "Example.COM", "port": 6697 }))
        .map_err(|err| format!("expected valid default tls net.connect: {err:?}"))?;
    assert_eq!(tls.host, "example.com");
    assert_eq!(tls.port, 6697);
    assert_eq!(tls.protocol, NetProtocol::Tls);
    assert_eq!(tls.entry, "example.com:6697");

    assert!(net_entry_admits("example.com:6697", &tls));
    assert!(!net_entry_admits("example.com", &tls));
    assert!(!net_entry_admits("example.com:6667", &tls));

    let ipv6_tcp = validate_net_connect(&json!({
        "host": "[::1]",
        "port": 8080,
        "protocol": "tcp",
    }))
    .map_err(|err| format!("expected valid ipv6 tcp net.connect: {err:?}"))?;
    assert_eq!(ipv6_tcp.host, "::1");
    assert_eq!(ipv6_tcp.entry, "[::1]:8080");
    assert_eq!(ipv6_tcp.protocol, NetProtocol::Tcp);
    assert!(net_entry_admits("[::1]:8080", &ipv6_tcp));

    for (args, expected_reason) in [
        (
            json!({ "host": "example.com", "port": 443, "extra": 1 }),
            "malformed_args",
        ),
        (json!({ "host": "example.com", "port": 0 }), "port_invalid"),
        (
            json!({ "host": "example.com", "port": 70000 }),
            "port_invalid",
        ),
        (
            json!({ "host": "example.com", "port": 443, "protocol": "udp" }),
            "protocol_not_allowed",
        ),
        (json!({ "host": "", "port": 443 }), "host_invalid"),
    ] {
        assert_eq!(
            validate_net_connect(&args),
            Err(CapError::bad_args_with(expected_reason)),
            "unexpected net.connect outcome for {args}"
        );
    }

    assert_eq!(
        validate_net_send(&json!({ "socket": 3, "data": "AQID" })),
        Ok((3, "AQID".to_owned()))
    );
    let oversize_b64 = "A".repeat((MAX_NET_SEND_BYTES / 3 + 2) * 4);
    assert_eq!(
        validate_net_send(&json!({ "socket": 3, "data": oversize_b64 })),
        Err(CapError::bad_args_with("message_too_large"))
    );
    assert_eq!(validate_net_close(&json!({ "socket": 9 })), Ok(9));

    Ok(())
}

proptest! {
    #[test]
    fn valid_ws_connect_bounds_roundtrip_verbatim(
        max_message_bytes in 1_u32..=MAX_WS_CLIENT_MESSAGE_BYTES,
        idle_timeout_ms in MIN_WS_IDLE_TIMEOUT_MS..=MAX_WS_IDLE_TIMEOUT_MS,
    ) {
        let parsed = validate_ws_connect(&json!({
            "url": "wss://example.com/stream",
            "max_message_bytes": max_message_bytes,
            "idle_timeout_ms": idle_timeout_ms,
        }));
        prop_assert!(parsed.is_ok());
        if let Ok(conn) = parsed {
            prop_assert_eq!(conn.max_message_bytes, max_message_bytes);
            prop_assert_eq!(conn.idle_timeout_ms, idle_timeout_ms);
        }
    }

    #[test]
    fn net_connect_any_nonzero_port_requires_port_in_allowlist(
        port in 1_u16..=u16::MAX,
    ) {
        let parsed = validate_net_connect(&json!({
            "host": "example.com",
            "port": u32::from(port),
        }));
        prop_assert!(parsed.is_ok());
        if let Ok(target) = parsed {
            prop_assert_eq!(target.port, port);
            prop_assert!(net_entry_admits(&format!("example.com:{port}"), &target), "condition must hold");
            prop_assert!(!net_entry_admits("example.com", &target));
        }
    }
}
