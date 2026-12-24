//! Relying-party side of the provider: verify access tokens
//! against a JWKS and gate on roles (#13416). Verification
//! enforces the RFC 9068 JWT access-token profile (#24866):
//! the header `typ` must be `at+jwt` or `application/at+jwt`
//! (strict separation from ID tokens, whose typ is `JWT`), and
//! the RFC 9068 §2.2 required claims — iss, exp, aud, sub,
//! client_id, iat, jti — must all be present.
//!
//! This is the consumer half of the per-app integration pattern
//! documented in the crate README. A consuming application:
//!
//! 1. builds a [`TokenVerifier`] from the issuer (discovery →
//!    JWKS), or from a JWKS it already holds;
//! 2. calls [`TokenVerifier::verify_access_token`] on every
//!    request's bearer token — the verifier selects the JWKS key
//!    by the token's `kid`, so a provider key rollover (Slice 5)
//!    needs no consumer change and no flag day;
//! 3. gates writes server-side with [`require_any_role`], reading
//!    roles only from the verified token — never from request
//!    bodies, headers, or client-side state.
//!
//! [`reference_app`] is the smallest complete consumer: a router
//! with a read endpoint any valid token may use and a write
//! endpoint gated on the `owner`/`orchestrator` roles. The
//! `role-gated-app` example serves it; other apps copy the shape.

use axum::extract::State;
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD as B64URL};
use rsa::pkcs1v15::{Signature, VerifyingKey};
use rsa::signature::Verifier;
use rsa::{BigUint, RsaPublicKey};
use serde_json::{Value, json};
use sha2::Sha256;
use std::sync::Arc;

use crate::Jwks;
use crate::registry::now_unix;

/// A verified access token: the claims an app may act on.
#[derive(Debug, Clone)]
pub struct VerifiedToken {
    pub sub: String,
    pub roles: Vec<String>,
    pub claims: Value,
}

/// Verifies this provider's access tokens against a JWKS.
#[derive(Debug, Clone)]
pub struct TokenVerifier {
    issuer: String,
    jwks: Jwks,
    /// The audience this resource server answers to, when the
    /// deployment configures one: the token's `aud` must name it
    /// (RFC 9068 §4). `None` requires `aud` to be present without
    /// pinning its value.
    audience: Option<String>,
}

fn b64_decode(s: &str) -> Result<Vec<u8>, String> {
    B64URL
        .decode(s)
        .map_err(|e| format!("base64url decode failed: {e}"))
}

impl TokenVerifier {
    pub fn new(issuer: impl Into<String>, jwks: Jwks) -> Self {
        TokenVerifier {
            issuer: issuer.into(),
            jwks,
            audience: None,
        }
    }

    /// Build a verifier that also pins the token audience: the
    /// token's `aud` (a string, or one member of an array) must
    /// equal `audience` — this resource server's own identifier.
    pub fn with_audience(
        issuer: impl Into<String>,
        jwks: Jwks,
        audience: impl Into<String>,
    ) -> Self {
        TokenVerifier {
            issuer: issuer.into(),
            jwks,
            audience: Some(audience.into()),
        }
    }

    /// Build a verifier from an issuer base URL: fetch the
    /// discovery document, then the JWKS it names. (A long-lived
    /// consumer re-fetches on a schedule so a provider key
    /// rollover is picked up without a restart; verification
    /// itself is per-token and offline.)
    pub async fn from_issuer(issuer: &str) -> Result<Self, String> {
        let issuer = issuer.trim_end_matches('/');
        let client = reqwest::Client::new();
        let discovery: Value = client
            .get(format!("{issuer}/.well-known/openid-configuration"))
            .send()
            .await
            .map_err(|e| format!("discovery fetch failed: {e}"))?
            .error_for_status()
            .map_err(|e| format!("discovery fetch failed: {e}"))?
            .json()
            .await
            .map_err(|e| format!("discovery parse failed: {e}"))?;
        let jwks_uri = discovery["jwks_uri"]
            .as_str()
            .ok_or("discovery document has no jwks_uri")?;
        let jwks: Jwks = client
            .get(jwks_uri)
            .send()
            .await
            .map_err(|e| format!("jwks fetch failed: {e}"))?
            .error_for_status()
            .map_err(|e| format!("jwks fetch failed: {e}"))?
            .json()
            .await
            .map_err(|e| format!("jwks parse failed: {e}"))?;
        Ok(TokenVerifier::new(issuer.to_string(), jwks))
    }

