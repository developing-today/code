#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_core::oidc_login::IdTokenPolicy;
use id_store::oidc_relying_party::{MAX_TOKEN_RESPONSE_BYTES, OidcConfig};

#[test]
fn oidc_config_validates_required_endpoints_and_policy_fields() {
    assert_eq!(MAX_TOKEN_RESPONSE_BYTES, 64 * 1024);

    let valid = OidcConfig {
        authorization_endpoint: "https://idp.example.com/authorize".to_owned(),
        redirect_uri: "https://app.example.com/callback".to_owned(),
        policy: IdTokenPolicy {
            issuer: "https://idp.example.com".to_owned(),
            client_id: "client-123".to_owned(),
            leeway_secs: 60,
        },
    };
    assert!(valid.validate().is_ok());

    let mut empty_auth = valid.clone();
    empty_auth.authorization_endpoint.clear();
    assert!(empty_auth.validate().is_err());

    let mut empty_redirect = valid;
    empty_redirect.redirect_uri.clear();
    assert!(empty_redirect.validate().is_err());
}
