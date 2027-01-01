//! Property-based tests for `id_caps::http_fetch_url` (#1062, #18746).
//!
//! Covers host normalization idempotence, canonical source entry validation,
//! exact host/port admission without wildcard or subdomain expansion,
//! scheme and credential rejection, bracketed IPv6 handling, and
//! `HttpFetchSource` serde round-trip with unknown-field rejection.

use id_caps::http_fetch_url::{
    HttpFetchSource, MAX_HTTP_FETCH_SOURCES, http_fetch_entry_admits, http_fetch_source_admits,
    normalize_http_fetch_host, validate_http_fetch_entry, validate_http_fetch_url,
};
use proptest::prelude::*;

fn arb_domain_host() -> impl Strategy<Value = String> {
    (
        "[a-zA-Z][a-zA-Z0-9]{0,8}",
        "[a-zA-Z][a-zA-Z0-9]{0,8}",
        prop_oneof![Just("com"), Just("org"), Just("net"), Just("example")],
    )
        .prop_map(|(a, b, tld)| format!("{a}.{b}.{tld}"))
}

fn arb_label() -> impl Strategy<Value = String> {
    "[a-zA-Z][a-zA-Z0-9]{0,8}"
}

fn arb_non_http_scheme() -> impl Strategy<Value = &'static str> {
    prop_oneof![
        Just("ftp"),
        Just("file"),
        Just("ws"),
        Just("wss"),
        Just("gopher"),
        Just("data"),
    ]
}

proptest! {
    #[test]
    fn normalize_host_is_idempotent_and_strips_one_trailing_dot(
        host in arb_domain_host(),
    ) {
        let norm = normalize_http_fetch_host(&host);
        prop_assert_eq!(normalize_http_fetch_host(&norm), norm.clone());
        prop_assert_eq!(norm.clone(), host.to_ascii_lowercase());
        let with_dot = format!("{host}.");
        prop_assert_eq!(normalize_http_fetch_host(&with_dot), norm);
    }

    #[test]
    fn bare_host_entry_validates_canonically_and_admits_default_ports_only(
        host in arb_domain_host(),
        non_default_https_port in (1u16..=65535u16).prop_filter("not 443", |p| *p != 443),
        non_default_http_port in (1u16..=65535u16).prop_filter("not 80", |p| *p != 80),
    ) {
        let canon = validate_http_fetch_entry(&host);
        prop_assert!(canon.is_ok(), "valid domain host should pass validation");
        if let Ok(canon_host) = canon {
            prop_assert_eq!(canon_host.clone(), normalize_http_fetch_host(&host));
            prop_assert_eq!(
                validate_http_fetch_entry(&canon_host).ok(),
                Some(canon_host.clone())
            );

            let https_default = format!("https://{host}/api/v1");
            let https_explicit_default = format!("https://{host}:443/api/v1");
            let http_default = format!("http://{host}/api/v1");
            let http_explicit_default = format!("http://{host}:80/api/v1");
            let https_other = format!("https://{host}:{non_default_https_port}/api/v1");
            let http_other = format!("http://{host}:{non_default_http_port}/api/v1");

            prop_assert!(http_fetch_entry_admits(&canon_host, &https_default));
            prop_assert!(http_fetch_entry_admits(&canon_host, &https_explicit_default));
            prop_assert!(http_fetch_entry_admits(&canon_host, &http_default));
            prop_assert!(http_fetch_entry_admits(&canon_host, &http_explicit_default));
            prop_assert!(!http_fetch_entry_admits(&canon_host, &https_other));
            prop_assert!(!http_fetch_entry_admits(&canon_host, &http_other));
        }
    }

    #[test]
    fn explicit_port_entry_admits_exact_port_only_and_matches_source_helper(
        host in arb_domain_host(),
        port in 1u16..=65535u16,
        other_port in 1u16..=65535u16,
        lifetime in prop::option::of(any::<u64>()),
    ) {
        prop_assume!(port != other_port);
        let entry = format!("{host}:{port}");
        let validated = validate_http_fetch_entry(&entry);
        prop_assert!(validated.is_ok(), "host:port entry should validate");
        if let Ok(canon) = validated {
            let expected = format!("{}:{port}", normalize_http_fetch_host(&host));
            prop_assert_eq!(canon.clone(), expected);

            let source = HttpFetchSource {
                entry: canon.clone(),
                capture_lifetime_ms: lifetime,
            };
            let https_match = format!("https://{host}:{port}/resource");
            let http_match = format!("http://{host}:{port}/resource");
            let https_mismatch = format!("https://{host}:{other_port}/resource");

            prop_assert!(http_fetch_entry_admits(&canon, &https_match));
            prop_assert!(http_fetch_entry_admits(&canon, &http_match));
            prop_assert!(!http_fetch_entry_admits(&canon, &https_mismatch));

            prop_assert_eq!(
                http_fetch_source_admits(&source, &https_match),
                http_fetch_entry_admits(&canon, &https_match)
            );
            prop_assert_eq!(
                http_fetch_source_admits(&source, &https_mismatch),
                http_fetch_entry_admits(&canon, &https_mismatch)
            );
        }
    }

    #[test]
    fn allowlist_never_implies_subdomains_or_accepts_wildcards(
        sub in arb_label(),
        host in arb_domain_host(),
    ) {
        let sub_url = format!("https://{sub}.{host}/");
        prop_assert!(!http_fetch_entry_admits(&host, &sub_url));

        let wildcard_entry = format!("*.{host}");
        prop_assert!(validate_http_fetch_entry(&wildcard_entry).is_err());
        prop_assert!(!http_fetch_entry_admits(&wildcard_entry, &sub_url));
    }

    #[test]
    fn non_http_schemes_and_credentials_are_rejected_and_never_admitted(
        host in arb_domain_host(),
        scheme in arb_non_http_scheme(),
        user in arb_label(),
        pass in arb_label(),
    ) {
        let bad_scheme_url = format!("{scheme}://{host}/item");
        prop_assert!(validate_http_fetch_url(&bad_scheme_url).is_err());
        prop_assert!(!http_fetch_entry_admits(&host, &bad_scheme_url));

        let user_only_url = format!("https://{user}@{host}/item");
        prop_assert!(validate_http_fetch_url(&user_only_url).is_err());
        prop_assert!(!http_fetch_entry_admits(&host, &user_only_url));

        let user_pass_url = format!("https://{user}:{pass}@{host}/item");
        prop_assert!(validate_http_fetch_url(&user_pass_url).is_err());
        prop_assert!(!http_fetch_entry_admits(&host, &user_pass_url));
    }

    #[test]
    fn malformed_entries_with_url_syntax_whitespace_or_overflow_ports_fail_closed(
        host in arb_domain_host(),
        bad_port in 65536u32..=999_999u32,
    ) {
        let with_scheme = format!("https://{host}");
        let with_path = format!("{host}/path");
        let with_at = format!("user@{host}");
        let with_space = format!(" {host}");
        let with_overflow_port = format!("{host}:{bad_port}");

        prop_assert!(validate_http_fetch_entry(&with_scheme).is_err());
        prop_assert!(validate_http_fetch_entry(&with_path).is_err());
        prop_assert!(validate_http_fetch_entry(&with_at).is_err());
        prop_assert!(validate_http_fetch_entry(&with_space).is_err());
        prop_assert!(validate_http_fetch_entry(&with_overflow_port).is_err());

        let ok_url = format!("https://{host}/");
        prop_assert!(!http_fetch_entry_admits(&with_overflow_port, &ok_url));
    }

    #[test]
    fn http_fetch_source_serde_roundtrip_preserves_fields(
        host in arb_domain_host(),
        lifetime in prop::option::of(any::<u64>()),
    ) {
        let source = HttpFetchSource {
            entry: normalize_http_fetch_host(&host),
            capture_lifetime_ms: lifetime,
        };
        let encoded = serde_json::to_string(&source);
        prop_assert!(encoded.is_ok(), "HttpFetchSource should serialize to JSON");
        if let Ok(json) = encoded {
            if lifetime.is_none() {
                prop_assert!(!json.contains("capture_lifetime_ms"));
            }
            let decoded: Result<HttpFetchSource, _> = serde_json::from_str(&json);
            prop_assert_eq!(decoded.ok(), Some(source));
        }
    }
}

