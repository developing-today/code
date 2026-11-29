//! Account session + pending-claim approval surface (#16655,
//! #13972 slice 3 remainder): the policy's example flow over real
//! HTTP against mock upstreams.
//!
//! Proven here: a door login completed with an active identity
//! establishes the account session; a cold sign-in whose verified
//! email matches the account registers pending (email-match) and
//! gets no access; the session holder lists the claim and approves
//! it (identity becomes active, history + audit written) and the
//! identity then signs in fully; a rejected claim stays denied; a
//! provider added from inside a session registers pending
//! (session-add) against the same account; a session for one
//! account can neither see nor act on another account's claims;
//! and the claim + surface rate limits bite.
//!
//! The mock differs from tests/doors.rs in two ways: the OIDC
//! token's `aud` echoes the client_id the provider presented (so
//! the Microsoft door, configured with its own client id, verifies
//! against the same mock), and the claims carry an `oid` beside
//! `sub` (the Microsoft door's subject claim). Microsoft is
//! enabled here (it has a secret) because the example flow needs
//! it.

use axum::{
    Json, Router,
    extract::{Form, Query, State},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD as B64URL};
use idp_provider::audit::AuditLog;
use idp_provider::flow::FlowState;
use idp_provider::identities::IdentityStore;
use idp_provider::registry::{Account, Client, Identity, ProviderConfig, UpstreamDoor, now_unix};
use idp_provider::signing::TokenSigner;
use idp_provider::upstream::DoorRuntime;
use idp_provider::{Config, Jwk, Jwks, b64url, build_app_with_flow};
use rand_core::OsRng;
use rsa::pkcs1v15::{Signature, VerifyingKey};
use rsa::signature::Verifier;
use rsa::traits::PublicKeyParts;
use rsa::{RsaPrivateKey, RsaPublicKey};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

const CLIENT_ID: &str = "test-rp";
const RP_REDIRECT: &str = "http://127.0.0.1:8912/callback";
const GOOGLE_SUB: &str = "drew-google-sub";
const MS_SUB: &str = "ms-claim-sub";
const GITHUB_ID: i64 = 424242;
const ADDED_GITHUB_ID: i64 = 515151;
const OWNER_CREDENTIAL: &str = "test-owner-credential";
const ROLES: [&str; 4] = ["owner", "orchestrator", "agent", "read-only"];

// ---------------- mock upstreams ----------------

struct MockState {
    key: RsaPrivateKey,
    issuer: String,
    subject: Mutex<String>,
    github_id: Mutex<i64>,
    email: Mutex<Option<String>>,
    email_verified: Mutex<bool>,
    last_nonce: Mutex<Option<String>>,
    last_challenge: Mutex<Option<String>>,
}

fn mock_app(state: Arc<MockState>) -> Router {
    Router::new()
        .route("/oidc/authorize", get(mock_oidc_authorize))
        .route("/oidc/token", post(mock_oidc_token))
        .route("/oidc/jwks", get(mock_oidc_jwks))
        .route("/gh/authorize", get(mock_gh_authorize))
        .route("/gh/token", post(mock_gh_token))
        .route("/gh/user", get(mock_gh_user))
        .route("/gh/user/emails", get(mock_gh_emails))
        .with_state(state)
}

async fn mock_oidc_authorize(
    State(m): State<Arc<MockState>>,
    Query(q): Query<HashMap<String, String>>,
) -> Response {
    *m.last_nonce.lock().unwrap() = q.get("nonce").cloned();
    *m.last_challenge.lock().unwrap() = q.get("code_challenge").cloned();
    let redirect = q.get("redirect_uri").cloned().unwrap_or_default();
    let state = q.get("state").cloned().unwrap_or_default();
    (
        StatusCode::FOUND,
        [(
            header::LOCATION,
            format!("{redirect}?code=mockcode&state={state}"),
        )],
    )
        .into_response()
}

