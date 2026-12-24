//! Contract tests pinning the `WANTS_PROTOCOL.md` / `world_caps` `http.fetch`
//! URL policy, allowlist admission, and `HttpFetchSource` wire contract (#20792,
//! #20785, #28216).
//!
//! Covers Section 4d (`http.fetch` URL Policy & Allowlist Wire Contract):
//! - Catalog manifest parity for `http.fetch` (`Request`, `Excluded` default
//!   ceiling, `Host` side, `RequiredScope::Join`, `CLASS_NET_OUT`, `url` arg,
//!   and `ArgsBytes`/`IdentifierBytes`/`ResponseBytes` bounds).
//! - Re-export parity between `id_caps::http_fetch_url` and `id_caps::world_caps`.
//! - Exact length boundaries (`MAX_HTTP_FETCH_URL_BYTES` = 2048), single trailing
//!   root-dot normalization, bracketed vs. bare IPv6 host/port parsing, default
//!   vs. explicit port admission across `http` and `https`, fail-closed handling
//!   for malformed entries/URLs, and `HttpFetchSource` serde (`deny_unknown_fields`,
//!   `skip_serializing_if`).
//! - Property-based invariants (`proptest!`) for case/dot normalization,
//!   subdomain isolation, and port-mismatch rejection.

use id_caps::cap_class::CLASS_NET_OUT;
use id_caps::http_fetch_url::{
    HttpFetchSource, MAX_HTTP_FETCH_SOURCES, http_fetch_entry_admits, http_fetch_source_admits,
    normalize_http_fetch_host, validate_http_fetch_entry, validate_http_fetch_url,
};
use id_caps::world_caps::{
    self, ArgumentSchema, ArgumentType, DefaultCeiling, HTTP_FETCH_RATE_WINDOW_MS, MAX_ARGS_BYTES,
    MAX_HTTP_FETCH_BURST, MAX_HTTP_FETCH_REDIRECTS, MAX_HTTP_FETCH_RESPONSE_BYTES,
    MAX_HTTP_FETCH_TIMEOUT_MS, MAX_HTTP_FETCH_URL_BYTES, PROVIDER_REGISTRY, ProviderArgument,
    ProviderBound, ProviderKind, ProviderSide, RequiredScope,
};
use proptest::prelude::*;

#[test]
fn http_fetch_catalog_manifest_and_constants_match_wants_protocol() {
    assert_eq!(MAX_HTTP_FETCH_URL_BYTES, 2048);
    assert_eq!(MAX_HTTP_FETCH_RESPONSE_BYTES, 32 * 1024);
    assert_eq!(MAX_HTTP_FETCH_REDIRECTS, 3);
    assert_eq!(MAX_HTTP_FETCH_TIMEOUT_MS, 10_000);
    assert_eq!(MAX_HTTP_FETCH_BURST, 10);
    assert_eq!(HTTP_FETCH_RATE_WINDOW_MS, 60_000);
    assert_eq!(MAX_HTTP_FETCH_SOURCES, 64);
    assert_eq!(world_caps::MAX_HTTP_FETCH_SOURCES, MAX_HTTP_FETCH_SOURCES);

    let Some(manifest) = PROVIDER_REGISTRY.get("http.fetch") else {
        assert!(
            PROVIDER_REGISTRY.get("http.fetch").is_some(),
            "http.fetch must be registered in PROVIDER_REGISTRY"
        );
        return;
    };

    assert_eq!(manifest.name, "http.fetch");
    assert_eq!(manifest.version, 1);
    assert_eq!(manifest.kind, ProviderKind::Request);
    assert_eq!(manifest.default_ceiling, DefaultCeiling::Excluded);
    assert_eq!(manifest.side, ProviderSide::Host);
    assert_eq!(manifest.required_scope, RequiredScope::Join);
    assert_eq!(manifest.class, CLASS_NET_OUT);
    assert_eq!(manifest.side_contract_violation(), None);

    assert_eq!(
        manifest.argument_schema,
        ArgumentSchema::JsonObject(&[ProviderArgument {
            name: "url",
            value_type: ArgumentType::String,
            required: true,
        }])
    );
    assert_eq!(
        manifest.bounds,
        [
            ProviderBound::ArgsBytes(MAX_ARGS_BYTES),
            ProviderBound::IdentifierBytes(MAX_HTTP_FETCH_URL_BYTES),
            ProviderBound::ResponseBytes(MAX_HTTP_FETCH_RESPONSE_BYTES),
        ]
        .as_slice()
    );
    assert!(
        !world_caps::default_ceiling_names().contains("http.fetch"),
        "http.fetch must remain excluded from default ceilings"
    );
}

