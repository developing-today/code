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

#[test]
fn authorization_request_url_encodes_params_and_preserves_existing_query() {
    let pkce = Pkce::generate();
    let req = AuthorizationRequest::new(
        "https://idp.example/auth",
        "client 1",
        "https://app.example/cb?foo=bar",
        &pkce,
    );
    let url = req.url();
    assert!(url.starts_with("https://idp.example/auth?"));
    assert!(url.contains("response_type=code"));
    assert!(url.contains("scope=openid"));
    assert!(url.contains("code_challenge_method=S256"));
    assert!(url.contains(&format!("code_challenge={}", pkce.challenge())));
    assert!(url.contains("client_id=client%201"));

    let req_with_query = AuthorizationRequest::new(
        "https://idp.example/auth?prompt=consent",
        "client-2",
        "https://app.example/cb",
        &pkce,
    );
    assert!(
        req_with_query
            .url()
            .starts_with("https://idp.example/auth?prompt=consent&")
    );

    let req_with_fragment = AuthorizationRequest::new(
        "https://idp.example/auth#section",
        "client-3",
        "https://app.example/cb",
        &pkce,
    );
    let url = req_with_fragment.url();
    assert!(url.starts_with("https://idp.example/auth?response_type=code&"));
    assert!(url.ends_with("#section"));
    assert!(url.find("response_type=code").unwrap() < url.find('#').unwrap());
}
