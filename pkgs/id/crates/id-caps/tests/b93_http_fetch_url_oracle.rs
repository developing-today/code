#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_caps::http_fetch_url::{
    HttpFetchSource, http_fetch_entry_admits, http_fetch_source_admits, normalize_http_fetch_host,
    validate_http_fetch_entry, validate_http_fetch_url,
};

#[test]
fn validate_entry_accepts_canonical_hosts_and_rejects_urls_and_wildcards() {
    assert_eq!(
        validate_http_fetch_entry("API.Example.COM.").unwrap(),
        "api.example.com"
    );
    assert_eq!(
        validate_http_fetch_entry("example.com:8443").unwrap(),
        "example.com:8443"
    );
    assert!(validate_http_fetch_entry("").is_err());
    assert!(validate_http_fetch_entry("https://example.com").is_err());
    assert!(validate_http_fetch_entry("example.com/path").is_err());
    assert!(validate_http_fetch_entry("*.example.com").is_err());
    assert!(validate_http_fetch_entry("user@example.com").is_err());
    assert!(validate_http_fetch_entry("example.com:99999").is_err());
}

#[test]
fn validate_url_enforces_http_https_and_rejects_credentials() {
    assert_eq!(
        validate_http_fetch_url("https://Example.COM./v1/data").unwrap(),
        "example.com"
    );
    assert_eq!(normalize_http_fetch_host("LOCAL.HOST."), "local.host");
    assert!(validate_http_fetch_url("ftp://example.com/file").is_err());
    assert!(validate_http_fetch_url("https://user:pass@example.com/").is_err());
    assert!(validate_http_fetch_url("not a url").is_err());
}

#[test]
fn entry_and_source_admission_enforce_exact_host_and_port_match() {
    assert!(http_fetch_entry_admits(
        "example.com",
        "https://example.com/a"
    ));
    assert!(http_fetch_entry_admits(
        "example.com",
        "https://example.com:443/a"
    ));
    assert!(!http_fetch_entry_admits(
        "example.com",
        "https://example.com:8443/a"
    ));
    assert!(!http_fetch_entry_admits(
        "example.com",
        "https://sub.example.com/a"
    ));
    assert!(http_fetch_entry_admits(
        "example.com:8443",
        "https://example.com:8443/a"
    ));

    let source = HttpFetchSource {
        entry: "api.example.com".to_owned(),
        capture_lifetime_ms: Some(60_000),
    };
    assert!(http_fetch_source_admits(
        &source,
        "https://api.example.com/items"
    ));
    assert!(!http_fetch_source_admits(
        &source,
        "https://other.example.com/items"
    ));
}
