#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Cross-module property-based tests for `id_caps::http_request` and
//! `id_caps::http_fetch_url` (Refs #4403, Refs #25105).
//!
//! Verifies host/port normalization and exact admission parity across
//! `http_fetch_url` and `http_request`, HTTP method parsing and body-allowance
//! rules, host header binding lookup consistency, and response header
//! filtering and result envelope bounds.

use std::collections::BTreeMap;

use id_caps::http_fetch_url::{
    HttpFetchSource, http_fetch_entry_admits, http_fetch_source_admits,
    normalize_http_fetch_host, validate_http_fetch_entry, validate_http_fetch_url,
};
use id_caps::http_request::{
    HostHeaderBinding, HttpMethod, MAX_HTTP_RESPONSE_HEADER_VALUE_BYTES,
    MAX_HTTP_RESPONSE_HEADERS, SAFE_REQUEST_HEADERS, SAFE_RESPONSE_HEADERS, bindings_for,
    filter_response_headers, http_request_result_value, validate_host_header_bindings,
    validate_http_request,
};
use proptest::prelude::*;

fn arb_host_label() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9]{1,8}"
}

fn arb_domain() -> impl Strategy<Value = String> {
    (arb_host_label(), arb_host_label()).prop_map(|(a, b)| format!("{a}.{b}.example"))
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

fn arb_safe_req_header() -> impl Strategy<Value = &'static str> {
    (0..SAFE_REQUEST_HEADERS.len()).prop_map(|i| SAFE_REQUEST_HEADERS[i])
}

fn arb_safe_resp_header() -> impl Strategy<Value = &'static str> {
    (0..SAFE_RESPONSE_HEADERS.len()).prop_map(|i| SAFE_RESPONSE_HEADERS[i])
}

