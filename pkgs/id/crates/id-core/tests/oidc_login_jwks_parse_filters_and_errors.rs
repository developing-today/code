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
        let pkcs8 =
            EcdsaKeyPair::generate_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, &rng).unwrap();
        let pair =
            EcdsaKeyPair::from_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, pkcs8.as_ref(), &rng)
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

#[test]
fn jwks_parse_filters_non_sig_keys_and_rejects_malformed_docs() {
    assert_eq!(Jwks::parse("not json").unwrap_err(), OidcError::Jwks("not JSON"));
    assert_eq!(
        Jwks::parse(r#"{"other":[]}"#).unwrap_err(),
        OidcError::Jwks("no keys array")
    );

    let short_coord = URL_SAFE_NO_PAD.encode([1u8; 16]);
    let bad_ec = format!(
        r#"{{"keys":[{{"kty":"EC","crv":"P-256","kid":"k1","x":"{short_coord}","y":"{short_coord}"}}]}}"#
    );
    assert_eq!(
        Jwks::parse(&bad_ec).unwrap_err(),
        OidcError::Jwks("P-256 coordinate is not 32 bytes")
    );

    let coord = URL_SAFE_NO_PAD.encode([2u8; 32]);
    let mixed = format!(
        r#"{{"keys":[
            {{"kty":"EC","crv":"P-256","kid":"enc-only","use":"enc","x":"{coord}","y":"{coord}"}},
            {{"kty":"EC","crv":"P-256","x":"{coord}","y":"{coord}"}},
            {{"kty":"oct","kid":"sym","k":"abc"}},
            {{"kty":"EC","crv":"P-256","kid":"good-ec","use":"sig","x":"{coord}","y":"{coord}"}}
        ]}}"#
    );
    let jwks = Jwks::parse(&mixed).unwrap();
    assert_eq!(jwks.len(), 1);
    assert!(!jwks.is_empty());
}
