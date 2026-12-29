//! Spec-derived table tests for `id_core::oidc_login`.
//!
//! Covers `PKCE_METHOD`, `MAX_ID_TOKEN_BYTES`, `MAX_LEEWAY_SECS`, `Pkce`,
//! `AuthorizationRequest::url`, `token_request_body`, `Jwks::parse`, and
//! `validate_id_token` fail-closed error handling.

use id_core::oidc_login::{
    AuthorizationRequest, IdTokenPolicy, Jwks, MAX_ID_TOKEN_BYTES, MAX_LEEWAY_SECS, OidcError,
    PKCE_METHOD, Pkce, random_token, token_request_body, validate_id_token,
};

#[test]
fn constants_pkce_and_authorization_request_table() {
    assert_eq!(PKCE_METHOD, "S256");
    assert_eq!(MAX_ID_TOKEN_BYTES, 16 * 1024);
    assert_eq!(MAX_LEEWAY_SECS, 300);

    let pkce = Pkce::generate();
    assert!(!pkce.verifier().is_empty());
    let challenge = pkce.challenge();
    assert!(!challenge.is_empty());
    assert_ne!(pkce.verifier(), challenge);

    let t1 = random_token();
    let t2 = random_token();
    assert!(!t1.is_empty());
    assert_ne!(t1, t2);

    let req = AuthorizationRequest::new(
        "https://idp.example.com/authorize",
        "client-123",
        "http://127.0.0.1:8080/callback",
        &pkce,
    );
    let url = req.url();
    assert!(url.starts_with("https://idp.example.com/authorize?"));
    assert!(url.contains("response_type=code"));
    assert!(url.contains("client_id=client-123"));
    assert!(url.contains("code_challenge_method=S256"));
    assert!(url.contains(&format!("code_challenge={challenge}")));
    assert!(url.contains(&format!("state={}", req.state)));
    assert!(url.contains(&format!("nonce={}", req.nonce)));

    let body = token_request_body(
        "auth-code-9",
        "http://127.0.0.1:8080/callback",
        "client-123",
        &pkce,
    );
    assert!(body.contains("grant_type=authorization_code"));
    assert!(body.contains("code=auth-code-9"));
    assert!(body.contains("client_id=client-123"));
    assert!(body.contains(&format!("code_verifier={}", pkce.verifier())));
}

#[test]
fn jwks_parse_and_validate_id_token_fail_closed_table() -> Result<(), String> {
    // Empty keys array parses cleanly to an empty JWKS.
    let empty_jwks = Jwks::parse(r#"{"keys":[]}"#).map_err(|e| format!("empty keys array: {e}"))?;
    assert!(empty_jwks.is_empty());
    assert_eq!(empty_jwks.len(), 0);

    // Malformed JWKS documents fail closed.
    let bad_jwks = ["not json", r#"{}"#, r#"{"keys":"not-an-array"}"#];
    for raw in bad_jwks {
        assert!(
            matches!(Jwks::parse(raw), Err(OidcError::Jwks(_))),
            "expected Jwks error for {raw:?}"
        );
    }

    let policy = IdTokenPolicy {
        issuer: "https://idp.example.com".to_owned(),
        client_id: "client-123".to_owned(),
        leeway_secs: 60,
    };

    // Oversized token fails closed.
    let oversized = "a".repeat(MAX_ID_TOKEN_BYTES + 1);
    assert_eq!(
        validate_id_token(&oversized, &empty_jwks, &policy, "nonce-1", 1_800_000_000),
        Err(OidcError::Malformed("too large"))
    );

    // Non-3-segment compact JWS fails closed.
    for bad_token in ["", "only-one", "a.b", "a.b.c.d"] {
        assert_eq!(
            validate_id_token(bad_token, &empty_jwks, &policy, "nonce-1", 1_800_000_000),
            Err(OidcError::Malformed("not three segments"))
        );
    }

    Ok(())
}
