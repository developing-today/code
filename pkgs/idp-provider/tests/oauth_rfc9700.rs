//! OAuth 2.0 Security BCP conformance tests (#24773, RFC 9700):
//! the provider's authorize/token endpoints must —
//!
//! - match `redirect_uri` EXACTLY against the client's registered
//!   list (no wildcard, prefix, or suffix matching);
//! - reject the legacy Implicit grant (`response_type=token`, and
//!   hybrid `code token`) — only `response_type=code` exists;
//! - require PKCE with `code_challenge_method=S256` at authorize
//!   time (missing challenge and `plain` are both refused);
//! - bind the issued code to the exact `redirect_uri` and PKCE
//!   challenge: a token exchange naming a different redirect_uri
//!   or a wrong `code_verifier` is refused.
//!
//! Oracle: RFC 9700 §2.1 (exact redirect URI matching), §2.1.1
//! (no implicit grant), §2.3 (PKCE). A positive control (the full
//! code flow succeeds) proves the refusals are properties of the
//! attack shapes, not of the harness. Codes are single-use and
//! consumed on first presentation, so every token-endpoint case
//! mints a fresh code.

use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use idp_provider::audit::AuditLog;
use idp_provider::flow::FlowState;
use idp_provider::identities::IdentityStore;
use idp_provider::registry::{Account, Client, Identity, ProviderConfig, url_encode};
use idp_provider::signing::TokenSigner;
use idp_provider::{Config, Jwk, Jwks, b64url, build_app_with_flow};
use rand_core::OsRng;
use rsa::traits::PublicKeyParts;
use rsa::{RsaPrivateKey, RsaPublicKey};
use sha2::{Digest, Sha256};
use std::path::PathBuf;
use std::sync::Arc;
use tower::ServiceExt;

const ISSUER: &str = "http://127.0.0.1:8911";
const CLIENT_ID: &str = "test-rp";
const REDIRECT_URI: &str = "http://127.0.0.1:8912/callback";
const OWNER_CREDENTIAL: &str = "test-owner-credential";
const KID: &str = "test-kid";
const VERIFIER: &str = "rfc9700-test-verifier-0123456789-abcdefghij";

fn jwks_for(pubkey: &RsaPublicKey) -> Jwks {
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

fn provider() -> axum::Router {
    let mut rng = OsRng;
    let key = RsaPrivateKey::new(&mut rng, 2048).expect("generate throwaway key");
    let pubkey = RsaPublicKey::from(&key);
    let credential_hash = {
        let salt = b"0123456789abcdef";
        let hash = idp_provider::registry::pbkdf2_sha256(OWNER_CREDENTIAL.as_bytes(), salt, 1000);
        format!("pbkdf2-sha256$1000${}${}", b64url(salt), b64url(&hash))
    };
    let registry = ProviderConfig {
        saml_sps: vec![],
        account: Account {
            account_id: "drew".to_string(),
            display_name: "Drew".to_string(),
            email: None,
            roles: ["owner".to_string()].to_vec(),
            identities: vec![Identity {
                provider: "devtoday-local".to_string(),
                subject: "drew".to_string(),
            }],
            local_credential_hash: credential_hash,
        },
        allowlist: vec!["devtoday-local:drew".to_string()],
        clients: vec![Client {
            binding_ids: Default::default(),
            client_id: CLIENT_ID.to_string(),
            name: "Test RP".to_string(),
            redirect_uris: vec![REDIRECT_URI.to_string()],
        }],
        doors: vec![],
        audit_db_path: None,
        identity_db_path: None,
    };
    let audit = Arc::new(AuditLog::open(None).expect("audit"));
    let identities = Arc::new(IdentityStore::open(None).expect("identity store"));
    let flow = Arc::new(FlowState::new(
        registry,
        TokenSigner::new(key, KID.to_string()),
        audit,
        identities,
        vec![],
        ISSUER.to_string(),
    ));
    let config = Config {
        issuer: ISSUER.to_string(),
        bind: "127.0.0.1:0".to_string(),
        oidc_cert_path: PathBuf::new(),
        provider_config_path: None,
        signing_key_path: None,
        audit_db_path: None,
        identity_db_path: None,
        oidc_cert_paths: vec![],
        signing_key_paths: vec![],
        oidc_active_kid: None,
        saml_key_paths: vec![],
        saml_cert_paths: vec![],
        saml_active_kid: None,
    };
    build_app_with_flow(config, jwks_for(&pubkey), Some(flow))
}

fn form_body(pairs: &[(&str, &str)]) -> String {
    pairs
        .iter()
        .map(|(k, v)| format!("{}={}", url_encode(k), url_encode(v)))
        .collect::<Vec<_>>()
        .join("&")
}

async fn post_form(
    app: &axum::Router,
    uri: &str,
    pairs: &[(&str, &str)],
) -> (StatusCode, serde_json::Value, Option<String>) {
    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(uri)
                .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
                .body(Body::from(form_body(pairs)))
                .unwrap(),
        )
        .await
        .unwrap();
    let status = resp.status();
    let location = resp
        .headers()
        .get(header::LOCATION)
        .and_then(|v| v.to_str().ok())
        .map(str::to_string);
    let bytes = axum::body::to_bytes(resp.into_body(), usize::MAX)
        .await
        .unwrap();
    let body = serde_json::from_slice(&bytes).unwrap_or(serde_json::Value::Null);
    (status, body, location)
}

