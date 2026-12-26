#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

//! Cross-module property-based tests for `ws_connect`, `http_request`, and
//! `http_fetch_url` (Refs #20785, Refs #4403).

use std::collections::BTreeMap;

use id_caps::http_fetch_url::{
    HttpFetchSource, http_fetch_entry_admits, http_fetch_source_admits, normalize_http_fetch_host,
    validate_http_fetch_entry, validate_http_fetch_url,
};
use id_caps::http_request::{
    HostHeaderBinding, HttpMethod, MAX_HTTP_REQUEST_BODY_BYTES,
    MAX_HTTP_RESPONSE_HEADER_VALUE_BYTES, SAFE_REQUEST_HEADERS, SAFE_RESPONSE_HEADERS,
    bindings_for, filter_response_headers, http_request_result_value,
    validate_host_header_bindings, validate_http_request,
};
use id_caps::world_caps::{MAX_EVENT_BYTES, result_event};
use id_caps::ws_connect::{
    DEFAULT_WS_CLIENT_MESSAGE_BYTES, DEFAULT_WS_IDLE_TIMEOUT_MS, MAX_NET_SEND_BYTES,
    MAX_WS_CLIENT_MESSAGE_BYTES, MAX_WS_CONNECT_PROTOCOLS, MAX_WS_IDLE_TIMEOUT_MS,
    MIN_WS_IDLE_TIMEOUT_MS, NetProtocol, WsPayload, check_negotiated_protocol, net_entry_admits,
    validate_net_close, validate_net_connect, validate_net_send, validate_ws_close,
    validate_ws_connect, validate_ws_send, validate_ws_url, ws_entry_admits,
};
use proptest::prelude::*;

fn dns_label_strategy() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9]{0,10}"
}

fn hostname_strategy() -> impl Strategy<Value = String> {
    (dns_label_strategy(), dns_label_strategy()).prop_map(|(a, b)| format!("{a}.{b}.example"))
}

fn non_default_port_strategy() -> impl Strategy<Value = u16> {
    (1024u16..=65000).prop_filter("non-default port", |&p| p != 80 && p != 443)
}

fn safe_header_value_strategy() -> impl Strategy<Value = String> {
    "[a-zA-Z0-9._:/;,=-]{1,32}"
}

fn secret_name_strategy() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9._-]{0,20}"
}