    /// Verify an access token: RS256 signature against the JWKS
    /// key named by the token's `kid`, the RFC 9068 header type,
    /// then issuer, `token_use`, expiry, and the remaining
    /// RFC 9068 §2.2 required claims. Any failure is an error
    /// string the caller maps to 401 — the checks are ordered so
    /// a forged token fails at the signature, before any claim
    /// is read.
    pub fn verify_access_token(&self, token: &str) -> Result<VerifiedToken, String> {
        let parts: Vec<&str> = token.split('.').collect();
        if parts.len() != 3 {
            return Err("token is not a compact JWS".to_string());
        }
        let header: Value = serde_json::from_slice(&b64_decode(parts[0])?)
            .map_err(|e| format!("jwt header parse failed: {e}"))?;
        if header["alg"] != "RS256" {
            return Err("unexpected jwt alg".to_string());
        }
        // RFC 9068 §2.1: a JWT access token's `typ` header is
        // `at+jwt` (or its media-type form
        // `application/at+jwt`). Anything else — above all the
        // ID token's plain `JWT` — is not an access token, no
        // matter what its claims say.
        // RFC 7515 §4.1.11: reject any critical header extensions
        // this verifier does not implement.
        if header.get("crit").is_some() {
            return Err("unsupported jwt crit header".to_string());
        }
        match header["typ"].as_str() {
            Some("at+jwt") | Some("application/at+jwt") => {}
            _ => return Err("jwt typ is not at+jwt".to_string()),
        }
        let kid = match header["kid"].as_str() {
            Some(k) if !k.is_empty() => k,
            _ => return Err("jwt header has no kid".to_string()),
        };
        let mut matching_keys = self.jwks.keys.iter().filter(|k| k.kid == kid);
        let jwk = matching_keys.next().ok_or("unexpected jwt kid")?;
        if matching_keys.next().is_some() {
            return Err("ambiguous jwt kid in jwks".to_string());
        }
        if jwk.kty != "RSA" || jwk.use_ != "sig" || jwk.alg != "RS256" {
            return Err("jwks key metadata is not eligible for RS256 signing".to_string());
        }
        let pubkey = RsaPublicKey::new(
            BigUint::from_bytes_be(&b64_decode(&jwk.n)?),
            BigUint::from_bytes_be(&b64_decode(&jwk.e)?),
        )
        .map_err(|e| format!("jwks key is not a valid RSA public key: {e}"))?;
        let signature = Signature::try_from(b64_decode(parts[2])?.as_slice())
            .map_err(|_| "bad signature encoding".to_string())?;
        VerifyingKey::<Sha256>::new(pubkey)
            .verify(format!("{}.{}", parts[0], parts[1]).as_bytes(), &signature)
            .map_err(|_| "jwt signature verification failed".to_string())?;
        let claims: Value = serde_json::from_slice(&b64_decode(parts[1])?)
            .map_err(|e| format!("jwt claims parse failed: {e}"))?;
        if claims["iss"].as_str() != Some(self.issuer.as_str()) {
            return Err("unexpected jwt issuer".to_string());
        }
        if claims["token_use"].as_str() != Some("access") {
            return Err("not an access token".to_string());
        }
        let now = now_unix();
        let exp = claims["exp"].as_i64().ok_or("jwt has no exp")?;
        if exp <= now {
            return Err("jwt expired".to_string());
        }
        if let Some(nbf_val) = claims.get("nbf") {
            if !nbf_val.is_null() {
                let nbf = nbf_val.as_i64().ok_or("jwt nbf is not a valid timestamp")?;
                if nbf > now {
                    return Err("jwt not yet valid".to_string());
                }
            }
        }
        let sub = match claims["sub"].as_str() {
            Some(s) if !s.is_empty() => s.to_string(),
            _ => return Err("jwt has no sub".to_string()),
        };
        // RFC 9068 §2.2 required claims beyond iss/exp/sub:
        // aud, client_id, iat, jti must all be present and
        // well-formed; a token minted without them is not a
        // profile-conformant access token.
        let audiences: Vec<&str> = match &claims["aud"] {
            Value::String(a) if !a.is_empty() => vec![a.as_str()],
            Value::Array(list) if !list.is_empty() => list
                .iter()
                .map(|a| {
                    a.as_str()
                        .filter(|s| !s.is_empty())
                        .ok_or("jwt aud entry is not a non-empty string")
                })
                .collect::<Result<_, _>>()?,
            _ => return Err("jwt has no aud".to_string()),
        };
        if let Some(expected) = &self.audience {
            if !audiences.iter().any(|a| a == expected) {
                return Err("jwt audience does not name this resource server".to_string());
            }
        }
        match claims["client_id"].as_str() {
            Some(c) if !c.is_empty() => {}
            _ => return Err("jwt has no client_id".to_string()),
        }
        let iat = claims["iat"].as_i64().ok_or("jwt has no iat")?;
        if iat > exp {
            return Err("jwt iat is after exp".to_string());
        }
        match claims["jti"].as_str() {
            Some(j) if !j.is_empty() => {}
            _ => return Err("jwt has no jti".to_string()),
        }
        let roles = claims["roles"]
            .as_array()
            .map(|a| {
                a.iter()
                    .filter_map(|r| r.as_str().map(str::to_string))
                    .collect()
            })
            .unwrap_or_default();
        Ok(VerifiedToken { sub, roles, claims })
    }
}

