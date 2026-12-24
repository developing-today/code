//! Cross-module property-based tests for `http_fetch_url`, `http_request`, and
//! `ws_connect` (`20261224-070037z`).
//!
//! Verifies:
//! - `normalize_http_fetch_host` idempotence and case/trailing-dot equivalence.
//! - `validate_http_fetch_entry` vs. `http_fetch_entry_admits` and
//!   `ws_entry_admits` HTTP/WS scheme-twin equivalence (`http` <-> `ws`,
//!   `https` <-> `wss`) including default ports (80/443) and explicit ports.
//! - `HttpMethod::parse` / `as_str` case-insensitive round-trip and `GET`
//!   body-rejection invariant in `validate_http_request`.
//! - `check_negotiated_protocol` RFC 6455 selection soundness.

use id_caps::http_fetch_url::{
    HttpFetchSource, http_fetch_entry_admits, http_fetch_source_admits, normalize_http_fetch_host,
    validate_http_fetch_entry, validate_http_fetch_url,
};
use id_caps::http_request::{HttpMethod, validate_http_request};
use id_caps::ws_connect::{check_negotiated_protocol, validate_ws_url, ws_entry_admits};
use proptest::prelude::*;
use serde_json::json;

fn arb_label() -> impl Strategy<Value = String> {
    "[a-z]{1,8}".prop_map(|s| s)
}

fn arb_host() -> impl Strategy<Value = String> {
    (arb_label(), arb_label()).prop_map(|(a, b)| format!("{a}.{b}.example"))
}

fn arb_method() -> impl Strategy<Value = HttpMethod> {
    prop_oneof![
        Just(HttpMethod::Get),
        Just(HttpMethod::Post),
        Just(HttpMethod::Put),
        Just(HttpMethod::Patch),
        Just(HttpMethod::Delete),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn prop_http_and_ws_entry_admission_agree_across_scheme_twins(
        host in arb_host(),
        uppercase in any::<bool>(),
        trailing_dot in any::<bool>(),
        secure in any::<bool>(),
        custom_port in prop::option::of(1025u16..=65000u16),
    ) {
        let mut raw_host = if uppercase {
            host.to_ascii_uppercase()
        } else {
            host.clone()
        };
        if trailing_dot {
            raw_host.push('.');
        }

        let norm = normalize_http_fetch_host(&raw_host);
        prop_assert_eq!(normalize_http_fetch_host(&norm), norm.clone());
        prop_assert_eq!(&norm, &host);

        let entry = match custom_port {
            Some(p) => format!("{raw_host}:{p}"),
            None => raw_host.clone(),
        };
        let Ok(canonical_entry) = validate_http_fetch_entry(&entry) else {
            prop_assert!(false, "well-formed host[:port] entry must validate");
            return Ok(());
        };
        let expected_canonical = match custom_port {
            Some(p) => format!("{host}:{p}"),
            None => host.clone(),
        };
        prop_assert_eq!(canonical_entry, expected_canonical);

        let (http_scheme, ws_scheme) = if secure {
            ("https", "wss")
        } else {
            ("http", "ws")
        };
        let authority = match custom_port {
            Some(p) => format!("{host}:{p}"),
            None => host.clone(),
        };
        let http_url = format!("{http_scheme}://{authority}/v1/data");
        let ws_url = format!("{ws_scheme}://{authority}/v1/stream");

        prop_assert_eq!(validate_http_fetch_url(&http_url).ok(), Some(host.clone()));
        prop_assert_eq!(validate_ws_url(&ws_url), Some(host.clone()));
        prop_assert!(http_fetch_entry_admits(&entry, &http_url));
        prop_assert!(ws_entry_admits(&entry, &ws_url));

        let source = HttpFetchSource {
            entry: entry.clone(),
            capture_lifetime_ms: None,
        };
        prop_assert_eq!(
            http_fetch_source_admits(&source, &http_url),
            http_fetch_entry_admits(&entry, &http_url)
        );

        // Bare host entry must never admit a non-default port.
        if custom_port.is_some() {
            prop_assert!(!http_fetch_entry_admits(&host, &http_url));
            prop_assert!(!ws_entry_admits(&host, &ws_url));
        }
    }

    #[test]
    fn prop_http_and_ws_reject_credentials_and_bad_schemes(
        host in arb_host(),
        user in "[a-z]{1,6}",
        pass in "[a-z]{1,6}",
    ) {
        let cred_http = format!("https://{user}:{pass}@{host}/path");
        let cred_ws = format!("wss://{user}:{pass}@{host}/ws");
        prop_assert!(validate_http_fetch_url(&cred_http).is_err());
        prop_assert_eq!(validate_ws_url(&cred_ws), None);
        prop_assert!(!http_fetch_entry_admits(&host, &cred_http));
        prop_assert!(!ws_entry_admits(&host, &cred_ws));

        let frag_ws = format!("wss://{host}/ws#frag");
        prop_assert_eq!(validate_ws_url(&frag_ws), None);
        prop_assert!(!ws_entry_admits(&host, &frag_ws));
    }

    #[test]
    fn prop_http_request_method_roundtrip_and_body_policy(
        host in arb_host(),
        method in arb_method(),
        lowercase_method in any::<bool>(),
        body in "[a-z0-9]{1,32}",
    ) {
        let wire = if lowercase_method {
            method.as_str().to_ascii_lowercase()
        } else {
            method.as_str().to_owned()
        };
        prop_assert_eq!(HttpMethod::parse(&wire).ok(), Some(method));

        let args = json!({
            "url": format!("https://{host}/api"),
            "method": wire,
            "body": body,
        });
        let res = validate_http_request(&args);
        if method.allows_body() {
            let Ok(req) = res else {
                prop_assert!(false, "method allowing body must validate");
                return Ok(());
            };
            prop_assert_eq!(req.host, host);
            prop_assert_eq!(req.method, method);
        } else {
            prop_assert!(res.is_err());
        }
    }

    #[test]
    fn prop_ws_negotiated_protocol_must_be_in_offered_set(
        offered in prop::collection::vec("[a-z0-9.-]{1,12}", 0..=6),
        candidate in "[a-z0-9.-]{1,12}",
    ) {
        prop_assert_eq!(check_negotiated_protocol(&offered, None).ok(), Some(None));
        let res = check_negotiated_protocol(&offered, Some(&candidate));
        if offered.iter().any(|p| p == &candidate) {
            prop_assert_eq!(res.ok(), Some(Some(candidate)));
        } else {
            prop_assert!(res.is_err());
        }
    }
}
