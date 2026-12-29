//! Contract tests for `WANTS_PROTOCOL.md` §2.2 (`http.fetch` URL limit).
//!
//! Verifies exact `MAX_HTTP_FETCH_URL_BYTES` (`2048`) boundary enforcement in
//! `validate_http_fetch_url`, `validate_http_fetch_entry`,
//! `http_fetch_entry_admits`, and `http_fetch_source_admits`, along with
//! trailing-dot host normalization, default-port vs explicit-port admission,
//! and credential/scheme rejection.

use id_caps::world_caps::{
    HttpFetchSource, MAX_HTTP_FETCH_SOURCES, MAX_HTTP_FETCH_URL_BYTES, http_fetch_entry_admits,
    http_fetch_source_admits, normalize_http_fetch_host, validate_http_fetch_entry,
    validate_http_fetch_url,
};

#[test]
fn validate_http_fetch_url_enforces_exact_2048_byte_limit() {
    assert_eq!(MAX_HTTP_FETCH_URL_BYTES, 2_048);
    assert_eq!(MAX_HTTP_FETCH_SOURCES, 64);

    let prefix = "https://example.com/";
    let exact_url = format!(
        "{prefix}{}",
        "a".repeat(MAX_HTTP_FETCH_URL_BYTES - prefix.len())
    );
    assert_eq!(exact_url.len(), MAX_HTTP_FETCH_URL_BYTES);
    assert_eq!(
        validate_http_fetch_url(&exact_url).ok().as_deref(),
        Some("example.com")
    );

    let over_url = format!("{exact_url}b");
    assert_eq!(over_url.len(), MAX_HTTP_FETCH_URL_BYTES + 1);
    assert!(validate_http_fetch_url(&over_url).is_err());
    assert!(validate_http_fetch_url("").is_err());

    // Oversize URL fails closed in admission helpers even when host matches.
    assert!(http_fetch_entry_admits("example.com", &exact_url));
    assert!(!http_fetch_entry_admits("example.com", &over_url));

    let source = HttpFetchSource {
        entry: "EXAMPLE.COM.".to_owned(),
        capture_lifetime_ms: Some(60_000),
    };
    assert!(http_fetch_source_admits(&source, &exact_url));
    assert!(!http_fetch_source_admits(&source, &over_url));
}

#[test]
fn validate_http_fetch_entry_enforces_exact_byte_limit_and_host_normalization() {
    let exact_entry = "a".repeat(MAX_HTTP_FETCH_URL_BYTES);
    assert_eq!(exact_entry.len(), MAX_HTTP_FETCH_URL_BYTES);
    assert_eq!(
        validate_http_fetch_entry(&exact_entry).ok().as_deref(),
        Some(exact_entry.as_str())
    );

    let over_entry = "a".repeat(MAX_HTTP_FETCH_URL_BYTES + 1);
    assert!(validate_http_fetch_entry(&over_entry).is_err());
    assert!(validate_http_fetch_entry("").is_err());

    assert_eq!(
        normalize_http_fetch_host("API.Example.COM."),
        "api.example.com"
    );
    assert_eq!(
        validate_http_fetch_entry("API.Example.COM.:8443")
            .ok()
            .as_deref(),
        Some("api.example.com:8443")
    );
    assert!(validate_http_fetch_entry("https://example.com").is_err());
    assert!(validate_http_fetch_entry("*.example.com").is_err());
    assert!(validate_http_fetch_entry("example.com:99999").is_err());
}

#[test]
fn http_fetch_url_rejects_credentials_non_http_schemes_and_mismatched_ports() {
    assert!(validate_http_fetch_url("https://user:pass@example.com/path").is_err());
    assert!(validate_http_fetch_url("ftp://example.com/file").is_err());
    assert!(validate_http_fetch_url("file:///etc/passwd").is_err());

    // Bare host admits scheme default port (443 for https, 80 for http) only.
    assert!(http_fetch_entry_admits(
        "example.com",
        "https://example.com:443/ok"
    ));
    assert!(http_fetch_entry_admits(
        "example.com",
        "http://example.com:80/ok"
    ));
    assert!(!http_fetch_entry_admits(
        "example.com",
        "https://example.com:8443/no"
    ));

    // Explicit port entry admits that port only.
    assert!(http_fetch_entry_admits(
        "example.com:8443",
        "https://example.com:8443/ok"
    ));
    assert!(!http_fetch_entry_admits(
        "example.com:8443",
        "https://example.com/no"
    ));
    // Out-of-range port in entry fails closed.
    assert!(!http_fetch_entry_admits(
        "example.com:70000",
        "https://example.com/no"
    ));
}
