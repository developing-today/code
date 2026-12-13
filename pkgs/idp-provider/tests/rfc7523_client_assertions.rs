//! RFC 7523 client-assertion conformance tests (issue #24953).
//! Oracles: RFC 7523 §3 — for `private_key_jwt`, `iss` MUST be the
//! client_id, `sub` MUST be the client_id, `aud` MUST identify the
//! token endpoint, `exp` is REQUIRED, `jti` is REQUIRED and single-
//! use; RFC 7523 §4 — for the jwt-bearer grant, `iss` MUST be a
//! trusted issuer and `aud` MUST identify the authorization server.
//! Every rejection surfaces as `invalid_client` (RFC 6749 §5.2).

use idp_provider::rfc7523::{
    AssertionClaims, AssertionError, JtiReplayCache, validate_client_assertion,
    validate_grant_assertion,
};

const NOW: i64 = 1_700_000_000;
const CLIENT: &str = "client-42";
const TOKEN_ENDPOINT: &str = "https://idp.example.test/token";
const AS_AUDIENCE: &str = "https://idp.example.test";

fn client_claims() -> AssertionClaims {
    AssertionClaims {
        iss: Some(CLIENT.into()),
        sub: Some(CLIENT.into()),
        aud: vec![TOKEN_ENDPOINT.into()],
        exp: Some(NOW + 120),
        iat: Some(NOW - 10),
        jti: Some("assertion-1".into()),
    }
}

#[test]
fn well_formed_private_key_jwt_is_accepted() {
    let mut cache = JtiReplayCache::new();
    assert_eq!(
        validate_client_assertion(&client_claims(), CLIENT, TOKEN_ENDPOINT, &mut cache, NOW),
        Ok(())
    );
}

#[test]
fn subject_must_equal_client_id() {
    let mut cache = JtiReplayCache::new();
    let mut claims = client_claims();
    claims.sub = Some("someone-else".into());
    let err = validate_client_assertion(&claims, CLIENT, TOKEN_ENDPOINT, &mut cache, NOW)
        .expect_err("sub != client_id must fail");
    assert_eq!(err, AssertionError::ClientMismatch);
    assert_eq!(err.oauth_error(), "invalid_client");
}

#[test]
fn issuer_must_equal_subject_for_client_auth() {
    let mut cache = JtiReplayCache::new();
    let mut claims = client_claims();
    claims.iss = Some("another-client".into());
    assert_eq!(
        validate_client_assertion(&claims, CLIENT, TOKEN_ENDPOINT, &mut cache, NOW),
        Err(AssertionError::ClientMismatch)
    );
    // An assertion for a different client presented by this client.
    let mut foreign = client_claims();
    foreign.iss = Some("client-7".into());
    foreign.sub = Some("client-7".into());
    assert_eq!(
        validate_client_assertion(&foreign, CLIENT, TOKEN_ENDPOINT, &mut cache, NOW),
        Err(AssertionError::ClientMismatch)
    );
}

#[test]
fn audience_must_match_token_endpoint_exactly() {
    let mut cache = JtiReplayCache::new();
    for aud in [
        vec!["https://idp.example.test/token/".to_string()], // trailing slash
        vec!["https://idp.example.test".to_string()],        // issuer, not endpoint
        vec![
            TOKEN_ENDPOINT.to_string(),
            "https://other.example/token".to_string(),
        ],
        vec![],
    ] {
        let mut claims = client_claims();
        claims.aud = aud;
        assert_eq!(
            validate_client_assertion(&claims, CLIENT, TOKEN_ENDPOINT, &mut cache, NOW),
            Err(AssertionError::AudienceMismatch),
            "aud {:?} must be rejected",
            claims.aud
        );
    }
}