async fn mock_oidc_token(
    State(m): State<Arc<MockState>>,
    Form(f): Form<HashMap<String, String>>,
) -> Response {
    if f.get("code").map(|s| s.as_str()) != Some("mockcode") {
        return (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({"error": "bad_code"})),
        )
            .into_response();
    }
    let verifier = f.get("code_verifier").cloned().unwrap_or_default();
    let computed = b64url(&Sha256::digest(verifier.as_bytes()));
    if m.last_challenge.lock().unwrap().as_deref() != Some(computed.as_str()) {
        return (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({"error": "pkce_failed"})),
        )
            .into_response();
    }
    let now = now_unix();
    let subject = m.subject.lock().unwrap().clone();
    // aud echoes the client the provider authenticated as, so one
    // mock serves both the google and microsoft door configs.
    let aud = f
        .get("client_id")
        .cloned()
        .unwrap_or_else(|| "mock-google-client".to_string());
    let mut claims = serde_json::json!({
        "iss": m.issuer,
        "sub": subject,
        "oid": subject,
        "aud": aud,
        "iat": now,
        "exp": now + 600,
    });
    if let Some(email) = m.email.lock().unwrap().clone() {
        claims["email"] = serde_json::Value::String(email);
        claims["email_verified"] = serde_json::Value::Bool(*m.email_verified.lock().unwrap());
    }
    if let Some(nonce) = m.last_nonce.lock().unwrap().clone() {
        claims["nonce"] = serde_json::Value::String(nonce);
    }
    let signer = TokenSigner::new(m.key.clone(), "mock-kid".to_string());
    let id_token = signer.sign_jwt(&claims).expect("mock signing");
    Json(serde_json::json!({
        "access_token": "mock-access-token",
        "id_token": id_token,
        "token_type": "Bearer",
        "expires_in": 600,
    }))
    .into_response()
}

async fn mock_oidc_jwks(State(m): State<Arc<MockState>>) -> Response {
    let pubkey = RsaPublicKey::from(&m.key);
    Json(serde_json::json!({
        "keys": [{
            "kty": "RSA",
            "use": "sig",
            "alg": "RS256",
            "kid": "mock-kid",
            "n": b64url(&pubkey.n().to_bytes_be()),
            "e": b64url(&pubkey.e().to_bytes_be()),
        }]
    }))
    .into_response()
}

async fn mock_gh_authorize(
    State(_m): State<Arc<MockState>>,
    Query(q): Query<HashMap<String, String>>,
) -> Response {
    let redirect = q.get("redirect_uri").cloned().unwrap_or_default();
    let state = q.get("state").cloned().unwrap_or_default();
    (
        StatusCode::FOUND,
        [(
            header::LOCATION,
            format!("{redirect}?code=ghcode&state={state}"),
        )],
    )
        .into_response()
}

async fn mock_gh_token(Form(f): Form<HashMap<String, String>>) -> Response {
    if f.get("code").map(|s| s.as_str()) != Some("ghcode") {
        return (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({"error": "bad_code"})),
        )
            .into_response();
    }
    Json(serde_json::json!({
        "access_token": "mock-gh-token",
        "scope": "read:user user:email",
        "token_type": "bearer",
    }))
    .into_response()
}

async fn mock_gh_user(State(m): State<Arc<MockState>>, headers: HeaderMap) -> Response {
    let auth = headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    if auth != "Bearer mock-gh-token" {
        return (
            StatusCode::UNAUTHORIZED,
            Json(serde_json::json!({"error": "bad_token"})),
        )
            .into_response();
    }
    Json(serde_json::json!({
        "id": *m.github_id.lock().unwrap(),
        "login": "drew",
    }))
    .into_response()
}

