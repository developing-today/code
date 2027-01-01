#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Property-based tests for `id_store::oidc_http` (`ProviderEndpoints::parse`,
//! `discovery_url`, and protocol constants).
//!
//! Pass 4 audit (`094031`), `Refs #13710`.

use id_store::oidc_http::{
    CONNECT_TIMEOUT, JWKS_CACHE_TTL, MAX_DOCUMENT_BYTES, ProviderEndpoints, REQUEST_TIMEOUT,
    discovery_url,
};
use proptest::prelude::*;

fn safe_host() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9]{1,12}\\.[a-z]{2,6}"
}

fn safe_path() -> impl Strategy<Value = String> {
    "[a-z0-9_-]{1,16}"
}

#[test]
fn oidc_http_constants_are_positive_and_ordered() {
    assert!(MAX_DOCUMENT_BYTES > 0);
    assert!(JWKS_CACHE_TTL.as_secs() > 0);
    assert!(CONNECT_TIMEOUT.as_secs() > 0);
    assert!(REQUEST_TIMEOUT >= CONNECT_TIMEOUT);
}

proptest! {
    #[test]
    fn prop_discovery_url_strips_trailing_slashes_and_appends_well_known(
        host in safe_host(),
        path in safe_path(),
        slashes in 0usize..8,
    ) {
        let base = format!("https://{host}/{path}");
        let mut with_slashes = base.clone();
        for _ in 0..slashes {
            with_slashes.push('/');
        }
        let expected = format!("{base}/.well-known/openid-configuration");
        prop_assert_eq!(discovery_url(&with_slashes), expected);
    }

    #[test]
    fn prop_provider_endpoints_parse_valid_https_document(
        host in safe_host(),
        auth_p in safe_path(),
        token_p in safe_path(),
        jwks_p in safe_path(),
    ) {
        let issuer = format!("https://{host}");
        let auth_ep = format!("https://{host}/{auth_p}");
        let token_ep = format!("https://{host}/{token_p}");
        let jwks_ep = format!("https://{host}/{jwks_p}");

        let doc = serde_json::json!({
            "issuer": issuer,
            "authorization_endpoint": auth_ep,
            "token_endpoint": token_ep,
            "jwks_uri": jwks_ep,
        })
        .to_string();

        let parsed = ProviderEndpoints::parse(&doc, &issuer).unwrap();
        prop_assert_eq!(parsed.issuer, issuer);
        prop_assert_eq!(parsed.authorization_endpoint, auth_ep);
        prop_assert_eq!(parsed.token_endpoint, token_ep);
        prop_assert_eq!(parsed.jwks_uri, jwks_ep);
    }

    #[test]
    fn prop_provider_endpoints_parse_accepts_loopback_http(
        port in 1024u16..65535u16,
        token_p in safe_path(),
        jwks_p in safe_path(),
    ) {
        let issuer = format!("http://127.0.0.1:{port}");
        let doc = serde_json::json!({
            "issuer": issuer,
            "authorization_endpoint": format!("http://127.0.0.1:{port}/auth"),
            "token_endpoint": format!("http://127.0.0.1:{port}/{token_p}"),
            "jwks_uri": format!("http://localhost:{port}/{jwks_p}"),
        })
        .to_string();

        let parsed = ProviderEndpoints::parse(&doc, &issuer).unwrap();
        prop_assert_eq!(parsed.issuer, issuer);
    }

    #[test]
    fn prop_provider_endpoints_rejects_issuer_mismatch(
        host_a in safe_host(),
        host_b in safe_host(),
    ) {
        prop_assume!(host_a != host_b);
        let issuer_a = format!("https://{host_a}");
        let issuer_b = format!("https://{host_b}");
        let doc = serde_json::json!({
            "issuer": issuer_a,
            "authorization_endpoint": format!("https://{host_a}/auth"),
            "token_endpoint": format!("https://{host_a}/token"),
            "jwks_uri": format!("https://{host_a}/jwks"),
        })
        .to_string();

        prop_assert!(ProviderEndpoints::parse(&doc, &issuer_b).is_err());
    }

    #[test]
    fn prop_provider_endpoints_rejects_insecure_token_or_jwks_url(
        host in safe_host(),
        bad_token in any::<bool>(),
    ) {
        let issuer = format!("https://{host}");
        let token_ep = if bad_token {
            format!("http://{host}/token")
        } else {
            format!("https://{host}/token")
        };
        let jwks_ep = if bad_token {
            format!("https://{host}/jwks")
        } else {
            format!("http://{host}/jwks")
        };
        let doc = serde_json::json!({
            "issuer": issuer,
            "authorization_endpoint": format!("https://{host}/auth"),
            "token_endpoint": token_ep,
            "jwks_uri": jwks_ep,
        })
        .to_string();

        prop_assert!(ProviderEndpoints::parse(&doc, &issuer).is_err());
    }

    #[test]
    fn prop_provider_endpoints_rejects_missing_required_fields(
        host in safe_host(),
        omit_idx in 0usize..4usize,
    ) {
        let issuer = format!("https://{host}");
        let mut obj = serde_json::Map::new();
        let pairs = [
            ("issuer", issuer.clone()),
            ("authorization_endpoint", format!("https://{host}/auth")),
            ("token_endpoint", format!("https://{host}/token")),
            ("jwks_uri", format!("https://{host}/jwks")),
        ];
        for (idx, (k, v)) in pairs.into_iter().enumerate() {
            if idx != omit_idx {
                obj.insert(k.to_owned(), serde_json::Value::String(v));
            }
        }
        let doc = serde_json::Value::Object(obj).to_string();
        prop_assert!(ProviderEndpoints::parse(&doc, &issuer).is_err());
    }

    #[test]
    fn prop_provider_endpoints_parse_arbitrary_strings_never_panics(
        doc in ".*",
        issuer in ".*",
    ) {
        let _ = ProviderEndpoints::parse(&doc, &issuer);
    }
}
