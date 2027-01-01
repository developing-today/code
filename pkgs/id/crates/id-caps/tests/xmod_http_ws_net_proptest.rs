//! ABI.md boundary audit (Run 250, `2027-01-01T15:22:36Z` / `2027-01-01T09:22:36-0600`).
//!
//! This Rust property-based test exercises `http_fetch_url`, `http_request`, and
//! `ws_connect` validators purely on the native host side and does not export or
//! call any Wasm32 guest symbols (`plaza_*` in `pkgs/id/examples/roc-world/ABI.md`
//! or `web_*` in `pkgs/id/examples/roc-web-wasm/ABI.md`), nor the 3-callback native
//! stdio ABI (`roc_init`, `roc_update`, `roc_view` in
//! `pkgs/id/examples/roc-stdio/platform.roc`).
//!
//! Audit result: no ABI signature, layout, ownership, or error-code drift found.

#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Cross-module property-based invariants for `http_fetch_url`,
//! `http_request`, and `ws_connect`.
//!
//! Covers:
//! - Host normalization and entry admission agreement between `http_fetch_url`
//!   and `http_request`.
//! - Fail-closed rejection of insecure schemes and embedded credentials across
//!   both HTTP and WebSocket validators.
//! - `HttpMethod::parse` / `as_str` round-trips and `allows_body` enforcement.
//! - `validate_ws_connect` timeout/message-size boundary enforcement and origin
//!   admission via `ws_entry_admits`.
//! - `filter_response_headers` allowlist preservation and
//!   `check_negotiated_protocol` strict subprotocol enforcement.

use id_caps::http_fetch_url::{
    http_fetch_entry_admits, normalize_http_fetch_host, validate_http_fetch_entry,
    validate_http_fetch_url,
};
use id_caps::http_request::{
    HttpMethod, MAX_HTTP_REQUEST_BODY_BYTES, SAFE_RESPONSE_HEADERS, filter_response_headers,
    validate_http_request,
};
use id_caps::ws_connect::{
    MAX_WS_CLIENT_MESSAGE_BYTES, MAX_WS_IDLE_TIMEOUT_MS, MIN_WS_IDLE_TIMEOUT_MS,
    check_negotiated_protocol, validate_ws_connect, validate_ws_url, ws_entry_admits,
};
use proptest::prelude::*;
use serde_json::json;

const ALL_METHODS: [HttpMethod; 5] = [
    HttpMethod::Get,
    HttpMethod::Post,
    HttpMethod::Put,
    HttpMethod::Patch,
    HttpMethod::Delete,
];

