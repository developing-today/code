#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_caps::http_fetch_url::{
    HttpFetchSource, MAX_HTTP_FETCH_SOURCES, http_fetch_entry_admits, http_fetch_source_admits,
    normalize_http_fetch_host, validate_http_fetch_entry, validate_http_fetch_url,
};

#[test]
fn validate_http_fetch_entry_normalizes_and_rejects_urls_wildcards_and_bad_ports() {
    assert!(MAX_HTTP_FETCH_SOURCES >= 1);
    assert_eq!(
        validate_http_fetch_entry("Example.COM.").expect("normalized host"),
        "example.com"
    );
    assert_eq!(
        validate_http_fetch_entry("API.Example.com:8443").expect("host with port"),
        "api.example.com:8443"
    );

    for bad in [
        "",
        "https://example.com",
        "example.com/path",
        "*.example.com",
        "user@example.com",
        "example.com:99999",
        "example.com:abc",
    ] {
        assert!(
            validate_http_fetch_entry(bad).is_err(),
            "expected err for {bad:?}"
        );
    }
}

#[test]
fn validate_http_fetch_url_enforces_http_https_and_forbids_credentials() {
    assert_eq!(
        validate_http_fetch_url("https://API.Example.COM./v1/data").expect("valid https"),
        "api.example.com"
    );
    assert_eq!(normalize_http_fetch_host("LOCALHOST."), "localhost");

    for bad in [
        "",
        "ftp://example.com/file",
        "file:///etc/passwd",
        "https://user:pass@example.com/secret",
        "not a url",
    ] {
        assert!(
            validate_http_fetch_url(bad).is_err(),
            "expected err for {bad:?}"
        );
    }
}

#[test]
fn http_fetch_admission_is_exact_host_and_port_match() {
    assert!(http_fetch_entry_admits(
        "example.com",
        "https://example.com/path"
    ));
    assert!(http_fetch_entry_admits(
        "example.com",
        "https://example.com:443/path"
    ));
    assert!(!http_fetch_entry_admits(
        "example.com",
        "https://example.com:8443/path"
    ));
    assert!(!http_fetch_entry_admits(
        "example.com",
        "https://sub.example.com/path"
    ));

    let source = HttpFetchSource {
        entry: "api.example.com:8443".to_owned(),
        capture_lifetime_ms: Some(60_000),
    };
    assert!(http_fetch_source_admits(
        &source,
        "https://api.example.com:8443/v1"
    ));
    assert!(!http_fetch_source_admits(
        &source,
        "https://api.example.com/v1"
    ));
}
