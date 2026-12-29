//! Property-based tests for `id_store::LoginHttpClient` URL validation and normalization.
//!
//! Producer audit batch: 2026-12-25T20:47:18Z (Refs #4405, #20785).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_store::LoginHttpClient;
use proptest::prelude::*;

fn host_label() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9]{0,7}".prop_map(|s| s)
}

fn path_segment() -> impl Strategy<Value = String> {
    "[a-z0-9_-]{1,8}".prop_map(|s| s)
}

proptest! {
    #[test]
    fn https_urls_strip_trailing_slashes_and_are_idempotent(
        label in host_label(),
        tld in prop_oneof![Just("com"), Just("org"), Just("net"), Just("dev")],
        segments in prop::collection::vec(path_segment(), 0..=3),
        trailing_slashes in 0usize..=5,
    ) {
        let mut raw = format!("https://{label}.{tld}");
        for seg in &segments {
            raw.push('/');
            raw.push_str(seg);
        }
        let expected = raw.clone();
        raw.push_str(&"/".repeat(trailing_slashes));

        let client = LoginHttpClient::new(&raw).expect("valid https base URL");
        prop_assert_eq!(client.base_url(), expected.as_str());
        prop_assert!(!client.base_url().ends_with('/'));

        let again = LoginHttpClient::new(client.base_url()).expect("normalized URL remains valid");
        prop_assert_eq!(again.base_url(), client.base_url());
    }

    #[test]
    fn loopback_http_urls_accepted_and_normalized(
        host in prop_oneof![Just("127.0.0.1"), Just("localhost"), Just("[::1]")],
        port in prop::option::of(1024u16..65535u16),
        segments in prop::collection::vec(path_segment(), 0..=2),
        trailing_slashes in 0usize..=4,
    ) {
        let mut raw = match port {
            Some(p) => format!("http://{host}:{p}"),
            None => format!("http://{host}"),
        };
        for seg in &segments {
            raw.push('/');
            raw.push_str(seg);
        }
        let expected = raw.clone();
        raw.push_str(&"/".repeat(trailing_slashes));

        let client = LoginHttpClient::new(&raw).expect("loopback http URL should be accepted");
        prop_assert_eq!(client.base_url(), expected.as_str());
        prop_assert!(!client.base_url().ends_with('/'));
    }

    #[test]
    fn non_loopback_http_and_other_schemes_rejected(
        scheme in prop_oneof![Just("http"), Just("ftp"), Just("ws"), Just("file")],
        label in host_label(),
        tld in prop_oneof![Just("com"), Just("example"), Just("internal")],
    ) {
        let raw = format!("{scheme}://{label}.{tld}/login");
        let err = LoginHttpClient::new(&raw).unwrap_err();
        prop_assert!(
            err.to_string().contains("https") || err.to_string().contains("loopback"),
            "unexpected error: {err}"
        );
    }

    #[test]
    fn urls_with_query_or_fragment_always_rejected(
        label in host_label(),
        sep in prop_oneof![Just("?"), Just("#")],
        suffix in "[a-z0-9=_-]{1,12}",
    ) {
        let raw = format!("https://{label}.example.com/auth{sep}{suffix}");
        let err = LoginHttpClient::new(&raw).unwrap_err();
        prop_assert!(
            err.to_string().contains("query") || err.to_string().contains("fragment"),
            "unexpected error: {err}"
        );
    }
}
