#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Property-based tests for [`id_caps::http_request`].
//!
//! Covers `HttpMethod` parsing/semantics, `validate_http_request` URL/header/body
//! enforcement, `validate_host_header_bindings` secret-isolation and canonicalization,
//! `bindings_for` per-hop redirect credential isolation, `filter_response_headers`
//! allowlisting/joining/dropping, and `http_request_result_value` complete-event
//! budget enforcement (`#21545`, `#1062`).

use std::collections::BTreeMap;

use id_caps::http_request::{
    HTTP_REQUEST_CAP, HostHeaderBinding, HttpMethod, HttpRequestArgs, MAX_HOST_HEADER_BINDINGS,
    MAX_HTTP_REQUEST_BODY_BYTES, MAX_HTTP_REQUEST_HEADER_VALUE_BYTES,
    MAX_HTTP_RESPONSE_HEADER_VALUE_BYTES, MAX_HTTP_RESPONSE_HEADERS, MAX_SECRET_NAME_BYTES,
    SAFE_REQUEST_HEADERS, SAFE_RESPONSE_HEADERS, bindings_for, filter_response_headers,
    http_request_result_value, validate_host_header_bindings, validate_http_request,
};
use id_caps::world_caps::{CapError, MAX_EVENT_BYTES, result_event};
use proptest::prelude::*;
use serde_json::json;

fn host_label_strategy() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9-]{1,10}"
}

fn secret_name_strategy() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9._-]{1,16}"
}

fn visible_value_strategy() -> impl Strategy<Value = String> {
    "[A-Za-z0-9._:/;-]{1,40}"
}

fn method_strategy() -> impl Strategy<Value = HttpMethod> {
    prop_oneof![
        Just(HttpMethod::Get),
        Just(HttpMethod::Post),
        Just(HttpMethod::Put),
        Just(HttpMethod::Patch),
        Just(HttpMethod::Delete),
    ]
}

fn apply_case_mask(s: &str, mask: u32) -> String {
    s.chars()
        .enumerate()
        .map(|(idx, ch)| {
            if (mask >> (idx % 32)) & 1 == 1 {
                ch.to_ascii_uppercase()
            } else {
                ch.to_ascii_lowercase()
            }
        })
        .collect()
}

