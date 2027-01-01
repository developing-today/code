//! Contract tests pinning `WANTS_PROTOCOL.md` Section 2.2 (lines 149-156):
//! all 8 `http.request` limit constants, `HostHeaderBinding` validation and
//! `MAX_HOST_HEADER_BINDINGS` / `MAX_SECRET_NAME_BYTES` bounds, `bindings_for`
//! host scoping, and `filter_response_headers` safe-list & 2048-byte drop rules.

use id_caps::http_request::{
    HostHeaderBinding, MAX_HOST_HEADER_BINDINGS, MAX_HTTP_REQUEST_BODY_BYTES,
    MAX_HTTP_REQUEST_HEADER_VALUE_BYTES, MAX_HTTP_REQUEST_HEADERS, MAX_HTTP_REQUEST_RESPONSE_BYTES,
    MAX_HTTP_RESPONSE_HEADER_VALUE_BYTES, MAX_HTTP_RESPONSE_HEADERS, MAX_SECRET_NAME_BYTES,
    bindings_for, filter_response_headers, validate_host_header_bindings,
};
use id_caps::world_caps::{MAX_ARGS_BYTES, MAX_HTTP_FETCH_RESPONSE_BYTES};

#[test]
fn http_request_section2_limit_constants_match_spec() {
    assert_eq!(MAX_HTTP_REQUEST_HEADERS, 16);
    assert_eq!(MAX_HTTP_REQUEST_HEADER_VALUE_BYTES, 1024);
    assert_eq!(MAX_HTTP_REQUEST_BODY_BYTES, 4096);
    assert_eq!(MAX_HTTP_REQUEST_BODY_BYTES, MAX_ARGS_BYTES / 2);
    assert_eq!(MAX_HTTP_REQUEST_RESPONSE_BYTES, 32_768);
    assert_eq!(
        MAX_HTTP_REQUEST_RESPONSE_BYTES,
        MAX_HTTP_FETCH_RESPONSE_BYTES
    );
    assert_eq!(MAX_HTTP_RESPONSE_HEADERS, 32);
    assert_eq!(MAX_HTTP_RESPONSE_HEADER_VALUE_BYTES, 2048);
    assert_eq!(MAX_HOST_HEADER_BINDINGS, 64);
    assert_eq!(MAX_SECRET_NAME_BYTES, 64);
}

#[test]
fn host_header_bindings_enforce_count_secret_name_and_header_rules() {
    // Exactly MAX_HOST_HEADER_BINDINGS (64) valid bindings pass.
    let mut sixty_four = Vec::with_capacity(MAX_HOST_HEADER_BINDINGS);
    for i in 0..MAX_HOST_HEADER_BINDINGS {
        sixty_four.push(HostHeaderBinding {
            entry: format!("api-{i}.example.com"),
            header: String::from("X-Api-Key"),
            secret: format!("api_key_{i}"),
        });
    }
    let validated = validate_host_header_bindings(&sixty_four);
    assert!(validated.is_ok());
    if let Ok(checked) = validated {
        assert_eq!(checked.len(), MAX_HOST_HEADER_BINDINGS);
        assert_eq!(checked[0].header, "x-api-key");
        // bindings_for matches exact host and never leaks across hosts or ports.
        let matched = bindings_for(&checked, "https://api-0.example.com/v1/items");
        assert_eq!(matched.len(), 1);
        assert_eq!(matched[0].secret, "api_key_0");
        assert!(bindings_for(&checked, "https://api-0.example.com:8443/v1/items").is_empty());
        assert!(bindings_for(&checked, "https://other.example.com/v1/items").is_empty());
    }

    // Exceeding MAX_HOST_HEADER_BINDINGS (65) is rejected.
    sixty_four.push(HostHeaderBinding {
        entry: String::from("api-overflow.example.com"),
        header: String::from("x-api-key"),
        secret: String::from("api_key_overflow"),
    });
    assert!(validate_host_header_bindings(&sixty_four).is_err());

    // Secret name length boundary (1..=MAX_SECRET_NAME_BYTES) and traversal/case rejection.
    let max_secret = "s".repeat(MAX_SECRET_NAME_BYTES);
    let over_secret = "s".repeat(MAX_SECRET_NAME_BYTES + 1);
    assert!(
        validate_host_header_bindings(&[HostHeaderBinding {
            entry: String::from("api.example.com"),
            header: String::from("authorization"),
            secret: max_secret,
        }])
        .is_ok()
    );
    for bad_secret in [
        over_secret,
        String::new(),
        String::from("."),
        String::from(".."),
        String::from("BadCase"),
    ] {
        assert!(
            validate_host_header_bindings(&[HostHeaderBinding {
                entry: String::from("api.example.com"),
                header: String::from("authorization"),
                secret: bad_secret,
            }])
            .is_err()
        );
    }

    // Unbindable headers and program-settable safe headers are rejected.
    for forbidden in [
        "host",
        "connection",
        "content-length",
        "accept",
        "content-type",
    ] {
        assert!(
            validate_host_header_bindings(&[HostHeaderBinding {
                entry: String::from("api.example.com"),
                header: String::from(forbidden),
                secret: String::from("tok"),
            }])
            .is_err()
        );
    }

    // Duplicate (entry, header) pair is rejected case-insensitively.
    assert!(
        validate_host_header_bindings(&[
            HostHeaderBinding {
                entry: String::from("API.example.com"),
                header: String::from("Authorization"),
                secret: String::from("tok_a"),
            },
            HostHeaderBinding {
                entry: String::from("api.example.com"),
                header: String::from("authorization"),
                secret: String::from("tok_b"),
            },
        ])
        .is_err()
    );
}

#[test]
fn filter_response_headers_enforces_safe_list_join_and_2048_drop_rule() {
    let exact_max = "a".repeat(MAX_HTTP_RESPONSE_HEADER_VALUE_BYTES);
    let over_max = "b".repeat(MAX_HTTP_RESPONSE_HEADER_VALUE_BYTES + 1);
    let half_plus = "c".repeat(MAX_HTTP_RESPONSE_HEADER_VALUE_BYTES / 2 + 10);

    let raw: Vec<(&str, &[u8])> = vec![
        ("Set-Cookie", b"sid=secret"),
        ("X-Custom-Internal", b"drop-me"),
        ("ETag", exact_max.as_bytes()),
        ("Link", over_max.as_bytes()),
        ("Cache-Control", b"public"),
        ("cache-control", b"max-age=60"),
        // Repeated header whose joined length exceeds MAX_HTTP_RESPONSE_HEADER_VALUE_BYTES is dropped whole.
        ("Vary", half_plus.as_bytes()),
        ("vary", half_plus.as_bytes()),
        // Control chars and invalid UTF-8 are dropped.
        ("Retry-After", b"10\r\nEvil: 1"),
        ("Content-Type", &[0xff, 0xfe]),
    ];

    let kept = filter_response_headers(raw);
    assert!(kept.get("set-cookie").is_none());
    assert!(kept.get("x-custom-internal").is_none());
    assert_eq!(
        kept.get("etag").map(String::as_str),
        Some(exact_max.as_str())
    );
    assert!(kept.get("link").is_none());
    assert_eq!(
        kept.get("cache-control").map(String::as_str),
        Some("public, max-age=60")
    );
    assert!(kept.get("vary").is_none());
    assert!(kept.get("retry-after").is_none());
    assert!(kept.get("content-type").is_none());
    assert_eq!(kept.len(), 2);
}