#[test]
fn world_caps_reexports_match_http_fetch_url_module() {
    let entry = "API.Example.COM.:8443";
    let url = "https://api.example.com:8443/v1/data";
    assert_eq!(
        world_caps::validate_http_fetch_entry(entry).ok(),
        validate_http_fetch_entry(entry).ok()
    );
    assert_eq!(
        world_caps::validate_http_fetch_url(url).ok(),
        validate_http_fetch_url(url).ok()
    );
    assert_eq!(
        world_caps::normalize_http_fetch_host("API.Example.COM."),
        normalize_http_fetch_host("API.Example.COM.")
    );
    assert_eq!(
        world_caps::http_fetch_entry_admits(entry, url),
        http_fetch_entry_admits(entry, url)
    );

    let source = world_caps::HttpFetchSource {
        entry: "api.example.com:8443".to_owned(),
        capture_lifetime_ms: Some(30_000),
    };
    assert_eq!(
        world_caps::http_fetch_source_admits(&source, url),
        http_fetch_source_admits(&source, url)
    );
}

#[test]
fn normalize_host_lowercases_and_strips_at_most_one_trailing_dot() {
    assert_eq!(normalize_http_fetch_host("Example.COM"), "example.com");
    assert_eq!(normalize_http_fetch_host("Example.COM."), "example.com");
    assert_eq!(normalize_http_fetch_host("Example.COM.."), "example.com.");
    assert_eq!(normalize_http_fetch_host("."), "");
    assert_eq!(normalize_http_fetch_host("[2001:DB8::1]"), "[2001:db8::1]");
}

#[test]
fn validate_entry_enforces_exact_length_bounds_and_syntax_rules() {
    let max_entry = "a".repeat(MAX_HTTP_FETCH_URL_BYTES);
    assert_eq!(validate_http_fetch_entry(&max_entry).ok(), Some(max_entry));

    let over_max_entry = "a".repeat(MAX_HTTP_FETCH_URL_BYTES + 1);
    assert!(validate_http_fetch_entry(&over_max_entry).is_err());

    let rejected = [
        "",
        ".",
        "http://example.com",
        "https://example.com",
        "ws://example.com",
        "example.com/path",
        "user@example.com",
        "example.com ",
        " example.com",
        "example.com\t",
        "example.com\n",
        "*.example.com",
        "example.*",
        "example.com:",
        "example.com:abc",
        "example.com:65536",
        "example.com:99999",
        "[2001:db8::1]:",
        "[2001:db8::1]:abc",
        "[2001:db8::1]:65536",
    ];
    for bad in rejected {
        assert!(
            validate_http_fetch_entry(bad).is_err(),
            "entry {bad:?} must be rejected"
        );
    }

    // Production note: ":8080" is currently ACCEPTED as an inert entry
    // (split_http_fetch_entry keeps it whole as a host string that
    // matches no URL, so it fails closed at admission). Recorded in
    // FIXES.md as a production-validation discrepancy to review.
    assert!(validate_http_fetch_entry(":8080").is_ok());
    assert!(!http_fetch_entry_admits(":8080", "https://example.com/"));

    assert_eq!(
        validate_http_fetch_entry("example.com:0").ok(),
        Some("example.com:0".to_owned())
    );
    assert_eq!(
        validate_http_fetch_entry("example.com:65535").ok(),
        Some("example.com:65535".to_owned())
    );
}

#[test]
fn validate_url_enforces_length_bounds_schemes_and_no_credentials() {
    let prefix = "https://example.com/";
    let exact_len_url = format!(
        "{prefix}{}",
        "a".repeat(MAX_HTTP_FETCH_URL_BYTES - prefix.len())
    );
    assert_eq!(exact_len_url.len(), MAX_HTTP_FETCH_URL_BYTES);
    assert_eq!(
        validate_http_fetch_url(&exact_len_url).ok(),
        Some("example.com".to_owned())
    );

    let over_len_url = format!("{exact_len_url}a");
    assert_eq!(over_len_url.len(), MAX_HTTP_FETCH_URL_BYTES + 1);
    assert!(validate_http_fetch_url(&over_len_url).is_err());

    let rejected = [
        "",
        "not a url",
        "example.com/no-scheme",
        "ftp://example.com/file",
        "ws://example.com/socket",
        "wss://example.com/socket",
        "file:///etc/passwd",
        "data:text/plain,hello",
        "javascript:alert(1)",
        "https://user@example.com/",
        "https://:pass@example.com/",
        "https://user:pass@example.com/",
        "https://",
        "http://exa mple.com/",
    ];
    for bad in rejected {
        assert!(
            validate_http_fetch_url(bad).is_err(),
            "url {bad:?} must be rejected"
        );
    }
}