async fn mock_gh_emails(State(m): State<Arc<MockState>>, headers: HeaderMap) -> Response {
    let auth = headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    if auth != "Bearer mock-gh-token" {
        return (
            StatusCode::UNAUTHORIZED,
            Json(serde_json::json!({"error": "bad_token"})),
        )
            .into_response();
    }
    let emails = m
        .email
        .lock()
        .unwrap()
        .clone()
        .map(|email| {
            serde_json::json!([{
                "email": email,
                "primary": true,
                "verified": *m.email_verified.lock().unwrap(),
                "visibility": "private"
            }])
        })
        .unwrap_or_else(|| serde_json::json!([]));
    Json(emails).into_response()
}

// ---------------- harness ----------------

struct Harness {
    issuer: String,
    client: reqwest::Client,
    audit: Arc<AuditLog>,
    identities: Arc<IdentityStore>,
    mock: Arc<MockState>,
    provider_pubkey: RsaPublicKey,
}

/// The owner's own identity set plus the claim subjects the
/// example flow exercises (allowlisted, as Drew's door identities
/// are in the live config — the allowlist gates cold logins, while
/// a matching verified email still routes an unseen allowlisted
/// identity to a pending claim instead of enrollment).
fn allowlist() -> Vec<String> {
    vec![
        "devtoday-local:drew".to_string(),
        format!("google:{GOOGLE_SUB}"),
        format!("github:{GITHUB_ID}"),
        format!("microsoft:{MS_SUB}"),
        format!("github:{ADDED_GITHUB_ID}"),
        "google:stranger-sub".to_string(),
        "google:claim-sub-1".to_string(),
        "google:claim-sub-2".to_string(),
        "google:claim-sub-3".to_string(),
        "google:claim-sub-4".to_string(),
        "google:claim-sub-5".to_string(),
        "google:claim-sub-6".to_string(),
    ]
}

