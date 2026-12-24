//! Cross-module property-based tests for `http_fetch_url`, `http_request`,
//! and `ws_connect` (`20261224-150712z`, Refs #4403, Refs #25105).

use std::collections::BTreeMap;

use id_caps::http_fetch_url::{
    HttpFetchSource, http_fetch_entry_admits, http_fetch_source_admits, normalize_http_fetch_host,
    validate_http_fetch_entry, validate_http_fetch_url,
};
use id_caps::http_request::{
    HostHeaderBinding, HttpMethod, MAX_HTTP_REQUEST_BODY_BYTES, SAFE_REQUEST_HEADERS,
    SAFE_RESPONSE_HEADERS, bindings_for, filter_response_headers, validate_host_header_bindings,
    validate_http_request,
};
use id_caps::ws_connect::{
    DEFAULT_WS_CLIENT_MESSAGE_BYTES, DEFAULT_WS_IDLE_TIMEOUT_MS, MAX_NET_SEND_BYTES,
    MAX_WS_CLIENT_MESSAGE_BYTES, MAX_WS_IDLE_TIMEOUT_MS, MIN_WS_IDLE_TIMEOUT_MS, NetProtocol,
    WsPayload, check_negotiated_protocol, net_entry_admits, validate_net_close,
    validate_net_connect, validate_net_send, validate_ws_close, validate_ws_connect,
    validate_ws_send, validate_ws_url, ws_entry_admits,
};
use proptest::prelude::*;

fn arb_host() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9-]{0,10}\\.[a-z]{2,6}"
}

