#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_caps::http_fetch_url::{
    HttpFetchSource, MAX_HTTP_FETCH_SOURCES, http_fetch_entry_admits, http_fetch_source_admits,
    normalize_http_fetch_host, validate_http_fetch_entry, validate_http_fetch_url,
};

#[test]
fn host_normalization_entry_validation_and_url_admission() {
    assert!(MAX_HTTP_FETCH_SOURCES >= 1);
    assert_eq!(normalize_http_fetch_host("Example.COM."), "example.com");

    let entry = validate_http_fetch_entry("https://api.example.com/v1/*").unwrap();
    assert!(validate_http_fetch_entry("http://insecure.example.com/").is_err());

    let url = validate_http_fetch_url("https://api.example.com/v1/items").unwrap();
    assert!(http_fetch_entry_admits(&entry, &url));
    assert!(!http_fetch_entry_admits(&entry, "https://other.example.com/v1/items"));

    let source = HttpFetchSource {
        entry,
        capture_lifetime_ms: Some(60_000),
    };
    assert!(http_fetch_source_admits(&source, &url));
    assert!(!http_fetch_source_admits(&source, "https://api.example.com/v2/items"));
}
