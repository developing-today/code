//! Contract tests for `WANTS_PROTOCOL.md` §2 (`## 2. Enforced Limits`):
//! exact boundary corners and diagnostic precedence for `ws.connect`,
//! `ws.send`, `ws.close`, `net.connect`, `net.send`, and `net.close`
//! in `id_caps::ws_connect`.
//!
//! Refs #20792, #20785, #21547, #28216.

use id_caps::world_caps::{CapError, MAX_HTTP_FETCH_URL_BYTES};
use id_caps::ws_connect::{
    MAX_NET_SEND_BYTES, MAX_WS_CLIENT_MESSAGE_BYTES, MAX_WS_CONNECT_PROTOCOLS,
    MAX_WS_IDLE_TIMEOUT_MS, MAX_WS_PROTOCOL_BYTES, MIN_WS_IDLE_TIMEOUT_MS, NetProtocol, WsPayload,
    net_entry_admits, validate_net_close, validate_net_connect, validate_net_send,
    validate_ws_connect, validate_ws_send, validate_ws_url, ws_entry_admits,
};
use serde_json::json;

fn ws_url_of_len(prefix: &str, total_len: usize) -> Result<String, String> {
    if total_len < prefix.len() {
        return Err(format!(
            "target length {total_len} is shorter than prefix length {}",
            prefix.len()
        ));
    }
    Ok(format!("{prefix}{}", "a".repeat(total_len - prefix.len())))
}

#[test]
fn validate_ws_url_and_allowlist_enforce_exact_2048_byte_ceiling_and_reject_userinfo_or_fragment()
-> Result<(), String> {
    let exact_url = ws_url_of_len("wss://example.com/", MAX_HTTP_FETCH_URL_BYTES)?;
    assert_eq!(exact_url.len(), MAX_HTTP_FETCH_URL_BYTES);
    assert_eq!(
        validate_ws_url(&exact_url),
        Some(String::from("example.com"))
    );
    // Entry admission matches the URL as its https twin (ws_connect.rs
    // ws_entry_admits), and the twin's scheme is two bytes longer, so the
    // largest wss URL an entry admits is MAX_HTTP_FETCH_URL_BYTES - 2.
    let admitted_url = ws_url_of_len("wss://example.com/", MAX_HTTP_FETCH_URL_BYTES - 2)?;
    assert!(ws_entry_admits("example.com", &admitted_url));
    assert!(ws_entry_admits("example.com:443", &admitted_url));
    assert!(!ws_entry_admits("example.com", &exact_url));

    let over_url = ws_url_of_len("wss://example.com/", MAX_HTTP_FETCH_URL_BYTES + 1)?;
    assert_eq!(over_url.len(), MAX_HTTP_FETCH_URL_BYTES + 1);
    assert_eq!(validate_ws_url(&over_url), None);
    assert!(!ws_entry_admits("example.com", &over_url));

    // Userinfo (username-only or password-only) and empty fragments are refused.
    for rejected in [
        "ws://user@example.com/",
        "ws://:pass@example.com/",
        "wss://example.com/#",
        "wss://example.com/path#section",
        "http://example.com/",
        "https://example.com/",
    ] {
        assert_eq!(
            validate_ws_url(rejected),
            None,
            "expected validate_ws_url to reject {rejected}"
        );
        assert!(
            !ws_entry_admits("example.com", rejected),
            "expected ws_entry_admits to reject {rejected}"
        );
    }

    // Bracketed IPv6 hosts normalize to lowercase and match explicit-port allowlist entries.
    let ipv6_url = "wss://[2001:DB8::1]:8443/live";
    assert_eq!(
        validate_ws_url(ipv6_url),
        Some(String::from("[2001:db8::1]"))
    );
    assert!(ws_entry_admits("[2001:DB8::1]:8443", ipv6_url));
    assert!(!ws_entry_admits("[2001:DB8::1]", ipv6_url));

    Ok(())
}

