//! Contract tests pinning the `WANTS_PROTOCOL.md` / `world_caps` `http.request`
//! wire contract (#20792, #20785, #28216, #21545).
//!
//! Covers Section 4e (`http.request` Unscoped HTTP Wire Contract):
//! - Catalog manifest and constant parity (`Request`, `Excluded` default
//!   ceiling, `Host` side, `RequiredScope::Join`, `CLASS_NET_OUT`, argument
//!   schema, and `ArgsBytes`/`IdentifierBytes`/`ResponseBytes` bounds).
//! - `HttpMethod` wire spellings, body/idempotency rules, case-insensitive
//!   parsing, and `UPPERCASE` serde roundtrips.
//! - `validate_http_request` exact error codes (`malformed_args`,
//!   `malformed_url`, `method_not_allowed`, `too_many_headers`,
//!   `duplicate_header`, `header_not_allowed`, `header_value_invalid`,
//!   `body_not_allowed`, `body_too_large`) and boundary lengths.
//! - `HostHeaderBinding` validation, canonicalization, unbindable/safe-header
//!   exclusions, secret-name path-safety rules, and `bindings_for` redirect
//!   isolation.
//! - `filter_response_headers` allowlist, RFC 9110 joining, tombstone dropping
//!   on overflow, and `http_request_result_value` `MAX_EVENT_BYTES` budgeting.
//! - Property-based invariants (`proptest!`).
//!
//! ABI drift-audit scope (Run 223, 2026-12-31T12:06:40Z):
//! Pure Rust contract test suite pinning `id_caps::http_request` wire validation
//! and response budgeting; defines no `extern "C"` FFI exports, host shims, or Roc
//! platform bindings. Audited against `pkgs/id/examples/roc-world/ABI.md`,
//! `pkgs/id/examples/roc-world/platform.roc`, `pkgs/id/examples/roc-web-wasm/ABI.md`,
//! `pkgs/id/examples/roc-web-wasm/platform.roc`, and `pkgs/id/examples/roc-stdio/platform.roc`:
//! zero ABI drift observed.

use std::collections::BTreeMap;

use id_caps::cap_class::CLASS_NET_OUT;
use id_caps::http_request::{
    HTTP_REQUEST_CAP, HostHeaderBinding, HttpMethod, HttpRequestArgs, MAX_HOST_HEADER_BINDINGS,
    MAX_HTTP_REQUEST_BODY_BYTES, MAX_HTTP_REQUEST_HEADER_VALUE_BYTES, MAX_HTTP_REQUEST_HEADERS,
    MAX_HTTP_REQUEST_RESPONSE_BYTES, MAX_HTTP_RESPONSE_HEADER_VALUE_BYTES,
    MAX_HTTP_RESPONSE_HEADERS, MAX_SECRET_NAME_BYTES, SAFE_REQUEST_HEADERS, SAFE_RESPONSE_HEADERS,
    bindings_for, filter_response_headers, http_request_result_value,
    validate_host_header_bindings, validate_http_request,
};
use id_caps::world_caps::{
    self, ArgumentSchema, ArgumentType, CapError, DefaultCeiling, MAX_ARGS_BYTES, MAX_EVENT_BYTES,
    MAX_HTTP_FETCH_RESPONSE_BYTES, MAX_HTTP_FETCH_URL_BYTES, PROVIDER_REGISTRY, ProviderArgument,
    ProviderBound, ProviderKind, ProviderSide, RequiredScope, result_event,
};
use proptest::prelude::*;
use serde_json::json;