async fn harness() -> Harness {
    let mut rng = OsRng;
    let mock_listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind mock");
    let mock_base = format!("http://{}", mock_listener.local_addr().unwrap());
    let mock = Arc::new(MockState {
        key: RsaPrivateKey::new(&mut rng, 2048).expect("mock key"),
        issuer: mock_base.clone(),
        subject: Mutex::new(GOOGLE_SUB.to_string()),
        github_id: Mutex::new(GITHUB_ID),
        email: Mutex::new(None),
        email_verified: Mutex::new(false),
        last_nonce: Mutex::new(None),
        last_challenge: Mutex::new(None),
    });
    let mock2 = mock.clone();
    tokio::spawn(async move {
        axum::serve(mock_listener, mock_app(mock2)).await.unwrap();
    });

    let prov_listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind provider");
    let issuer = format!("http://{}", prov_listener.local_addr().unwrap());

    let provider_key = RsaPrivateKey::new(&mut rng, 2048).expect("provider key");
    let provider_pubkey = RsaPublicKey::from(&provider_key);
    let kid = "test-kid".to_string();
    let jwks = Jwks {
        keys: vec![Jwk {
            kty: "RSA".to_string(),
            use_: "sig".to_string(),
            alg: "RS256".to_string(),
            kid: kid.clone(),
            x5t_s256: kid.clone(),
            n: b64url(&provider_pubkey.n().to_bytes_be()),
            e: b64url(&provider_pubkey.e().to_bytes_be()),
        }],
    };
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
            email: Some("owner@example.test".to_string()),
            roles: ROLES.iter().map(|s| s.to_string()).collect(),
            identities: vec![
                Identity {
                    provider: "devtoday-local".to_string(),
                    subject: "drew".to_string(),
                },
                Identity {
                    provider: "google".to_string(),
                    subject: GOOGLE_SUB.to_string(),
                },
                Identity {
                    provider: "github".to_string(),
                    subject: GITHUB_ID.to_string(),
                },
            ],
            local_credential_hash: credential_hash,
        },
        allowlist: allowlist(),
        clients: vec![Client {
            client_id: CLIENT_ID.to_string(),
            name: "Test RP".to_string(),
            redirect_uris: vec![RP_REDIRECT.to_string()],
        }],
        doors: vec![
            UpstreamDoor {
                name: "google".to_string(),
                kind: "oidc".to_string(),
                display_name: "Google".to_string(),
                client_id: "mock-google-client".to_string(),
                client_secret_env: "UNUSED_IN_TESTS".to_string(),
                authorize_url: format!("{mock_base}/oidc/authorize"),
                token_url: format!("{mock_base}/oidc/token"),
                jwks_uri: Some(format!("{mock_base}/oidc/jwks")),
                userinfo_url: None,
                issuer: Some(mock_base.clone()),
                subject_claim: None,
                scopes: vec!["openid".to_string()],
            },
            UpstreamDoor {
                name: "github".to_string(),
                kind: "github".to_string(),
                display_name: "GitHub".to_string(),
                client_id: "mock-gh-client".to_string(),
                client_secret_env: "UNUSED_IN_TESTS".to_string(),
                authorize_url: format!("{mock_base}/gh/authorize"),
                token_url: format!("{mock_base}/gh/token"),
                jwks_uri: None,
                userinfo_url: Some(format!("{mock_base}/gh/user")),
                issuer: None,
                subject_claim: None,
                scopes: vec!["read:user".to_string()],
            },
            UpstreamDoor {
                name: "microsoft".to_string(),
                kind: "oidc".to_string(),
                display_name: "Microsoft".to_string(),
                client_id: "mock-ms-client".to_string(),
                client_secret_env: "UNUSED_IN_TESTS".to_string(),
                authorize_url: format!("{mock_base}/oidc/authorize"),
                token_url: format!("{mock_base}/oidc/token"),
                jwks_uri: Some(format!("{mock_base}/oidc/jwks")),
                userinfo_url: None,
                issuer: Some(mock_base.clone()),
                subject_claim: Some("oid".to_string()),
                scopes: vec!["openid".to_string()],
            },
        ],
        audit_db_path: None,
        identity_db_path: None,
    };
    let audit = Arc::new(AuditLog::open(None).expect("audit"));
    let identities = Arc::new(IdentityStore::open(None).expect("identity store"));
    let doors = vec![
        DoorRuntime {
            config: registry.doors[0].clone(),
            client_secret: Some("mock-secret".to_string()),
        },
        DoorRuntime {
            config: registry.doors[1].clone(),
            client_secret: Some("mock-secret".to_string()),
        },
        DoorRuntime {
            config: registry.doors[2].clone(),
            client_secret: Some("mock-secret".to_string()),
        },
    ];
    let flow = Arc::new(FlowState::new(
        registry,
        TokenSigner::new(provider_key, kid),
        audit.clone(),
        identities.clone(),
        doors,
        issuer.clone(),
    ));
    let config = Config {
        issuer: issuer.clone(),
        bind: "127.0.0.1:0".to_string(),
        oidc_cert_path: PathBuf::new(),
        provider_config_path: None,
        signing_key_path: None,
        audit_db_path: None,
        identity_db_path: None,
        oidc_cert_paths: vec![],
        signing_key_paths: vec![],
        oidc_active_kid: None,
    };
    let app = build_app_with_flow(config, jwks, Some(flow));
    tokio::spawn(async move {
        axum::serve(prov_listener, app).await.unwrap();
    });

    Harness {
        issuer,
        client: reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .unwrap(),
        audit,
        identities,
        mock,
        provider_pubkey,
    }
}

fn pkce() -> (String, String) {
    let verifier = "test-verifier-0123456789-abcdefghijklmnopqrstuvwxyz";
    let challenge = b64url(&Sha256::digest(verifier.as_bytes()));
    (verifier.to_string(), challenge)
}

fn authorize_query() -> String {
    let (_, challenge) = pkce();
    format!(
        "response_type=code&client_id={CLIENT_ID}&redirect_uri={}&scope=openid&state=rpstate&nonce=rpnonce&code_challenge={challenge}&code_challenge_method=S256",
        url_encode(RP_REDIRECT)
    )
}