#[test]
fn validate_ws_connect_diagnostic_precedence_and_rfc9110_token_boundaries() -> Result<(), String> {
    let over_url = ws_url_of_len("wss://example.com/", MAX_HTTP_FETCH_URL_BYTES + 1)?;
    let too_many_protocols: Vec<String> = (0..=MAX_WS_CONNECT_PROTOCOLS)
        .map(|i| format!("p{i}"))
        .collect();

    // 1. malformed_args (unknown field) beats malformed_url, too_many_protocols, and range errors.
    assert_eq!(
        validate_ws_connect(&json!({
            "url": over_url,
            "protocols": too_many_protocols,
            "max_message_bytes": 0,
            "idle_timeout_ms": 0,
            "unknown": true,
        })),
        Err(CapError::bad_args_with("malformed_args"))
    );

    // 2. malformed_url (2049-byte URL) beats too_many_protocols and range errors.
    assert_eq!(
        validate_ws_connect(&json!({
            "url": over_url,
            "protocols": too_many_protocols,
            "max_message_bytes": 0,
            "idle_timeout_ms": 0,
        })),
        Err(CapError::bad_args_with("malformed_url"))
    );

    // 3. too_many_protocols beats protocol_invalid and duplicate_protocol.
    let mut over_cap_with_invalid = vec![String::new(), String::from("dup"), String::from("dup")];
    while over_cap_with_invalid.len() <= MAX_WS_CONNECT_PROTOCOLS {
        over_cap_with_invalid.push(format!("p{}", over_cap_with_invalid.len()));
    }
    assert_eq!(
        validate_ws_connect(&json!({
            "url": "wss://example.com/ws",
            "protocols": over_cap_with_invalid,
            "max_message_bytes": 0,
        })),
        Err(CapError::bad_args_with("too_many_protocols"))
    );

    // 4. protocol_invalid beats duplicate_protocol when invalid precedes duplicate.
    assert_eq!(
        validate_ws_connect(&json!({
            "url": "wss://example.com/ws",
            "protocols": ["bad/proto", "dup", "dup"],
            "max_message_bytes": 0,
        })),
        Err(CapError::bad_args_with("protocol_invalid"))
    );

    // 5. message_cap_out_of_range beats idle_timeout_out_of_range.
    assert_eq!(
        validate_ws_connect(&json!({
            "url": "wss://example.com/ws",
            "max_message_bytes": 0,
            "idle_timeout_ms": MIN_WS_IDLE_TIMEOUT_MS - 1,
        })),
        Err(CapError::bad_args_with("message_cap_out_of_range"))
    );
    assert_eq!(
        validate_ws_connect(&json!({
            "url": "wss://example.com/ws",
            "max_message_bytes": MAX_WS_CLIENT_MESSAGE_BYTES + 1,
            "idle_timeout_ms": MAX_WS_IDLE_TIMEOUT_MS + 1,
        })),
        Err(CapError::bad_args_with("message_cap_out_of_range"))
    );

    // Exact MAX_WS_CONNECT_PROTOCOLS count and MAX_WS_PROTOCOL_BYTES token with RFC 9110 tchars.
    let tchar_prefix = "!#$%&'*+-.^_`|~";
    let exact_tchar_token = format!(
        "{tchar_prefix}{}",
        "x".repeat(MAX_WS_PROTOCOL_BYTES - tchar_prefix.len())
    );
    assert_eq!(exact_tchar_token.len(), MAX_WS_PROTOCOL_BYTES);
    let mut max_protocols = vec![exact_tchar_token.clone()];
    for idx in 1..MAX_WS_CONNECT_PROTOCOLS {
        max_protocols.push(format!("proto-{idx}"));
    }
    let ok = validate_ws_connect(&json!({
        "url": "wss://example.com/ws",
        "protocols": max_protocols,
    }))
    .map_err(|err| format!("expected max-count and max-len tchar protocols to pass: {err:?}"))?;
    assert_eq!(ok.protocols.len(), MAX_WS_CONNECT_PROTOCOLS);

    // RFC 9110 delimiters must be rejected as protocol_invalid.
    for bad_token in ["a(b)", "a/b", "a:b", "a;b", "a=b", "a,b"] {
        assert_eq!(
            validate_ws_connect(&json!({
                "url": "wss://example.com/ws",
                "protocols": [bad_token],
            })),
            Err(CapError::bad_args_with("protocol_invalid")),
            "expected delimiter token {bad_token} to be rejected"
        );
    }

    Ok(())
}