#[test]
fn http_request_catalog_manifest_and_constants_match_wants_protocol() {
    assert_eq!(HTTP_REQUEST_CAP, "http.request");
    assert_eq!(MAX_HTTP_REQUEST_HEADERS, 16);
    assert_eq!(MAX_HTTP_REQUEST_HEADER_VALUE_BYTES, 1024);
    assert_eq!(MAX_HTTP_REQUEST_BODY_BYTES, MAX_ARGS_BYTES / 2);
    assert_eq!(
        MAX_HTTP_REQUEST_RESPONSE_BYTES,
        MAX_HTTP_FETCH_RESPONSE_BYTES
    );
    assert_eq!(MAX_HTTP_RESPONSE_HEADERS, 32);
    assert_eq!(MAX_HTTP_RESPONSE_HEADER_VALUE_BYTES, 2048);
    assert_eq!(MAX_HOST_HEADER_BINDINGS, 64);
    assert_eq!(MAX_SECRET_NAME_BYTES, 64);

    let Some(manifest) = PROVIDER_REGISTRY.get(HTTP_REQUEST_CAP) else {
        assert!(
            PROVIDER_REGISTRY.get(HTTP_REQUEST_CAP).is_some(),
            "http.request must be registered in PROVIDER_REGISTRY"
        );
        return;
    };

    assert_eq!(manifest.name, HTTP_REQUEST_CAP);
    assert_eq!(manifest.version, 1);
    assert_eq!(manifest.kind, ProviderKind::Request);
    assert_eq!(manifest.default_ceiling, DefaultCeiling::Excluded);
    assert_eq!(manifest.side, ProviderSide::Host);
    assert_eq!(manifest.required_scope, RequiredScope::Join);
    assert_eq!(manifest.class, CLASS_NET_OUT);
    assert_eq!(manifest.side_contract_violation(), None);

    assert_eq!(
        manifest.argument_schema,
        ArgumentSchema::JsonObject(&[
            ProviderArgument {
                name: "url",
                value_type: ArgumentType::String,
                required: true,
            },
            ProviderArgument {
                name: "method",
                value_type: ArgumentType::String,
                required: false,
            },
            ProviderArgument {
                name: "headers",
                value_type: ArgumentType::Object,
                required: false,
            },
            ProviderArgument {
                name: "body",
                value_type: ArgumentType::String,
                required: false,
            },
        ])
    );
    assert_eq!(
        manifest.bounds,
        [
            ProviderBound::ArgsBytes(MAX_ARGS_BYTES),
            ProviderBound::IdentifierBytes(MAX_HTTP_FETCH_URL_BYTES),
            ProviderBound::ResponseBytes(MAX_HTTP_REQUEST_RESPONSE_BYTES),
        ]
        .as_slice()
    );
    assert!(
        !world_caps::default_ceiling_names().contains(HTTP_REQUEST_CAP),
        "http.request must remain excluded from default ceilings"
    );
}

#[test]
fn http_method_semantics_parsing_and_serde_roundtrip() {
    assert_eq!(HttpMethod::default(), HttpMethod::Get);

    let table = [
        (HttpMethod::Get, "GET", false, true),
        (HttpMethod::Post, "POST", true, false),
        (HttpMethod::Put, "PUT", true, true),
        (HttpMethod::Patch, "PATCH", true, false),
        (HttpMethod::Delete, "DELETE", true, true),
    ];
    for (method, wire, allows_body, idempotent) in table {
        assert_eq!(method.as_str(), wire);
        assert_eq!(method.allows_body(), allows_body);
        assert_eq!(method.idempotent(), idempotent);
        assert_eq!(HttpMethod::parse(wire).ok(), Some(method));
        assert_eq!(
            HttpMethod::parse(&wire.to_ascii_lowercase()).ok(),
            Some(method)
        );
        let Ok(serialized) = serde_json::to_string(&method) else {
            assert!(serde_json::to_string(&method).is_ok());
            return;
        };
        assert_eq!(serialized, format!("\"{wire}\""));
        assert_eq!(
            serde_json::from_str::<HttpMethod>(&serialized).ok(),
            Some(method)
        );
    }

    for disallowed in ["", "HEAD", "OPTIONS", "TRACE", "CONNECT", "GET "] {
        assert_eq!(
            HttpMethod::parse(disallowed),
            Err(CapError::bad_args_with("method_not_allowed")),
            "method {disallowed:?} must be refused"
        );
    }
}

