#![allow(clippy::unwrap_used, clippy::expect_used)]

use idp_provider::registry::UpstreamDoor;
use idp_provider::upstream::{
    DoorRuntime, parse_upstream_jwks, subject_from_claims, verified_oidc_email,
};
use serde_json::json;

fn oidc_door() -> UpstreamDoor {
    serde_json::from_value(json!({
        "name": "google",
        "kind": "oidc",
        "client_id": "cid-1",
        "client_secret_env": "GOOGLE_SECRET",
        "authorize_url": "https://accounts.google.com/o/oauth2/v2/auth",
        "token_url": "https://oauth2.googleapis.com/token",
        "issuer": "https://accounts.google.com",
        "jwks_uri": "https://www.googleapis.com/oauth2/v3/certs"
    }))
    .unwrap()
}

#[test]
fn door_runtime_enabled_callback_and_claims_helpers() {
    let disabled = DoorRuntime {
        config: oidc_door(),
        client_secret: None,
    };
    assert!(!disabled.enabled());
    assert_eq!(disabled.name(), "google");
    assert_eq!(disabled.identity_provider(), "google");
    assert_eq!(
        disabled.callback_uri("https://idp.example"),
        "https://idp.example/door/google/callback"
    );

    let enabled = DoorRuntime {
        config: oidc_door(),
        client_secret: Some("secret".to_owned()),
    };
    assert!(enabled.enabled());

    assert_eq!(
        verified_oidc_email(&json!({"email": "A@Example.com", "email_verified": true})).as_deref(),
        Some("a@example.com")
    );
    assert!(
        verified_oidc_email(&json!({"email": "a@example.com", "email_verified": false})).is_none()
    );
    assert_eq!(
        subject_from_claims(&enabled, &json!({"sub": "user-123"})).as_deref(),
        Some("user-123")
    );
}

#[test]
fn parse_upstream_jwks_rejects_malformed_or_empty_keysets() {
    assert!(parse_upstream_jwks(&json!({})).is_err());
    assert!(parse_upstream_jwks(&json!({"keys": []})).is_err());
    assert!(
        parse_upstream_jwks(&json!({
            "keys": [{"kty": "EC", "kid": "ec-1"}]
        }))
        .is_err()
    );
}
