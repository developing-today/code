//! Defensive offline-replay verification suite for `id_caps::http_request` (Refs #21545).
//!
//! Validates HTTP method allowlisting and idempotency classification, request
//! header allowlisting and CRLF/duplicate/size refusal, host credential binding
//! isolation and path-traversal secret-name rejection, redirect-hop binding
//! filtering, and response-header filtering plus event-budget enforcement.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;

use id_caps::http_request::{
    HostHeaderBinding, HttpMethod, MAX_HTTP_REQUEST_BODY_BYTES,
    MAX_HTTP_RESPONSE_HEADER_VALUE_BYTES, bindings_for, filter_response_headers,
    http_request_result_value, validate_host_header_bindings, validate_http_request,
};

#[test]
fn http_method_parse_body_and_idempotency_rules() {
    assert_eq!(HttpMethod::parse("get").expect("get"), HttpMethod::Get);
    assert_eq!(HttpMethod::parse("PoSt").expect("post"), HttpMethod::Post);
    assert_eq!(HttpMethod::parse("PUT").expect("put"), HttpMethod::Put);
    assert_eq!(
        HttpMethod::parse("patch").expect("patch"),
        HttpMethod::Patch
    );
    assert_eq!(
        HttpMethod::parse("delete").expect("delete"),
        HttpMethod::Delete
    );
    assert!(HttpMethod::parse("TRACE").is_err());
    assert!(HttpMethod::parse("CONNECT").is_err());

    assert!(!HttpMethod::Get.allows_body());
    assert!(HttpMethod::Post.allows_body());
    assert!(HttpMethod::Put.allows_body());
    assert!(HttpMethod::Patch.allows_body());
    assert!(HttpMethod::Delete.allows_body());

    // RFC 9110 §9.2.2 idempotency classification for safe retries.
    assert!(HttpMethod::Get.idempotent());
    assert!(HttpMethod::Put.idempotent());
    assert!(HttpMethod::Delete.idempotent());
    assert!(!HttpMethod::Post.idempotent());
    assert!(!HttpMethod::Patch.idempotent());
}

#[test]
fn validate_http_request_rejects_disallowed_headers_duplicates_crlf_and_oversized_body() {
    // Program may never set Authorization or Cookie headers.
    let auth_req = serde_json::json!({
        "url": "https://api.example.com/v1/items",
        "headers": { "Authorization": "Bearer secret" }
    });
    assert!(validate_http_request(&auth_req).is_err());

    // Case-folded duplicate header names must be refused, not silently collapsed.
    let dup_hdr = serde_json::json!({
        "url": "https://api.example.com/v1/items",
        "headers": {
            "Accept": "application/json",
            "accept": "text/plain"
        }
    });
    assert!(validate_http_request(&dup_hdr).is_err());

    // CRLF header-splitting attempt must be refused.
    let crlf_hdr = serde_json::json!({
        "url": "https://api.example.com/v1/items",
        "headers": { "Accept": "application/json\r\nX-Injected: 1" }
    });
    assert!(validate_http_request(&crlf_hdr).is_err());

    // GET with a non-empty body must be refused.
    let get_body = serde_json::json!({
        "url": "https://api.example.com/v1/items",
        "method": "GET",
        "body": "unexpected"
    });
    assert!(validate_http_request(&get_body).is_err());

    // Body exceeding MAX_HTTP_REQUEST_BODY_BYTES must be refused.
    let huge_body = "x".repeat(MAX_HTTP_REQUEST_BODY_BYTES + 1);
    let oversized = serde_json::json!({
        "url": "https://api.example.com/v1/items",
        "method": "POST",
        "body": huge_body
    });
    assert!(validate_http_request(&oversized).is_err());
}

#[test]
fn validate_http_request_normalizes_safe_headers_and_rejects_unknown_fields() {
    let valid = serde_json::json!({
        "url": "https://api.example.com/v1/items",
        "method": "post",
        "headers": {
            "Idempotency-Key": "req-001",
            "Content-Type": "application/json"
        },
        "body": "{\"ok\":true}"
    });
    let req = validate_http_request(&valid).expect("valid POST request");
    assert_eq!(req.method, HttpMethod::Post);
    assert_eq!(
        req.headers,
        vec![
            ("content-type".to_owned(), "application/json".to_owned()),
            ("idempotency-key".to_owned(), "req-001".to_owned()),
        ]
    );
    assert_eq!(req.body, b"{\"ok\":true}");

    // #[serde(deny_unknown_fields)] rejects extra JSON fields.
    let extra = serde_json::json!({
        "url": "https://api.example.com/v1/items",
        "smuggled_option": true
    });
    assert!(validate_http_request(&extra).is_err());
}