#[test]
fn validate_http_request_enforces_exact_error_codes_and_boundaries() {
    // Unknown field -> malformed_args (#[serde(deny_unknown_fields)]).
    assert_eq!(
        validate_http_request(&json!({"url": "https://api.example.com/", "extra": 1})),
        Err(CapError::bad_args_with("malformed_args"))
    );
    assert_eq!(
        validate_http_request(&json!({})),
        Err(CapError::bad_args_with("malformed_args"))
    );

    // Invalid URL -> malformed_url.
    for bad_url in [
        "",
        "ws://api.example.com/",
        "ftp://api.example.com/file",
        "https://user:pass@api.example.com/",
    ] {
        assert_eq!(
            validate_http_request(&json!({"url": bad_url})),
            Err(CapError::bad_args_with("malformed_url")),
            "url {bad_url:?} must fail with malformed_url"
        );
    }

    // Disallowed method -> method_not_allowed.
    assert_eq!(
        validate_http_request(&json!({"url": "https://api.example.com/", "method": "HEAD"})),
        Err(CapError::bad_args_with("method_not_allowed"))
    );

    // Too many headers (> 16) checked before header_not_allowed.
    let mut too_many = serde_json::Map::new();
    for idx in 0..=MAX_HTTP_REQUEST_HEADERS {
        too_many.insert(format!("x-h-{idx}"), json!("v"));
    }
    assert_eq!(
        validate_http_request(&json!({
            "url": "https://api.example.com/",
            "headers": too_many,
        })),
        Err(CapError::bad_args_with("too_many_headers"))
    );

    // Unsafe request headers -> header_not_allowed.
    for forbidden in ["Authorization", "Cookie", "Host", "X-Api-Key"] {
        assert_eq!(
            validate_http_request(&json!({
                "url": "https://api.example.com/",
                "headers": { forbidden: "secret" },
            })),
            Err(CapError::bad_args_with("header_not_allowed")),
            "header {forbidden:?} must be refused"
        );
    }

    // Case-colliding safe headers -> duplicate_header.
    assert_eq!(
        validate_http_request(&json!({
            "url": "https://api.example.com/",
            "headers": { "Accept": "application/json", "accept": "text/plain" },
        })),
        Err(CapError::bad_args_with("duplicate_header"))
    );

    // Header value length boundary (1024 ok, 1025 err) and control/whitespace checks.
    let exact_hdr = "v".repeat(MAX_HTTP_REQUEST_HEADER_VALUE_BYTES);
    assert!(
        validate_http_request(&json!({
            "url": "https://api.example.com/",
            "headers": { "Accept": exact_hdr },
        }))
        .is_ok()
    );
    let over_hdr = "v".repeat(MAX_HTTP_REQUEST_HEADER_VALUE_BYTES + 1);
    for bad_val in [
        over_hdr.as_str(),
        "bad\r\nvalue",
        "bad\nvalue",
        "bad\0value",
        " leading",
        "trailing ",
    ] {
        assert_eq!(
            validate_http_request(&json!({
                "url": "https://api.example.com/",
                "headers": { "Accept": bad_val },
            })),
            Err(CapError::bad_args_with("header_value_invalid")),
            "header value {bad_val:?} must be refused"
        );
    }

    // Empty body on GET is allowed; non-empty body on GET is refused.
    assert!(validate_http_request(&json!({"url": "https://api.example.com/", "body": ""})).is_ok());
    assert_eq!(
        validate_http_request(&json!({"url": "https://api.example.com/", "body": "x"})),
        Err(CapError::bad_args_with("body_not_allowed"))
    );

    // Body length boundary on POST (4096 ok, 4097 err).
    let exact_body = "b".repeat(MAX_HTTP_REQUEST_BODY_BYTES);
    assert!(
        validate_http_request(&json!({
            "url": "https://api.example.com/",
            "method": "POST",
            "body": exact_body,
        }))
        .is_ok()
    );
    let over_body = "b".repeat(MAX_HTTP_REQUEST_BODY_BYTES + 1);
    assert_eq!(
        validate_http_request(&json!({
            "url": "https://api.example.com/",
            "method": "POST",
            "body": over_body,
        })),
        Err(CapError::bad_args_with("body_too_large"))
    );
}

#[test]
fn http_request_args_serde_omits_optional_empty_fields() {
    let minimal = HttpRequestArgs {
        url: "https://api.example.com/v1".to_owned(),
        method: None,
        headers: BTreeMap::new(),
        body: None,
    };
    let Ok(wire) = serde_json::to_string(&minimal) else {
        assert!(serde_json::to_string(&minimal).is_ok());
        return;
    };
    assert!(!wire.contains("method"));
    assert!(!wire.contains("headers"));
    assert!(!wire.contains("body"));
    assert_eq!(
        serde_json::from_str::<HttpRequestArgs>(&wire).ok(),
        Some(minimal)
    );
}