fn arb_header_value() -> impl Strategy<Value = String> {
    "[a-zA-Z0-9._/-]{1,24}"
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(128))]

    /// `validate_http_fetch_entry` normalizes case and trailing dots, and
    /// `http_fetch_entry_admits` enforces exact host and port equality while
    /// rejecting subdomains, non-default ports on bare entries, and userinfo.
    #[test]
    fn http_fetch_entry_normalization_and_exact_admission(
        domain in arb_domain(),
        trailing_dot in any::<bool>(),
        uppercase in any::<bool>(),
        custom_port in 1025u16..=65000u16,
    ) {
        let mut raw_entry = if uppercase {
            domain.to_ascii_uppercase()
        } else {
            domain.clone()
        };
        if trailing_dot {
            raw_entry.push('.');
        }

        let normalized = validate_http_fetch_entry(&raw_entry);
        prop_assert!(normalized.is_ok());
        if let Ok(norm) = normalized {
            prop_assert_eq!(norm.as_str(), domain.as_str());
            prop_assert_eq!(normalize_http_fetch_host(&raw_entry), domain.clone());

            let https_default = format!("https://{domain}/v1/items");
            let https_explicit_443 = format!("https://{domain}:443/v1/items");
            let https_custom = format!("https://{domain}:{custom_port}/v1/items");
            let sub_url = format!("https://sub.{domain}/v1/items");
            let cred_url = format!("https://user:pass@{domain}/v1/items");

            prop_assert!(http_fetch_entry_admits(&norm, &https_default));
            prop_assert!(http_fetch_entry_admits(&norm, &https_explicit_443));
            prop_assert!(!http_fetch_entry_admits(&norm, &https_custom));
            prop_assert!(!http_fetch_entry_admits(&norm, &sub_url));
            prop_assert!(!http_fetch_entry_admits(&norm, &cred_url));
            prop_assert!(validate_http_fetch_url(&cred_url).is_err());

            let port_entry = format!("{domain}:{custom_port}");
            prop_assert!(validate_http_fetch_entry(&port_entry).is_ok());
            prop_assert!(http_fetch_entry_admits(&port_entry, &https_custom));
            prop_assert!(!http_fetch_entry_admits(&port_entry, &https_default));
        }
    }

    /// Validated `HttpRequest` URLs produce the same normalized host as
    /// `validate_http_fetch_url`, and `http_fetch_source_admits` agrees
    /// identically with `http_fetch_entry_admits`.
    #[test]
    fn http_request_and_fetch_source_admission_parity(
        domain in arb_domain(),
        other_domain in arb_domain(),
        method in arb_method(),
        hdr_name in arb_safe_req_header(),
        hdr_val in arb_header_value(),
        lifetime_ms in prop::option::of(1u64..=60_000u64),
    ) {
        let url = format!("https://{domain}/api/data");
        let body_val = if method.allows_body() {
            serde_json::json!("payload")
        } else {
            serde_json::Value::Null
        };

        let mut args = serde_json::json!({
            "url": url,
            "method": method.as_str(),
            "headers": { hdr_name: hdr_val },
        });
        if let Some(obj) = args.as_object_mut() {
            if !body_val.is_null() {
                obj.insert("body".to_string(), body_val);
            }
        }

        let validated = validate_http_request(&args);
        prop_assert!(validated.is_ok());
        if let Ok(req) = validated {
            prop_assert_eq!(req.method, method);
            let fetch_host = validate_http_fetch_url(&req.url);
            prop_assert!(fetch_host.is_ok());
            if let Ok(fh) = fetch_host {
                prop_assert_eq!(req.host.as_str(), fh.as_str());
            }

            let src_same = HttpFetchSource {
                entry: domain.clone(),
                capture_lifetime_ms: lifetime_ms,
            };
            prop_assert_eq!(
                http_fetch_source_admits(&src_same, &req.url),
                http_fetch_entry_admits(&domain, &req.url)
            );
            prop_assert!(http_fetch_source_admits(&src_same, &req.url));

            let src_other = HttpFetchSource {
                entry: other_domain.clone(),
                capture_lifetime_ms: lifetime_ms,
            };
            prop_assert_eq!(
                http_fetch_source_admits(&src_other, &req.url),
                http_fetch_entry_admits(&other_domain, &req.url)
            );
        }
    }

    /// `HttpMethod::parse` round-trips across case spellings and enforces that
    /// the only non-body method (`GET`) refuses a non-empty request body.
    #[test]
    fn http_method_parse_and_body_policy(
        method in arb_method(),
        lowercase in any::<bool>(),
        domain in arb_domain(),
    ) {
        let spelling = if lowercase {
            method.as_str().to_ascii_lowercase()
        } else {
            method.as_str().to_string()
        };
        prop_assert_eq!(HttpMethod::parse(&spelling).ok(), Some(method));
        // Current contract (http_request.rs `allows_body`): every method
        // except `GET` may carry a body — `DELETE` included.
        prop_assert_eq!(method.allows_body(), !matches!(method, HttpMethod::Get));
        prop_assert_eq!(
            method.idempotent(),
            matches!(method, HttpMethod::Get | HttpMethod::Put | HttpMethod::Delete)
        );

        let args = serde_json::json!({
            "url": format!("https://{domain}/check"),
            "method": method.as_str(),
            "body": "non-empty-body",
        });
        let res = validate_http_request(&args);
        if method.allows_body() {
            prop_assert!(res.is_ok());
        } else {
            prop_assert!(res.is_err());
        }
    }

    /// `validate_host_header_bindings` accepts valid host/header/secret triples,
    /// and `bindings_for` selects exactly those whose `entry` admits the URL.
    #[test]
    fn host_header_bindings_match_http_fetch_entry_admission(
        domain_a in arb_domain(),
        domain_b in arb_domain(),
        secret_a in "[a-z][a-z0-9_]{2,12}",
        secret_b in "[a-z][a-z0-9_]{2,12}",
    ) {
        prop_assume!(domain_a != domain_b);
        let bindings = vec![
            HostHeaderBinding {
                entry: domain_a.clone(),
                header: "x-api-token".to_string(),
                secret: secret_a,
            },
            HostHeaderBinding {
                entry: domain_b.clone(),
                header: "x-service-key".to_string(),
                secret: secret_b,
            },
        ];

        prop_assert!(validate_host_header_bindings(&bindings).is_ok());

        let url_a = format!("https://{domain_a}/v2/resource");
        let matched: Vec<&HostHeaderBinding> = bindings_for(&bindings, &url_a);
        let expected: Vec<&HostHeaderBinding> = bindings
            .iter()
            .filter(|b| http_fetch_entry_admits(&b.entry, &url_a))
            .collect();
        prop_assert_eq!(matched.clone(), expected);
        prop_assert_eq!(matched.len(), 1);
        prop_assert_eq!(matched[0].entry.as_str(), domain_a.as_str());
    }

    /// `filter_response_headers` retains only lowercased `SAFE_RESPONSE_HEADERS`
    /// within byte and count limits, and `http_request_result_value` frames the
    /// filtered response within `MAX_EVENT_BYTES`.
    #[test]
    fn response_header_filtering_and_result_framing(
        safe_name in arb_safe_resp_header(),
        safe_val in arb_header_value(),
        domain in arb_domain(),
        status in 200u16..=599u16,
    ) {
        let upper_name = safe_name.to_ascii_uppercase();
        let raw_headers = vec![
            (upper_name.as_str(), safe_val.as_bytes()),
            ("Set-Cookie", b"session=secret".as_slice()),
            ("X-Internal-Debug", b"omit-me".as_slice()),
        ];

        let kept: BTreeMap<String, String> = filter_response_headers(raw_headers);
        prop_assert!(kept.len() <= MAX_HTTP_RESPONSE_HEADERS);
        prop_assert!(!kept.contains_key("set-cookie"));
        prop_assert!(!kept.contains_key("x-internal-debug"));
        prop_assert_eq!(kept.get(safe_name).map(String::as_str), Some(safe_val.as_str()));
        for (k, v) in &kept {
            prop_assert!(SAFE_RESPONSE_HEADERS.contains(&k.as_str()));
            prop_assert!(v.len() <= MAX_HTTP_RESPONSE_HEADER_VALUE_BYTES);
        }

        let url = format!("https://{domain}/v1/ok");
        let framed = http_request_result_value("req-175324z", &url, status, kept, "b2s=", 2);
        prop_assert!(framed.is_ok());
        if let Ok(val) = framed {
            prop_assert_eq!(val["url"].as_str(), Some(url.as_str()));
            prop_assert_eq!(val["status"].as_u64(), Some(u64::from(status)));
            prop_assert_eq!(val["body"].as_str(), Some("b2s="));
            prop_assert_eq!(val["body_bytes"].as_u64(), Some(2));
        }
    }
}
