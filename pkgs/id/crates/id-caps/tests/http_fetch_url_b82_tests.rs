#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_caps::http_fetch_url::{
    HttpFetchSource, MAX_HTTP_FETCH_SOURCES, http_fetch_entry_admits, http_fetch_source_admits,
    normalize_http_fetch_host, validate_http_fetch_entry, validate_http_fetch_url,
};

#[test]
fn validate_entry_normalizes_host_and_rejects_urls_or_wildcards() {
    assert_eq!(MAX_HTTP_FETCH_SOURCES, 64);
    assert_eq!(normalize_http_fetch_host("Example.COM."), "example.com");
    assert_eq!(
        validate_http_fetch_entry("API.Example.COM:8443").unwrap(),
        "api.example.com:8443"
    );
    assert!(validate_http_fetch_entry("https://api.example.com").is_err());
    assert!(validate_http_fetch_entry("*.example.com").is_err());
    assert!(validate_http_fetch_entry("api.example.com/path").is_err());
}

#[test]
fn validate_url_and_exact_host_admission() {
    let url = validate_http_fetch_url("https://api.example.com/v1/items").unwrap();
    assert!(url.starts_with("https://api.example.com"));
    assert!(http_fetch_entry_admits("api.example.com", &url));
    assert!(!http_fetch_entry_admits("other.example.com", &url));
}

#[test]
fn http_fetch_source_admits_matching_origin_only() {
    let src = HttpFetchSource {
        entry: "data.example.org".to_owned(),
        capture_lifetime_ms: Some(30_000),
    };
    assert!(http_fetch_source_admits(&src, "https://data.example.org/feed.json"));
    assert!(!http_fetch_source_admits(&src, "https://evil.example.org/feed.json"));
}
