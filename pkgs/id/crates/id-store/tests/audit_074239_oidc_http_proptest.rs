#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

//! Property-based tests for `id_store::oidc_http` (run 074239, Refs #4405, #20785).

use id_store::oidc_http::{
    CONNECT_TIMEOUT, HttpOidcProvider, JWKS_CACHE_TTL, MAX_DOCUMENT_BYTES, ProviderEndpoints,
    REQUEST_TIMEOUT, discovery_url,
};
use proptest::prelude::*;

fn arb_host() -> impl Strategy<Value = String> {
    "[a-z]{2,10}\\.[a-z]{2,6}"
}

fn arb_path_seg() -> impl Strategy<Value = String> {
    "[a-z0-9_-]{1,12}"
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn discovery_url_normalizes_trailing_slashes(
        host in arb_host(),
        seg in arb_path_seg(),
        slashes in 0usize..=6,
    ) {
        let base = format!("https://{host}/{seg}");
        let with_slashes = format!("{base}{}", "/".repeat(slashes));
        let expected = format!("{base}/.well-known/openid-configuration");
        prop_assert_eq!(discovery_url(&with_slashes), expected.clone());
        prop_assert_eq!(discovery_url(&base), expected);
    }

    #[test]
    fn provider_endpoints_parse_accepts_matching_https_and_loopback_documents(
        host in arb_host(),
        auth_seg in arb_path_seg(),
        tok_seg in arb_path_seg(),
        jwks_seg in arb_path_seg(),
        port in 1024u16..=65000,
        use_loopback in any::<bool>(),
    ) {
        let issuer = if use_loopback {
            format!("http://127.0.0.1:{port}")
        } else {
            format!("https://{host}")
        };
        let auth_ep = format!("{issuer}/{auth_seg}");
        let tok_ep = format!("{issuer}/{tok_seg}");
        let jwks_ep = format!("{issuer}/{jwks_seg}");

        let doc = serde_json::json!({
            "issuer": issuer,
            "authorization_endpoint": auth_ep,
            "token_endpoint": tok_ep,
            "jwks_uri": jwks_ep,
        })
        .to_string();

        let parsed = ProviderEndpoints::parse(&doc, &issuer).unwrap();
        prop_assert_eq!(parsed.issuer, issuer);
        prop_assert_eq!(parsed.authorization_endpoint, auth_ep);
        prop_assert_eq!(parsed.token_endpoint, tok_ep);
        prop_assert_eq!(parsed.jwks_uri, jwks_ep);
    }

    #[test]
    fn provider_endpoints_parse_rejects_mismatched_issuer_and_insecure_urls(
        host_a in arb_host(),
        host_b in arb_host(),
        seg in arb_path_seg(),
    ) {
        let issuer_a = format!("https://{host_a}");
        let issuer_b = format!("https://{host_b}");

        if issuer_a != issuer_b {
            let mismatched = serde_json::json!({
                "issuer": issuer_a,
                "authorization_endpoint": format!("{issuer_a}/auth"),
                "token_endpoint": format!("{issuer_a}/token"),
                "jwks_uri": format!("{issuer_a}/jwks"),
            })
            .to_string();
            prop_assert!(ProviderEndpoints::parse(&mismatched, &issuer_b).is_err());
        }

        let insecure_token = serde_json::json!({
            "issuer": issuer_a,
            "authorization_endpoint": format!("{issuer_a}/auth"),
            "token_endpoint": format!("http://{host_a}/{seg}"),
            "jwks_uri": format!("{issuer_a}/jwks"),
        })
        .to_string();
        prop_assert!(ProviderEndpoints::parse(&insecure_token, &issuer_a).is_err());

        let insecure_jwks = serde_json::json!({
            "issuer": issuer_a,
            "authorization_endpoint": format!("{issuer_a}/auth"),
            "token_endpoint": format!("{issuer_a}/token"),
            "jwks_uri": format!("http://{host_a}/{seg}"),
        })
        .to_string();
        prop_assert!(ProviderEndpoints::parse(&insecure_jwks, &issuer_a).is_err());

        let missing_field = serde_json::json!({
            "issuer": issuer_a,
            "authorization_endpoint": format!("{issuer_a}/auth"),
            "token_endpoint": format!("{issuer_a}/token"),
        })
        .to_string();
        prop_assert!(ProviderEndpoints::parse(&missing_field, &issuer_a).is_err());

        let not_json = "{not-json";
        prop_assert!(ProviderEndpoints::parse(not_json, &issuer_a).is_err());
    }

    #[test]
    fn discover_rejects_non_loopback_http_issuers_and_constants_are_positive(
        host in arb_host(),
        client_id in arb_path_seg(),
        leeway in 0u64..=300,
    ) {
        prop_assert!(MAX_DOCUMENT_BYTES > 0);
        prop_assert!(!JWKS_CACHE_TTL.is_zero());
        prop_assert!(!CONNECT_TIMEOUT.is_zero());
        prop_assert!(!REQUEST_TIMEOUT.is_zero());

        let insecure_issuer = format!("http://{host}");
        let res = HttpOidcProvider::discover(
            &insecure_issuer,
            &client_id,
            None,
            "https://id.example/cb",
            leeway,
        );
        prop_assert!(res.is_err());
    }
}
