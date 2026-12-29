#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_caps::http_fetch_url::{
    HttpFetchSource, MAX_HTTP_FETCH_SOURCES, http_fetch_entry_admits, http_fetch_source_admits,
    normalize_http_fetch_host, validate_http_fetch_entry, validate_http_fetch_url,
};

#[test]
fn host_normalization_lowercases_and_strips_trailing_dot() {
    assert_eq!(MAX_HTTP_FETCH_SOURCES, 64);
    assert_eq!(
        normalize_http_fetch_host("API.Example.COM."),
        "api.example.com"
    );
    assert_eq!(normalize_http_fetch_host("example.org"), "example.org");
}

#[test]
fn validate_entry_and_url_accept_https_and_reject_unsafe_schemes() {
    // Current contract (#18746): an entry is a host with an optional port,
    // never a URL; admission is exact-host (any path), with a bare host
    // admitting only the scheme-default port. validate_http_fetch_url
    // returns the normalized host, not the URL.
    let entry = validate_http_fetch_entry("api.example.com").unwrap();
    assert_eq!(entry, "api.example.com");

    let host = validate_http_fetch_url("https://api.example.com/v1/items").unwrap();
    assert_eq!(host, "api.example.com");

    assert!(validate_http_fetch_entry("ftp://example.com/file").is_err());
    assert!(validate_http_fetch_url("javascript:alert(1)").is_err());
    assert!(validate_http_fetch_url("not a url").is_err());
}

#[test]
fn entry_and_source_admission_enforce_origin_and_prefix() {
    let entry = "api.example.com";
    assert!(http_fetch_entry_admits(
        entry,
        "https://api.example.com/v1/data"
    ));
    // No path-prefix semantics remain, but a non-default port is refused
    // for a bare-host entry.
    assert!(http_fetch_entry_admits(
        entry,
        "https://api.example.com/v2/data"
    ));
    assert!(!http_fetch_entry_admits(
        entry,
        "https://api.example.com:8443/v2/data"
    ));
    assert!(!http_fetch_entry_admits(
        entry,
        "https://evil.example.com/v1/data"
    ));

    let source = HttpFetchSource {
        entry: entry.to_string(),
        capture_lifetime_ms: None,
    };
    assert!(http_fetch_source_admits(
        &source,
        "https://api.example.com/v1/users"
    ));
    assert!(!http_fetch_source_admits(
        &source,
        "https://other.org/v1/users"
    ));
}