#[test]
fn host_header_bindings_validate_canonicalize_and_isolate_redirects() {
    let raw = vec![
        HostHeaderBinding {
            entry: "API.Example.COM.".to_owned(),
            header: "Authorization".to_owned(),
            secret: "api_token.v1-prod".to_owned(),
        },
        HostHeaderBinding {
            entry: "api.example.com:8443".to_owned(),
            header: "X-API-Key".to_owned(),
            secret: "alt_key".to_owned(),
        },
    ];
    let Ok(canonical) = validate_host_header_bindings(&raw) else {
        assert!(validate_host_header_bindings(&raw).is_ok());
        return;
    };
    assert_eq!(canonical[0].entry, "api.example.com");
    assert_eq!(canonical[0].header, "authorization");
    assert_eq!(canonical[1].entry, "api.example.com:8443");
    assert_eq!(canonical[1].header, "x-api-key");

    // Redirect isolation: bare entry matches default 443 only; :8443 matches :8443 only;
    // another host receives zero bindings.
    let matched_default = bindings_for(&canonical, "https://api.example.com/v1");
    assert_eq!(matched_default.len(), 1);
    assert_eq!(matched_default[0].secret, "api_token.v1-prod");

    let matched_port = bindings_for(&canonical, "https://api.example.com:8443/v1");
    assert_eq!(matched_port.len(), 1);
    assert_eq!(matched_port[0].secret, "alt_key");

    assert!(bindings_for(&canonical, "https://other.example.com/v1").is_empty());

    // Unbindable connection/framing headers and safe program headers are rejected.
    for unbindable in [
        "host",
        "connection",
        "content-length",
        "transfer-encoding",
        "upgrade",
        "content-type",
        "accept",
    ] {
        let bad = [HostHeaderBinding {
            entry: "api.example.com".to_owned(),
            header: unbindable.to_owned(),
            secret: "tok".to_owned(),
        }];
        assert!(
            validate_host_header_bindings(&bad).is_err(),
            "binding header {unbindable:?} must be rejected"
        );
    }

    // Secret name path-traversal and charset checks (max 64 bytes).
    let max_secret = "s".repeat(MAX_SECRET_NAME_BYTES);
    assert!(
        validate_host_header_bindings(&[HostHeaderBinding {
            entry: "api.example.com".to_owned(),
            header: "authorization".to_owned(),
            secret: max_secret,
        }])
        .is_ok()
    );
    let over_secret = "s".repeat(MAX_SECRET_NAME_BYTES + 1);
    for bad_secret in ["", ".", "..", "Upper", "a/b", "a\\b", over_secret.as_str()] {
        let bad = [HostHeaderBinding {
            entry: "api.example.com".to_owned(),
            header: "authorization".to_owned(),
            secret: bad_secret.to_owned(),
        }];
        assert!(
            validate_host_header_bindings(&bad).is_err(),
            "secret name {bad_secret:?} must be rejected"
        );
    }

    // Duplicate canonical (entry, header) pair rejected even with different spelling.
    let dup = [
        HostHeaderBinding {
            entry: "API.Example.COM.".to_owned(),
            header: "Authorization".to_owned(),
            secret: "a".to_owned(),
        },
        HostHeaderBinding {
            entry: "api.example.com".to_owned(),
            header: "authorization".to_owned(),
            secret: "b".to_owned(),
        },
    ];
    assert!(validate_host_header_bindings(&dup).is_err());

    // Max bindings boundary: 64 ok, 65 err.
    let max_bindings: Vec<HostHeaderBinding> = (0..MAX_HOST_HEADER_BINDINGS)
        .map(|idx| HostHeaderBinding {
            entry: format!("h{idx}.example.com"),
            header: "authorization".to_owned(),
            secret: format!("sec_{idx}"),
        })
        .collect();
    assert!(validate_host_header_bindings(&max_bindings).is_ok());

    let mut over_bindings = max_bindings;
    over_bindings.push(HostHeaderBinding {
        entry: "overflow.example.com".to_owned(),
        header: "authorization".to_owned(),
        secret: "sec_over".to_owned(),
    });
    assert!(validate_host_header_bindings(&over_bindings).is_err());

    // Serde deny_unknown_fields on HostHeaderBinding.
    let unknown = r#"{"entry":"api.example.com","header":"authorization","secret":"s","x":1}"#;
    assert!(serde_json::from_str::<HostHeaderBinding>(unknown).is_err());
}

