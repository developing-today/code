//! Contract tests locking `WANTS_PROTOCOL.md` Section 2.2 (`http.fetch` URL
//! and allowlist/source entry limits) against `id_caps::world_caps` /
//! `id_caps::http_fetch_url`.
//!
//! While `wants_protocol_section2_limits_contract.rs` pins the numeric value of
//! `MAX_HTTP_FETCH_URL_BYTES` (2048) and `wants_protocol_section2_provider_limits_contract.rs`
//! pins `MAX_HTTP_FETCH_SOURCES` (64), this test locks the runtime boundary
//! enforcement, diagnostic precedence, canonicalization, and fail-closed
//! admission behavior of `validate_http_fetch_url`, `validate_http_fetch_entry`,
//! `normalize_http_fetch_host`, `http_fetch_entry_admits`, and
//! `http_fetch_source_admits` at the exact `MAX_HTTP_FETCH_URL_BYTES` ceiling.

use id_caps::world_caps::{
    HttpFetchSource, MAX_HTTP_FETCH_SOURCES, MAX_HTTP_FETCH_URL_BYTES, http_fetch_entry_admits,
    http_fetch_source_admits, normalize_http_fetch_host, validate_http_fetch_entry,
    validate_http_fetch_url,
};

fn expect_err_contains<T: std::fmt::Debug>(
    result: Result<T, impl std::fmt::Display>,
    expected_substring: &str,
    context: &str,
) -> Result<(), String> {
    match result {
        Ok(value) => Err(format!(
            "{context}: expected Err containing {expected_substring:?}, got Ok({value:?})"
        )),
        Err(err) => {
            let rendered = format!("{err}");
            if rendered.contains(expected_substring) {
                Ok(())
            } else {
                Err(format!(
                    "{context}: expected Err containing {expected_substring:?}, got {rendered:?}"
                ))
            }
        }
    }
}

fn url_of_exact_len(total_bytes: usize) -> String {
    let prefix = "https://example.com/";
    let pad_len = total_bytes.saturating_sub(prefix.len());
    let mut url = String::with_capacity(total_bytes);
    url.push_str(prefix);
    for _ in 0..pad_len {
        url.push('a');
    }
    url
}

#[test]
fn validate_http_fetch_url_enforces_exact_2048_byte_ceiling_and_precedence() -> Result<(), String> {
    assert_eq!(MAX_HTTP_FETCH_URL_BYTES, 2048);
    assert_eq!(MAX_HTTP_FETCH_SOURCES, 64);

    // Exact empty, ceiling, and ceiling + 1 boundaries.
    expect_err_contains(
        validate_http_fetch_url(""),
        "http fetch url must be 1 to 2048 bytes",
        "empty url",
    )?;

    let exact_max = url_of_exact_len(MAX_HTTP_FETCH_URL_BYTES);
    assert_eq!(exact_max.len(), MAX_HTTP_FETCH_URL_BYTES);
    let host = validate_http_fetch_url(&exact_max)
        .map_err(|err| format!("exact MAX_HTTP_FETCH_URL_BYTES url should pass: {err}"))?;
    assert_eq!(host, "example.com");

    let over_max = url_of_exact_len(MAX_HTTP_FETCH_URL_BYTES + 1);
    assert_eq!(over_max.len(), MAX_HTTP_FETCH_URL_BYTES + 1);
    expect_err_contains(
        validate_http_fetch_url(&over_max),
        "http fetch url must be 1 to 2048 bytes",
        "url at MAX_HTTP_FETCH_URL_BYTES + 1",
    )?;

    // Precedence 1: length check precedes URL parsing.
    let over_max_malformed = "not a url ".repeat(210);
    assert!(over_max_malformed.len() > MAX_HTTP_FETCH_URL_BYTES);
    expect_err_contains(
        validate_http_fetch_url(&over_max_malformed),
        "http fetch url must be 1 to 2048 bytes",
        "over-length malformed url must fail on length first",
    )?;

    // Precedence 2: URL parsing precedes scheme check.
    expect_err_contains(
        validate_http_fetch_url("not a valid url"),
        "http fetch url is malformed",
        "malformed url",
    )?;

    // Precedence 3: scheme check precedes credential check.
    expect_err_contains(
        validate_http_fetch_url("ftp://user:pass@example.com/resource"),
        "http fetch url scheme must be http or https",
        "non-http scheme with credentials must fail on scheme first",
    )?;
    expect_err_contains(
        validate_http_fetch_url("file:///etc/passwd"),
        "http fetch url scheme must be http or https",
        "file scheme",
    )?;

    // Precedence 4: credentials rejected for both username and password forms.
    expect_err_contains(
        validate_http_fetch_url("https://user:pass@example.com/"),
        "http fetch url must not carry credentials",
        "user and pass credentials",
    )?;
    expect_err_contains(
        validate_http_fetch_url("https://user@example.com/"),
        "http fetch url must not carry credentials",
        "username-only credentials",
    )?;
    expect_err_contains(
        validate_http_fetch_url("https://:pass@example.com/"),
        "http fetch url must not carry credentials",
        "password-only credentials",
    )?;

    // Canonical host normalization: ASCII lowercase + single trailing dot stripped.
    let normalized = validate_http_fetch_url("HTTPS://Example.COM./v1/items")
        .map_err(|err| format!("valid uppercase trailing-dot url should pass: {err}"))?;
    assert_eq!(normalized, "example.com");
    assert_eq!(
        normalize_http_fetch_host("API.Example.ORG."),
        "api.example.org"
    );
    assert_eq!(
        normalize_http_fetch_host("api.example.org.."),
        "api.example.org."
    );

    Ok(())
}