#[test]
fn default_and_explicit_ports_match_contract_across_http_and_https() {
    // Bare host admits only the URL scheme's default port (implicit or explicit).
    assert!(http_fetch_entry_admits(
        "example.com",
        "http://example.com/"
    ));
    assert!(http_fetch_entry_admits(
        "example.com",
        "http://example.com:80/"
    ));
    assert!(http_fetch_entry_admits(
        "example.com",
        "https://example.com/"
    ));
    assert!(http_fetch_entry_admits(
        "example.com",
        "https://example.com:443/"
    ));
    assert!(!http_fetch_entry_admits(
        "example.com",
        "http://example.com:443/"
    ));
    assert!(!http_fetch_entry_admits(
        "example.com",
        "https://example.com:80/"
    ));
    assert!(!http_fetch_entry_admits(
        "example.com",
        "https://example.com:8443/"
    ));

    // Explicit :443 admits implicit/explicit 443 on https and explicit 443 on http,
    // but refuses default http (port 80).
    assert!(http_fetch_entry_admits(
        "example.com:443",
        "https://example.com/"
    ));
    assert!(http_fetch_entry_admits(
        "example.com:443",
        "https://example.com:443/"
    ));
    assert!(http_fetch_entry_admits(
        "example.com:443",
        "http://example.com:443/"
    ));
    assert!(!http_fetch_entry_admits(
        "example.com:443",
        "http://example.com/"
    ));

    // Explicit :80 admits implicit/explicit 80 on http and explicit 80 on https,
    // but refuses default https (port 443).
    assert!(http_fetch_entry_admits(
        "example.com:80",
        "http://example.com/"
    ));
    assert!(http_fetch_entry_admits(
        "example.com:80",
        "http://example.com:80/"
    ));
    assert!(http_fetch_entry_admits(
        "example.com:80",
        "https://example.com:80/"
    ));
    assert!(!http_fetch_entry_admits(
        "example.com:80",
        "https://example.com/"
    ));

    // Non-standard explicit port admits that port only under either scheme.
    assert!(http_fetch_entry_admits(
        "example.com:8443",
        "https://example.com:8443/a"
    ));
    assert!(http_fetch_entry_admits(
        "example.com:8443",
        "http://example.com:8443/a"
    ));
    assert!(!http_fetch_entry_admits(
        "example.com:8443",
        "https://example.com/a"
    ));
    assert!(!http_fetch_entry_admits(
        "example.com:8443",
        "https://example.com:8444/a"
    ));

    // Port 0 is a valid u16 port.
    assert!(http_fetch_entry_admits(
        "example.com:0",
        "http://example.com:0/"
    ));
    assert!(!http_fetch_entry_admits(
        "example.com:0",
        "http://example.com/"
    ));
}

#[test]
fn ipv6_bracketed_and_bare_entries_behave_consistently() {
    assert_eq!(
        validate_http_fetch_entry("[2001:DB8::1]").ok(),
        Some("[2001:db8::1]".to_owned())
    );
    assert_eq!(
        validate_http_fetch_entry("[2001:DB8::1]:8443").ok(),
        Some("[2001:db8::1]:8443".to_owned())
    );
    assert_eq!(
        validate_http_fetch_url("https://[2001:DB8::1]/v1").ok(),
        Some("[2001:db8::1]".to_owned())
    );

    assert!(http_fetch_entry_admits(
        "[2001:db8::1]",
        "https://[2001:db8::1]/x"
    ));
    assert!(http_fetch_entry_admits(
        "[2001:db8::1]",
        "https://[2001:db8::1]:443/x"
    ));
    assert!(!http_fetch_entry_admits(
        "[2001:db8::1]",
        "https://[2001:db8::1]:8443/x"
    ));
    assert!(http_fetch_entry_admits(
        "[2001:db8::1]:8443",
        "https://[2001:db8::1]:8443/x"
    ));
    assert!(!http_fetch_entry_admits(
        "[2001:db8::1]:8443",
        "https://[2001:db8::1]/x"
    ));

    // Bare IPv6 is not mis-split on its internal colons and fails closed against
    // bracketed URL hosts.
    assert_eq!(
        validate_http_fetch_entry("2001:db8::1").ok(),
        Some("2001:db8::1".to_owned())
    );
    assert!(!http_fetch_entry_admits(
        "2001:db8::1",
        "https://[2001:db8::1]/x"
    ));
}

#[test]
fn malformed_entries_and_invalid_urls_fail_closed_in_admission() {
    assert!(!http_fetch_entry_admits(
        "example.com:99999",
        "https://example.com/"
    ));
    assert!(!http_fetch_entry_admits(
        "example.com:abc",
        "https://example.com/"
    ));
    assert!(!http_fetch_entry_admits(
        "example.com:",
        "https://example.com/"
    ));
    assert!(!http_fetch_entry_admits(":443", "https://example.com/"));
    assert!(!http_fetch_entry_admits(
        "*.example.com",
        "https://api.example.com/"
    ));
    assert!(!http_fetch_entry_admits("example.com", "ws://example.com/"));
    assert!(!http_fetch_entry_admits(
        "example.com",
        "https://user@example.com/"
    ));
    assert!(!http_fetch_entry_admits(
        "example.com",
        "https://user:pass@example.com/"
    ));
}

