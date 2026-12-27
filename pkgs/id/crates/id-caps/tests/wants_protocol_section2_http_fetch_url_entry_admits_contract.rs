//! Contract tests pinning `WANTS_PROTOCOL.md` §2.2 (`http.fetch` limits and URL/entry rules):
//! - `validate_http_fetch_url` exact `MAX_HTTP_FETCH_URL_BYTES` (2048-byte) boundary, scheme,
//!   credential rejection, and host normalization.
//! - `validate_http_fetch_entry` exact 2048-byte boundary, port validation, and forbidden shapes
//!   (scheme, path, userinfo, whitespace, wildcard).
//! - `http_fetch_entry_admits` default-port vs explicit-port and exact-host matching.
//! - `HttpFetchSource` serde (`deny_unknown_fields`, `skip_serializing_if`) and
//!   `http_fetch_source_admits` parity.

use id_caps::world_caps::{
    HttpFetchSource, MAX_HTTP_FETCH_SOURCES, MAX_HTTP_FETCH_URL_BYTES, http_fetch_entry_admits,
    http_fetch_source_admits, normalize_http_fetch_host, validate_http_fetch_entry,
    validate_http_fetch_url,
};

#[test]
fn validate_http_fetch_url_exact_2048_byte_boundary_scheme_and_creds() {
    assert_eq!(MAX_HTTP_FETCH_URL_BYTES, 2_048);
    assert_eq!(MAX_HTTP_FETCH_SOURCES, 64);

    let prefix = "https://example.com/";
    let exact_url = format!(
        "{prefix}{}",
        "a".repeat(MAX_HTTP_FETCH_URL_BYTES.saturating_sub(prefix.len()))
    );
    assert_eq!(exact_url.len(), MAX_HTTP_FETCH_URL_BYTES);
    assert_eq!(
        validate_http_fetch_url(&exact_url).ok().as_deref(),
        Some("example.com")
    );

    let over_url = format!("{exact_url}a");
    assert_eq!(over_url.len(), MAX_HTTP_FETCH_URL_BYTES.saturating_add(1));
    let over_err = validate_http_fetch_url(&over_url);
    assert!(over_err.is_err());
    if let Err(err) = over_err {
        assert!(format!("{err}").contains("http fetch url must be 1 to 2048 bytes"));
    }

    assert!(validate_http_fetch_url("").is_err());

    let ftp_err = validate_http_fetch_url("ftp://example.com/file");
    assert!(ftp_err.is_err());
    if let Err(err) = ftp_err {
        assert!(format!("{err}").contains("http fetch url scheme must be http or https"));
    }

    let creds_err = validate_http_fetch_url("https://user:pass@example.com/");
    assert!(creds_err.is_err());
    if let Err(err) = creds_err {
        assert!(format!("{err}").contains("http fetch url must not carry credentials"));
    }

    assert_eq!(
        validate_http_fetch_url("https://API.Example.COM./v1")
            .ok()
            .as_deref(),
        Some("api.example.com")
    );
    assert_eq!(
        normalize_http_fetch_host("API.Example.COM."),
        "api.example.com"
    );
}

#[test]
fn validate_http_fetch_entry_exact_2048_boundary_port_and_forbidden_shapes() {
    assert_eq!(
        validate_http_fetch_entry("API.Example.COM.").ok().as_deref(),
        Some("api.example.com")
    );
    assert_eq!(
        validate_http_fetch_entry("Example.COM.:8443")
            .ok()
            .as_deref(),
        Some("example.com:8443")
    );
    assert_eq!(
        validate_http_fetch_entry("[::1]:8080").ok().as_deref(),
        Some("[::1]:8080")
    );

    let exact_entry = "h".repeat(MAX_HTTP_FETCH_URL_BYTES);
    assert!(validate_http_fetch_entry(&exact_entry).is_ok());

    let over_entry = "h".repeat(MAX_HTTP_FETCH_URL_BYTES.saturating_add(1));
    for bad_len in ["", over_entry.as_str()] {
        let err = validate_http_fetch_entry(bad_len);
        assert!(err.is_err());
        if let Err(e) = err {
            assert!(format!("{e}").contains("http fetch source entry must be 1 to 2048 bytes"));
        }
    }

    for url_shaped in ["https://example.com", "example.com/a", "u@example.com"] {
        let err = validate_http_fetch_entry(url_shaped);
        assert!(err.is_err());
        if let Err(e) = err {
            assert!(
                format!("{e}")
                    .contains("http fetch source entry must be a host with an optional port, not a url")
            );
        }
    }

    assert!(validate_http_fetch_entry("example.com ").is_err());
    assert!(validate_http_fetch_entry("*.example.com").is_err());
    assert!(validate_http_fetch_entry("example.com:99999").is_err());
    assert!(validate_http_fetch_entry("example.com:abc").is_err());
}

#[test]
fn http_fetch_entry_admits_default_port_explicit_port_and_exact_host_match() {
    assert!(http_fetch_entry_admits(
        "example.com",
        "http://example.com/a"
    ));
    assert!(http_fetch_entry_admits(
        "example.com",
        "http://example.com:80/a"
    ));
    assert!(http_fetch_entry_admits(
        "example.com",
        "https://example.com/a"
    ));
    assert!(http_fetch_entry_admits(
        "example.com",
        "https://example.com:443/a"
    ));
    assert!(http_fetch_entry_admits(
        "example.com",
        "https://EXAMPLE.COM./a"
    ));

    // Bare host never opens non-default ports or subdomains.
    assert!(!http_fetch_entry_admits(
        "example.com",
        "https://example.com:8443/a"
    ));
    assert!(!http_fetch_entry_admits(
        "example.com",
        "https://sub.example.com/a"
    ));

    // Explicit port admits that port only.
    assert!(http_fetch_entry_admits(
        "example.com:8443",
        "https://example.com:8443/a"
    ));
    assert!(!http_fetch_entry_admits(
        "example.com:8443",
        "https://example.com/a"
    ));

    // Invalid URL is never admitted.
    assert!(!http_fetch_entry_admits(
        "example.com",
        "https://user:pass@example.com/a"
    ));
}

#[test]
fn http_fetch_source_admits_and_serde_deny_unknown_fields()
-> Result<(), Box<dyn std::error::Error>> {
    let source = HttpFetchSource {
        entry: String::from("api.example.com"),
        capture_lifetime_ms: None,
    };
    let wire = serde_json::to_string(&source)?;
    assert!(!wire.contains("capture_lifetime_ms"));

    let decoded: HttpFetchSource = serde_json::from_str(&wire)?;
    assert_eq!(decoded, source);

    assert!(http_fetch_source_admits(
        &source,
        "https://api.example.com/data"
    ));
    assert!(!http_fetch_source_admits(
        &source,
        "https://api.example.com:8443/data"
    ));

    let unknown_field = serde_json::from_str::<HttpFetchSource>(
        r#"{"entry":"api.example.com","extra":true}"#,
    );
    assert!(unknown_field.is_err());

    Ok(())
}
