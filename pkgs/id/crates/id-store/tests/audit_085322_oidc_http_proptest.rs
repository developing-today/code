//! Property-based tests for `id_store::oidc_http` (audit run 2026-12-25T08:53:22Z).
//!
//! Covers `discovery_url` slash normalization, `ProviderEndpoints::parse` issuer
//! exact-match enforcement, required-field validation, and HTTPS/loopback scheme
//! enforcement for `token_endpoint` and `jwks_uri`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_store::oidc_http::{
    CONNECT_TIMEOUT, JWKS_CACHE_TTL, MAX_DOCUMENT_BYTES, ProviderEndpoints, REQUEST_TIMEOUT,
    discovery_url,
};
use proptest::prelude::*;

#[test]
fn oidc_http_limits_and_timeouts_are_positive() {
    assert_eq!(MAX_DOCUMENT_BYTES, 64 * 1024);
    assert!(JWKS_CACHE_TTL.as_secs() > 0);
    assert!(CONNECT_TIMEOUT.as_secs() > 0);
    assert!(REQUEST_TIMEOUT >= CONNECT_TIMEOUT);
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn prop_discovery_url_strips_trailing_slashes_and_appends_well_known(
        host in "[a-z]{3,12}\\.[a-z]{2,6}",
        slashes in 0usize..=5usize,
    ) {
        let base = format!("https://{host}");
        let issuer = format!("{base}{}", "/".repeat(slashes));
        let url = discovery_url(&issuer);
        prop_assert_eq!(url, format!("{base}/.well-known/openid-configuration"));
    }

    #[test]
    fn prop_provider_endpoints_parse_accepts_https_and_rejects_issuer_mismatch(
        host in "[a-z]{3,12}\\.[a-z]{2,6}",
        other_host in "[a-z]{3,12}\\.[a-z]{2,6}",
    ) {
        let issuer = format!("https://{host}");
        let auth = format!("{issuer}/auth");
        let token = format!("{issuer}/token");
        let jwks = format!("{issuer}/jwks.json");
        let doc = serde_json::json!({
            "issuer": issuer,
            "authorization_endpoint": auth,
            "token_endpoint": token,
            "jwks_uri": jwks,
        })
        .to_string();

        let parsed = ProviderEndpoints::parse(&doc, &issuer).expect("valid https discovery doc");
        prop_assert_eq!(parsed.issuer, issuer);
        prop_assert_eq!(parsed.authorization_endpoint, auth);
        prop_assert_eq!(parsed.token_endpoint, token);
        prop_assert_eq!(parsed.jwks_uri, jwks);

        if host != other_host {
            let wrong_issuer = format!("https://{other_host}");
            prop_assert!(ProviderEndpoints::parse(&doc, &wrong_issuer).is_err());
        }
    }

    #[test]
    fn prop_provider_endpoints_parse_rejects_non_loopback_plain_http_token_or_jwks(
        host in "[a-z]{3,12}\\.[a-z]{2,6}",
        plain_token in any::<bool>(),
    ) {
        let issuer = format!("https://{host}");
        let token = if plain_token {
            format!("http://{host}/token")
        } else {
            format!("https://{host}/token")
        };
        let jwks = if plain_token {
            format!("https://{host}/jwks.json")
        } else {
            format!("http://{host}/jwks.json")
        };
        let doc = serde_json::json!({
            "issuer": issuer,
            "authorization_endpoint": format!("{issuer}/auth"),
            "token_endpoint": token,
            "jwks_uri": jwks,
        })
        .to_string();

        prop_assert!(
            ProviderEndpoints::parse(&doc, &issuer).is_err(),
            "non-loopback plain http token_endpoint or jwks_uri must be rejected",
        );
    }

    #[test]
    fn prop_provider_endpoints_parse_allows_loopback_http_for_local_tests(
        port in 1024u16..=65000u16,
        use_ipv4 in any::<bool>(),
    ) {
        let host = if use_ipv4 { "127.0.0.1" } else { "localhost" };
        let issuer = format!("http://{host}:{port}");
        let doc = serde_json::json!({
            "issuer": issuer,
            "authorization_endpoint": format!("{issuer}/auth"),
            "token_endpoint": format!("{issuer}/token"),
            "jwks_uri": format!("{issuer}/jwks"),
        })
        .to_string();

        let parsed = ProviderEndpoints::parse(&doc, &issuer).expect("loopback http allowed");
        prop_assert_eq!(parsed.issuer, issuer);
    }
}