fn url_encode(s: &str) -> String {
    idp_provider::registry::url_encode(s)
}

fn location(resp: &reqwest::Response) -> String {
    resp.headers()
        .get(header::LOCATION)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_string()
}

/// The `idp_account_session=...` cookie pair from a response, if
/// the response established a session.
fn session_cookie(resp: &reqwest::Response) -> Option<String> {
    let raw = resp
        .headers()
        .get(header::SET_COOKIE)
        .and_then(|v| v.to_str().ok())?;
    let pair = raw.split(';').next()?;
    pair.starts_with("idp_account_session=")
        .then(|| pair.to_string())
}

/// Drive one door login from the RP authorize URL through the
/// upstream and back. Returns the final callback response.
async fn drive_door(h: &Harness, door: &str) -> reqwest::Response {
    let q = authorize_query();
    let start = format!("{}/door/{door}/start?{q}", h.issuer);
    let resp = h.client.get(&start).send().await.expect("door start");
    assert_eq!(resp.status(), 302, "door start should redirect upstream");
    let upstream_url = location(&resp);
    let resp = h
        .client
        .get(&upstream_url)
        .send()
        .await
        .expect("upstream authorize");
    assert_eq!(resp.status(), 302, "upstream should redirect back");
    let callback_url = location(&resp);
    h.client
        .get(&callback_url)
        .send()
        .await
        .expect("door callback")
}

/// Drive a session-add door flow: start under the session cookie,
/// through the upstream, back to the provider callback.
async fn drive_add(h: &Harness, cookie: &str, door: &str) -> reqwest::Response {
    let resp = h
        .client
        .get(format!("{}/account/add/{door}/start", h.issuer))
        .header(header::COOKIE, cookie)
        .send()
        .await
        .expect("add start");
    assert_eq!(resp.status(), 302, "add start should redirect upstream");
    let upstream_url = location(&resp);
    let resp = h
        .client
        .get(&upstream_url)
        .send()
        .await
        .expect("upstream authorize");
    assert_eq!(resp.status(), 302, "upstream should redirect back");
    let callback_url = location(&resp);
    h.client
        .get(&callback_url)
        .send()
        .await
        .expect("add callback")
}

/// The owner's established session: a Google door login with the
/// seeded active identity. Returns the session cookie pair.
async fn owner_session(h: &Harness) -> String {
    *h.mock.subject.lock().unwrap() = GOOGLE_SUB.to_string();
    *h.mock.email.lock().unwrap() = None;
    let resp = drive_door(h, "google").await;
    assert_eq!(resp.status(), 302, "owner door login succeeds");
    session_cookie(&resp).expect("door login establishes a session")
}

async fn list_claims(h: &Harness, cookie: &str) -> (StatusCode, serde_json::Value) {
    let resp = h
        .client
        .get(format!("{}/account/claims", h.issuer))
        .header(header::COOKIE, cookie)
        .send()
        .await
        .expect("list claims");
    let status = resp.status();
    let body = resp.json().await.unwrap_or(serde_json::Value::Null);
    (status, body)
}

async fn act_claim(
    h: &Harness,
    cookie: Option<&str>,
    provider: &str,
    subject: &str,
    action: &str,
) -> (StatusCode, serde_json::Value) {
    let mut req = h.client.post(format!(
        "{}/account/claims/{provider}/{subject}/{action}",
        h.issuer
    ));
    if let Some(cookie) = cookie {
        req = req.header(header::COOKIE, cookie);
    }
    let resp = req.send().await.expect("claim act");
    let status = resp.status();
    let body = resp.json().await.unwrap_or(serde_json::Value::Null);
    (status, body)
}