#[test]
fn host_header_bindings_reject_unbindable_safe_headers_and_path_traversal_secrets() {
    // Unbindable hop-by-hop / framing header ("host") refused.
    let unbindable = [HostHeaderBinding {
        entry: "api.example.com".to_owned(),
        header: "Host".to_owned(),
        secret: "api_token".to_owned(),
    }];
    assert!(validate_host_header_bindings(&unbindable).is_err());

    // Program-settable safe header ("accept") cannot also be bound to a host secret.
    let safe_collision = [HostHeaderBinding {
        entry: "api.example.com".to_owned(),
        header: "Accept".to_owned(),
        secret: "api_token".to_owned(),
    }];
    assert!(validate_host_header_bindings(&safe_collision).is_err());

    // Path-traversal and uppercase secret names refused.
    for bad_secret in ["..", ".", "../escape", "UPPER_SECRET", ""] {
        let bad = [HostHeaderBinding {
            entry: "api.example.com".to_owned(),
            header: "Authorization".to_owned(),
            secret: bad_secret.to_owned(),
        }];
        assert!(validate_host_header_bindings(&bad).is_err());
    }

    // Duplicate (entry, header) pair refused even under differing case.
    let dup = [
        HostHeaderBinding {
            entry: "api.example.com".to_owned(),
            header: "Authorization".to_owned(),
            secret: "tok_a".to_owned(),
        },
        HostHeaderBinding {
            entry: "api.example.com".to_owned(),
            header: "authorization".to_owned(),
            secret: "tok_b".to_owned(),
        },
    ];
    assert!(validate_host_header_bindings(&dup).is_err());
}

#[test]
fn bindings_for_isolates_credentials_across_redirect_hosts() {
    let raw = [
        HostHeaderBinding {
            entry: "api.example.com".to_owned(),
            header: "Authorization".to_owned(),
            secret: "example_api_secret".to_owned(),
        },
        HostHeaderBinding {
            entry: "other.example.net".to_owned(),
            header: "X-Api-Key".to_owned(),
            secret: "other_api_secret".to_owned(),
        },
    ];
    let checked = validate_host_header_bindings(&raw).expect("valid bindings");
    assert_eq!(checked[0].header, "authorization");
    assert_eq!(checked[1].header, "x-api-key");

    // First hop gets only api.example.com's binding.
    let hop1 = bindings_for(&checked, "https://api.example.com/v1/resource");
    assert_eq!(hop1.len(), 1);
    assert_eq!(hop1[0].secret, "example_api_secret");

    // Redirect to an unbound third-party host receives zero credentials.
    let hop2 = bindings_for(&checked, "https://cdn.thirdparty.invalid/file");
    assert!(hop2.is_empty());
}

#[test]
fn filter_response_headers_and_result_value_drop_unsafe_and_enforce_event_budget() {
    let long_etag = "a".repeat(MAX_HTTP_RESPONSE_HEADER_VALUE_BYTES + 1);
    let raw: Vec<(&str, &[u8])> = vec![
        ("Set-Cookie", b"session=secret; HttpOnly"),
        ("X-Internal-Secret", b"do-not-expose"),
        ("ETag", b"\"v1\""),
        ("Cache-Control", b"no-cache"),
        ("Cache-Control", b"no-store"),
        ("Link", long_etag.as_bytes()),
    ];
    let filtered = filter_response_headers(raw);
    assert!(!filtered.contains_key("set-cookie"));
    assert!(!filtered.contains_key("x-internal-secret"));
    assert!(!filtered.contains_key("link"));
    assert_eq!(filtered.get("etag").map(String::as_str), Some("\"v1\""));
    assert_eq!(
        filtered.get("cache-control").map(String::as_str),
        Some("no-cache, no-store")
    );

    let ok_val = http_request_result_value(
        "req-1",
        "https://api.example.com/v1",
        200,
        filtered,
        "aGVsbG8=",
        5,
    )
    .expect("fits within MAX_EVENT_BYTES");
    assert_eq!(ok_val["status"], serde_json::json!(200));

    // An impossibly large body that cannot fit even headerless must return Err.
    let huge_b64 = "A".repeat(1024 * 1024);
    assert!(
        http_request_result_value(
            "req-2",
            "https://api.example.com/v1",
            200,
            BTreeMap::new(),
            &huge_b64,
            768 * 1024,
        )
        .is_err()
    );
}
