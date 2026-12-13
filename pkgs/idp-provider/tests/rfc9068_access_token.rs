//! RFC 9068 (JWT Profile for OAuth 2.0 Access Tokens)
//! conformance tests for the resource-server verifier
//! (#24866): `TokenVerifier::verify_access_token` must —
//!
//! - require the explicit JOSE `typ` header `at+jwt` (or
//!   `application/at+jwt`) per §2.1, so access tokens are
//!   separated from ID tokens by header, not claims alone;
//! - require the §2.2 claims `iss`, `exp`, `aud`, `sub`,
//!   `client_id`, `iat`, and `jti` to be present;
//! - keep refusing an ID token (`token_use: "id"`) even when
//!   its header is forged to the access-token type.
//!
//! Oracle: RFC 9068 §2.1, §2.2, and §4 (validation rules).
//! A positive control (a fully-formed `at+jwt` token verifies)
//! proves the refusals are properties of the token shapes, not
//! of the harness.

use idp_provider::registry::now_unix;
use idp_provider::signing::TokenSigner;
use idp_provider::verify::TokenVerifier;
use idp_provider::{Jwk, Jwks, b64url};
use rand_core::OsRng;
use rsa::pkcs1v15::SigningKey;
use rsa::signature::{SignatureEncoding, Signer};
use rsa::traits::PublicKeyParts;
use rsa::{RsaPrivateKey, RsaPublicKey};
use sha2::Sha256;

const ISSUER: &str = "http://127.0.0.1:8911";
const KID: &str = "test-kid";
const CLIENT_ID: &str = "test-rp";

struct Fixture {
    verifier: TokenVerifier,
    signer: TokenSigner,
    key: RsaPrivateKey,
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
        signer: TokenSigner::new(key.clone(), KID.to_string()),
        key,
    }
}

/// The full RFC 9068 §2.2 claim set, as the provider's token
/// endpoint issues it.
fn full_claims() -> serde_json::Value {
    let now = now_unix();
    serde_json::json!({
        "iss": ISSUER,
        "sub": "drew",
        "aud": CLIENT_ID,
        "iat": now,
        "exp": now + 300,
        "scope": "openid",
        "roles": ["owner"],
        "token_use": "access",
        "client_id": CLIENT_ID,
        "jti": "rfc9068-test-jti",
    })
}

/// Sign a compact JWS with an arbitrary header — the shapes
/// `TokenSigner` deliberately cannot mint (no `typ` at all).
fn sign_with_header(f: &Fixture, header: &serde_json::Value, claims: &serde_json::Value) -> String {
    let encode = |v: &serde_json::Value| b64url(&serde_json::to_vec(v).expect("encode segment"));
    let signing_input = format!("{}.{}", encode(header), encode(claims));
    let signing_key = SigningKey::<Sha256>::new(f.key.clone());
    let signature = signing_key.sign(signing_input.as_bytes());
    format!("{}.{}", signing_input, b64url(&signature.to_bytes()))
}

#[test]
fn at_jwt_token_with_full_claims_verifies() {
    let f = fixture();
    let token = f
        .signer
        .sign_jwt_typed(&full_claims(), "at+jwt")
        .expect("mint token");
    let verified = f
        .verifier
        .verify_access_token(&token)
        .expect("fully-formed at+jwt access token verifies");
    assert_eq!(verified.sub, "drew");
    assert_eq!(verified.claims["client_id"], CLIENT_ID);
    assert_eq!(verified.claims["jti"], "rfc9068-test-jti");
}

#[test]
fn application_at_jwt_media_type_verifies() {
    let f = fixture();
    let token = f
        .signer
        .sign_jwt_typed(&full_claims(), "application/at+jwt")
        .expect("mint token");
    assert!(
        f.verifier.verify_access_token(&token).is_ok(),
        "application/at+jwt is the same type in media-type form (RFC 9068 §2.1)"
    );
}

#[test]
fn generic_jwt_typ_is_rejected() {
    let f = fixture();
    // The pre-RFC-9068 shape: every claim correct, but the
    // header is the generic `JWT` type `sign_jwt` produces.
    let token = f.signer.sign_jwt(&full_claims()).expect("mint token");
    assert!(
        f.verifier.verify_access_token(&token).is_err(),
        "an access token must be explicitly typed at+jwt (RFC 9068 §2.1)"
    );
}

#[test]
fn missing_typ_is_rejected() {
    let f = fixture();
    let header = serde_json::json!({"alg": "RS256", "kid": KID});
    let token = sign_with_header(&f, &header, &full_claims());
    assert!(
        f.verifier.verify_access_token(&token).is_err(),
        "a token with no typ header must not verify as an access token"
    );
}

#[test]
fn id_token_is_rejected_as_access_token() {
    let f = fixture();
    let now = now_unix();
    let id_claims = serde_json::json!({
        "iss": ISSUER,
        "sub": "drew",
        "aud": CLIENT_ID,
        "iat": now,
        "exp": now + 300,
        "auth_time": now,
        "roles": ["owner"],
        "token_use": "id",
    });
    // The real ID-token shape (generic type, token_use "id").
    let id_token = f.signer.sign_jwt(&id_claims).expect("mint id token");
    assert!(
        f.verifier.verify_access_token(&id_token).is_err(),
        "an ID token must never verify as an access token"
    );
    // Even with the header forged to the access-token type, the
    // token_use separation still refuses it.
    let forged = f
        .signer
        .sign_jwt_typed(&id_claims, "at+jwt")
        .expect("mint forged token");
    assert!(
        f.verifier.verify_access_token(&forged).is_err(),
        "token_use \"id\" must be refused even under an at+jwt header"
    );
}

#[test]
fn each_required_claim_missing_is_rejected() {
    let f = fixture();
    for claim in ["iss", "exp", "aud", "sub", "client_id", "iat", "jti"] {
        let mut claims = full_claims();
        claims.as_object_mut().expect("claims object").remove(claim);
        let token = f
            .signer
            .sign_jwt_typed(&claims, "at+jwt")
            .expect("mint token");
        assert!(
            f.verifier.verify_access_token(&token).is_err(),
            "access token missing required claim {claim} must not verify (RFC 9068 §2.2)"
        );
    }
}

#[test]
fn audience_shapes() {
    let f = fixture();
    // An audience list naming this resource server verifies.
    let mut claims = full_claims();
    claims["aud"] = serde_json::json!(["other-rs", CLIENT_ID]);
    let token = f
        .signer
        .sign_jwt_typed(&claims, "at+jwt")
        .expect("mint token");
    assert!(f.verifier.verify_access_token(&token).is_ok());
    // An empty audience — string or list — is no audience.
    for aud in [serde_json::json!(""), serde_json::json!([])] {
        let mut claims = full_claims();
        claims["aud"] = aud;
        let token = f
            .signer
            .sign_jwt_typed(&claims, "at+jwt")
            .expect("mint token");
        assert!(
            f.verifier.verify_access_token(&token).is_err(),
            "access token with an empty aud must not verify (RFC 9068 §2.2)"
        );
    }
}
