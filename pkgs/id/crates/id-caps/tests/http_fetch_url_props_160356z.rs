//! Property-based tests for `id_caps::http_fetch_url` host normalization,
//! source entry validation, URL validation, and exact-match host/port admission
//! (Refs #20785, #4403).

use id_caps::http_fetch_url::{
    HttpFetchSource, http_fetch_entry_admits, http_fetch_source_admits, normalize_http_fetch_host,
    validate_http_fetch_entry, validate_http_fetch_url,
};
use id_caps::world_caps::MAX_HTTP_FETCH_URL_BYTES;
use proptest::prelude::*;

fn arb_label() -> impl Strategy<Value = String> {
    "[a-zA-Z][a-zA-Z0-9-]{0,10}[a-zA-Z0-9]"
}

fn arb_domain() -> impl Strategy<Value = String> {
    (arb_label(), arb_label()).prop_map(|(a, b)| format!("{a}.{b}.example"))
}

fn arb_path() -> impl Strategy<Value = String> {
    "/[a-z0-9/_-]{0,24}"
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn normalize_http_fetch_host_case_and_single_trailing_dot(
        domain in arb_domain(),
    ) {
        let lower = domain.to_ascii_lowercase();
        let with_dot = format!("{domain}.");
        prop_assert_eq!(normalize_http_fetch_host(&domain), lower.clone());
        prop_assert_eq!(normalize_http_fetch_host(&with_dot), lower.clone());
        // Idempotent on normalized hosts.
        prop_assert_eq!(normalize_http_fetch_host(&lower), lower);
    }

    #[test]
    fn validate_http_fetch_entry_canonical_and_rejections(
        domain in arb_domain(),
        port in 1u16..=65535u16,
        bad_port in 65536u32..100_000u32,
        path in arb_path(),
    ) {
        let canonical_host = domain.to_ascii_lowercase();

        // Bare host and trailing-dot host normalize identically.
        let ok_bare = validate_http_fetch_entry(&domain)
            .map_err(|e| TestCaseError::fail(format!("bare entry: {e}")))?;
        let ok_dot = validate_http_fetch_entry(&format!("{domain}."))
            .map_err(|e| TestCaseError::fail(format!("dot entry: {e}")))?;
        prop_assert_eq!(&ok_bare, &canonical_host);
        prop_assert_eq!(&ok_dot, &canonical_host);

        // Host with valid u16 port normalizes host and preserves port.
        let ok_port = validate_http_fetch_entry(&format!("{domain}:{port}"))
            .map_err(|e| TestCaseError::fail(format!("port entry: {e}")))?;
        prop_assert_eq!(ok_port, format!("{canonical_host}:{port}"));

        // Schemes, paths, userinfo, wildcards, whitespace, empty, and overflow ports are rejected.
        prop_assert!(validate_http_fetch_entry("").is_err());
        prop_assert!(validate_http_fetch_entry(&format!("https://{domain}")).is_err(), "entry with a scheme must be rejected");
        prop_assert!(validate_http_fetch_entry(&format!("{domain}{path}")).is_err(), "entry with a path must be rejected");
        prop_assert!(validate_http_fetch_entry(&format!("user@{domain}")).is_err(), "entry with userinfo must be rejected");
        prop_assert!(validate_http_fetch_entry(&format!("*.{domain}")).is_err(), "wildcard entry must be rejected");
        prop_assert!(validate_http_fetch_entry(&format!(" {domain}")).is_err(), "entry with leading whitespace must be rejected");
        prop_assert!(validate_http_fetch_entry(&format!("{domain}:{bad_port}")).is_err(), "entry with an out-of-range port must be rejected");
        prop_assert!(validate_http_fetch_entry(&format!("{domain}:notaport")).is_err(), "entry with a non-numeric port must be rejected");

        // Over-length entry is rejected.
        let oversized = "a".repeat(MAX_HTTP_FETCH_URL_BYTES + 1);
        prop_assert!(validate_http_fetch_entry(&oversized).is_err());
    }

    #[test]
    fn validate_http_fetch_url_scheme_and_credentials_guard(
        domain in arb_domain(),
        path in arb_path(),
        use_https in any::<bool>(),
        user in "[a-z]{1,8}",
        pass in "[a-z0-9]{1,8}",
    ) {
        let scheme = if use_https { "https" } else { "http" };
        let url = format!("{scheme}://{domain}{path}");
        let host = validate_http_fetch_url(&url)
            .map_err(|e| TestCaseError::fail(format!("valid url: {e}")))?;
        prop_assert_eq!(host, domain.to_ascii_lowercase());

        // Non-http(s) schemes are refused.
        prop_assert!(validate_http_fetch_url(&format!("ftp://{domain}{path}")).is_err(), "ftp scheme must be refused");
        prop_assert!(validate_http_fetch_url(&format!("wss://{domain}{path}")).is_err(), "wss scheme must be refused");
        prop_assert!(validate_http_fetch_url("file:///etc/hosts").is_err());

        // Embedded credentials are refused.
        prop_assert!(
            validate_http_fetch_url(&format!("{scheme}://{user}:{pass}@{domain}{path}")).is_err(),
            "url with embedded credentials must be refused"
        );
        prop_assert!(
            validate_http_fetch_url(&format!("{scheme}://{user}@{domain}{path}")).is_err(),
            "url with embedded userinfo must be refused"
        );

        // Empty and over-length URLs are refused.
        prop_assert!(validate_http_fetch_url("").is_err());
        let oversized = format!("https://{domain}/{}", "x".repeat(MAX_HTTP_FETCH_URL_BYTES));
        prop_assert!(validate_http_fetch_url(&oversized).is_err());
    }

    #[test]
    fn http_fetch_entry_admits_exact_host_and_port_isolation(
        domain in arb_domain(),
        sub in arb_label(),
        path in arb_path(),
        non_default_port in 1024u16..65000u16,
        capture_lifetime_ms in prop::option::of(1u64..86_400_000u64),
    ) {
        let http_default = format!("http://{domain}{path}");
        let https_default = format!("https://{domain}{path}");
        let https_explicit_443 = format!("https://{domain}:443{path}");
        let https_custom = format!("https://{domain}:{non_default_port}{path}");
        let sub_url = format!("https://{sub}.{domain}{path}");

        // Bare host admits default ports (implicit or explicit) and refuses non-default ports.
        prop_assert!(http_fetch_entry_admits(&domain, &http_default));
        prop_assert!(http_fetch_entry_admits(&domain, &https_default));
        prop_assert!(http_fetch_entry_admits(&domain, &https_explicit_443));
        prop_assert!(!http_fetch_entry_admits(&domain, &https_custom));

        // No implied subdomain admission.
        prop_assert!(!http_fetch_entry_admits(&domain, &sub_url));

        // Explicit port entry admits that exact port only.
        let port_entry = format!("{domain}:{non_default_port}");
        prop_assert!(http_fetch_entry_admits(&port_entry, &https_custom));
        prop_assert!(!http_fetch_entry_admits(&port_entry, &https_default));

        // HttpFetchSource wrapper agrees with http_fetch_entry_admits and round-trips JSON.
        let source = HttpFetchSource {
            entry: port_entry,
            capture_lifetime_ms,
        };
        prop_assert_eq!(
            http_fetch_source_admits(&source, &https_custom),
            http_fetch_entry_admits(&source.entry, &https_custom)
        );
        let json = serde_json::to_string(&source)
            .map_err(|e| TestCaseError::fail(format!("ser: {e}")))?;
        let back: HttpFetchSource = serde_json::from_str(&json)
            .map_err(|e| TestCaseError::fail(format!("de: {e}")))?;
        prop_assert_eq!(back, source);

        // Unknown fields are denied by serde(deny_unknown_fields).
        let bad_json = format!("{{\"entry\":\"{domain}\",\"unexpected\":true}}");
        prop_assert!(serde_json::from_str::<HttpFetchSource>(&bad_json).is_err());
    }
}