fn ws_protocol_token_strategy() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9._-]{0,14}"
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// 1. http_fetch_url normalization, entry validation, and exact host[:port] admission parity.
    #[test]
    fn http_fetch_host_normalization_and_entry_admits_port_parity(
        host in hostname_strategy(),
        other_host in hostname_strategy(),
        port in non_default_port_strategy(),
    ) {
        prop_assume!(host != other_host);

        let upper_fqdn = format!("{}.", host.to_ascii_uppercase());
        prop_assert_eq!(normalize_http_fetch_host(&upper_fqdn), host.clone());
        prop_assert_eq!(validate_http_fetch_entry(&upper_fqdn).expect("valid bare entry"), host.clone());

        let with_port = format!("{upper_fqdn}:{port}");
        prop_assert_eq!(
            validate_http_fetch_entry(&with_port).expect("valid host:port entry"),
            format!("{host}:{port}")
        );

        // Reject URLs, wildcards, whitespace, and invalid ports.
        prop_assert!(validate_http_fetch_entry(&format!("https://{host}")).is_err(), "condition must hold");
        prop_assert!(validate_http_fetch_entry(&format!("*.{host}")).is_err(), "condition must hold");
        prop_assert!(validate_http_fetch_entry(&format!("{host}:99999")).is_err(), "condition must hold");
        prop_assert!(validate_http_fetch_entry(&format!(" {host}")).is_err(), "condition must hold");

        // Bare entry admits default ports (80/443) only, never non-default ports or other hosts.
        let https_default = format!("https://{host}/path");
        let http_default = format!("http://{host}:80/path");
        let https_custom = format!("https://{host}:{port}/path");
        let cred_url = format!("https://user:pass@{host}/path");
        let ftp_url = format!("ftp://{host}/path");

        prop_assert_eq!(validate_http_fetch_url(&https_default).expect("valid https"), host.clone());
        prop_assert!(validate_http_fetch_url(&cred_url).is_err());
        prop_assert!(validate_http_fetch_url(&ftp_url).is_err());

        prop_assert!(http_fetch_entry_admits(&host, &https_default));
        prop_assert!(http_fetch_entry_admits(&host, &http_default));
        prop_assert!(!http_fetch_entry_admits(&host, &https_custom));
        prop_assert!(!http_fetch_entry_admits(&other_host, &https_default));
        prop_assert!(!http_fetch_entry_admits(&host, &cred_url));

        let src = HttpFetchSource {
            entry: format!("{host}:{port}"),
            capture_lifetime_ms: Some(5_000),
        };
        prop_assert!(http_fetch_source_admits(&src, &https_custom));
        prop_assert!(!http_fetch_source_admits(&src, &https_default));
    }

    /// 2. ws_entry_admits mirrors its HTTP twin and rejects fragments, credentials, and HTTP schemes.
    #[test]
    fn ws_entry_admits_mirrors_http_fetch_twin_and_rejects_fragments_creds(
        host in hostname_strategy(),
        port in non_default_port_strategy(),
    ) {
        let ws_def = format!("ws://{host}/sock");
        let wss_def = format!("wss://{host}/sock");
        let wss_port = format!("wss://{host}:{port}/sock");
        let http_def = format!("http://{host}/sock");
        let https_def = format!("https://{host}/sock");
        let https_port = format!("https://{host}:{port}/sock");

        prop_assert_eq!(validate_ws_url(&ws_def), Some(host.clone()));
        prop_assert_eq!(validate_ws_url(&wss_def), Some(host.clone()));
        prop_assert_eq!(validate_ws_url(&http_def), None);
        prop_assert_eq!(validate_ws_url(&format!("{wss_def}#frag")), None);
        prop_assert_eq!(validate_ws_url(&format!("wss://user:pass@{host}/sock")), None);

        // Twin parity for bare and explicit-port entries.
        let bare = host.as_str();
        let explicit = format!("{host}:{port}");
        prop_assert_eq!(ws_entry_admits(bare, &ws_def), http_fetch_entry_admits(bare, &http_def));
        prop_assert_eq!(ws_entry_admits(bare, &wss_def), http_fetch_entry_admits(bare, &https_def));
        prop_assert_eq!(ws_entry_admits(bare, &wss_port), http_fetch_entry_admits(bare, &https_port));
        prop_assert_eq!(ws_entry_admits(&explicit, &wss_port), http_fetch_entry_admits(&explicit, &https_port));
        prop_assert!(!ws_entry_admits(bare, &format!("{wss_def}#frag")), "condition must hold");
    }

    /// 3. validate_ws_connect enforces protocol, message-cap, and idle-timeout bounds plus negotiation.
    #[test]
    fn ws_connect_validation_bounds_protocols_and_negotiation(
        host in hostname_strategy(),
        proto_a in ws_protocol_token_strategy(),
        proto_b in ws_protocol_token_strategy(),
        max_msg in 1u32..=MAX_WS_CLIENT_MESSAGE_BYTES,
        idle_ms in MIN_WS_IDLE_TIMEOUT_MS..=MAX_WS_IDLE_TIMEOUT_MS,
    ) {
        prop_assume!(proto_a != proto_b);
        let url = format!("wss://{host}/ws");

        // Defaults when optional fields are omitted.
        let def_conn = validate_ws_connect(&serde_json::json!({ "url": url })).expect("defaults valid");
        prop_assert_eq!(def_conn.host, host.clone());
        prop_assert_eq!(def_conn.max_message_bytes, DEFAULT_WS_CLIENT_MESSAGE_BYTES);
        prop_assert_eq!(def_conn.idle_timeout_ms, DEFAULT_WS_IDLE_TIMEOUT_MS);

        // Explicit valid values.
        let conn = validate_ws_connect(&serde_json::json!({
            "url": url,
            "protocols": [proto_a, proto_b],
            "max_message_bytes": max_msg,
            "idle_timeout_ms": idle_ms,
        }))
        .expect("explicit ws.connect valid");
        prop_assert_eq!(conn.protocols.len(), 2);
        prop_assert_eq!(check_negotiated_protocol(&conn.protocols, None).expect("none ok"), None);
        prop_assert_eq!(
            check_negotiated_protocol(&conn.protocols, Some(&proto_a)).expect("offered ok"),
            Some(proto_a.clone())
        );
        prop_assert!(check_negotiated_protocol(&conn.protocols, Some("unoffered.proto")).is_err());

        // Duplicate protocol, too many protocols, out-of-range message cap & idle timeout all fail.
        prop_assert!(validate_ws_connect(&serde_json::json!({
            "url": url,
            "protocols": [proto_a, proto_a],
        })).is_err(), "condition must hold");
        let too_many: Vec<String> = (0..=MAX_WS_CONNECT_PROTOCOLS)
            .map(|i| format!("p{i}"))
            .collect();
        prop_assert!(validate_ws_connect(&serde_json::json!({
            "url": url,
            "protocols": too_many,
        })).is_err(), "condition must hold");
        prop_assert!(validate_ws_connect(&serde_json::json!({
            "url": url,
            "max_message_bytes": 0,
        })).is_err(), "condition must hold");
        prop_assert!(validate_ws_connect(&serde_json::json!({
            "url": url,
            "max_message_bytes": MAX_WS_CLIENT_MESSAGE_BYTES + 1,
        })).is_err(), "condition must hold");
        prop_assert!(validate_ws_connect(&serde_json::json!({
            "url": url,
            "idle_timeout_ms": MIN_WS_IDLE_TIMEOUT_MS - 1,
        })).is_err(), "condition must hold");
        prop_assert!(validate_ws_connect(&serde_json::json!({
            "url": url,
            "idle_timeout_ms": MAX_WS_IDLE_TIMEOUT_MS + 1,
        })).is_err(), "condition must hold");
    }

    /// 4. validate_net_connect & net_entry_admits require explicit ports and canonicalize IPv6.
    #[test]
    fn net_connect_requires_explicit_port_and_supports_ipv6_brackets(
        host in hostname_strategy(),
        port in 1u16..=65535,
        use_tcp in any::<bool>(),
    ) {
        let proto_val = if use_tcp { Some("tcp") } else { None };
        let args = if let Some(p) = proto_val {
            serde_json::json!({ "host": host.to_ascii_uppercase(), "port": port, "protocol": p })
        } else {
            serde_json::json!({ "host": host.to_ascii_uppercase(), "port": port })
        };
        let target = validate_net_connect(&args).expect("valid net.connect");
        prop_assert_eq!(target.host, host.clone());
        prop_assert_eq!(target.port, port);
        prop_assert_eq!(&target.entry, &format!("{host}:{port}"));
        prop_assert_eq!(target.protocol, if use_tcp { NetProtocol::Tcp } else { NetProtocol::Tls });

        // Bare host never admits a raw socket; explicit host:port does.
        prop_assert!(!net_entry_admits(&host, &target));
        prop_assert!(net_entry_admits(&format!("{}:{port}", host.to_ascii_uppercase()), &target), "condition must hold");

        // Port 0, port > 65535, and unknown protocol are refused.
        prop_assert!(validate_net_connect(&serde_json::json!({ "host": host, "port": 0 })).is_err(), "condition must hold");
        prop_assert!(validate_net_connect(&serde_json::json!({ "host": host, "port": 70000 })).is_err(), "condition must hold");
        prop_assert!(validate_net_connect(&serde_json::json!({ "host": host, "port": port, "protocol": "udp" })).is_err(), "condition must hold");

        // IPv6 bare and bracketed both canonicalize to [::1]:port.
        let v6_bare = validate_net_connect(&serde_json::json!({ "host": "::1", "port": port })).expect("v6 bare");
        let v6_brack = validate_net_connect(&serde_json::json!({ "host": "[::1]", "port": port })).expect("v6 bracketed");
        prop_assert_eq!(&v6_bare, &v6_brack);
        prop_assert_eq!(&v6_bare.entry, &format!("[::1]:{port}"));
        prop_assert!(net_entry_admits(&format!("[::1]:{port}"), &v6_bare), "condition must hold");
    }

    /// 5. ws.send, net.send, ws.close, and net.close enforce payload exclusivity and size caps.
    #[test]
    fn ws_send_and_net_send_payload_exclusivity_and_size_caps(
        socket in any::<u64>(),
        text in "[a-zA-Z0-9 ]{0,64}",
    ) {
        let ws_text = validate_ws_send(&serde_json::json!({ "socket": socket, "text": text }))
            .expect("ws text send valid");
        prop_assert_eq!(ws_text.socket, socket);
        prop_assert_eq!(ws_text.payload, WsPayload::Text(text.clone()));

        let ws_bin = validate_ws_send(&serde_json::json!({ "socket": socket, "data": "AAAA" }))
            .expect("ws bin send valid");
        prop_assert_eq!(ws_bin.payload, WsPayload::Base64("AAAA".to_owned()));

        // Both present or neither present -> error.
        prop_assert!(validate_ws_send(&serde_json::json!({ "socket": socket })).is_err(), "condition must hold");
        prop_assert!(validate_ws_send(&serde_json::json!({ "socket": socket, "text": "a", "data": "AAAA" })).is_err(), "condition must hold");

        // net.send accepts bounded payload and rejects oversized base64.
        let (ns_sock, ns_data) = validate_net_send(&serde_json::json!({ "socket": socket, "data": "AAAA" }))
            .expect("net.send valid");
        prop_assert_eq!(ns_sock, socket);
        prop_assert_eq!(ns_data, "AAAA");

        let oversized = "A".repeat(((MAX_NET_SEND_BYTES / 3) + 4) * 4);
        prop_assert!(validate_net_send(&serde_json::json!({ "socket": socket, "data": oversized })).is_err(), "condition must hold");

        // ws.close & net.close round-trip socket IDs.
        prop_assert_eq!(validate_ws_close(&serde_json::json!({ "socket": socket })).expect("ws.close"), socket);
        prop_assert_eq!(validate_net_close(&serde_json::json!({ "socket": socket })).expect("net.close"), socket);
    }

    /// 6. HttpMethod::parse is case-insensitive and preserves body/idempotency semantics.
    #[test]
    fn http_method_parse_case_insensitivity_and_semantics(
        idx in 0usize..5,
        unknown in "X[A-Z]{2,8}",
    ) {
        let all = [
            HttpMethod::Get,
            HttpMethod::Post,
            HttpMethod::Put,
            HttpMethod::Patch,
            HttpMethod::Delete,
        ];
        let m = all[idx];
        prop_assert_eq!(HttpMethod::parse(m.as_str()).expect("upper"), m);
        prop_assert_eq!(HttpMethod::parse(&m.as_str().to_ascii_lowercase()).expect("lower"), m);
        prop_assert_eq!(m.allows_body(), m != HttpMethod::Get);
        prop_assert_eq!(m.idempotent(), !matches!(m, HttpMethod::Post | HttpMethod::Patch));
        prop_assert!(HttpMethod::parse(&unknown).is_err());
    }

    /// 7. validate_http_request enforces safe headers, duplicate-case refusal, CRLF rejection, and body rules.
    #[test]
    fn http_request_safe_headers_body_rules_and_crlf_rejection(
        host in hostname_strategy(),
        hdr_idx in 0usize..SAFE_REQUEST_HEADERS.len(),
        val in safe_header_value_strategy(),
        body in "[a-z0-9]{1,64}",
    ) {
        let url = format!("https://{host}/api");
        let safe_hdr = SAFE_REQUEST_HEADERS[hdr_idx];

        // Valid POST with uppercase safe header name -> lowercased in output.
        let req = validate_http_request(&serde_json::json!({
            "url": url,
            "method": "post",
            "headers": { safe_hdr.to_ascii_uppercase(): val },
            "body": body,
        }))
        .expect("valid POST");
        prop_assert_eq!(req.host, host.clone());
        prop_assert_eq!(req.method, HttpMethod::Post);
        prop_assert_eq!(req.headers, vec![(safe_hdr.to_owned(), val.clone())]);
        prop_assert_eq!(req.body, body.as_bytes());

        // GET with non-empty body fails with body_not_allowed.
        prop_assert!(validate_http_request(&serde_json::json!({
            "url": url,
            "method": "GET",
            "body": body,
        })).is_err(), "condition must hold");

        // Oversized body fails with body_too_large.
        let huge_body = "x".repeat(MAX_HTTP_REQUEST_BODY_BYTES + 1);
        prop_assert!(validate_http_request(&serde_json::json!({
            "url": url,
            "method": "POST",
            "body": huge_body,
        })).is_err(), "condition must hold");

        // Credential headers (Authorization, Cookie) are always rejected.
        prop_assert!(validate_http_request(&serde_json::json!({
            "url": url,
            "headers": { "Authorization": "Bearer secret" },
        })).is_err(), "condition must hold");
        prop_assert!(validate_http_request(&serde_json::json!({
            "url": url,
            "headers": { "Cookie": "sid=1" },
        })).is_err(), "condition must hold");

        // Case-folded duplicate safe header fails.
        prop_assert!(validate_http_request(&serde_json::json!({
            "url": url,
            "headers": {
                safe_hdr: val,
                safe_hdr.to_ascii_uppercase(): val,
            },
        })).is_err(), "condition must hold");

        // CRLF injection in header value fails.
        prop_assert!(validate_http_request(&serde_json::json!({
            "url": url,
            "headers": { safe_hdr: format!("{val}\r\nX-Injected: 1") },
        })).is_err(), "condition must hold");
    }

    /// 8. HostHeaderBinding isolates secrets from safe/unbindable headers and redirect hops.
    #[test]
    fn host_header_bindings_isolate_secrets_and_match_redirect_hops(
        host in hostname_strategy(),
        other_host in hostname_strategy(),
        port in non_default_port_strategy(),
        secret in secret_name_strategy(),
    ) {
        prop_assume!(host != other_host);

        let valid_binding = HostHeaderBinding {
            entry: host.to_ascii_uppercase(),
            header: "Authorization".to_owned(),
            secret: secret.clone(),
        };
        let checked = validate_host_header_bindings(&[valid_binding]).expect("valid binding");
        prop_assert_eq!(checked.len(), 1);
        prop_assert_eq!(&checked[0].entry, &host);
        prop_assert_eq!(checked[0].header.as_str(), "authorization");

        // Matches target host default port; drops on redirect to other host or non-default port.
        prop_assert_eq!(bindings_for(&checked, &format!("https://{host}/v1")).len(), 1);
        prop_assert!(bindings_for(&checked, &format!("https://{other_host}/v1")).is_empty(), "condition must hold");
        prop_assert!(bindings_for(&checked, &format!("https://{host}:{port}/v1")).is_empty(), "condition must hold");

        // Unbindable header ("host"), safe program header ("accept"), path-traversal secret (".."), and duplicates all fail.
        prop_assert!(validate_host_header_bindings(&[HostHeaderBinding {
            entry: host.clone(),
            header: "Host".to_owned(),
            secret: secret.clone(),
        }]).is_err(), "condition must hold");
        prop_assert!(validate_host_header_bindings(&[HostHeaderBinding {
            entry: host.clone(),
            header: "Accept".to_owned(),
            secret: secret.clone(),
        }]).is_err(), "condition must hold");
        prop_assert!(validate_host_header_bindings(&[HostHeaderBinding {
            entry: host.clone(),
            header: "x-api-key".to_owned(),
            secret: "..".to_owned(),
        }]).is_err(), "condition must hold");
        prop_assert!(validate_host_header_bindings(&[
            HostHeaderBinding { entry: host.clone(), header: "x-api-key".to_owned(), secret: secret.clone() },
            HostHeaderBinding { entry: host, header: "X-API-KEY".to_owned(), secret },
        ]).is_err(), "condition must hold");
    }

    /// 9. filter_response_headers keeps only safe headers, joins repeats, and drops oversized/unsafe ones.
    #[test]
    fn filter_response_headers_drops_unsafe_oversized_and_joins_repeats(
        idx in 0usize..SAFE_RESPONSE_HEADERS.len(),
        v1 in safe_header_value_strategy(),
        v2 in safe_header_value_strategy(),
    ) {
        let safe_name = SAFE_RESPONSE_HEADERS[idx];
        let upper = safe_name.to_ascii_uppercase();
        let kept = filter_response_headers([
            (upper.as_str(), v1.as_bytes()),
            (safe_name, v2.as_bytes()),
            ("Set-Cookie", b"sid=secret" as &[u8]),
            ("X-Secret-Header", b"leak" as &[u8]),
        ]);

        prop_assert!(!kept.contains_key("set-cookie"));
        prop_assert!(!kept.contains_key("x-secret-header"));
        prop_assert_eq!(kept.get(safe_name), Some(&format!("{v1}, {v2}")));

        // Oversized single header value is dropped entirely, not truncated.
        let too_big = "a".repeat(MAX_HTTP_RESPONSE_HEADER_VALUE_BYTES + 1);
        let dropped = filter_response_headers([(safe_name, too_big.as_bytes())]);
        prop_assert!(!dropped.contains_key(safe_name));
    }

    /// 10. http_request_result_value enforces MAX_EVENT_BYTES by dropping whole headers without truncation.
    #[test]
    fn http_request_result_value_enforces_event_budget_without_truncating_values(
        host in hostname_strategy(),
        status in 200u16..=599,
        val in safe_header_value_strategy(),
    ) {
        let url = format!("https://{host}/res");
        let mut headers = BTreeMap::new();
        headers.insert("etag".to_owned(), val.clone());
        headers.insert("vary".to_owned(), val.clone());

        let res = http_request_result_value("req-1", &url, status, headers, "AAAA", 3)
            .expect("small result fits");
        let rendered = result_event("req-1", Ok(res.clone()));
        prop_assert!(rendered.len() <= MAX_EVENT_BYTES);
        prop_assert_eq!(res["headers"]["etag"].as_str(), Some(val.as_str()));

        // Body exceeding MAX_EVENT_BYTES fails with response_too_large.
        let huge = "A".repeat(MAX_EVENT_BYTES + 64);
        prop_assert!(
            http_request_result_value("req-1", &url, status, BTreeMap::new(), &huge, huge.len())
                .is_err()
        );
    }
}