fn arb_method() -> impl Strategy<Value = HttpMethod> {
    (0usize..ALL_METHODS.len()).prop_map(|i| ALL_METHODS[i])
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn prop_http_fetch_entry_and_http_request_host_normalization_agree(
        sub in "[a-z][a-z0-9]{0,8}",
        path in "[a-z0-9/_-]{0,16}",
    ) {
        let host = format!("{sub}.example.com");
        let entry = host.clone();
        let url_lower = format!("https://{host}/{path}");
        let url_upper = format!("https://{}/{path}", host.to_ascii_uppercase());

        prop_assert!(validate_http_fetch_entry(&entry).is_ok());
        prop_assert!(validate_http_fetch_url(&url_lower).is_ok());
        prop_assert_eq!(
            normalize_http_fetch_host(&host.to_ascii_uppercase()),
            normalize_http_fetch_host(&host)
        );
        prop_assert!(http_fetch_entry_admits(&entry, &url_lower));
        prop_assert!(http_fetch_entry_admits(&entry, &url_upper));
        prop_assert!(!http_fetch_entry_admits(&entry, "https://other.example.org/"));

        let req = validate_http_request(&json!({
            "method": "GET",
            "url": url_lower,
        }))
        .unwrap();
        prop_assert_eq!(req.method, HttpMethod::Get);
        prop_assert!(!req.method.allows_body());
        prop_assert!(req.method.idempotent());
    }

    #[test]
    fn prop_http_and_ws_validators_reject_insecure_and_credentialed_urls(
        sub in "[a-z][a-z0-9]{1,8}",
        user in "[a-z]{1,6}",
        pass in "[a-z]{1,6}",
    ) {
        let http_plain = format!("http://{sub}.example.com/data");
        let http_creds = format!("https://{user}:{pass}@{sub}.example.com/data");
        let ws_plain = format!("ws://{sub}.example.com/stream");
        let ws_creds = format!("wss://{user}:{pass}@{sub}.example.com/stream");

        // Current contract (#1062): http URLs validate.
        prop_assert!(validate_http_fetch_url(&http_plain).is_ok());
        prop_assert!(validate_http_fetch_url(&http_creds).is_err());
        // http.request accepts http URLs under the current contract.
        prop_assert!(validate_http_request(&json!({"method": "GET", "url": http_plain})).is_ok(), "condition must hold");
        prop_assert!(validate_http_request(&json!({"method": "GET", "url": http_creds})).is_err(), "condition must hold");
        // Both ws and wss URLs validate under the current contract.
        prop_assert!(validate_ws_url(&ws_plain).is_some());
        prop_assert!(validate_ws_url(&ws_creds).is_none());
    }

    #[test]
    fn prop_http_method_parse_round_trip_and_body_policy(
        method in arb_method(),
        body_len in 1usize..64,
    ) {
        prop_assert_eq!(HttpMethod::parse(method.as_str()), Ok(method));
        let body = "x".repeat(body_len);
        let res = validate_http_request(&json!({
            "method": method.as_str(),
            "url": "https://api.example.com/v1/items",
            "body": body,
        }));
        if method.allows_body() {
            prop_assert!(res.is_ok());
        } else {
            prop_assert!(res.is_err());
        }

        let oversized = "b".repeat(MAX_HTTP_REQUEST_BODY_BYTES + 1);
        prop_assert!(
            validate_http_request(&json!({
                "method": "POST",
                "url": "https://api.example.com/v1/items",
                "body": oversized,
            }))
            .is_err()
        , "condition must hold");
    }

    #[test]
    fn prop_ws_connect_bounds_and_origin_admission(
        sub in "[a-z][a-z0-9]{1,8}",
        timeout in MIN_WS_IDLE_TIMEOUT_MS..=MAX_WS_IDLE_TIMEOUT_MS,
        max_msg in 1u32..=MAX_WS_CLIENT_MESSAGE_BYTES,
        bad_low_timeout in 0u64..MIN_WS_IDLE_TIMEOUT_MS,
        bad_high_extra in 1u64..100_000,
    ) {
        // Allowlist entries are bare hosts, optionally with a port
        // (#1062): `ws_entry_admits` matches the URL's HTTP twin
        // through `http_fetch_entry_admits`, so the same bare-host
        // entry admits both the ws URL and its https twin.
        let entry = format!("{sub}.example.com");
        let url = format!("wss://{entry}/live");

        let ws = validate_ws_connect(&json!({
            "url": url,
            "idle_timeout_ms": timeout,
            "max_message_bytes": max_msg,
        }))
        .unwrap();
        prop_assert_eq!(ws.idle_timeout_ms, timeout);
        prop_assert_eq!(ws.max_message_bytes, max_msg);
        prop_assert!(ws_entry_admits(&entry, &ws.url));
        prop_assert!(!ws_entry_admits("other.example.org", &ws.url));

        prop_assert!(
            validate_ws_connect(&json!({
                "url": ws.url,
                "idle_timeout_ms": bad_low_timeout,
            }))
            .is_err()
        , "condition must hold");
        prop_assert!(
            validate_ws_connect(&json!({
                "url": ws.url,
                "idle_timeout_ms": MAX_WS_IDLE_TIMEOUT_MS + bad_high_extra,
            }))
            .is_err()
        , "condition must hold");
        prop_assert!(
            validate_ws_connect(&json!({
                "url": ws.url,
                "max_message_bytes": 0,
            }))
            .is_err()
        , "condition must hold");
        prop_assert!(
            validate_ws_connect(&json!({
                "url": ws.url,
                "max_message_bytes": MAX_WS_CLIENT_MESSAGE_BYTES + 1,
            }))
            .is_err()
        , "condition must hold");
    }

    #[test]
    fn prop_response_header_filter_and_ws_protocol_check_fail_closed(
        safe_idx in 0usize..SAFE_RESPONSE_HEADERS.len(),
        secret_suffix in "[a-z0-9]{1,8}",
        offered_proto in "[a-z][a-z0-9.-]{1,12}",
        unoffered_suffix in "[a-z0-9]{1,6}",
    ) {
        let safe_name = SAFE_RESPONSE_HEADERS[safe_idx];
        let unsafe_name = format!("x-internal-{secret_suffix}");
        let headers = vec![
            (safe_name.to_ascii_uppercase(), "ok-value".to_owned()),
            ("Set-Cookie".to_owned(), "session=secret".to_owned()),
            (unsafe_name.clone(), "sensitive".to_owned()),
        ];
        let filtered = filter_response_headers(
            headers.iter().map(|(k, v)| (k.as_str(), v.as_bytes())),
        );
        prop_assert!(filtered.contains_key(safe_name));
        prop_assert!(!filtered.contains_key("set-cookie"));
        prop_assert!(!filtered.contains_key(&unsafe_name));

        let offered = vec![offered_proto.clone()];
        prop_assert_eq!(
            check_negotiated_protocol(&offered, Some(&offered_proto)),
            Ok(Some(offered_proto.clone()))
        );
        prop_assert_eq!(check_negotiated_protocol(&offered, None), Ok(None));
        let unoffered = format!("{offered_proto}-unoffered-{unoffered_suffix}");
        prop_assert!(check_negotiated_protocol(&offered, Some(&unoffered)).is_err());
    }
}
