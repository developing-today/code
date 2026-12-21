//! RFC 9068 (JWT Profile for OAuth 2.0 Access Tokens)
//! conformance tests (#24866): the resource-server verifier
//! (`TokenVerifier`, the middleware shape every consuming app
//! copies) must —
//!
//! - accept only access tokens whose header `typ` is `at+jwt`
//!   or `application/at+jwt` (RFC 9068 §2.1) — an ID token
//!   (typ `JWT`), a typ-less token, or a token of any other type
//!   is refused even when its signature is genuine and its
//!   claims are access-shaped: strict separation of access
//!   tokens from ID tokens;
//! - require every RFC 9068 §2.2 claim: iss, exp, aud, sub,
//!   client_id, iat, jti — a token missing any one is refused;
//! - when configured with an audience, require the token's
//!   `aud` (string or array member) to name this resource
//!   server (§4 validation).
//!
//! Oracle: RFC 9068 §2.1, §2.2, §4. Positive controls (a
//! fully conformant token verifies, in both typ spellings and
//! both aud shapes) prove the refusals are properties of the
//! token shapes, not of the harness. Tokens are minted with the
//! provider's own signer, so every refusal below is a
//! validation refusal, never a signature failure — except the
//! one control that says so.

use idp_provider::registry::now_unix;
use idp_provider::signing::TokenSigner;
use idp_provider::verify::TokenVerifier;
use idp_provider::{Jwk, Jwks, b64url};
use rand_core::OsRng;
use rsa::traits::PublicKeyParts;
use rsa::{RsaPrivateKey, RsaPublicKey};

const ISSUER: &str = "http://127.0.0.1:8911";
const KID: &str = "test-kid";
const CLIENT_ID: &str = "test-rp";

struct Fixture {
    verifier: TokenVerifier,
    signer: TokenSigner,
}

fn fixture() -> Fixture {
    let mut rng = OsRng;
    let key = RsaPrivateKey::new(&mut rng, 2048).expect("generate throwaway key");
    let pubkey = RsaPublicKey::from(&key);
    let jwks = Jwks {
        keys: vec![Jwk {
            kty: "RSA".to_string(),
            use_: "sig".to_string(),
            alg: "RS256".to_string(),
            kid: KID.to_string(),
            x5t_s256: KID.to_string(),
            n: b64url(&pubkey.n().to_bytes_be()),
            e: b64url(&pubkey.e().to_bytes_be()),
        }],
    };
    Fixture {
        verifier: TokenVerifier::new(ISSUER, jwks),
        signer: TokenSigner::new(key, KID.to_string()),
    }
}

fn jwks_of(signer_key: &RsaPrivateKey) -> Jwks {
    let pubkey = RsaPublicKey::from(signer_key);
    Jwks {
        keys: vec![Jwk {
            kty: "RSA".to_string(),
            use_: "sig".to_string(),
            alg: "RS256".to_string(),
            kid: KID.to_string(),
            x5t_s256: KID.to_string(),
            n: b64url(&pubkey.n().to_bytes_be()),
            e: b64url(&pubkey.e().to_bytes_be()),
        }],
    }
}

/// A fully RFC 9068-conformant access-token claim set.
fn valid_claims() -> serde_json::Value {
    let now = now_unix();
    serde_json::json!({
        "iss": ISSUER,
        "sub": "drew",
        "aud": CLIENT_ID,
        "client_id": CLIENT_ID,
        "iat": now,
        "exp": now + 300,
        "scope": "openid",
        "roles": ["owner"],
        "token_use": "access",
        "jti": "rfc9068-fixture-jti",
    })
}

fn without(claims: &serde_json::Value, key: &str) -> serde_json::Value {
    let mut claims = claims.clone();
    claims.as_object_mut().unwrap().remove(key);
    claims
}

fn with(claims: &serde_json::Value, key: &str, value: serde_json::Value) -> serde_json::Value {
    let mut claims = claims.clone();
    claims[key] = value;
    claims
}

#[test]
fn conformant_access_tokens_verify_in_both_typ_spellings() {
    let f = fixture();
    for typ in ["at+jwt", "application/at+jwt"] {
        let token = f
            .signer
            .sign_jwt_with_typ(&valid_claims(), typ)
            .expect("mint token");
        let verified = f
            .verifier
            .verify_access_token(&token)
            .unwrap_or_else(|e| panic!("typ {typ} must verify: {e}"));
        assert_eq!(verified.sub, "drew");
        assert_eq!(verified.roles, vec!["owner".to_string()]);
    }
}

