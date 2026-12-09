#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_caps::http_fetch_url::{
    HttpFetchSource, MAX_HTTP_FETCH_SOURCES, http_fetch_entry_admits, http_fetch_source_admits,
    normalize_http_fetch_host, validate_http_fetch_entry, validate_http_fetch_url,
};

#[test]
fn host_normalization_lowercases_and_trims_trailing_dot() {
    assert!(MAX_HTTP_FETCH_SOURCES >= 1);
    assert_eq!(normalize_http_fetch_host("Example.COM."), "example.com");
    assert_eq!(normalize_http_fetch_host("API.Example.Org"), "api.example.org");
}

#[test]
fn validate_entry_and_url_enforce_https_and_reject_bad_schemes() {
    let entry = validate_http_fetch_entry("https://example.com/api/").expect("valid entry");
    assert!(entry.starts_with("https://example.com"));

    assert!(validate_http_fetch_url("https://example.com/api/v1").is_ok());
    assert!(validate_http_fetch_url("ftp://example.com/file").is_err());
    assert!(validate_http_fetch_entry("not a url").is_err());
}

#[test]
fn source_admission_allows_matching_prefix_and_rejects_other_hosts() {
    let source = HttpFetchSource {
        entry: "https://example.com/api/".to_owned(),
        capture_lifetime_ms: Some(60_000),
    };
    assert!(http_fetch_source_admits(&source, "https://example.com/api/items"));
    assert!(!http_fetch_source_admits(&source, "https://evil.example/api/items"));
    assert!(http_fetch_entry_admits(
        "https://example.com/api/",
        "https://example.com/api/v2"
    ));
}