#[test]
fn validate_net_connect_diagnostic_precedence_and_port_ipv6_boundaries() -> Result<(), String> {
    // 1. malformed_args beats port_invalid, protocol_not_allowed, and host_invalid.
    assert_eq!(
        validate_net_connect(&json!({
            "host": "",
            "port": 0,
            "protocol": "udp",
            "extra": 1,
        })),
        Err(CapError::bad_args_with("malformed_args"))
    );

    // 2. port_invalid beats protocol_not_allowed and host_invalid.
    for bad_port in [0_u32, 65_536_u32] {
        assert_eq!(
            validate_net_connect(&json!({
                "host": "",
                "port": bad_port,
                "protocol": "udp",
            })),
            Err(CapError::bad_args_with("port_invalid"))
        );
    }

    // 3. protocol_not_allowed (case-sensitive) beats host_invalid.
    for bad_proto in ["udp", "TLS", "TCP", ""] {
        assert_eq!(
            validate_net_connect(&json!({
                "host": "",
                "port": 443,
                "protocol": bad_proto,
            })),
            Err(CapError::bad_args_with("protocol_not_allowed")),
            "expected protocol {bad_proto:?} to fail with protocol_not_allowed"
        );
    }

    // Exact inclusive u16 port boundaries: 1 and 65535.
    let low_port = validate_net_connect(&json!({ "host": "Example.COM", "port": 1 }))
        .map_err(|err| format!("expected port 1 to pass: {err:?}"))?;
    assert_eq!(low_port.port, 1);
    assert_eq!(low_port.entry, "example.com:1");
    assert_eq!(low_port.protocol, NetProtocol::Tls);

    let high_port = validate_net_connect(&json!({
        "host": "example.com",
        "port": 65_535,
        "protocol": "tcp",
    }))
    .map_err(|err| format!("expected port 65535 to pass: {err:?}"))?;
    assert_eq!(high_port.port, 65_535);
    assert_eq!(high_port.entry, "example.com:65535");
    assert_eq!(high_port.protocol, NetProtocol::Tcp);

    // Bracketed and unbracketed IPv6 inputs normalize identically.
    let bare_v6 = validate_net_connect(&json!({ "host": "2001:DB8::1", "port": 443 }))
        .map_err(|err| format!("expected bare IPv6 to pass: {err:?}"))?;
    let bracket_v6 = validate_net_connect(&json!({ "host": "[2001:DB8::1]", "port": 443 }))
        .map_err(|err| format!("expected bracketed IPv6 to pass: {err:?}"))?;
    assert_eq!(bare_v6, bracket_v6);
    assert_eq!(bare_v6.host, "2001:db8::1");
    assert_eq!(bare_v6.entry, "[2001:db8::1]:443");

    assert!(net_entry_admits("[2001:DB8::1]:443", &bare_v6));
    assert!(!net_entry_admits("[2001:db8::1]", &bare_v6));
    assert!(!net_entry_admits("2001:db8::1", &bare_v6));
    assert!(!net_entry_admits("", &bare_v6));

    // Malformed hosts (empty, embedded port, non-IPv6 colon, whitespace, wildcard) fail host_invalid.
    for bad_host in [
        "",
        "example.com:443",
        "not:an:ipv6",
        "bad host",
        "*.example.com",
    ] {
        assert_eq!(
            validate_net_connect(&json!({ "host": bad_host, "port": 443 })),
            Err(CapError::bad_args_with("host_invalid")),
            "expected host {bad_host:?} to fail with host_invalid"
        );
    }

    Ok(())
}

