#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_caps::http_fetch_url::{
    HttpFetchSource, MAX_HTTP_FETCH_SOURCES, http_fetch_entry_admits, http_fetch_source_admits,
    normalize_http_fetch_host, validate_http_fetch_entry, validate_http_fetch_url,
};

#[test]
fn host_normalization_lowercases_and_strips_trailing_dot() {
    assert_eq!(MAX_HTTP_FETCH_SOURCES, 64);
    assert_eq!(normalize_http_fetch_host("API.Example.COM."), "api.example.com");
    assert_eq!(normalize_http_fetch_host("example.org"), "example.org");
}

#[test]
fn validate_entry_and_url_accept_https_and_reject_unsafe_schemes() {
    let entry = validate_http_fetch_entry("https://api.example.com/v1/").unwrap();
    assert!(entry.starts_with("https://"));

    let url = validate_http_fetch_url("https://api.example.com/v1/items").unwrap();
    assert!(url.contains("/v1/items"));

    assert!(validate_http_fetch_entry("ftp://example.com/file").is_err());
    assert!(validate_http_fetch_url("javascript:alert(1)").is_err());
    assert!(validate_http_fetch_url("not a url").is_err());
}

#[test]
fn entry_and_source_admission_enforce_origin_and_prefix() {
    let entry = "https://api.example.com/v1/";
    assert!(http_fetch_entry_admits(entry, "https://api.example.com/v1/data"));
    assert!(!http_fetch_entry_admits(entry, "https://api.example.com/v2/data"));
    assert!(!http_fetch_entry_admits(entry, "https://evil.example.com/v1/data"));

    let source = HttpFetchSource {
        entry: entry.to_string(),
        capture_lifetime_ms: None,
    };
    assert!(http_fetch_source_admits(&source, "https://api.example.com/v1/users"));
    assert!(!http_fetch_source_admits(&source, "https://other.org/v1/users"));
}