#[test]
fn filter_response_headers_and_result_value_budgeting() {
    let over = "x".repeat(MAX_HTTP_RESPONSE_HEADER_VALUE_BYTES + 1);
    let filtered = filter_response_headers([
        ("Set-Cookie", b"sid=secret".as_slice()),
        ("ETag", b" \"v1\" ".as_slice()),
        ("Cache-Control", b"public".as_slice()),
        ("cache-control", b"max-age=60".as_slice()),
        ("Vary", b"bad\r\nline".as_slice()),
        ("Content-Type", &[0xff, 0xfe]),
        ("Link", over.as_bytes()),
        // Subsequent shorter Link must remain dropped because Link overflowed.
        (
            "Link",
            b"<https://api.example.com/next>; rel=\"next\"".as_slice(),
        ),
    ]);

    assert!(!filtered.contains_key("set-cookie"));
    assert!(!filtered.contains_key("vary"));
    assert!(!filtered.contains_key("content-type"));
    assert!(!filtered.contains_key("link"));
    assert_eq!(filtered.get("etag").map(String::as_str), Some("\"v1\""));
    assert_eq!(
        filtered.get("cache-control").map(String::as_str),
        Some("public, max-age=60")
    );

    // Budget shedding drops whole headers from lexicographic end to stay <= MAX_EVENT_BYTES.
    let mut headers = BTreeMap::new();
    headers.insert("age".to_owned(), "10".to_owned());
    headers.insert("etag".to_owned(), "e".repeat(1500));
    headers.insert("x-ratelimit-reset".to_owned(), "r".repeat(1500));

    let body_base64 = "A".repeat(MAX_EVENT_BYTES - 2_000);
    let res = http_request_result_value(
        "req-1",
        "https://api.example.com/v1",
        200,
        headers,
        &body_base64,
        1024,
    );
    assert!(res.is_ok(), "budgeted result should succeed: {res:?}");
    let Ok(val) = res else {
        return;
    };
    let wire = result_event("req-1", Ok(val.clone()));
    assert!(
        wire.len() <= MAX_EVENT_BYTES,
        "serialized result event must fit MAX_EVENT_BYTES"
    );
    let Some(hdr_obj) = val.get("headers").and_then(serde_json::Value::as_object) else {
        assert!(val.get("headers").is_some());
        return;
    };
    assert!(hdr_obj.contains_key("age"));
    assert!(
        !hdr_obj.contains_key("x-ratelimit-reset"),
        "lexicographically last header should be dropped first under budget pressure"
    );

    // Headerless payload exceeding MAX_EVENT_BYTES returns response_too_large.
    let huge_body = "A".repeat(MAX_EVENT_BYTES + 64);
    assert_eq!(
        http_request_result_value(
            "req-2",
            "https://api.example.com/v1",
            200,
            BTreeMap::new(),
            &huge_body,
            MAX_EVENT_BYTES,
        ),
        Err(CapError::failed_with("response_too_large"))
    );
}

proptest! {
    #[test]
    fn prop_all_safe_request_headers_accept_bounded_visible_ascii(
        idx in 0usize..SAFE_REQUEST_HEADERS.len(),
        val in "[!-~]{1,64}",
    ) {
        let name = SAFE_REQUEST_HEADERS[idx];
        let upper_name = name.to_ascii_uppercase();
        let req = validate_http_request(&json!({
            "url": "https://api.example.com/v1",
            "headers": { upper_name: val.clone() },
        }));
        prop_assert!(req.is_ok());
        if let Ok(req) = req {
            prop_assert_eq!(req.headers, vec![(name.to_owned(), val)]);
        }
    }

    #[test]
    fn prop_all_safe_response_headers_keep_valid_and_drop_oversized(
        idx in 0usize..SAFE_RESPONSE_HEADERS.len(),
        val in "[!-~]{1,64}",
    ) {
        let name = SAFE_RESPONSE_HEADERS[idx];
        let kept = filter_response_headers([(name, val.as_bytes())]);
        prop_assert_eq!(kept.get(name).map(String::as_str), Some(val.as_str()));

        let too_long = "z".repeat(MAX_HTTP_RESPONSE_HEADER_VALUE_BYTES + 1);
        let dropped = filter_response_headers([(name, too_long.as_bytes())]);
        prop_assert!(!dropped.contains_key(name));
    }
}
