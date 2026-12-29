//! Defensive offline-replay verification guards for `id_core::oidc_login`.
//!
//! Covers nonce replay mismatch rejection, `MAX_LEEWAY_SECS` clock-skew
//! clamping on expired tokens, oversized token rejection, unsupported
//! algorithm (`alg: "none"`) refusal, and signature tamper detection.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_core::login_binding::AuthAccount;
use id_core::oidc_login::{
    IdTokenPolicy, Jwks, MAX_ID_TOKEN_BYTES, MAX_LEEWAY_SECS, OidcError, validate_id_token,
};

const ISSUER: &str = "https://accounts.google.com";
const CLIENT: &str = "test-client.apps.example";
const FIXTURE_NOW: u64 = 1_800_000_100;
const FIXTURE_EXP: u64 = 1_800_003_600;
const RS256_TOKEN: &str = include_str!("../test-data/oidc_rs256_fixture.jwt");
const RS256_N: &str = include_str!("../test-data/oidc_rs256_fixture.n");

fn fixture_jwks() -> Jwks {
    let json = format!(
        r#"{{"keys":[{{"kty":"RSA","kid":"test-rsa-1","use":"sig","alg":"RS256","n":"{}","e":"AQAB"}}]}}"#,
        RS256_N.trim()
    );
    Jwks::parse(&json).expect("fixture JWKS must parse")
}

fn policy_with_leeway(leeway_secs: u64) -> IdTokenPolicy {
    IdTokenPolicy {
        issuer: ISSUER.to_owned(),
        client_id: CLIENT.to_owned(),
        leeway_secs,
    }
}

#[test]
fn valid_rs256_fixture_verifies_and_rejects_nonce_replay_mismatch() {
    let jwks = fixture_jwks();
    let policy = policy_with_leeway(60);
    let token = RS256_TOKEN.trim();

    let account = validate_id_token(token, &jwks, &policy, "fixture-nonce", FIXTURE_NOW)
        .expect("valid RS256 fixture must verify with matching nonce");
    assert_eq!(
        account.account(),
        &AuthAccount::oidc(ISSUER, "110169484474386276334").unwrap()
    );

    let mismatch = validate_id_token(token, &jwks, &policy, "replayed-other-nonce", FIXTURE_NOW);
    assert_eq!(
        mismatch,
        Err(OidcError::Claim("nonce")),
        "replaying a valid token against a different expected nonce must fail"
    );
}

#[test]
fn excessive_leeway_is_clamped_to_max_leeway_secs_on_expired_token() {
    let jwks = fixture_jwks();
    // Request a huge misconfigured leeway (10 hours); MAX_LEEWAY_SECS must clamp it.
    let policy = policy_with_leeway(36_000);
    let token = RS256_TOKEN.trim();

    let past_clamp = FIXTURE_EXP + MAX_LEEWAY_SECS + 1;
    let expired = validate_id_token(token, &jwks, &policy, "fixture-nonce", past_clamp);
    assert_eq!(
        expired,
        Err(OidcError::Claim("exp")),
        "misconfigured leeway larger than MAX_LEEWAY_SECS must not extend expired tokens"
    );
}

#[test]
fn oversized_unsupported_alg_and_tampered_signature_tokens_are_refused() {
    let jwks = fixture_jwks();
    let policy = policy_with_leeway(60);

    let oversized = "a".repeat(MAX_ID_TOKEN_BYTES + 1);
    assert_eq!(
        validate_id_token(&oversized, &jwks, &policy, "fixture-nonce", FIXTURE_NOW),
        Err(OidcError::Malformed("too large"))
    );

    // Base64URL({"alg":"none"}).Base64URL({}).""
    let alg_none = "eyJhbGciOiJub25lIn0.e30.";
    assert_eq!(
        validate_id_token(alg_none, &jwks, &policy, "fixture-nonce", FIXTURE_NOW),
        Err(OidcError::UnsupportedAlgorithm),
        "unsigned alg=none JWS must be rejected"
    );

    let token = RS256_TOKEN.trim();
    let mut parts = token.split('.');
    let header = parts.next().expect("header");
    let claims = parts.next().expect("claims");
    let sig = parts.next().expect("signature");
    let mut sig_bytes = sig.as_bytes().to_vec();
    let mid = sig_bytes.len() / 2;
    sig_bytes[mid] = if sig_bytes[mid] == b'A' { b'B' } else { b'A' };
    let tampered = format!(
        "{header}.{claims}.{}",
        String::from_utf8(sig_bytes).expect("ascii base64url")
    );
    assert_eq!(
        validate_id_token(&tampered, &jwks, &policy, "fixture-nonce", FIXTURE_NOW),
        Err(OidcError::BadSignature),
        "modifying the signature segment must fail strict verification"
    );
}


// ---- fix-forward r11 content-compare union (published/offline-replay-oidc-login-guards-v2) ----
// Assertions unique to this generation, composed onto the generation
// already on main; main's items above are untouched. Provenance:
// run-2026-12-22-aggregate/compare_cc_r11.json + analyze_cc_r11.json.

#[test]
fn valid_rs256_fixture_verifies_and_rejects_nonce_replay_mismatch_cc11() {
    let jwks = fixture_jwks();
    let policy = policy_with_leeway(60);
    let token = RS256_TOKEN.trim();

    let account = validate_id_token(token, &jwks, &policy, "fixture-nonce", FIXTURE_NOW)
        .expect("valid RS256 fixture must verify with matching nonce");
    assert_eq!(account.account().subject(), "110169484474386276334");

    let mismatch = validate_id_token(token, &jwks, &policy, "replayed-other-nonce", FIXTURE_NOW);
    assert_eq!(
        mismatch,
        Err(OidcError::Claim("nonce")),
        "replaying a valid token against a different expected nonce must fail"
    );
}
