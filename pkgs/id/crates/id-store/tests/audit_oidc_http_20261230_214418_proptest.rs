//! Property-based audit tests for [`id_store::oidc_http`] (`Refs #13710`, `Refs #4405`).
//!
//! Strictly additive integration tests covering `oidc_http` constants,
//! discovery URL normalization, `ProviderEndpoints::parse` validation and
//! round-trip invariants, and pre-network `HttpOidcProvider::discover`
//! insecure-issuer rejection.

use std::time::Duration;

use id_store::oidc_http::{
    CONNECT_TIMEOUT, HttpOidcProvider, JWKS_CACHE_TTL, MAX_DOCUMENT_BYTES, ProviderEndpoints,
    REQUEST_TIMEOUT, discovery_url,
};
use proptest::prelude::*;
use serde_json::{Value, json};

fn host_label() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9]{1,10}"
}

fn path_segment() -> impl Strategy<Value = String> {
    "[a-z0-9_-]{1,12}"
}

fn https_origin() -> impl Strategy<Value = String> {
    (host_label(), host_label()).prop_map(|(sub, dom)| format!("https://{sub}.{dom}.example"))
}

fn https_url() -> impl Strategy<Value = String> {
    (https_origin(), path_segment()).prop_map(|(origin, seg)| format!("{origin}/{seg}"))
}

fn secure_endpoint_url() -> impl Strategy<Value = String> {
    prop_oneof![
        https_url(),
        (1024u16..=65535u16, path_segment())
            .prop_map(|(port, seg)| format!("http://127.0.0.1:{port}/{seg}")),
        (1024u16..=65535u16, path_segment())
            .prop_map(|(port, seg)| format!("http://localhost:{port}/{seg}")),
        (1024u16..=65535u16, path_segment())
            .prop_map(|(port, seg)| format!("http://[::1]:{port}/{seg}")),
    ]
}

fn insecure_url() -> impl Strategy<Value = String> {
    prop_oneof![
        (host_label(), host_label(), path_segment())
            .prop_map(|(sub, dom, seg)| format!("http://{sub}.{dom}.example/{seg}")),
        (host_label(), path_segment())
            .prop_map(|(host, seg)| format!("ftp://{host}.example/{seg}")),
        path_segment().prop_map(|seg| format!("file:///{seg}")),
        path_segment().prop_map(|seg| format!("javascript:{seg}")),
    ]
}

fn non_string_json_value() -> impl Strategy<Value = Value> {
    prop_oneof![
        Just(Value::Null),
        any::<bool>().prop_map(Value::Bool),
        any::<i64>().prop_map(|n| json!(n)),
        Just(json!(["https://idp.example/auth"])),
        Just(json!({ "url": "https://idp.example/auth" })),
    ]
}

#[test]
fn constants_match_documented_bounds() {
    assert_eq!(MAX_DOCUMENT_BYTES, 64 * 1024);
    assert_eq!(JWKS_CACHE_TTL, Duration::from_secs(300));
    assert_eq!(CONNECT_TIMEOUT, Duration::from_secs(5));
    assert_eq!(REQUEST_TIMEOUT, Duration::from_secs(15));
    assert!(CONNECT_TIMEOUT < REQUEST_TIMEOUT);
}