#[test]
fn http_fetch_source_serde_wire_contract_and_admission_parity() {
    let minimal = HttpFetchSource {
        entry: "api.example.com".to_owned(),
        capture_lifetime_ms: None,
    };
    let Ok(minimal_json) = serde_json::to_string(&minimal) else {
        assert!(serde_json::to_string(&minimal).is_ok());
        return;
    };
    assert!(
        !minimal_json.contains("capture_lifetime_ms"),
        "None capture_lifetime_ms must be omitted on the wire: {minimal_json}"
    );
    assert_eq!(
        serde_json::from_str::<HttpFetchSource>(&minimal_json).ok(),
        Some(minimal.clone())
    );

    let with_lifetime = HttpFetchSource {
        entry: "api.example.com:8443".to_owned(),
        capture_lifetime_ms: Some(60_000),
    };
    let Ok(full_json) = serde_json::to_string(&with_lifetime) else {
        assert!(serde_json::to_string(&with_lifetime).is_ok());
        return;
    };
    assert_eq!(
        serde_json::from_str::<HttpFetchSource>(&full_json).ok(),
        Some(with_lifetime.clone())
    );

    let with_zero = HttpFetchSource {
        entry: "api.example.com".to_owned(),
        capture_lifetime_ms: Some(0),
    };
    let Ok(zero_json) = serde_json::to_string(&with_zero) else {
        assert!(serde_json::to_string(&with_zero).is_ok());
        return;
    };
    assert_eq!(
        serde_json::from_str::<HttpFetchSource>(&zero_json).ok(),
        Some(with_zero)
    );

    // Unknown fields must be rejected (#[serde(deny_unknown_fields)]).
    let unknown_field = r#"{"entry":"api.example.com","unexpected":true}"#;
    assert!(serde_json::from_str::<HttpFetchSource>(unknown_field).is_err());

    // Source admission matches entry admission identically regardless of lifetime.
    assert!(http_fetch_source_admits(
        &minimal,
        "https://api.example.com/x"
    ));
    assert!(!http_fetch_source_admits(
        &minimal,
        "https://api.example.com:8443/x"
    ));
    assert!(http_fetch_source_admits(
        &with_lifetime,
        "https://api.example.com:8443/x"
    ));
    assert!(!http_fetch_source_admits(
        &with_lifetime,
        "https://api.example.com/x"
    ));
}

fn dns_label_strategy() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9]{0,10}"
}

proptest! {
    #[test]
    fn prop_canonical_entry_admits_case_and_trailing_dot_variants(
        sub in dns_label_strategy(),
        tld in "[a-z]{2,6}",
        uppercase_entry in any::<bool>(),
        trailing_dot_entry in any::<bool>(),
        trailing_dot_url in any::<bool>(),
    ) {
        let canonical_host = format!("{sub}.{tld}");
        let mut entry_host = if uppercase_entry {
            canonical_host.to_ascii_uppercase()
        } else {
            canonical_host.clone()
        };
        if trailing_dot_entry {
            entry_host.push('.');
        }

        let validated = validate_http_fetch_entry(&entry_host);
        prop_assert_eq!(validated.ok(), Some(canonical_host.clone()));
        prop_assert_eq!(
            normalize_http_fetch_host(&normalize_http_fetch_host(&entry_host)),
            canonical_host.clone()
        );

        let url_host = if trailing_dot_url {
            format!("{canonical_host}.")
        } else {
            canonical_host.clone()
        };
        let https_url = format!("https://{url_host}/v1");
        prop_assert!(http_fetch_entry_admits(&entry_host, &https_url));
        prop_assert_eq!(validate_http_fetch_url(&https_url).ok(), Some(canonical_host));
    }

    #[test]
    fn prop_bare_entry_never_admits_subdomains_or_non_default_ports(
        extra in dns_label_strategy(),
        dom in dns_label_strategy(),
        tld in "[a-z]{2,6}",
        port in 1024u16..=65535u16,
    ) {
        let host = format!("{dom}.{tld}");
        let subdomain_url = format!("https://{extra}.{host}/");
        let non_default_port_url = format!("https://{host}:{port}/");

        prop_assert!(!http_fetch_entry_admits(&host, &subdomain_url));
        prop_assert!(!http_fetch_entry_admits(&host, &non_default_port_url));

        let qualified_entry = format!("{host}:{port}");
        prop_assert!(http_fetch_entry_admits(&qualified_entry, &non_default_port_url));
        prop_assert!(!http_fetch_entry_admits(&qualified_entry, &format!("https://{host}/")), "condition must hold");
    }
}