/// The write gate: the verified token must carry at least one of
/// `roles`. This is the whole of role enforcement — it runs on
/// the server, on every write, against the verified token.
pub fn require_any_role(token: &VerifiedToken, roles: &[&str]) -> Result<(), String> {
    if token.roles.iter().any(|r| roles.contains(&r.as_str())) {
        Ok(())
    } else {
        Err(format!("requires one of the roles: {}", roles.join(", ")))
    }
}

/// Roles allowed to write in the reference consumer.
pub const WRITE_ROLES: [&str; 2] = ["owner", "orchestrator"];

fn bearer(headers: &HeaderMap) -> Result<&str, Response> {
    headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
        .ok_or_else(|| {
            (
                StatusCode::UNAUTHORIZED,
                Json(json!({"error": "missing bearer token"})),
            )
                .into_response()
        })
}

async fn read_handler(State(verifier): State<Arc<TokenVerifier>>, headers: HeaderMap) -> Response {
    let token = match bearer(&headers) {
        Ok(t) => t,
        Err(r) => return r,
    };
    match verifier.verify_access_token(token) {
        Ok(v) => (
            StatusCode::OK,
            Json(json!({"sub": v.sub, "roles": v.roles})),
        )
            .into_response(),
        Err(e) => (StatusCode::UNAUTHORIZED, Json(json!({"error": e}))).into_response(),
    }
}

async fn write_handler(State(verifier): State<Arc<TokenVerifier>>, headers: HeaderMap) -> Response {
    let token = match bearer(&headers) {
        Ok(t) => t,
        Err(r) => return r,
    };
    let verified = match verifier.verify_access_token(token) {
        Ok(v) => v,
        Err(e) => return (StatusCode::UNAUTHORIZED, Json(json!({"error": e}))).into_response(),
    };
    match require_any_role(&verified, &WRITE_ROLES) {
        Ok(()) => (
            StatusCode::OK,
            Json(json!({"written": true, "sub": verified.sub})),
        )
            .into_response(),
        Err(e) => (StatusCode::FORBIDDEN, Json(json!({"error": e}))).into_response(),
    }
}

/// The reference consumer application: `/healthz`, `/read` (any
/// valid access token), `/write` (valid token + a write role).
pub fn reference_app(verifier: Arc<TokenVerifier>) -> Router {
    Router::new()
        .route("/healthz", get(|| async { Json(json!({"status": "ok"})) }))
        .route("/read", get(read_handler))
        .route("/write", post(write_handler))
        .with_state(verifier)
}

#[cfg(test)]
mod verify_hardening_tests {
    use super::*;
    use crate::{Jwk, Jwks, b64url};
    use rand_core::OsRng;
    use rsa::RsaPrivateKey;
    use rsa::pkcs1v15::SigningKey;
    use rsa::signature::{SignatureEncoding, Signer};
    use rsa::traits::PublicKeyParts;

    const ISSUER: &str = "https://idp.example.test";
    const KID: &str = "kid-active";