fn authorize_pairs<'a>(
    response_type: &'a str,
    redirect_uri: &'a str,
    challenge: Option<&'a str>,
    method: Option<&'a str>,
) -> Vec<(&'a str, &'a str)> {
    let mut pairs = vec![
        ("response_type", response_type),
        ("client_id", CLIENT_ID),
        ("redirect_uri", redirect_uri),
        ("scope", "openid"),
        ("state", "rfc9700-test"),
        ("nonce", "rfc9700-test"),
        ("login_id", "drew"),
        ("credential", OWNER_CREDENTIAL),
    ];
    if let Some(c) = challenge {
        pairs.push(("code_challenge", c));
    }
    if let Some(m) = method {
        pairs.push(("code_challenge_method", m));
    }
    pairs
}

fn challenge_for(verifier: &str) -> String {
    b64url(&Sha256::digest(verifier.as_bytes()))
}

/// Run a clean authorize request and return the issued code.
async fn issue_code(app: &axum::Router) -> String {
    let challenge = challenge_for(VERIFIER);
    let (status, _, location) = post_form(
        app,
        "/authorize",
        &authorize_pairs("code", REDIRECT_URI, Some(&challenge), Some("S256")),
    )
    .await;
    assert_eq!(status, StatusCode::FOUND, "authorize redirects");
    let location = location.expect("redirect location");
    location
        .split("code=")
        .nth(1)
        .unwrap()
        .split('&')
        .next()
        .unwrap()
        .to_string()
}

#[tokio::test]
async fn unregistered_redirect_uris_are_refused() {
    let app = provider();
    let challenge = challenge_for(VERIFIER);
    for evil in [
        // A different origin entirely.
        "http://127.0.0.1:9999/callback",
        // Registered URI plus a suffix — prefix/pattern matching
        // would accept this; exact matching must not.
        "http://127.0.0.1:8912/callback/extra",
        // Registered URI as a prefix of an attacker host.
        "http://127.0.0.1:8912/callback.evil.example",
        // Trailing-slash variant.
        "http://127.0.0.1:8912/callback/",
    ] {
        let (status, body, location) = post_form(
            &app,
            "/authorize",
            &authorize_pairs("code", evil, Some(&challenge), Some("S256")),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "redirect_uri {evil}");
        assert_eq!(body["error"], "invalid_request", "redirect_uri {evil}");
        assert!(location.is_none(), "no code redirect for {evil}");
    }
}

#[tokio::test]
async fn implicit_and_hybrid_response_types_are_refused() {
    let app = provider();
    let challenge = challenge_for(VERIFIER);
    for rt in ["token", "code token", "id_token", "code id_token"] {
        let (status, body, _) = post_form(
            &app,
            "/authorize",
            &authorize_pairs(rt, REDIRECT_URI, Some(&challenge), Some("S256")),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "response_type {rt}");
        assert_eq!(
            body["error"], "unsupported_response_type",
            "response_type {rt}"
        );
    }
}

#[tokio::test]
async fn pkce_s256_is_required_at_authorize() {
    let app = provider();
    // No challenge at all.
    let (status, body, _) = post_form(
        &app,
        "/authorize",
        &authorize_pairs("code", REDIRECT_URI, None, None),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["error"], "invalid_request");
    // `plain` method with a challenge present.
    let (status, body, _) = post_form(
        &app,
        "/authorize",
        &authorize_pairs("code", REDIRECT_URI, Some(VERIFIER), Some("plain")),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["error"], "invalid_request");
}

#[tokio::test]
async fn code_is_bound_to_redirect_uri_and_pkce_verifier() {
    let app = provider();

    // Positive control: correct redirect_uri + verifier succeeds.
    let code = issue_code(&app).await;
    let (status, body, _) = post_form(
        &app,
        "/token",
        &[
            ("grant_type", "authorization_code"),
            ("code", &code),
            ("redirect_uri", REDIRECT_URI),
            ("client_id", CLIENT_ID),
            ("code_verifier", VERIFIER),
        ],
    )
    .await;
    assert_eq!(status, StatusCode::OK, "clean exchange succeeds: {body}");

    // A different redirect_uri at exchange time is refused.
    let code = issue_code(&app).await;
    let (status, body, _) = post_form(
        &app,
        "/token",
        &[
            ("grant_type", "authorization_code"),
            ("code", &code),
            ("redirect_uri", "http://127.0.0.1:8912/other"),
            ("client_id", CLIENT_ID),
            ("code_verifier", VERIFIER),
        ],
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["error"], "invalid_grant");

    // A wrong code_verifier is refused.
    let code = issue_code(&app).await;
    let (status, body, _) = post_form(
        &app,
        "/token",
        &[
            ("grant_type", "authorization_code"),
            ("code", &code),
            ("redirect_uri", REDIRECT_URI),
            ("client_id", CLIENT_ID),
            ("code_verifier", "the-wrong-verifier-0123456789-abcdefghij"),
        ],
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["error"], "invalid_grant");
}