#[test]
fn expiry_is_required_unexpired_and_short_lived() {
    let mut cache = JtiReplayCache::new();
    let mut claims = client_claims();
    claims.exp = None;
    assert_eq!(
        validate_client_assertion(&claims, CLIENT, TOKEN_ENDPOINT, &mut cache, NOW),
        Err(AssertionError::MissingExpiry)
    );
    claims.exp = Some(NOW);
    assert_eq!(
        validate_client_assertion(&claims, CLIENT, TOKEN_ENDPOINT, &mut cache, NOW),
        Err(AssertionError::Expired)
    );
    // One hour out is not a short-lived assertion.
    claims.exp = Some(NOW + 3600);
    claims.iat = Some(NOW);
    assert_eq!(
        validate_client_assertion(&claims, CLIENT, TOKEN_ENDPOINT, &mut cache, NOW),
        Err(AssertionError::LifetimeTooLong)
    );
    // iat in the future is rejected.
    claims.exp = Some(NOW + 120);
    claims.iat = Some(NOW + 60);
    assert_eq!(
        validate_client_assertion(&claims, CLIENT, TOKEN_ENDPOINT, &mut cache, NOW),
        Err(AssertionError::IssuedInFuture)
    );
}

#[test]
fn jti_is_required_and_replay_is_rejected_as_invalid_client() {
    let mut cache = JtiReplayCache::new();
    let mut claims = client_claims();
    claims.jti = None;
    assert_eq!(
        validate_client_assertion(&claims, CLIENT, TOKEN_ENDPOINT, &mut cache, NOW),
        Err(AssertionError::MissingJwtId)
    );
    claims.jti = Some(String::new());
    assert_eq!(
        validate_client_assertion(&claims, CLIENT, TOKEN_ENDPOINT, &mut cache, NOW),
        Err(AssertionError::MissingJwtId)
    );
    // First presentation succeeds; the identical replay is refused.
    let claims = client_claims();
    assert_eq!(
        validate_client_assertion(&claims, CLIENT, TOKEN_ENDPOINT, &mut cache, NOW),
        Ok(())
    );
    let err = validate_client_assertion(&claims, CLIENT, TOKEN_ENDPOINT, &mut cache, NOW)
        .expect_err("replayed jti must fail");
    assert_eq!(err, AssertionError::Replay);
    assert_eq!(err.oauth_error(), "invalid_client");
    // The same jti from a different client is a different assertion.
    let mut other = client_claims();
    other.iss = Some("client-7".into());
    other.sub = Some("client-7".into());
    assert_eq!(
        validate_client_assertion(&other, "client-7", TOKEN_ENDPOINT, &mut cache, NOW),
        Ok(())
    );
    // After the first assertion expires, its jti may be reused.
    let mut later = client_claims();
    later.exp = Some(NOW + 400);
    later.iat = Some(NOW + 200);
    assert_eq!(
        validate_client_assertion(&later, CLIENT, TOKEN_ENDPOINT, &mut cache, NOW + 200),
        Ok(())
    );
}

#[test]
fn grant_assertion_requires_trusted_issuer_and_exact_audience() {
    let mut cache = JtiReplayCache::new();
    let claims = AssertionClaims {
        iss: Some("https://partner.example".into()),
        sub: Some("user-9".into()),
        aud: vec![AS_AUDIENCE.into()],
        exp: Some(NOW + 120),
        iat: Some(NOW),
        jti: Some("grant-1".into()),
    };
    assert_eq!(
        validate_grant_assertion(
            &claims,
            &["https://partner.example"],
            AS_AUDIENCE,
            &mut cache,
            NOW
        ),
        Ok("user-9".to_string())
    );
    // Untrusted issuer.
    assert_eq!(
        validate_grant_assertion(
            &claims,
            &["https://other.example"],
            AS_AUDIENCE,
            &mut JtiReplayCache::new(),
            NOW
        ),
        Err(AssertionError::UntrustedIssuer)
    );
    // Audience naming some other server.
    let mut wrong_aud = claims.clone();
    wrong_aud.aud = vec!["https://other.example".into()];
    wrong_aud.jti = Some("grant-2".into());
    assert_eq!(
        validate_grant_assertion(
            &wrong_aud,
            &["https://partner.example"],
            AS_AUDIENCE,
            &mut JtiReplayCache::new(),
            NOW
        ),
        Err(AssertionError::AudienceMismatch)
    );
    // Grant replay of the same jti is refused too.
    assert_eq!(
        validate_grant_assertion(
            &claims,
            &["https://partner.example"],
            AS_AUDIENCE,
            &mut cache,
            NOW
        ),
        Err(AssertionError::Replay)
    );
}
