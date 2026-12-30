#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_store::oidc_http::{
    CONNECT_TIMEOUT, JWKS_CACHE_TTL, MAX_DOCUMENT_BYTES, ProviderEndpoints, REQUEST_TIMEOUT,
    discovery_url,
};

#[test]
fn discovery_url_and_provider_endpoints_parse_contract() {
    assert_eq!(MAX_DOCUMENT_BYTES, 64 * 1024);
    assert!(JWKS_CACHE_TTL.as_secs() > 0);
    assert!(CONNECT_TIMEOUT.as_secs() > 0);
    assert!(REQUEST_TIMEOUT >= CONNECT_TIMEOUT);

    assert_eq!(
        discovery_url("https://idp.example.com/"),
        "https://idp.example.com/.well-known/openid-configuration"
    );
    assert_eq!(
        discovery_url("https://idp.example.com"),
        "https://idp.example.com/.well-known/openid-configuration"
    );

    let doc = r#"{
        "issuer": "https://idp.example.com",
        "authorization_endpoint": "https://idp.example.com/authorize",
        "token_endpoint": "https://idp.example.com/token",
        "jwks_uri": "https://idp.example.com/jwks.json"
    }"#;
    let parsed = ProviderEndpoints::parse(doc, "https://idp.example.com").unwrap();
    assert_eq!(parsed.issuer, "https://idp.example.com");
    assert_eq!(
        parsed.authorization_endpoint,
        "https://idp.example.com/authorize"
    );
    assert_eq!(parsed.token_endpoint, "https://idp.example.com/token");
    assert_eq!(parsed.jwks_uri, "https://idp.example.com/jwks.json");

    assert!(ProviderEndpoints::parse(doc, "https://other.example.com").is_err());
    assert!(ProviderEndpoints::parse("{}", "https://idp.example.com").is_err());
}