async fn exchange_and_verify(h: &Harness, loc: &str) -> serde_json::Value {
    let code = loc
        .split("code=")
        .nth(1)
        .and_then(|s| s.split('&').next())
        .expect("code in redirect")
        .to_string();
    let (verifier, _) = pkce();
    let resp = h
        .client
        .post(format!("{}/token", h.issuer))
        .form(&[
            ("grant_type", "authorization_code"),
            ("code", code.as_str()),
            ("redirect_uri", RP_REDIRECT),
            ("client_id", CLIENT_ID),
            ("code_verifier", verifier.as_str()),
        ])
        .send()
        .await
        .expect("token exchange");
    assert_eq!(resp.status(), 200, "token exchange succeeds");
    let doc: serde_json::Value = resp.json().await.expect("token json");
    let id_token = doc["id_token"].as_str().expect("id token");
    let parts: Vec<&str> = id_token.split('.').collect();
    assert_eq!(parts.len(), 3);
    let sig_bytes = B64URL.decode(parts[2]).unwrap();
    let signature = Signature::try_from(sig_bytes.as_slice()).unwrap();
    VerifyingKey::<Sha256>::new(h.provider_pubkey.clone())
        .verify(
            format!("{}.{}", parts[0], parts[1]).as_bytes(),
            &signature,
        )
        .expect("id token signature verifies");
    serde_json::from_slice(&B64URL.decode(parts[1]).unwrap()).unwrap()
}

fn audit_has(h: &Harness, endpoint: &str, outcome: &str, reason: &str, identity: &str) -> bool {
    h.audit.entries().unwrap().iter().any(|e| {
        e.endpoint == endpoint
            && e.outcome == outcome
            && e.reason == reason
            && e.identity == identity
    })
}

fn event_has(h: &Harness, event: &str, provider: &str, subject: &str, actor: &str) -> bool {
    h.identities.events().unwrap().iter().any(|e| {
        e.event == event && e.provider == provider && e.subject == subject && e.actor == actor
    })
}

// ---------------- tests ----------------

#[tokio::test]
async fn account_surface_requires_an_established_session() {
    let h = harness().await;
    // No cookie at all.
    let (status, _) = list_claims(&h, "").await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    let (status, _) = act_claim(&h, None, "google", "whoever", "approve").await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    // A bogus token is not a session either.
    let (status, _) = list_claims(&h, "idp_account_session=not-a-real-token").await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    let resp = h
        .client
        .get(format!("{}/account/add/github/start", h.issuer))
        .send()
        .await
        .expect("add start without session");
    assert_eq!(resp.status(), StatusCode::UNAUTHORIZED);
    assert!(audit_has(&h, "account", "denied", "no_session", ""));
}

#[tokio::test]
async fn example_flow_email_match_claim_approved_then_signs_in_fully() {
    let h = harness().await;
    let cookie = owner_session(&h).await;

    // Cold Microsoft sign-in: verified email matches the account,
    // so the identity registers pending and gets no code.
    *h.mock.subject.lock().unwrap() = MS_SUB.to_string();
    *h.mock.email.lock().unwrap() = Some("owner@example.test".to_string());
    *h.mock.email_verified.lock().unwrap() = true;
    let resp = drive_door(&h, "microsoft").await;
    assert_eq!(resp.status(), StatusCode::FORBIDDEN);
    assert!(location(&resp).is_empty(), "no code for a pending claim");
    assert_eq!(
        h.identities.status("microsoft", MS_SUB).unwrap().as_deref(),
        Some("pending")
    );
    assert!(event_has(&h, "register", "microsoft", MS_SUB, "email-match"));

    // The session holder sees exactly this claim.
    let (status, body) = list_claims(&h, &cookie).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["account_id"], "drew");
    let claims = body["claims"].as_array().expect("claims array");
    assert_eq!(claims.len(), 1);
    assert_eq!(claims[0]["provider"], "microsoft");
    assert_eq!(claims[0]["subject"], MS_SUB);
    assert_eq!(claims[0]["claimed_via"], "email-match");

    // Approve: identity becomes active; the act is in the history
    // (actor established-session) and in the audit record.
    let (status, body) = act_claim(&h, Some(&cookie), "microsoft", MS_SUB, "approve").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["status"], "approved");
    assert_eq!(
        h.identities.status("microsoft", MS_SUB).unwrap().as_deref(),
        Some("active")
    );
    assert!(event_has(
        &h,
        "approve",
        "microsoft",
        MS_SUB,
        "established-session"
    ));
    assert!(audit_has(
        &h,
        "account/claims",
        "allowed",
        "approve",
        &format!("microsoft:{MS_SUB}")
    ));

    // Microsoft now signs in fully, for the same account.
    let resp = drive_door(&h, "microsoft").await;
    assert_eq!(resp.status(), 302, "approved identity signs in");
    let claims = exchange_and_verify(&h, &location(&resp)).await;
    assert_eq!(claims["sub"], "drew");
}