proptest! {
    #[test]
    fn discovery_url_trims_trailing_slashes_and_appends_well_known(
        origin in https_origin(),
        path in prop::collection::vec(path_segment(), 0..=3),
        trailing_slashes in 0usize..=6,
    ) {
        let base = if path.is_empty() {
            origin
        } else {
            format!("{origin}/{}", path.join("/"))
        };
        let slashes = "/".repeat(trailing_slashes);
        let with_slashes = format!("{base}{slashes}");

        let actual = discovery_url(&with_slashes);
        let expected = format!("{base}/.well-known/openid-configuration");

        prop_assert_eq!(&actual, &expected);
        prop_assert_eq!(&actual, &discovery_url(&base));
        prop_assert!(actual.ends_with("/.well-known/openid-configuration"));
        let prefix = actual.strip_suffix("/.well-known/openid-configuration");
        prop_assert_eq!(prefix, Some(base.as_str()));
    }

    #[test]
    fn provider_endpoints_parse_accepts_https_and_loopback_http(
        issuer in https_origin(),
        auth_ep in https_url(),
        token_ep in secure_endpoint_url(),
        jwks_uri in secure_endpoint_url(),
        extra_key in "[a-z_]{3,12}",
        extra_val in "[a-z0-9]{1,12}",
    ) {
        let mut obj = serde_json::Map::new();
        obj.insert(String::from("issuer"), Value::String(issuer.clone()));
        obj.insert(
            String::from("authorization_endpoint"),
            Value::String(auth_ep.clone()),
        );
        obj.insert(
            String::from("token_endpoint"),
            Value::String(token_ep.clone()),
        );
        obj.insert(String::from("jwks_uri"), Value::String(jwks_uri.clone()));
        if !matches!(
            extra_key.as_str(),
            "issuer" | "authorization_endpoint" | "token_endpoint" | "jwks_uri"
        ) {
            obj.insert(extra_key, Value::String(extra_val));
        }

        let Ok(document) = serde_json::to_string(&Value::Object(obj)) else {
            return Err(TestCaseError::fail("failed to serialize discovery JSON"));
        };

        let parsed = ProviderEndpoints::parse(&document, &issuer);
        let Ok(endpoints) = parsed else {
            return Err(TestCaseError::fail(format!(
                "expected valid discovery document to parse: {parsed:?}"
            )));
        };

        prop_assert_eq!(&endpoints.issuer, &issuer);
        prop_assert_eq!(&endpoints.authorization_endpoint, &auth_ep);
        prop_assert_eq!(&endpoints.token_endpoint, &token_ep);
        prop_assert_eq!(&endpoints.jwks_uri, &jwks_uri);
        let debug = format!("{endpoints:?}");
        prop_assert!(debug.contains("ProviderEndpoints"));
        prop_assert_eq!(endpoints.clone(), endpoints);
    }

    #[test]
    fn provider_endpoints_parse_rejects_mismatched_issuer(
        expected_issuer in https_origin(),
        other_issuer in https_origin(),
        auth_ep in https_url(),
        token_ep in https_url(),
        jwks_uri in https_url(),
    ) {
        prop_assume!(expected_issuer != other_issuer);

        let Ok(document) = serde_json::to_string(&json!({
            "issuer": other_issuer,
            "authorization_endpoint": auth_ep,
            "token_endpoint": token_ep,
            "jwks_uri": jwks_uri,
        })) else {
            return Err(TestCaseError::fail("failed to serialize discovery JSON"));
        };

        let err = ProviderEndpoints::parse(&document, &expected_issuer);
        prop_assert!(err.is_err());
    }

    #[test]
    fn provider_endpoints_parse_rejects_missing_or_non_string_fields(
        issuer in https_origin(),
        auth_ep in https_url(),
        token_ep in https_url(),
        jwks_uri in https_url(),
        field_idx in 0usize..4,
        corrupt_val in prop::option::of(non_string_json_value()),
    ) {
        const FIELDS: [&str; 4] = [
            "issuer",
            "authorization_endpoint",
            "token_endpoint",
            "jwks_uri",
        ];
        let Some(&target_field) = FIELDS.get(field_idx) else {
            return Err(TestCaseError::fail("field index out of bounds"));
        };

        let mut obj = serde_json::Map::new();
        obj.insert(String::from("issuer"), Value::String(issuer.clone()));
        obj.insert(
            String::from("authorization_endpoint"),
            Value::String(auth_ep),
        );
        obj.insert(String::from("token_endpoint"), Value::String(token_ep));
        obj.insert(String::from("jwks_uri"), Value::String(jwks_uri));

        match corrupt_val {
            None => {
                obj.remove(target_field);
            }
            Some(bad) => {
                obj.insert(String::from(target_field), bad);
            }
        }

        let Ok(document) = serde_json::to_string(&Value::Object(obj)) else {
            return Err(TestCaseError::fail("failed to serialize discovery JSON"));
        };

        prop_assert!(ProviderEndpoints::parse(&document, &issuer).is_err());
    }

    #[test]
    fn provider_endpoints_parse_rejects_insecure_token_or_jwks_url(
        issuer in https_origin(),
        auth_ep in https_url(),
        good_ep in https_url(),
        bad_ep in insecure_url(),
        corrupt_token in any::<bool>(),
    ) {
        let (token_ep, jwks_uri) = if corrupt_token {
            (bad_ep, good_ep)
        } else {
            (good_ep, bad_ep)
        };

        let Ok(document) = serde_json::to_string(&json!({
            "issuer": issuer,
            "authorization_endpoint": auth_ep,
            "token_endpoint": token_ep,
            "jwks_uri": jwks_uri,
        })) else {
            return Err(TestCaseError::fail("failed to serialize discovery JSON"));
        };

        prop_assert!(ProviderEndpoints::parse(&document, &issuer).is_err());
    }

    #[test]
    fn provider_endpoints_parse_rejects_non_object_or_malformed_json(
        issuer in https_origin(),
        payload in prop_oneof![
            non_string_json_value().prop_map(|v| serde_json::to_string(&v).unwrap_or_default()),
            "[a-z0-9 :\"\\[\\]]{0,48}".prop_map(|body| format!("{{{body}")),
        ],
    ) {
        prop_assert!(ProviderEndpoints::parse(&payload, &issuer).is_err());
    }

    #[test]
    fn discover_refuses_insecure_issuer_before_network(
        bad_issuer in insecure_url(),
        client_id in "[a-zA-Z0-9_-]{1,24}",
        client_secret in prop::option::of("[a-zA-Z0-9_-]{4,24}"),
        redirect_uri in https_url(),
        leeway_secs in 0u64..=3600u64,
    ) {
        let result = HttpOidcProvider::discover(
            &bad_issuer,
            &client_id,
            client_secret,
            &redirect_uri,
            leeway_secs,
        );
        let Err(err) = result else {
            return Err(TestCaseError::fail(
                "expected HttpOidcProvider::discover to reject insecure issuer",
            ));
        };
        let msg = format!("{err:#}");
        prop_assert!(msg.contains("https"));
    }
}