#[test]
fn validate_ws_send_net_send_and_net_close_exact_ceilings_and_precedence() -> Result<(), String> {
    let ws_cap = usize::try_from(MAX_WS_CLIENT_MESSAGE_BYTES)
        .map_err(|err| format!("MAX_WS_CLIENT_MESSAGE_BYTES conversion failed: {err}"))?;

    // ws.send precedence: malformed_args > one_of_text_or_data > message_too_large.
    assert_eq!(
        validate_ws_send(&json!({ "socket": 1, "extra": true })),
        Err(CapError::bad_args_with("malformed_args"))
    );
    let oversize_text = "x".repeat(ws_cap + 1);
    assert_eq!(
        validate_ws_send(&json!({ "socket": 1, "text": oversize_text, "data": "YQ==" })),
        Err(CapError::bad_args_with("one_of_text_or_data"))
    );

    // ws.send exact text ceiling: ws_cap passes, ws_cap + 1 fails.
    let exact_text = "x".repeat(ws_cap);
    let sent_text =
        validate_ws_send(&json!({ "socket": 9, "text": exact_text })).map_err(|err| {
            format!("expected exact MAX_WS_CLIENT_MESSAGE_BYTES text to pass: {err:?}")
        })?;
    assert_eq!(sent_text.socket, 9);
    assert!(matches!(sent_text.payload, WsPayload::Text(ref s) if s.len() == ws_cap));

    // ws.send exact base64 ceiling: data.len() / 4 * 3 <= ws_cap.
    let ws_b64_groups = ws_cap / 3;
    let ws_b64_max_len = ws_b64_groups * 4 + 3;
    let ws_b64_over_len = (ws_b64_groups + 1) * 4;
    let sent_bin = validate_ws_send(&json!({
        "socket": 10,
        "data": "A".repeat(ws_b64_max_len),
    }))
    .map_err(|err| format!("expected ws.send exact base64 ceiling to pass: {err:?}"))?;
    assert_eq!(sent_bin.socket, 10);
    assert!(matches!(sent_bin.payload, WsPayload::Base64(ref s) if s.len() == ws_b64_max_len));
    assert_eq!(
        validate_ws_send(&json!({
            "socket": 10,
            "data": "A".repeat(ws_b64_over_len),
        })),
        Err(CapError::bad_args_with("message_too_large"))
    );

    // net.send exact base64 ceiling: data.len() / 4 * 3 <= MAX_NET_SEND_BYTES.
    let net_b64_groups = MAX_NET_SEND_BYTES / 3;
    let net_b64_max_len = net_b64_groups * 4 + 3;
    let net_b64_over_len = (net_b64_groups + 1) * 4;
    let (net_sock, net_data) = validate_net_send(&json!({
        "socket": 11,
        "data": "B".repeat(net_b64_max_len),
    }))
    .map_err(|err| format!("expected net.send exact base64 ceiling to pass: {err:?}"))?;
    assert_eq!(net_sock, 11);
    assert_eq!(net_data.len(), net_b64_max_len);
    assert_eq!(
        validate_net_send(&json!({
            "socket": 11,
            "data": "B".repeat(net_b64_over_len),
        })),
        Err(CapError::bad_args_with("message_too_large"))
    );

    // net.close boundaries and malformed_args rejection.
    assert_eq!(validate_net_close(&json!({ "socket": 0 })), Ok(0));
    assert_eq!(
        validate_net_close(&json!({ "socket": u64::MAX })),
        Ok(u64::MAX)
    );
    assert_eq!(
        validate_net_close(&json!({})),
        Err(CapError::bad_args_with("malformed_args"))
    );
    assert_eq!(
        validate_net_close(&json!({ "socket": 1, "extra": true })),
        Err(CapError::bad_args_with("malformed_args"))
    );

    Ok(())
}