fn arb_secret() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9._-]{1,15}"
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn prop_http_and_ws_entry_admission_agree_across_twin_schemes(
        host in arb_host(),
        port in 1024u16..=65000u16,
        use_tls in any::<bool>(),
        trailing_dot in any::<bool>(),
    ) {
        let entry_host = if trailing_dot {
            format!("{}.", host.to_ascii_uppercase())
        } else {
            host.to_ascii_uppercase()
        };
        let canonical_entry = validate_http_fetch_entry(&entry_host);
        prop_assert_eq!(canonical_entry.ok(), Some(normalize_http_fetch_host(&host)));

        let http_scheme = if use_tls { "https" } else { "http" };
        let ws_scheme = if use_tls { "wss" } else { "ws" };
        let http_url = format!("{http_scheme}://{host}/api/v1");
        let ws_url = format!("{ws_scheme}://{host}/api/v1");

        prop_assert_eq!(validate_http_fetch_url(&http_url).ok(), Some(host.clone()));
        prop_assert_eq!(validate_ws_url(&ws_url), Some(host.clone()));

        let source = HttpFetchSource {
            entry: entry_host.clone(),
            capture_lifetime_ms: Some(60_000),
        };
        prop_assert!(http_fetch_source_admits(&source, &http_url));
        prop_assert!(http_fetch_entry_admits(&entry_host, &http_url));
        prop_assert!(ws_entry_admits(&entry_host, &ws_url));

        // Non-default port must NOT be admitted by bare-host entry.
        let non_default_http = format!("{http_scheme}://{host}:{port}/api/v1");
        let non_default_ws = format!("{ws_scheme}://{host}:{port}/api/v1");
        prop_assert!(!http_fetch_entry_admits(&entry_host, &non_default_http));
        prop_assert!(!ws_entry_admits(&entry_host, &non_default_ws));

        // Explicit host:port entry admits only that port.
        let port_entry = format!("{host}:{port}");
        prop_assert!(http_fetch_entry_admits(&port_entry, &non_default_http));
        prop_assert!(ws_entry_admits(&port_entry, &non_default_ws));
        prop_assert!(!http_fetch_entry_admits(&port_entry, &http_url));
        prop_assert!(!ws_entry_admits(&port_entry, &ws_url));

        // Credentials and fragments are rejected fail-closed.
        let cred_http = format!("{http_scheme}://user:pass@{host}/");
        let frag_ws = format!("{ws_scheme}://{host}/#frag");
        prop_assert!(validate_http_fetch_url(&cred_http).is_err());
        prop_assert!(validate_ws_url(&frag_ws).is_none());
        prop_assert!(!ws_entry_admits(&entry_host, &frag_ws));
    }

    #[test]
    fn prop_http_request_and_host_bindings_enforce_method_body_and_secret_rules(
        host in arb_host(),
        other_host in arb_host(),
        secret in arb_secret(),
        method_idx in 0usize..5usize,
        body_len in 0usize..=64usize,
    ) {
        let methods = [
            HttpMethod::Get,
            HttpMethod::Post,
            HttpMethod::Put,
            HttpMethod::Patch,
            HttpMethod::Delete,
        ];
        let method = methods[method_idx];
        prop_assert_eq!(HttpMethod::parse(method.as_str()).ok(), Some(method));
        prop_assert_eq!(
            HttpMethod::parse(&method.as_str().to_ascii_lowercase()).ok(),
            Some(method)
        );
        prop_assert_eq!(method.allows_body(), !matches!(method, HttpMethod::Get));
        prop_assert_eq!(
            method.idempotent(),
            !matches!(method, HttpMethod::Post | HttpMethod::Patch)
        );

        let url = format!("https://{host}/items");
        let body = "a".repeat(body_len);
        let args = serde_json::json!({
            "url": url,
            "method": method.as_str(),
            "headers": { (SAFE_REQUEST_HEADERS[0]): "application/json" },
            "body": body,
        });
        let req = validate_http_request(&args);
        if body_len > 0 && !method.allows_body() {
            prop_assert!(req.is_err());
        } else {
            prop_assert!(req.is_ok());
            if let Ok(parsed) = req {
                prop_assert_eq!(parsed.host, host.clone());
                prop_assert_eq!(parsed.method, method);
                prop_assert_eq!(parsed.body.len(), body_len);
            }
        }

        // Oversized POST body is rejected.
        let oversized = serde_json::json!({
            "url": format!("https://{host}/upload"),
            "method": "POST",
            "body": "x".repeat(MAX_HTTP_REQUEST_BODY_BYTES + 1),
        });
        prop_assert!(validate_http_request(&oversized).is_err());

        // Host header binding applies only to its exact admitted host.
        let binding = HostHeaderBinding {
            entry: host.clone(),
            header: "X-Api-Key".to_owned(),
            secret,
        };
        let checked = validate_host_header_bindings(&[binding]);
        prop_assert!(checked.is_ok());
        if let Ok(list) = checked {
            let matched = bindings_for(&list, &format!("https://{host}/v1"));
            prop_assert_eq!(matched.len(), 1);
            prop_assert_eq!(matched[0].header.as_str(), "x-api-key");
            if other_host != host {
                let unmatched = bindings_for(&list, &format!("https://{other_host}/v1"));
                prop_assert!(unmatched.is_empty());
            }
        }

        // Response header filter keeps only SAFE_RESPONSE_HEADERS.
        let safe_name = SAFE_RESPONSE_HEADERS[0];
        let raw_headers = [
            (safe_name, b"ok-value".as_slice()),
            ("x-internal-secret", b"leaked".as_slice()),
        ];
        let filtered: BTreeMap<String, String> = filter_response_headers(raw_headers);
        prop_assert_eq!(filtered.get(safe_name).map(String::as_str), Some("ok-value"));
        prop_assert!(!filtered.contains_key("x-internal-secret"));
    }

    #[test]
    fn prop_ws_and_net_connect_bounds_and_protocol_negotiation(
        host in arb_host(),
        port in 1u16..=65535u16,
        socket in any::<u64>(),
        msg_cap in 1u32..=MAX_WS_CLIENT_MESSAGE_BYTES,
        idle_ms in MIN_WS_IDLE_TIMEOUT_MS..=MAX_WS_IDLE_TIMEOUT_MS,
        use_tcp in any::<bool>(),
    ) {
        let ws_args = serde_json::json!({
            "url": format!("wss://{host}/stream"),
            "protocols": ["chat.v1", "chat.v2"],
            "max_message_bytes": msg_cap,
            "idle_timeout_ms": idle_ms,
        });
        let ws_res = validate_ws_connect(&ws_args);
        prop_assert!(ws_res.is_ok());
        if let Ok(ws) = ws_res {
            prop_assert_eq!(ws.host, host.clone());
            prop_assert_eq!(ws.max_message_bytes, msg_cap);
            prop_assert_eq!(ws.idle_timeout_ms, idle_ms);
            prop_assert_eq!(
                check_negotiated_protocol(&ws.protocols, Some("chat.v1")).ok(),
                Some(Some("chat.v1".to_owned()))
            );
            prop_assert_eq!(check_negotiated_protocol(&ws.protocols, None).ok(), Some(None));
            prop_assert!(check_negotiated_protocol(&ws.protocols, Some("unoffered")).is_err());
        }

        // Defaults apply when optional fields are omitted.
        let default_ws = validate_ws_connect(&serde_json::json!({
            "url": format!("wss://{host}/default"),
        }));
        prop_assert!(default_ws.is_ok());
        if let Ok(ws) = default_ws {
            prop_assert_eq!(ws.max_message_bytes, DEFAULT_WS_CLIENT_MESSAGE_BYTES);
            prop_assert_eq!(ws.idle_timeout_ms, DEFAULT_WS_IDLE_TIMEOUT_MS);
        }

        // Out-of-range caps and idle timeouts fail closed.
        prop_assert!(validate_ws_connect(&serde_json::json!({
            "url": format!("wss://{host}/bad"),
            "max_message_bytes": 0,
        })).is_err(), "expected match");
        prop_assert!(validate_ws_connect(&serde_json::json!({
            "url": format!("wss://{host}/bad"),
            "idle_timeout_ms": MAX_WS_IDLE_TIMEOUT_MS + 1,
        })).is_err(), "expected match");

        // ws.send requires XOR of text or data.
        let send_text = validate_ws_send(&serde_json::json!({
            "socket": socket,
            "text": "hello",
        }));
        prop_assert!(matches!(send_text, Ok(ref s) if s.socket == socket && s.payload == WsPayload::Text("hello".to_owned())));
        prop_assert!(validate_ws_send(&serde_json::json!({
            "socket": socket,
            "text": "a",
            "data": "YQ==",
        })).is_err(), "expected match");
        prop_assert_eq!(validate_ws_close(&serde_json::json!({ "socket": socket })).ok(), Some(socket));

        // net.connect, net.send, net.close consistency.
        let proto = if use_tcp { "tcp" } else { "tls" };
        let net_res = validate_net_connect(&serde_json::json!({
            "host": host,
            "port": u32::from(port),
            "protocol": proto,
        }));
        prop_assert!(net_res.is_ok());
        if let Ok(target) = net_res {
            prop_assert_eq!(target.port, port);
            prop_assert_eq!(target.protocol, if use_tcp { NetProtocol::Tcp } else { NetProtocol::Tls });
            prop_assert!(net_entry_admits(&target.entry, &target));
        }
        prop_assert!(validate_net_connect(&serde_json::json!({
            "host": host,
            "port": 0,
        })).is_err(), "expected match");

        prop_assert_eq!(
            validate_net_send(&serde_json::json!({ "socket": socket, "data": "AQID" })).ok(),
            Some((socket, "AQID".to_owned()))
        );
        let too_big_b64 = "A".repeat(((MAX_NET_SEND_BYTES / 3) + 2) * 4);
        prop_assert!(validate_net_send(&serde_json::json!({
            "socket": socket,
            "data": too_big_b64,
        })).is_err(), "expected match");
        prop_assert_eq!(validate_net_close(&serde_json::json!({ "socket": socket })).ok(), Some(socket));
    }
}
