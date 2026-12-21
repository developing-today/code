#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    missing_docs,
    missing_debug_implementations
)]

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use id_core::login_binding::AuthAccount;
use id_core::oidc_login::{
    AuthorizationRequest, IdTokenPolicy, Jwks, MAX_ID_TOKEN_BYTES, OidcError, PKCE_METHOD, Pkce,
    random_token, token_request_body, validate_id_token,
};
use ring::hmac;
use ring::rand::SystemRandom;
use ring::signature::{ECDSA_P256_SHA256_FIXED_SIGNING, EcdsaKeyPair, KeyPair as _};
use serde_json::{Value as Json, json};

const ISSUER: &str = "https://accounts.example";
const CLIENT: &str = "client-app.example";
const NOW: u64 = 1_800_000_100;

fn default_policy() -> IdTokenPolicy {
    IdTokenPolicy {
        issuer: ISSUER.to_owned(),
        client_id: CLIENT.to_owned(),
        leeway_secs: 60,
    }
}

struct EcTestIssuer {
    pair: EcdsaKeyPair,
    rng: SystemRandom,
}

impl EcTestIssuer {
    fn new() -> Self {
        let rng = SystemRandom::new();
        let pkcs8 = EcdsaKeyPair::generate_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, &rng).unwrap();
        let pair = EcdsaKeyPair::from_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, pkcs8.as_ref(), &rng)
            .unwrap();
        Self { pair, rng }
    }

    fn jwks(&self, kid: &str) -> Jwks {
        let point = self.pair.public_key().as_ref();
        Jwks::parse(&format!(
            r#"{{"keys":[{{"kty":"EC","crv":"P-256","kid":"{}","x":"{}","y":"{}"}}]}}"#,
            kid,
            URL_SAFE_NO_PAD.encode(&point[1..33]),
            URL_SAFE_NO_PAD.encode(&point[33..65]),
        ))
        .unwrap()
    }

    fn sign_raw(&self, header_json: &str, claims_json: &str) -> String {
        let input = format!(
            "{}.{}",
            URL_SAFE_NO_PAD.encode(header_json.as_bytes()),
            URL_SAFE_NO_PAD.encode(claims_json.as_bytes()),
        );
        let sig = self.pair.sign(&self.rng, input.as_bytes()).unwrap();
        format!("{input}.{}", URL_SAFE_NO_PAD.encode(sig.as_ref()))
    }

    fn sign(&self, header: &Json, claims: &Json) -> String {
        self.sign_raw(&header.to_string(), &claims.to_string())
    }
}

fn es256_header(kid: &str) -> Json {
    json!({"alg": "ES256", "kid": kid, "typ": "JWT"})
}

fn valid_claims(nonce: &str) -> Json {
    json!({
        "iss": ISSUER,
        "aud": CLIENT,
        "sub": "subject-42",
        "nonce": nonce,
        "iat": NOW - 10,
        "exp": NOW + 3600,
    })
}

fn rsa_jwks() -> Jwks {
    Jwks::parse(&format!(
        r#"{{"keys":[{{"kty":"RSA","kid":"rsa-1","use":"sig","alg":"RS256","n":"{}","e":"AQAB"}}]}}"#,
        include_str!("../test-data/oidc_rs256_fixture.n").trim()
    ))
    .unwrap()
}

fn segment(value: &Json) -> String {
    URL_SAFE_NO_PAD.encode(value.to_string())
}

#[test]
fn unsupported_alg_and_crit_header_are_rejected() {
    let issuer = EcTestIssuer::new();
    let jwks = issuer.jwks("ec-1");
    let claims = valid_claims("n-alg");

    for bad_alg in ["none", "HS256", "PS256", "EdDSA"] {
        let hdr = json!({"alg": bad_alg, "kid": "ec-1"});
        let tok = issuer.sign(&hdr, &claims);
        assert_eq!(
            validate_id_token(&tok, &jwks, &default_policy(), "n-alg", NOW).unwrap_err(),
            OidcError::UnsupportedAlgorithm
        );
    }

    let crit_hdr = json!({"alg": "ES256", "kid": "ec-1", "crit": ["exp"]});
    let tok = issuer.sign(&crit_hdr, &claims);
    assert_eq!(
        validate_id_token(&tok, &jwks, &default_policy(), "n-alg", NOW).unwrap_err(),
        OidcError::UnsupportedAlgorithm
    );
}

#[test]
fn rsa_public_key_cannot_be_reused_as_hmac_secret_and_jwe_is_not_unwrapped() {
    let jwks = rsa_jwks();
    let claims = valid_claims("n-confusion");

    let unsigned = format!(
        "{}.{}.",
        segment(&json!({"alg": "none", "kid": "rsa-1"})),
        segment(&claims)
    );
    assert_eq!(
        validate_id_token(&unsigned, &jwks, &default_policy(), "n-confusion", NOW).map(|_| ()),
        Err(OidcError::UnsupportedAlgorithm)
    );

    let header = segment(&json!({"alg": "HS256", "kid": "rsa-1"}));
    let payload = segment(&claims);
    let signing_input = format!("{header}.{payload}");
    // RFC 8725 §2's key-confusion attack: the public RSA modulus is
    // available to anyone who can fetch this JWKS, so it must never
    // become a symmetric signing secret for this verifier.
    let public_modulus = URL_SAFE_NO_PAD
        .decode(include_str!("../test-data/oidc_rs256_fixture.n").trim())
        .unwrap();
    let hmac_key = hmac::Key::new(&hmac::HMAC_SHA256, &public_modulus);
    let mac = hmac::sign(&hmac_key, signing_input.as_bytes());
    let confused = format!("{signing_input}.{}", URL_SAFE_NO_PAD.encode(mac.as_ref()));
    assert_eq!(
        validate_id_token(&confused, &jwks, &default_policy(), "n-confusion", NOW).map(|_| ()),
        Err(OidcError::UnsupportedAlgorithm)
    );

    let jwe_header = segment(&json!({
        "alg": "RSA-OAEP",
        "enc": "A256GCM",
        "kid": "rsa-1",
        "cty": "JWT"
    }));
    let nested = format!(
        "{jwe_header}.{}.{}.{}.{}",
        URL_SAFE_NO_PAD.encode("encrypted-key"),
        URL_SAFE_NO_PAD.encode("iv"),
        URL_SAFE_NO_PAD.encode("ciphertext"),
        URL_SAFE_NO_PAD.encode("tag")
    );
    assert_eq!(
        validate_id_token(&nested, &jwks, &default_policy(), "n-confusion", NOW).map(|_| ()),
        Err(OidcError::Malformed("not three segments"))
    );

    let jwe_shaped = format!(
        "{jwe_header}.{payload}.{}",
        URL_SAFE_NO_PAD.encode("not-a-signature")
    );
    assert_eq!(
        validate_id_token(&jwe_shaped, &jwks, &default_policy(), "n-confusion", NOW).map(|_| ()),
        Err(OidcError::UnsupportedAlgorithm)
    );
}