#[tokio::test]
async fn rejected_claim_stays_denied() {
    let h = harness().await;
    let cookie = owner_session(&h).await;

    *h.mock.subject.lock().unwrap() = "claim-sub-1".to_string();
    *h.mock.email.lock().unwrap() = Some("owner@example.test".to_string());
    *h.mock.email_verified.lock().unwrap() = true;
    let resp = drive_door(&h, "google").await;
    assert_eq!(resp.status(), StatusCode::FORBIDDEN);
    assert_eq!(
        h.identities
            .status("google", "claim-sub-1")
            .unwrap()
            .as_deref(),
        Some("pending")
    );

    let (status, body) = act_claim(&h, Some(&cookie), "google", "claim-sub-1", "reject").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["status"], "rejected");
    assert_eq!(
        h.identities
            .status("google", "claim-sub-1")
            .unwrap()
            .as_deref(),
        Some("unlinked"),
        "rejection lands as unlinked"
    );
    assert!(event_has(
        &h,
        "reject",
        "google",
        "claim-sub-1",
        "established-session"
    ));
    assert!(audit_has(
        &h,
        "account/claims",
        "allowed",
        "reject",
        "google:claim-sub-1"
    ));

    // The rejected identity still gets nothing: no re-registration
    // (its row is no longer unseen) and no code.
    let resp = drive_door(&h, "google").await;
    assert_eq!(resp.status(), StatusCode::FORBIDDEN);
    assert!(location(&resp).is_empty());
    assert_eq!(
        h.identities
            .status("google", "claim-sub-1")
            .unwrap()
            .as_deref(),
        Some("unlinked")
    );
}