    fn make_key_and_jwk() -> (RsaPrivateKey, Jwk) {
        let mut rng = OsRng;
        let key = RsaPrivateKey::new(&mut rng, 2048).expect("generate test rsa key");
        let pubkey = RsaPublicKey::from(&key);
        let jwk = Jwk {
            kty: "RSA".to_string(),
            use_: "sig".to_string(),
            alg: "RS256".to_string(),
            kid: KID.to_string(),
            x5t_s256: KID.to_string(),
            n: b64url(&pubkey.n().to_bytes_be()),
            e: b64url(&pubkey.e().to_bytes_be()),
        };
        (key, jwk)
    }

    fn sign_raw(key: &RsaPrivateKey, header: &Value, claims: &Value) -> String {
        let h = b64url(&serde_json::to_vec(header).expect("serialize header"));
        let p = b64url(&serde_json::to_vec(claims).expect("serialize claims"));
        let signing_input = format!("{h}.{p}");
        let signing_key = SigningKey::<Sha256>::new(key.clone());
        let sig = signing_key.sign(signing_input.as_bytes());
        format!("{signing_input}.{}", b64url(&sig.to_bytes()))
    }

    fn base_header() -> Value {
        json!({"alg": "RS256", "typ": "at+jwt", "kid": KID})
    }

    fn base_claims() -> Value {
        let now = now_unix();
        json!({
            "iss": ISSUER,
            "sub": "user-1",
            "aud": ["api-1"],
            "client_id": "client-1",
            "token_use": "access",
            "iat": now,
            "nbf": now - 5,
            "exp": now + 300,
            "jti": "jti-1",
            "roles": ["owner"],
        })
    }

    #[test]
    fn accepts_conformant_token_with_past_nbf() {
        let (key, jwk) = make_key_and_jwk();
        let verifier = TokenVerifier::new(ISSUER, Jwks { keys: vec![jwk] });
        let token = sign_raw(&key, &base_header(), &base_claims());
        assert!(verifier.verify_access_token(&token).is_ok());
    }

    #[test]
    fn rejects_duplicate_kid_and_non_signing_jwk_metadata() {
        let (key, jwk) = make_key_and_jwk();
        let token = sign_raw(&key, &base_header(), &base_claims());

        let dup_verifier = TokenVerifier::new(
            ISSUER,
            Jwks {
                keys: vec![jwk.clone(), jwk.clone()],
            },
        );
        assert!(dup_verifier.verify_access_token(&token).is_err());

        let mut enc_jwk = jwk;
        enc_jwk.use_ = "enc".to_string();
        let enc_verifier = TokenVerifier::new(
            ISSUER,
            Jwks {
                keys: vec![enc_jwk],
            },
        );
        assert!(enc_verifier.verify_access_token(&token).is_err());
    }

    #[test]
    fn rejects_crit_header_future_nbf_inverted_iat_and_empty_sub_or_aud() {
        let (key, jwk) = make_key_and_jwk();
        let verifier = TokenVerifier::new(ISSUER, Jwks { keys: vec![jwk] });

        let mut crit_header = base_header();
        crit_header["crit"] = json!(["exp"]);
        let crit_tok = sign_raw(&key, &crit_header, &base_claims());
        assert!(verifier.verify_access_token(&crit_tok).is_err());

        let now = now_unix();
        let mut future_nbf = base_claims();
        future_nbf["nbf"] = json!(now + 120);
        assert!(
            verifier
                .verify_access_token(&sign_raw(&key, &base_header(), &future_nbf))
                .is_err()
        );

        let mut bad_nbf = base_claims();
        bad_nbf["nbf"] = json!("not-a-timestamp");
        assert!(
            verifier
                .verify_access_token(&sign_raw(&key, &base_header(), &bad_nbf))
                .is_err()
        );

        let mut inverted_iat = base_claims();
        inverted_iat["iat"] = json!(now + 600);
        assert!(
            verifier
                .verify_access_token(&sign_raw(&key, &base_header(), &inverted_iat))
                .is_err()
        );

        let mut empty_sub = base_claims();
        empty_sub["sub"] = json!("");
        assert!(
            verifier
                .verify_access_token(&sign_raw(&key, &base_header(), &empty_sub))
                .is_err()
        );

        let mut empty_aud_elem = base_claims();
        empty_aud_elem["aud"] = json!([""]);
        assert!(
            verifier
                .verify_access_token(&sign_raw(&key, &base_header(), &empty_aud_elem))
                .is_err()
        );
    }
}