#[test]
fn ipv6_bracketed_entries_and_boundary_rejections() {
    assert_eq!(MAX_HTTP_FETCH_SOURCES, 64);

    assert!(validate_http_fetch_entry("").is_err());
    assert!(validate_http_fetch_url("").is_err());
    assert!(validate_http_fetch_entry(".").is_err());
    assert!(!http_fetch_entry_admits("example.com", "not a url"));
    assert!(!http_fetch_entry_admits(
        "example.com:notaport",
        "https://example.com/"
    ));

    assert_eq!(
        validate_http_fetch_entry("[::1]").ok(),
        Some(String::from("[::1]"))
    );
    assert!(http_fetch_entry_admits("[::1]", "https://[::1]/health"));
    assert!(!http_fetch_entry_admits(
        "[::1]",
        "https://[::1]:8443/health"
    ));

    assert_eq!(
        validate_http_fetch_entry("[2001:DB8::1]:8443").ok(),
        Some(String::from("[2001:db8::1]:8443"))
    );
    assert!(http_fetch_entry_admits(
        "[2001:db8::1]:8443",
        "https://[2001:db8::1]:8443/data"
    ));
    assert!(!http_fetch_entry_admits(
        "[2001:db8::1]:8443",
        "https://[2001:db8::1]/data"
    ));

    let unknown_field_json = r#"{"entry":"example.com","extra_field":true}"#;
    let decoded: Result<HttpFetchSource, _> = serde_json::from_str(unknown_field_json);
    assert!(
        decoded.is_err(),
        "HttpFetchSource must reject unknown fields"
    );
}