proptest! {
    #[test]
    fn http_method_parse_case_insensitivity_serde_and_semantics(
        method in method_strategy(),
        case_mask in any::<u32>(),
        bad_name in "[A-Z]{2,10}".prop_filter("not allowed method", |s| !matches!(s.as_str(), "GET" | "POST" | "PUT" | "PATCH" | "DELETE")),
    ) {
        prop_assert_eq!(HTTP_REQUEST_CAP, "http.request");
        let mixed = apply_case_mask(method.as_str(), case_mask);
        prop_assert_eq!(HttpMethod::parse(&mixed), Ok(method));

        let serialized = serde_json::to_string(&method).unwrap();
        prop_assert_eq!(&serialized, &format!("\"{}\"", method.as_str()));
        let decoded: HttpMethod = serde_json::from_str(&serialized).unwrap();
        prop_assert_eq!(decoded, method);

        prop_assert_eq!(method.allows_body(), !matches!(method, HttpMethod::Get));
        prop_assert_eq!(
            method.idempotent(),
            !matches!(method, HttpMethod::Post | HttpMethod::Patch)
        );

        prop_assert_eq!(
            HttpMethod::parse(&bad_name),
            Err(CapError::bad_args_with("method_not_allowed"))
        );
    }

    #[test]
    fn validate_http_request_safe_headers_body_bounds_and_refusals(
        label in host_label_strategy(),
        path in "[a-z0-9/_-]{0,20}",
        method in method_strategy(),
        case_mask in any::<u32>(),
        hdr_idx in 0usize..SAFE_REQUEST_HEADERS.len(),
        hdr_val in visible_value_strategy(),
        body_text in "[a-zA-Z0-9 ]{1,64}",
        disallowed_hdr in prop_oneof![
            Just("Authorization"),
            Just("Cookie"),
            Just("Host"),
            Just("Transfer-Encoding"),
            Just("X-Custom-Token"),
        ],
    ) {
        let url = format!("https://{label}.example.com/{path}");
        let safe_name = SAFE_REQUEST_HEADERS[hdr_idx];
        let mixed_hdr = apply_case_mask(safe_name, case_mask);

        // Valid request with method-appropriate body succeeds and normalizes host + headers.
        let mut headers = BTreeMap::new();
        headers.insert(mixed_hdr, hdr_val.clone());
        let args = HttpRequestArgs {
            url: url.clone(),
            method: Some(apply_case_mask(method.as_str(), case_mask)),
            headers,
            body: method.allows_body().then(|| body_text.clone()),
        };
        let req = validate_http_request(&serde_json::to_value(&args).unwrap()).unwrap();
        prop_assert_eq!(&req.url, &url);
        prop_assert_eq!(req.host, format!("{label}.example.com"));
        prop_assert_eq!(req.method, method);
        prop_assert_eq!(req.headers, vec![(safe_name.to_owned(), hdr_val.clone())]);
        if method.allows_body() {
            prop_assert_eq!(req.body, body_text.as_bytes().to_vec());
        } else {
            prop_assert!(req.body.is_empty());
        }

        // Omitted method defaults to GET; non-empty body on GET is refused.
        let bare = validate_http_request(&json!({"url": url})).unwrap();
        prop_assert_eq!(bare.method, HttpMethod::Get);
        prop_assert_eq!(
            validate_http_request(&json!({"url": url, "body": body_text})),
            Err(CapError::bad_args_with("body_not_allowed"))
        );

        // Oversized body on POST is refused.
        let huge = "a".repeat(MAX_HTTP_REQUEST_BODY_BYTES + 1);
        prop_assert_eq!(
            validate_http_request(&json!({"url": url, "method": "POST", "body": huge})),
            Err(CapError::bad_args_with("body_too_large"))
        );

        // Disallowed header is refused.
        prop_assert_eq!(
            validate_http_request(&json!({"url": url, "headers": {disallowed_hdr: hdr_val}})),
            Err(CapError::bad_args_with("header_not_allowed"))
        );

        // Duplicate case-folded safe header is refused.
        let upper_safe = safe_name.to_ascii_uppercase();
        if upper_safe != safe_name {
            prop_assert_eq!(
                validate_http_request(&json!({
                    "url": url,
                    "headers": {safe_name: "v1", upper_safe: "v2"},
                })),
                Err(CapError::bad_args_with("duplicate_header"))
            );
        }

        // Header injection (CRLF) and oversized header values are refused.
        prop_assert_eq!(
            validate_http_request(&json!({
                "url": url,
                "headers": {safe_name: format!("{hdr_val}\r\nX-Injected: 1")},
            })),
            Err(CapError::bad_args_with("header_value_invalid"))
        );
        let long_val = "v".repeat(MAX_HTTP_REQUEST_HEADER_VALUE_BYTES + 1);
        prop_assert_eq!(
            validate_http_request(&json!({"url": url, "headers": {safe_name: long_val}})),
            Err(CapError::bad_args_with("header_value_invalid"))
        );

        // Unknown top-level argument field is refused with malformed_args.
        prop_assert_eq!(
            validate_http_request(&json!({"url": url, "unexpected": true})),
            Err(CapError::bad_args_with("malformed_args"))
        );
    }

    #[test]
    fn validate_host_header_bindings_canonicalization_and_isolation(
        label in host_label_strategy(),
        secret in secret_name_strategy(),
        case_mask in any::<u32>(),
        safe_idx in 0usize..SAFE_REQUEST_HEADERS.len(),
        unbindable in prop_oneof![
            Just("connection"),
            Just("content-length"),
            Just("expect"),
            Just("host"),
            Just("keep-alive"),
            Just("proxy-connection"),
            Just("te"),
            Just("trailer"),
            Just("transfer-encoding"),
            Just("upgrade"),
        ],
    ) {
        let raw_entry = apply_case_mask(&format!("{label}.example.com"), case_mask);
        let raw_hdr = apply_case_mask("x-api-key", case_mask);
        let valid = HostHeaderBinding {
            entry: raw_entry,
            header: raw_hdr,
            secret: secret.clone(),
        };
        let checked = validate_host_header_bindings(std::slice::from_ref(&valid)).unwrap();
        prop_assert_eq!(checked.len(), 1);
        prop_assert_eq!(&checked[0].entry, &format!("{label}.example.com"));
        prop_assert_eq!(&checked[0].header, "x-api-key");
        prop_assert_eq!(&checked[0].secret, &secret);

        // Duplicate (entry, header) regardless of case is rejected.
        let dup = HostHeaderBinding {
            entry: format!("{label}.example.com"),
            header: "X-API-KEY".to_owned(),
            secret: secret.clone(),
        };
        prop_assert!(validate_host_header_bindings(&[valid, dup]).is_err());

        // Unbindable connection/framing headers are rejected.
        let bad_unbindable = HostHeaderBinding {
            entry: format!("{label}.example.com"),
            header: apply_case_mask(unbindable, case_mask),
            secret: secret.clone(),
        };
        prop_assert!(validate_host_header_bindings(&[bad_unbindable]).is_err());

        // Safe program-settable headers cannot be bound to secrets.
        let bad_safe = HostHeaderBinding {
            entry: format!("{label}.example.com"),
            header: SAFE_REQUEST_HEADERS[safe_idx].to_owned(),
            secret,
        };
        prop_assert!(validate_host_header_bindings(&[bad_safe]).is_err());

        // Oversized secret name (> MAX_SECRET_NAME_BYTES) is rejected.
        let bad_secret = HostHeaderBinding {
            entry: format!("{label}.example.com"),
            header: "authorization".to_owned(),
            secret: "s".repeat(MAX_SECRET_NAME_BYTES + 1),
        };
        prop_assert!(validate_host_header_bindings(&[bad_secret]).is_err());

        // Exceeding MAX_HOST_HEADER_BINDINGS is rejected.
        let too_many: Vec<HostHeaderBinding> = (0..=MAX_HOST_HEADER_BINDINGS)
            .map(|idx| HostHeaderBinding {
                entry: format!("h{idx}.example.com"),
                header: "authorization".to_owned(),
                secret: "tok".to_owned(),
            })
            .collect();
        prop_assert!(validate_host_header_bindings(&too_many).is_err());
    }

    #[test]
    fn bindings_for_enforces_exact_host_and_port_redirect_isolation(
        label_a in host_label_strategy(),
        label_b in host_label_strategy(),
        port in 8000u16..9000,
        secret_a in secret_name_strategy(),
        secret_b in secret_name_strategy(),
    ) {
        prop_assume!(label_a != label_b);
        let bindings = validate_host_header_bindings(&[
            HostHeaderBinding {
                entry: format!("{label_a}.example.com"),
                header: "authorization".to_owned(),
                secret: secret_a,
            },
            HostHeaderBinding {
                entry: format!("{label_a}.example.com"),
                header: "x-api-key".to_owned(),
                secret: secret_b.clone(),
            },
            HostHeaderBinding {
                entry: format!("{label_b}.example.com:{port}"),
                header: "authorization".to_owned(),
                secret: secret_b,
            },
        ])
        .unwrap();

        // Matching default-port host gets both bindings in configured order.
        let matched_a = bindings_for(&bindings, &format!("https://{label_a}.example.com/v1"));
        prop_assert_eq!(matched_a.len(), 2);
        prop_assert_eq!(&matched_a[0].header, "authorization");
        prop_assert_eq!(&matched_a[1].header, "x-api-key");

        // Redirect to a non-default port on the same host drops default-port credentials.
        let wrong_port = bindings_for(
            &bindings,
            &format!("https://{label_a}.example.com:{port}/v1"),
        );
        prop_assert!(wrong_port.is_empty());

        // Redirect to another host without matching port gets no credentials.
        let wrong_host = bindings_for(&bindings, &format!("https://{label_b}.example.com/v1"));
        prop_assert!(wrong_host.is_empty());

        // Exact host + port matches only the port-scoped binding.
        let matched_b = bindings_for(
            &bindings,
            &format!("https://{label_b}.example.com:{port}/v1"),
        );
        prop_assert_eq!(matched_b.len(), 1);
        prop_assert_eq!(&matched_b[0].entry, &format!("{label_b}.example.com:{port}"));
    }

    #[test]
    fn filter_response_headers_allowlist_joining_and_drop_invariants(
        safe_idx in 0usize..SAFE_RESPONSE_HEADERS.len(),
        case_mask in any::<u32>(),
        v1 in visible_value_strategy(),
        v2 in visible_value_strategy(),
        unsafe_hdr in prop_oneof![
            Just("Set-Cookie"),
            Just("Authorization"),
            Just("X-Secret"),
            Just("Server"),
        ],
    ) {
        let safe_name = SAFE_RESPONSE_HEADERS[safe_idx];
        let mixed = apply_case_mask(safe_name, case_mask);
        let padded_v1 = format!("  {v1}  ");

        let raw: Vec<(&str, &[u8])> = vec![
            (mixed.as_str(), padded_v1.as_bytes()),
            (safe_name, v2.as_bytes()),
            (unsafe_hdr, b"secret-value"),
            ("etag", b"bad\r\nvalue"),
            ("vary", &[0xff, 0xfe]),
        ];
        let kept = filter_response_headers(raw);

        prop_assert!(kept.len() <= MAX_HTTP_RESPONSE_HEADERS);
        prop_assert!(!kept.contains_key(&unsafe_hdr.to_ascii_lowercase()));
        for key in kept.keys() {
            prop_assert!(SAFE_RESPONSE_HEADERS.contains(&key.as_str()));
        }
        let expected_joined = format!("{v1}, {v2}");
        if expected_joined.len() <= MAX_HTTP_RESPONSE_HEADER_VALUE_BYTES {
            prop_assert_eq!(kept.get(safe_name), Some(&expected_joined));
        } else {
            prop_assert!(!kept.contains_key(safe_name));
        }

        // An oversized value drops the header even if an earlier valid occurrence was seen.
        let too_long = "z".repeat(MAX_HTTP_RESPONSE_HEADER_VALUE_BYTES + 1);
        let dropped = filter_response_headers([
            (safe_name, v1.as_bytes()),
            (safe_name, too_long.as_bytes()),
            (safe_name, v2.as_bytes()),
        ]);
        prop_assert!(!dropped.contains_key(safe_name));
    }

    #[test]
    fn http_request_result_value_event_budget_and_prefix_preservation(
        req_id in "[a-z0-9_-]{1,24}",
        status in 100u16..600,
        body_len in 0usize..512,
        hdr_count in 0usize..=SAFE_RESPONSE_HEADERS.len(),
    ) {
        let mut headers = BTreeMap::new();
        for name in SAFE_RESPONSE_HEADERS.iter().take(hdr_count) {
            headers.insert((*name).to_owned(), "val-12345".to_owned());
        }
        let body_b64 = "A".repeat(body_len.div_ceil(3) * 4);
        let url = "https://api.example.com/resource";
        let val = http_request_result_value(
            &req_id,
            url,
            status,
            headers.clone(),
            &body_b64,
            body_len,
        )
        .unwrap();

        let event = result_event(&req_id, Ok(val.clone()));
        prop_assert!(event.len() <= MAX_EVENT_BYTES);
        prop_assert_eq!(val["url"].as_str(), Some(url));
        prop_assert_eq!(val["status"].as_u64(), Some(u64::from(status)));
        prop_assert_eq!(val["body"].as_str(), Some(body_b64.as_str()));
        prop_assert_eq!(val["body_bytes"].as_u64(), u64::try_from(body_len).ok());

        // Retained headers form a lexicographic prefix of whole input headers.
        let retained = val["headers"].as_object().unwrap();
        let retained_keys: Vec<&String> = retained.keys().collect();
        let expected_prefix: Vec<&String> = headers.keys().take(retained.len()).collect();
        prop_assert_eq!(retained_keys, expected_prefix);
        for (k, v) in retained {
            prop_assert_eq!(v.as_str(), headers.get(k).map(String::as_str));
        }

        // A payload exceeding MAX_EVENT_BYTES even with no headers returns response_too_large.
        let oversized = "A".repeat(MAX_EVENT_BYTES);
        prop_assert_eq!(
            http_request_result_value(&req_id, url, status, BTreeMap::new(), &oversized, MAX_EVENT_BYTES),
            Err(CapError::failed_with("response_too_large"))
        );
    }
}
