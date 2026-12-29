#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Property-based tests for `id_store::oidc_http` (`ProviderEndpoints::parse` and
//! `discovery_url`).

use id_store::oidc_http::{ProviderEndpoints, discovery_url};
use proptest::prelude::*;
use serde_json::json;

fn host_strategy() -> impl Strategy<Value = String> {
    "[a-z]{3,12}\\.(example|test|invalid)".prop_map(String::from)
}

fn path_segment_strategy() -> impl Strategy<Value = String> {
    "[a-z0-9_-]{1,12}".prop_map(String::from)
}

proptest! {
    #[test]
    fn discovery_url_normalizes_trailing_slashes(
        host in host_strategy(),
        seg in path_segment_strategy(),
        slashes in 0usize..5,
    ) {
        let base = format!("https://{host}/{seg}");
        let padded = format!("{base}{}", "/".repeat(slashes));
        let url = discovery_url(&padded);
        prop_assert_eq!(url, format!("{base}/.well-known/openid-configuration"));
    }

    #[test]
    fn parse_accepts_matching_https_endpoints(
        host in host_strategy(),
        auth_seg in path_segment_strategy(),
        token_seg in path_segment_strategy(),
        jwks_seg in path_segment_strategy(),
    ) {
        let issuer = format!("https://{host}");
        let auth = format!("https://{host}/{auth_seg}");
        let token = format!("https://{host}/{token_seg}");
        let jwks = format!("https://{host}/{jwks_seg}");
        let doc = json!({
            "issuer": issuer,
            "authorization_endpoint": auth,
            "token_endpoint": token,
            "jwks_uri": jwks,
        })
        .to_string();

        let parsed = ProviderEndpoints::parse(&doc, &issuer).unwrap();
        prop_assert_eq!(parsed.issuer, issuer);
        prop_assert_eq!(parsed.authorization_endpoint, auth);
        prop_assert_eq!(parsed.token_endpoint, token);
        prop_assert_eq!(parsed.jwks_uri, jwks);
    }

    #[test]
    fn parse_rejects_issuer_mismatch(
        host_a in host_strategy(),
        host_b in host_strategy(),
    ) {
        prop_assume!(host_a != host_b);
        let issuer_a = format!("https://{host_a}");
        let issuer_b = format!("https://{host_b}");
        let doc = json!({
            "issuer": issuer_a,
            "authorization_endpoint": format!("{issuer_a}/auth"),
            "token_endpoint": format!("{issuer_a}/token"),
            "jwks_uri": format!("{issuer_a}/jwks"),
        })
        .to_string();

        prop_assert!(ProviderEndpoints::parse(&doc, &issuer_b).is_err());
    }

    #[test]
    fn parse_rejects_non_https_remote_token_or_jwks(
        host in host_strategy(),
        bad_token in any::<bool>(),
    ) {
        let issuer = format!("https://{host}");
        let token = if bad_token {
            format!("http://{host}/token")
        } else {
            format!("https://{host}/token")
        };
        let jwks = if bad_token {
            format!("https://{host}/jwks")
        } else {
            format!("http://{host}/jwks")
        };
        let doc = json!({
            "issuer": issuer,
            "authorization_endpoint": format!("https://{host}/auth"),
            "token_endpoint": token,
            "jwks_uri": jwks,
        })
        .to_string();

        prop_assert!(ProviderEndpoints::parse(&doc, &issuer).is_err());
    }

    #[test]
    fn parse_accepts_loopback_http_endpoints(
        port in 1024u16..65000u16,
        use_ipv4 in any::<bool>(),
    ) {
        let host = if use_ipv4 { "127.0.0.1" } else { "localhost" };
        let issuer = format!("http://{host}:{port}");
        let doc = json!({
            "issuer": issuer,
            "authorization_endpoint": format!("{issuer}/auth"),
            "token_endpoint": format!("{issuer}/token"),
            "jwks_uri": format!("{issuer}/jwks"),
        })
        .to_string();

        let parsed = ProviderEndpoints::parse(&doc, &issuer).unwrap();
        prop_assert_eq!(parsed.issuer, issuer);
    }

    #[test]
    fn parse_rejects_missing_required_field(
        host in host_strategy(),
        drop_idx in 0usize..4,
    ) {
        let issuer = format!("https://{host}");
        let mut obj = serde_json::Map::new();
        let fields = [
            ("issuer", issuer.clone()),
            ("authorization_endpoint", format!("{issuer}/auth")),
            ("token_endpoint", format!("{issuer}/token")),
            ("jwks_uri", format!("{issuer}/jwks")),
        ];
        for (idx, (k, v)) in fields.into_iter().enumerate() {
            if idx != drop_idx {
                obj.insert(k.to_owned(), serde_json::Value::String(v));
            }
        }
        let doc = serde_json::Value::Object(obj).to_string();
        prop_assert!(ProviderEndpoints::parse(&doc, &issuer).is_err());
    }
}
