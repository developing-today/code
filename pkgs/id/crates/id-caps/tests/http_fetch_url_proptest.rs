#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Property-based tests for `id_caps::http_fetch_url` (`#1062`, `#18746`).

use id_caps::http_fetch_url::{
    HttpFetchSource, http_fetch_entry_admits, http_fetch_source_admits, normalize_http_fetch_host,
    validate_http_fetch_entry, validate_http_fetch_url,
};
use id_caps::world_caps::MAX_HTTP_FETCH_URL_BYTES;
use proptest::prelude::*;

fn arb_label() -> impl Strategy<Value = String> {
    "[a-zA-Z][a-zA-Z0-9]{0,7}"
}

fn arb_hostname() -> impl Strategy<Value = String> {
    proptest::collection::vec(arb_label(), 2..=3).prop_map(|parts| parts.join("."))
}

fn arb_scheme() -> impl Strategy<Value = &'static str> {
    prop_oneof![Just("http"), Just("https")]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(128))]

    /// `normalize_http_fetch_host` is lowercase-canonical and idempotent on
    /// standard hostnames with zero or one trailing dot.
    #[test]
    fn normalize_host_is_case_and_single_dot_canonical(
        host in arb_hostname(),
        trailing_dot in any::<bool>(),
    ) {
        let raw = if trailing_dot {
            format!("{host}.")
        } else {
            host.clone()
        };
        let norm = normalize_http_fetch_host(&raw);
        prop_assert_eq!(&norm, &host.to_ascii_lowercase());
        prop_assert_eq!(normalize_http_fetch_host(&norm), norm);
    }

    /// `validate_http_fetch_entry` canonicalizes valid host / host:port entries
    /// and is idempotent on its own output.
    #[test]
    fn validate_entry_canonicalizes_and_is_idempotent(
        host in arb_hostname(),
        trailing_dot in any::<bool>(),
        port in proptest::option::of(1u16..=65535u16),
    ) {
        let host_part = if trailing_dot {
            format!("{host}.")
        } else {
            host.clone()
        };
        let raw = match port {
            Some(p) => format!("{host_part}:{p}"),
            None => host_part,
        };
        let canonical = validate_http_fetch_entry(&raw).expect("valid entry");
        let expected = match port {
            Some(p) => format!("{}:{p}", host.to_ascii_lowercase()),
            None => host.to_ascii_lowercase(),
        };
        prop_assert_eq!(&canonical, &expected);
        prop_assert_eq!(validate_http_fetch_entry(&canonical).unwrap(), canonical);
    }

    /// Entries containing schemes, paths, userinfo, wildcards, whitespace,
    /// overlong payloads, or out-of-range ports are rejected.
    #[test]
    fn validate_entry_rejects_disallowed_forms(
        host in arb_hostname(),
        bad_port in 65536u32..=999_999u32,
        ws in prop_oneof![Just(" "), Just("\t"), Just("\n"), Just("\r")],
    ) {
        prop_assert!(validate_http_fetch_entry("").is_err());
        prop_assert!(validate_http_fetch_entry(&format!("https://{host}")).is_err(), "condition must hold");
        prop_assert!(validate_http_fetch_entry(&format!("{host}/path")).is_err(), "condition must hold");
        prop_assert!(validate_http_fetch_entry(&format!("user@{host}")).is_err(), "condition must hold");
        prop_assert!(validate_http_fetch_entry(&format!("*.{host}")).is_err(), "condition must hold");
        prop_assert!(validate_http_fetch_entry(&format!("{host}{ws}")).is_err(), "condition must hold");
        prop_assert!(validate_http_fetch_entry(&format!("{host}:{bad_port}")).is_err(), "condition must hold");
        prop_assert!(validate_http_fetch_entry(&format!("{host}:abc")).is_err(), "condition must hold");
        prop_assert!(validate_http_fetch_entry(&format!("{host}:")).is_err(), "condition must hold");

        let overlong = "a".repeat(MAX_HTTP_FETCH_URL_BYTES + 1);
        prop_assert!(validate_http_fetch_entry(&overlong).is_err());
    }

    /// `validate_http_fetch_url` accepts http/https URLs without credentials
    /// and rejects non-http(s) schemes, userinfo, and overlong URLs.
    #[test]
    fn validate_url_enforces_scheme_userinfo_and_length(
        scheme in arb_scheme(),
        host in arb_hostname(),
        path in "[a-z0-9/_-]{0,20}",
        bad_scheme in prop_oneof![Just("ftp"), Just("ws"), Just("wss"), Just("file"), Just("data")],
    ) {
        let valid_url = format!("{scheme}://{host}/{path}");
        let norm_host = validate_http_fetch_url(&valid_url).expect("valid http(s) url");
        prop_assert_eq!(norm_host, host.to_ascii_lowercase());

        let bad_scheme_url = format!("{bad_scheme}://{host}/{path}");
        prop_assert!(validate_http_fetch_url(&bad_scheme_url).is_err());

        let userinfo_url = format!("{scheme}://alice:secret@{host}/{path}");
        prop_assert!(validate_http_fetch_url(&userinfo_url).is_err());

        let overlong_url = format!(
            "{scheme}://{host}/{}",
            "x".repeat(MAX_HTTP_FETCH_URL_BYTES)
        );
        prop_assert!(validate_http_fetch_url(&overlong_url).is_err());
    }

    /// Bare host entries admit only the scheme's default port, never non-default
    /// ports and never subdomains or parent domains.
    #[test]
    fn bare_host_admits_only_exact_host_and_default_port(
        host in arb_hostname(),
        sub in arb_label(),
        scheme in arb_scheme(),
        non_default_port in 1024u16..=65535u16,
    ) {
        let default_port = if scheme == "http" { 80u16 } else { 443u16 };
        let url_implicit = format!("{scheme}://{host}/item");
        let url_explicit_default = format!("{scheme}://{host}:{default_port}/item");
        let url_non_default = format!("{scheme}://{host}:{non_default_port}/item");
        let url_subdomain = format!("{scheme}://{sub}.{host}/item");

        prop_assert!(http_fetch_entry_admits(&host, &url_implicit));
        prop_assert!(http_fetch_entry_admits(&host, &url_explicit_default));
        prop_assert!(!http_fetch_entry_admits(&host, &url_non_default));
        prop_assert!(!http_fetch_entry_admits(&host, &url_subdomain));
        prop_assert!(!http_fetch_entry_admits(&format!("{sub}.{host}"), &url_implicit), "condition must hold");

        let src = HttpFetchSource {
            entry: host.clone(),
            capture_lifetime_ms: Some(5_000),
        };
        prop_assert_eq!(
            http_fetch_source_admits(&src, &url_implicit),
            http_fetch_entry_admits(&host, &url_implicit)
        );
    }

    /// Explicit port entries match iff `port_or_known_default() == Some(port)`,
    /// and out-of-range port entries fail closed on every URL.
    #[test]
    fn explicit_port_exactness_and_invalid_port_fail_closed(
        host in arb_hostname(),
        scheme in arb_scheme(),
        allowed_port in 1024u16..=60000u16,
        other_port in 1024u16..=60000u16,
        overflow_port in 65536u32..=999_999u32,
    ) {
        let entry = format!("{host}:{allowed_port}");
        let url_allowed = format!("{scheme}://{host}:{allowed_port}/ok");
        let url_other = format!("{scheme}://{host}:{other_port}/other");
        let url_default = format!("{scheme}://{host}/default");

        prop_assert!(http_fetch_entry_admits(&entry, &url_allowed));
        prop_assert_eq!(
            http_fetch_entry_admits(&entry, &url_other),
            allowed_port == other_port
        );
        prop_assert!(!http_fetch_entry_admits(&entry, &url_default));

        let bad_entry = format!("{host}:{overflow_port}");
        prop_assert!(!http_fetch_entry_admits(&bad_entry, &url_allowed));
        prop_assert!(!http_fetch_entry_admits(&bad_entry, &url_default));
    }

    /// `HttpFetchSource` JSON round-trips cleanly and rejects unknown fields.
    #[test]
    fn http_fetch_source_json_roundtrip_and_deny_unknown_fields(
        host in arb_hostname(),
        lifetime in proptest::option::of(any::<u64>()),
    ) {
        let src = HttpFetchSource {
            entry: host,
            capture_lifetime_ms: lifetime,
        };
        let encoded = serde_json::to_string(&src).expect("serialize");
        let decoded: HttpFetchSource = serde_json::from_str(&encoded).expect("deserialize");
        prop_assert_eq!(decoded, src);

        let mut obj: serde_json::Value = serde_json::from_str(&encoded).unwrap();
        if let Some(map) = obj.as_object_mut() {
            map.insert("extra_unknown".to_owned(), serde_json::Value::Bool(true));
        }
        let with_unknown = serde_json::to_string(&obj).unwrap();
        prop_assert!(serde_json::from_str::<HttpFetchSource>(&with_unknown).is_err());
    }
}
