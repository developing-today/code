#![allow(clippy::unwrap_used, clippy::expect_used)]

use idp_provider::Jwks;
use idp_provider::verify::{TokenVerifier, VerifiedToken, WRITE_ROLES, require_any_role};
use serde_json::json;

#[test]
fn require_any_role_enforces_write_role_membership() {
    assert!(WRITE_ROLES.contains(&"owner"));
    assert!(WRITE_ROLES.contains(&"orchestrator"));

    let owner = VerifiedToken {
        sub: "acct-owner".to_owned(),
        roles: vec!["owner".to_owned()],
        claims: json!({"sub": "acct-owner"}),
    };
    let reader = VerifiedToken {
        sub: "acct-reader".to_owned(),
        roles: vec!["reader".to_owned()],
        claims: json!({"sub": "acct-reader"}),
    };

    assert!(require_any_role(&owner, &WRITE_ROLES).is_ok());
    assert!(require_any_role(&reader, &WRITE_ROLES).is_err());
    assert!(require_any_role(&reader, &["reader", "owner"]).is_ok());
}

#[test]
fn token_verifier_rejects_malformed_and_unknown_kid_tokens() {
    let verifier = TokenVerifier::new("https://idp.example", Jwks { keys: Vec::new() });
    assert!(verifier.verify_access_token("not-a-jwt").is_err());
    assert!(verifier.verify_access_token("a.b").is_err());
    assert!(verifier.verify_access_token("!!!.!!!.!!!").is_err());
}
