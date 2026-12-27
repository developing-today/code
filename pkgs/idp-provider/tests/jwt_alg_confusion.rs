//! JWT algorithm-confusion negative tests (#24737, RFC 8725 §2):
//! the relying-party verifier must reject, by default —
//!
//! - `alg: none` tokens (unsigned tokens are never access tokens);
//! - RS256→HS256 key-type confusion: a token HMAC-signed with the
//!   RSA *public* key material as the HMAC secret never verifies
//!   (the public key is public — anyone can mint such a token);
//! - nested JWS/JWE layers: a five-segment compact JWE, or a JWE
//!   header (`alg: RSA-OAEP`, `enc: …`), is not a compact JWS this
//!   verifier accepts — layers are never unwrapped implicitly.
//!
//! Oracle: RFC 8725 (JWT Best Current Practices) §2 — verifiers
//! allowlist algorithms and bind each key to a single algorithm.
//! A positive control (a genuine RS256 token from the provider's
//! own signer verifies) proves the refusals are properties of the
//! attack shapes, not of the harness.

use idp_provider::registry::now_unix;
use idp_provider::signing::TokenSigner;
use idp_provider::verify::TokenVerifier;
use idp_provider::{Jwk, Jwks, b64url};
use rand_core::OsRng;
use rsa::traits::PublicKeyParts;
use rsa::{RsaPrivateKey, RsaPublicKey};
use sha2::{Digest, Sha256};

const ISSUER: &str = "http://127.0.0.1:8911";
const KID: &str = "test-kid";

struct Fixture {
    verifier: TokenVerifier,
    signer: TokenSigner,
    pubkey: RsaPublicKey,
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
        pubkey,
    }
}

fn valid_claims() -> serde_json::Value {
    let now = now_unix();
    serde_json::json!({
        "iss": ISSUER,
        "sub": "drew",
        "aud": "test-rp",
        "client_id": "test-rp",
        "iat": now,
        "exp": now + 300,
        "scope": "openid",
        "roles": ["owner"],
        "token_use": "access",
        "jti": "alg-confusion-fixture-jti",
    })
}

fn segment(value: &serde_json::Value) -> String {
    b64url(&serde_json::to_vec(value).expect("encode segment"))
}

/// HMAC-SHA256 (RFC 2104) over `msg` with `key`, built on the
/// crate's own SHA-256 — the attacker's half of the confusion
/// attack needs no extra dependency.
fn hmac_sha256(key: &[u8], msg: &[u8]) -> Vec<u8> {
    const BLOCK: usize = 64;
    let mut key_block = [0u8; BLOCK];
    if key.len() > BLOCK {
        key_block[..32].copy_from_slice(&Sha256::digest(key));
    } else {
        key_block[..key.len()].copy_from_slice(key);
    }
    let inner: Vec<u8> = key_block.iter().map(|b| b ^ 0x36).collect();
    let outer: Vec<u8> = key_block.iter().map(|b| b ^ 0x5c).collect();
    let mut h = Sha256::new();
    h.update(&inner);
    h.update(msg);
    let inner_hash = h.finalize();
    let mut h = Sha256::new();
    h.update(&outer);
    h.update(inner_hash);
    h.finalize().to_vec()
}

#[test]
fn genuine_rs256_token_verifies() {
    let f = fixture();
    let token = f
        .signer
        .sign_jwt_with_typ(&valid_claims(), "at+jwt")
        .expect("mint token");
    let verified = f
        .verifier
        .verify_access_token(&token)
        .expect("genuine RS256 token verifies");
    assert_eq!(verified.sub, "drew");
}

#[test]
fn alg_none_token_is_rejected() {
    let f = fixture();
    let header = segment(&serde_json::json!({"alg": "none", "typ": "JWT", "kid": KID}));
    let claims = segment(&valid_claims());
    // The canonical unsigned shape: empty signature segment.
    let unsigned = format!("{header}.{claims}.");
    assert!(
        f.verifier.verify_access_token(&unsigned).is_err(),
        "alg=none token with empty signature must not verify"
    );
    // Same header with a junk signature segment attached.
    let junk_sig = format!("{header}.{claims}.{}", b64url(b"not-a-signature"));
    assert!(
        f.verifier.verify_access_token(&junk_sig).is_err(),
        "alg=none token must not verify"
    );
}

#[test]
fn hs256_public_key_confusion_is_rejected() {
    let f = fixture();
    // The attacker knows everything in the JWKS — here, the RSA
    // public modulus bytes — and uses them as an HMAC secret.
    let secret = f.pubkey.n().to_bytes_be();
    let header = segment(&serde_json::json!({"alg": "HS256", "typ": "JWT", "kid": KID}));
    let claims = segment(&valid_claims());
    let signing_input = format!("{header}.{claims}");
    let mac = hmac_sha256(&secret, signing_input.as_bytes());
    let token = format!("{signing_input}.{}", b64url(&mac));
    assert!(
        f.verifier.verify_access_token(&token).is_err(),
        "HS256 token keyed with the public key must not verify"
    );
}

#[test]
fn nested_jwe_is_rejected() {
    let f = fixture();
    let claims = segment(&valid_claims());
    // Five-segment compact JWE (nested/encrypted layer): never a
    // compact JWS for this verifier.
    let jwe_header = segment(
        &serde_json::json!({"alg": "RSA-OAEP", "enc": "A256GCM", "kid": KID, "cty": "JWT"}),
    );
    let nested = format!(
        "{jwe_header}.{}.{}.{}.{}",
        b64url(b"encrypted-key"),
        b64url(b"iv"),
        claims,
        b64url(b"tag")
    );
    assert!(
        f.verifier.verify_access_token(&nested).is_err(),
        "five-segment nested JWE must not verify"
    );
    // A three-segment token carrying a JWE header is refused at
    // the algorithm allowlist, not unwrapped.
    let jwe_shaped = format!("{jwe_header}.{claims}.{}", b64url(b"junk"));
    assert!(
        f.verifier.verify_access_token(&jwe_shaped).is_err(),
        "JWE-headed token must not verify"
    );
}