#[test]
fn validate_http_fetch_entry_enforces_2048_byte_ceiling_and_diagnostic_order() -> Result<(), String>
{
    // Exact empty, ceiling, and ceiling + 1 boundaries.
    expect_err_contains(
        validate_http_fetch_entry(""),
        "http fetch source entry must be 1 to 2048 bytes",
        "empty entry",
    )?;

    let exact_max_entry = "a".repeat(MAX_HTTP_FETCH_URL_BYTES);
    assert_eq!(exact_max_entry.len(), MAX_HTTP_FETCH_URL_BYTES);
    let canonical_max = validate_http_fetch_entry(&exact_max_entry)
        .map_err(|err| format!("exact MAX_HTTP_FETCH_URL_BYTES entry should pass: {err}"))?;
    assert_eq!(canonical_max, exact_max_entry);

    let over_max_entry = format!("https://{}", "a".repeat(MAX_HTTP_FETCH_URL_BYTES));
    assert!(over_max_entry.len() > MAX_HTTP_FETCH_URL_BYTES);
    expect_err_contains(
        validate_http_fetch_entry(&over_max_entry),
        "http fetch source entry must be 1 to 2048 bytes",
        "over-length url-shaped entry must fail on length first",
    )?;

    // Precedence: url-shape (://, /, @) before whitespace before wildcard before port before empty host.
    expect_err_contains(
        validate_http_fetch_entry("https://*.example.com /path:99999"),
        "http fetch source entry must be a host with an optional port, not a url",
        "url-shape precedes whitespace/wildcard/port",
    )?;
    expect_err_contains(
        validate_http_fetch_entry("user@example.com"),
        "http fetch source entry must be a host with an optional port, not a url",
        "at-sign rejected as url",
    )?;
    expect_err_contains(
        validate_http_fetch_entry("*.example .com:99999"),
        "http fetch source entry must not contain whitespace",
        "whitespace precedes wildcard and port",
    )?;
    expect_err_contains(
        validate_http_fetch_entry("*.example.com:99999"),
        "http fetch source entry must not contain a wildcard",
        "wildcard precedes port validation",
    )?;
    expect_err_contains(
        validate_http_fetch_entry("example.com:65536"),
        "http fetch source entry port is not a valid port number",
        "out-of-range u16 port",
    )?;
    expect_err_contains(
        validate_http_fetch_entry("example.com:notaport"),
        "http fetch source entry port is not a valid port number",
        "non-numeric port",
    )?;
    expect_err_contains(
        validate_http_fetch_entry("[::1]:99999"),
        "http fetch source entry port is not a valid port number",
        "bracketed ipv6 invalid port",
    )?;
    expect_err_contains(
        validate_http_fetch_entry("."),
        "http fetch source entry must name a host",
        "single trailing dot normalizes to empty host",
    )?;

    // Canonicalization of valid host, host:port, and bracketed IPv6:port entries.
    assert_eq!(
        validate_http_fetch_entry("Example.COM.")
            .map_err(|err| format!("host canonicalization failed: {err}"))?,
        "example.com"
    );
    assert_eq!(
        validate_http_fetch_entry("Example.COM.:8443")
            .map_err(|err| format!("host:port canonicalization failed: {err}"))?,
        "example.com:8443"
    );
    assert_eq!(
        validate_http_fetch_entry("[::1]:8080")
            .map_err(|err| format!("ipv6:port canonicalization failed: {err}"))?,
        "[::1]:8080"
    );

    Ok(())
}

#[test]
fn http_fetch_admission_enforces_2048_byte_limit_exact_host_and_port_rules() {
    let exact_max = url_of_exact_len(MAX_HTTP_FETCH_URL_BYTES);
    let over_max = url_of_exact_len(MAX_HTTP_FETCH_URL_BYTES + 1);

    assert!(http_fetch_entry_admits("example.com", &exact_max));
    assert!(!http_fetch_entry_admits("example.com", &over_max));

    // Bare host admits only the scheme's default port (spelled out or implicit).
    assert!(http_fetch_entry_admits(
        "Example.COM.",
        "https://example.com/"
    ));
    assert!(http_fetch_entry_admits(
        "example.com",
        "https://example.com:443/"
    ));
    assert!(http_fetch_entry_admits(
        "example.com",
        "http://example.com:80/"
    ));
    assert!(!http_fetch_entry_admits(
        "example.com",
        "https://example.com:8443/"
    ));
    assert!(!http_fetch_entry_admits(
        "example.com",
        "http://example.com:8080/"
    ));

    // No implied subdomains and no wildcards.
    assert!(!http_fetch_entry_admits(
        "example.com",
        "https://sub.example.com/"
    ));
    assert!(!http_fetch_entry_admits(
        "*.example.com",
        "https://sub.example.com/"
    ));

    // Explicit port admits that port only under either scheme.
    assert!(http_fetch_entry_admits(
        "example.com:8443",
        "https://example.com:8443/"
    ));
    assert!(http_fetch_entry_admits(
        "example.com:8443",
        "http://example.com:8443/"
    ));
    assert!(!http_fetch_entry_admits(
        "example.com:8443",
        "https://example.com/"
    ));

    // Out-of-range port entry fails closed.
    assert!(!http_fetch_entry_admits(
        "example.com:70000",
        "https://example.com/"
    ));

    // HttpFetchSource delegates to the same exact-match admission rule.
    let source = HttpFetchSource {
        entry: String::from("example.com"),
        capture_lifetime_ms: Some(60_000),
    };
    assert!(http_fetch_source_admits(&source, &exact_max));
    assert!(!http_fetch_source_admits(&source, &over_max));
    assert!(!http_fetch_source_admits(
        &source,
        "https://example.com:8443/"
    ));
}