#[test]
fn id_tokens_and_other_typs_are_refused() {
    let f = fixture();
    // The ID-token shape: generic JWT typ. Its claims here are
    // deliberately access-shaped (token_use=access, all required
    // claims present) — the typ alone must refuse it.
    let id_shaped = f.signer.sign_jwt(&valid_claims()).expect("mint token");
    let err = f.verifier.verify_access_token(&id_shaped).unwrap_err();
    assert!(err.contains("typ"), "refused on typ, got: {err}");

    // An unrelated explicit typ.
    let other = f
        .signer
        .sign_jwt_with_typ(&valid_claims(), "refresh+jwt")
        .expect("mint token");
    assert!(f.verifier.verify_access_token(&other).is_err());

    // And the mirror image: correct typ, but the claims say this
    // is an ID token — the token_use separation still applies.
    let id_claims = with(&valid_claims(), "token_use", serde_json::json!("id"));
    let token = f
        .signer
        .sign_jwt_with_typ(&id_claims, "at+jwt")
        .expect("mint token");
    assert!(f.verifier.verify_access_token(&token).is_err());
}

#[test]
fn every_rfc9068_required_claim_is_required() {
    let f = fixture();
    for missing in ["iss", "exp", "aud", "sub", "client_id", "iat", "jti"] {
        let claims = without(&valid_claims(), missing);
        let token = f
            .signer
            .sign_jwt_with_typ(&claims, "at+jwt")
            .expect("mint token");
        assert!(
            f.verifier.verify_access_token(&token).is_err(),
            "token without {missing} must be refused"
        );
    }
    // Empty-string forms of the string claims are equally absent.
    for (key, value) in [
        ("aud", serde_json::json!("")),
        ("aud", serde_json::json!([])),
        ("client_id", serde_json::json!("")),
        ("jti", serde_json::json!("")),
    ] {
        let claims = with(&valid_claims(), key, value);
        let token = f
            .signer
            .sign_jwt_with_typ(&claims, "at+jwt")
            .expect("mint token");
        assert!(
            f.verifier.verify_access_token(&token).is_err(),
            "token with empty {key} must be refused"
        );
    }
}

#[test]
fn configured_audience_must_be_named() {
    let mut rng = OsRng;
    let key = RsaPrivateKey::new(&mut rng, 2048).expect("generate throwaway key");
    let signer = TokenSigner::new(key.clone(), KID.to_string());
    let verifier = TokenVerifier::with_audience(ISSUER, jwks_of(&key), CLIENT_ID);

    // aud as the exact string.
    let token = signer
        .sign_jwt_with_typ(&valid_claims(), "at+jwt")
        .expect("mint token");
    assert!(verifier.verify_access_token(&token).is_ok());

    // aud as an array naming this server among others.
    let claims = with(
        &valid_claims(),
        "aud",
        serde_json::json!(["other-service", CLIENT_ID]),
    );
    let token = signer
        .sign_jwt_with_typ(&claims, "at+jwt")
        .expect("mint token");
    assert!(verifier.verify_access_token(&token).is_ok());

    // aud naming only someone else.
    let claims = with(&valid_claims(), "aud", serde_json::json!("other-service"));
    let token = signer
        .sign_jwt_with_typ(&claims, "at+jwt")
        .expect("mint token");
    let err = verifier.verify_access_token(&token).unwrap_err();
    assert!(err.contains("audience"), "refused on audience, got: {err}");
}

#[test]
fn expired_and_forged_tokens_stay_refused() {
    let f = fixture();
    let now = now_unix();
    let expired = with(&valid_claims(), "exp", serde_json::json!(now - 10));
    let token = f
        .signer
        .sign_jwt_with_typ(&expired, "at+jwt")
        .expect("mint token");
    assert!(f.verifier.verify_access_token(&token).is_err());

    // A conformant-shaped token from a DIFFERENT key: the typ
    // and claims are perfect; the signature is not this
    // provider's. (Control proving the checks above are not
    // passing tokens on shape alone.)
    let mut rng = OsRng;
    let other_key = RsaPrivateKey::new(&mut rng, 2048).expect("generate throwaway key");
    let other_signer = TokenSigner::new(other_key, KID.to_string());
    let forged = other_signer
        .sign_jwt_with_typ(&valid_claims(), "at+jwt")
        .expect("mint token");
    assert!(f.verifier.verify_access_token(&forged).is_err());
}
