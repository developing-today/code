#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_caps::http_fetch_url::{
    HttpFetchSource, MAX_HTTP_FETCH_SOURCES, http_fetch_entry_admits, http_fetch_source_admits,
    normalize_http_fetch_host, validate_http_fetch_entry, validate_http_fetch_url,
};

#[test]
fn host_normalization_entry_validation_and_url_admission() {
    assert!(MAX_HTTP_FETCH_SOURCES >= 1);
    assert_eq!(normalize_http_fetch_host("Example.COM."), "example.com");

    // Current contract (#18746): an entry is a host with an optional port,
    // never a URL; admission is exact-host (any path), with a bare host
    // admitting only the scheme-default port. validate_http_fetch_url
    // returns the normalized host, not the URL.
    let entry = validate_http_fetch_entry("api.example.com").unwrap();
    assert!(validate_http_fetch_entry("http://insecure.example.com/").is_err());

    let url = validate_http_fetch_url("https://api.example.com/v1/items").unwrap();
    assert!(http_fetch_entry_admits(&entry, &url));
    assert!(!http_fetch_entry_admits(&entry, "https://other.example.com/v1/items"));

    let source = HttpFetchSource {
        entry,
        capture_lifetime_ms: Some(60_000),
    };
    assert!(http_fetch_source_admits(&source, &url));
    // No path-prefix semantics remain: any path on the host is admitted,
    // but a non-default port is not.
    assert!(http_fetch_source_admits(&source, "https://api.example.com/v2/items"));
    assert!(!http_fetch_source_admits(&source, "https://api.example.com:8443/v2/items"));
}