#[tokio::test]
async fn session_add_registers_pending_then_approval_activates() {
    let h = harness().await;
    let cookie = owner_session(&h).await;

    // From inside the session, add GitHub with a new GitHub id.
    *h.mock.github_id.lock().unwrap() = ADDED_GITHUB_ID;
    *h.mock.email.lock().unwrap() = None;
    let resp = drive_add(&h, &cookie, "github").await;
    assert_eq!(resp.status(), StatusCode::OK);
    let body: serde_json::Value = resp.json().await.expect("add outcome json");
    assert_eq!(body["status"], "pending_registered");
    assert_eq!(
        h.identities
            .status("github", &ADDED_GITHUB_ID.to_string())
            .unwrap()
            .as_deref(),
        Some("pending")
    );
    assert!(event_has(
        &h,
        "register",
        "github",
        &ADDED_GITHUB_ID.to_string(),
        "session-add"
    ));

    // It is on the owner's claim list, and approval activates it.
    let (status, body) = list_claims(&h, &cookie).await;
    assert_eq!(status, StatusCode::OK);
    let claims = body["claims"].as_array().expect("claims array");
    assert_eq!(claims.len(), 1);
    assert_eq!(claims[0]["claimed_via"], "session-add");
    let (status, _) = act_claim(
        &h,
        Some(&cookie),
        "github",
        &ADDED_GITHUB_ID.to_string(),
        "approve",
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    // The added identity now signs in fully for the same account.
    let resp = drive_door(&h, "github").await;
    assert_eq!(resp.status(), 302);
    let claims = exchange_and_verify(&h, &location(&resp)).await;
    assert_eq!(claims["sub"], "drew");
}

#[tokio::test]
async fn another_accounts_session_cannot_see_or_act_on_claims() {
    let h = harness().await;
    let owner_cookie = owner_session(&h).await;

    // A claim against the owner's account.
    *h.mock.subject.lock().unwrap() = "claim-sub-2".to_string();
    *h.mock.email.lock().unwrap() = Some("owner@example.test".to_string());
    *h.mock.email_verified.lock().unwrap() = true;
    let resp = drive_door(&h, "google").await;
    assert_eq!(resp.status(), StatusCode::FORBIDDEN);

    // A stranger enrolls into their own account (allowlisted,
    // undeclared, no email) and gets their own session.
    *h.mock.subject.lock().unwrap() = "stranger-sub".to_string();
    *h.mock.email.lock().unwrap() = None;
    let resp = drive_door(&h, "google").await;
    assert_eq!(resp.status(), 302, "stranger enrolls and signs in");
    let stranger_cookie = session_cookie(&resp).expect("enrolled login establishes a session");

    // The stranger's claim list is empty — the owner's claim is
    // not theirs to see.
    let (status, body) = list_claims(&h, &stranger_cookie).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["claims"].as_array().expect("claims").len(), 0);

    // Nor theirs to approve: answered exactly like a claim that
    // does not exist, and the claim is untouched.
    let (status, _) = act_claim(
        &h,
        Some(&stranger_cookie),
        "google",
        "claim-sub-2",
        "approve",
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(
        h.identities
            .status("google", "claim-sub-2")
            .unwrap()
            .as_deref(),
        Some("pending")
    );

    // The owner can still approve it afterwards.
    let (status, _) = act_claim(&h, Some(&owner_cookie), "google", "claim-sub-2", "approve").await;
    assert_eq!(status, StatusCode::OK);
}

#[tokio::test]
async fn account_surface_rate_limit_bites() {
    let h = harness().await;
    let cookie = owner_session(&h).await;
    for i in 0..30 {
        let (status, _) = list_claims(&h, &cookie).await;
        assert_eq!(status, StatusCode::OK, "call {i} within the limit");
    }
    let (status, body) = list_claims(&h, &cookie).await;
    assert_eq!(status, StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(body["error"], "rate_limited");
}

#[tokio::test]
async fn claim_registration_rate_limit_bites_per_account() {
    let h = harness().await;
    *h.mock.email.lock().unwrap() = Some("owner@example.test".to_string());
    *h.mock.email_verified.lock().unwrap() = true;
    // Five distinct subjects register pending against the account
    // (the per-account cap); each is denied access as pending.
    for n in 1..=5 {
        *h.mock.subject.lock().unwrap() = format!("claim-sub-{n}");
        let resp = drive_door(&h, "google").await;
        assert_eq!(resp.status(), StatusCode::FORBIDDEN, "claim {n} registers pending");
    }
    let pending = h
        .identities
        .list()
        .unwrap()
        .iter()
        .filter(|r| r.status == "pending")
        .count();
    assert_eq!(pending, 5);
    // The sixth distinct subject is rate-limited: no registration.
    *h.mock.subject.lock().unwrap() = "claim-sub-6".to_string();
    let resp = drive_door(&h, "google").await;
    assert_eq!(resp.status(), StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(
        h.identities
            .status("google", "claim-sub-6")
            .unwrap()
            .as_deref(),
        None,
        "rate-limited registration leaves no row"
    );
    assert!(audit_has(
        &h,
        "door/google",
        "denied",
        "claim_rate_limited",
        "google:claim-sub-6"
    ));
}
