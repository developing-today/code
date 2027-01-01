//! Account session + pending-claim approval tests (#16655,
//! remainder of #13972): the minimal account session established
//! by completing a door login with an active identity, the
//! pending-claim list / approve / reject surface it unlocks, and
//! the rate limits guarding both.
//!
//! Proven here: a local-door login and a federated-door login
//! each establish a session; from a session a pending claim can
//! be listed, approved (the claimed identity then signs in fully
//! at its own door) and rejected (the door stays shut), with both
//! outcomes in the identity history (actor `established-session`)
//! and the audit record; without a session the surface denies and
//! audits; one account's claims are invisible to another
//! account's session; and the rate limits trip on both the
//! account surface and session establishment.

use axum::{
    Json, Router,
    extract::{Form, Query, State},
    http::{StatusCode, header},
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
const PENDING_SUB: &str = "pending-google-sub";
const REJECT_SUB: &str = "reject-google-sub";
const LINK_SUB: &str = "link-google-sub";
const MISMATCH_SUB: &str = "mismatch-google-sub";
const OWNER_CREDENTIAL: &str = "test-owner-credential";
const ROLES: [&str; 4] = ["owner", "orchestrator", "agent", "read-only"];

// ---------------- mock Google-shaped OIDC upstream ----------------

struct MockState {
    key: RsaPrivateKey,
    issuer: String,
    client_id: String,
    subject: Mutex<String>,
    last_nonce: Mutex<Option<String>>,
    last_challenge: Mutex<Option<String>>,
}

fn mock_app(state: Arc<MockState>) -> Router {
    Router::new()
        .route("/oidc/authorize", get(mock_oidc_authorize))
        .route("/oidc/token", post(mock_oidc_token))
        .route("/oidc/jwks", get(mock_oidc_jwks))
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
    let mut claims = serde_json::json!({
        "iss": m.issuer,
        "sub": *m.subject.lock().unwrap(),
        "aud": m.client_id,
        "iat": now,
        "exp": now + 600,
    });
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
            "x5t#S256": "mock-kid",
            "n": b64url(&pubkey.n().to_bytes_be()),
            "e": b64url(&pubkey.e().to_bytes_be()),
        }]
    }))
    .into_response()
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

async fn harness() -> Harness {
    let mut rng = OsRng;
    let mock_key = RsaPrivateKey::new(&mut rng, 2048).expect("mock key");
    let mock_listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind mock");
    let mock_base = format!("http://{}", mock_listener.local_addr().unwrap());
    let mock = Arc::new(MockState {
        key: mock_key,
        issuer: mock_base.clone(),
        client_id: "mock-google-client".to_string(),
        subject: Mutex::new(GOOGLE_SUB.to_string()),
        last_nonce: Mutex::new(None),
        last_challenge: Mutex::new(None),
    });
    let mock_router = mock_app(mock.clone());
    tokio::spawn(async move {
        axum::serve(mock_listener, mock_router).await.unwrap();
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
            ],
            local_credential_hash: credential_hash,
        },
        allowlist: vec![
            "devtoday-local:drew".to_string(),
            format!("google:{GOOGLE_SUB}"),
            format!("google:{PENDING_SUB}"),
            format!("google:{REJECT_SUB}"),
            format!("google:{LINK_SUB}"),
            format!("google:{MISMATCH_SUB}"),
        ],
        clients: vec![Client {
            binding_ids: Default::default(),
            client_id: CLIENT_ID.to_string(),
            name: "Test RP".to_string(),
            redirect_uris: vec![RP_REDIRECT.to_string()],
        }],
        doors: vec![UpstreamDoor {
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
        }],
        audit_db_path: None,
        identity_db_path: None,
    };
    let audit = Arc::new(AuditLog::open(None).expect("audit"));
    let identities = Arc::new(IdentityStore::open(None).expect("identity store"));
    let doors = vec![DoorRuntime {
        config: registry.doors[0].clone(),
        client_secret: Some("mock-secret".to_string()),
    }];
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
        saml_key_paths: vec![],
        saml_cert_paths: vec![],
        saml_active_kid: None,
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

fn url_encode(s: &str) -> String {
    idp_provider::registry::url_encode(s)
}

fn authorize_query() -> String {
    let (_, challenge) = pkce();
    format!(
        "response_type=code&client_id={CLIENT_ID}&redirect_uri={}&scope=openid&state=rpstate&nonce=rpnonce&code_challenge={challenge}&code_challenge_method=S256",
        url_encode(RP_REDIRECT)
    )
}

fn location(resp: &reqwest::Response) -> String {
    resp.headers()
        .get(header::LOCATION)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_string()
}

/// The session cookie pair (`__Host-idp_account_session=<token>`) from a
/// login response's Set-Cookie header, if a session was established.
fn session_cookie(resp: &reqwest::Response) -> Option<String> {
    let raw = resp.headers().get(header::SET_COOKIE)?.to_str().ok()?;
    let pair = raw.split(';').next()?.trim();
    pair.starts_with("__Host-idp_account_session=")
        .then(|| pair.to_string())
}

fn set_mock_subject(h: &Harness, subject: &str) {
    *h.mock.subject.lock().unwrap() = subject.to_string();
}

/// Complete a local-door login; returns the raw response (302 to
/// the RP on success).
async fn local_login(h: &Harness) -> reqwest::Response {
    let (_, challenge) = pkce();
    h.client
        .post(format!("{}/authorize", h.issuer))
        .form(&[
            ("response_type", "code"),
            ("client_id", CLIENT_ID),
            ("redirect_uri", RP_REDIRECT),
            ("scope", "openid"),
            ("state", "rpstate"),
            ("nonce", "rpnonce"),
            ("code_challenge", challenge.as_str()),
            ("code_challenge_method", "S256"),
            ("login_id", "drew"),
            ("credential", OWNER_CREDENTIAL),
        ])
        .send()
        .await
        .expect("local login")
}

/// Establish a session via the local door and return its cookie.
async fn local_session(h: &Harness) -> String {
    let resp = local_login(h).await;
    assert_eq!(resp.status(), 302, "local login should succeed");
    session_cookie(&resp).expect("local login establishes a session")
}

/// Drive one Google door login end to end; returns the provider's
/// callback response (302 to the RP with a code on success, 403 on
/// a denial).
async fn drive_door(h: &Harness) -> reqwest::Response {
    let q = authorize_query();
    let start = format!("{}/door/google/start?{q}", h.issuer);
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

/// Exchange an authorization code from a redirect Location at the
/// token endpoint and verify the ID token's signature and subject.
async fn exchange_and_verify(h: &Harness, redirect: &str) -> serde_json::Value {
    let code = redirect
        .split("code=")
        .nth(1)
        .and_then(|s| s.split('&').next())
        .expect("redirect carries a code")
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
    assert_eq!(resp.status(), 200, "token exchange should succeed");
    let doc: serde_json::Value = resp.json().await.expect("token json");
    let id_token = doc["id_token"].as_str().expect("id token present");
    let parts: Vec<&str> = id_token.split('.').collect();
    let signing_input = format!("{}.{}", parts[0], parts[1]);
    let sig_bytes = B64URL.decode(parts[2]).expect("signature b64url");
    let signature = Signature::try_from(sig_bytes.as_slice()).expect("signature bytes");
    let verifying = VerifyingKey::<Sha256>::new(h.provider_pubkey.clone());
    verifying
        .verify(signing_input.as_bytes(), &signature)
        .expect("id token signature verifies");
    let payload = B64URL.decode(parts[1]).expect("payload b64url");
    serde_json::from_slice(&payload).expect("claims json")
}

async fn get_pending(h: &Harness, cookie: Option<&str>) -> (StatusCode, serde_json::Value) {
    let mut req = h.client.get(format!("{}/account/pending", h.issuer));
    if let Some(cookie) = cookie {
        req = req.header(header::COOKIE, cookie);
    }
    let resp = req.send().await.expect("pending list");
    let status = resp.status();
    let body: serde_json::Value = resp.json().await.unwrap_or(serde_json::Value::Null);
    (status, body)
}

async fn post_decide(
    h: &Harness,
    cookie: Option<&str>,
    action: &str,
    provider: &str,
    subject: &str,
) -> (StatusCode, serde_json::Value) {
    let mut req = h
        .client
        .post(format!("{}/account/pending/{action}", h.issuer))
        .form(&[("provider", provider), ("subject", subject)]);
    if let Some(cookie) = cookie {
        req = req.header(header::COOKIE, cookie);
    }
    let resp = req.send().await.expect("decide");
    let status = resp.status();
    let body: serde_json::Value = resp.json().await.unwrap_or(serde_json::Value::Null);
    (status, body)
}

fn audit_has(h: &Harness, endpoint: &str, outcome: &str, reason: &str, identity: &str) -> bool {
    h.audit.entries().unwrap().iter().any(|e| {
        e.endpoint == endpoint
            && e.outcome == outcome
            && e.reason == reason
            && e.identity == identity
    })
}

fn register_claim(h: &Harness, provider: &str, subject: &str, account: &str) {
    assert!(
        h.identities
            .register_pending(provider, subject, account, "email-match")
            .unwrap(),
        "claim registers"
    );
}

// ---------------- tests ----------------

#[tokio::test]
async fn account_door_link_start_requires_an_established_session() {
    let h = harness().await;
    let response = h
        .client
        .post(format!("{}/account/doors/google/start", h.issuer))
        .send()
        .await
        .expect("unauthenticated account door link start");
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    assert!(audit_has(&h, "account", "denied", "no_session", ""));
}

#[tokio::test]
async fn account_door_link_flow_binds_new_identity_to_authenticated_account() {
    let h = harness().await;
    let cookie = local_session(&h).await;
    set_mock_subject(&h, LINK_SUB);

    let start = h
        .client
        .post(format!("{}/account/doors/google/start", h.issuer))
        .header(header::COOKIE, &cookie)
        .send()
        .await
        .expect("account door link start");
    assert_eq!(start.status(), StatusCode::FOUND);

    let upstream = h
        .client
        .get(location(&start))
        .send()
        .await
        .expect("upstream authorize");
    assert_eq!(upstream.status(), StatusCode::FOUND);

    let callback = h
        .client
        .get(location(&upstream))
        .header(header::COOKIE, &cookie)
        .send()
        .await
        .expect("door callback");
    assert!(callback.status().is_redirection());
    let callback_location = location(&callback);
    assert!(callback_location.contains("/account"));
    assert!(
        !callback_location.contains("code="),
        "link flow cannot issue an RP code"
    );
    assert_eq!(
        h.identities
            .account_id_for("google", LINK_SUB)
            .unwrap()
            .as_deref(),
        Some("drew"),
        "the verified door identity links to the account that initiated the flow"
    );
    assert_eq!(
        h.identities.status("google", LINK_SUB).unwrap().as_deref(),
        Some("active")
    );
    assert!(audit_has(
        &h,
        "account/link",
        "allowed",
        "link",
        &format!("google:{LINK_SUB}")
    ));
}

#[tokio::test]
async fn account_session_unlinks_only_its_own_door_and_keeps_one_active() {
    let h = harness().await;
    let anonymous = h
        .client
        .post(format!("{}/account/doors/google/unlink", h.issuer))
        .form(&[("subject", LINK_SUB)])
        .send()
        .await
        .expect("anonymous unlink request");
    assert_eq!(anonymous.status(), StatusCode::UNAUTHORIZED);
    let cookie = local_session(&h).await;
    h.identities
        .link("google", LINK_SUB, "drew", "test")
        .expect("seed linked Google identity");

    // Oracle: the harness seeds a local identity and GOOGLE_SUB. The
    // additional LINK_SUB makes three active identities, so removing
    // just that link does not exercise the last-door guard.
    for subject in [LINK_SUB, GOOGLE_SUB] {
        let response = h
            .client
            .post(format!("{}/account/doors/google/unlink", h.issuer))
            .header(header::COOKIE, &cookie)
            .form(&[("subject", subject)])
            .send()
            .await
            .expect("unlink linked Google identity");
        assert_eq!(response.status(), StatusCode::OK);
        let body: serde_json::Value = response.json().await.expect("unlink response");
        assert_eq!(body["status"], "unlinked");
        assert_eq!(
            h.identities.status("google", subject).unwrap().as_deref(),
            Some("unlinked")
        );
        assert!(audit_has(
            &h,
            "account/unlink",
            "allowed",
            "identity_unlinked",
            &format!("google:{subject}")
        ));
    }

    let active = h.identities.active_for_account("drew").unwrap();
    assert_eq!(active.len(), 1);
    assert_eq!(active[0].provider, "devtoday-local");
    assert_eq!(active[0].subject, "drew");
    let last = h
        .client
        .post(format!("{}/account/doors/devtoday-local/unlink", h.issuer))
        .header(header::COOKIE, &cookie)
        .form(&[("subject", "drew")])
        .send()
        .await
        .expect("attempt to unlink final sign-in door");
    assert_eq!(last.status(), StatusCode::CONFLICT);
    assert!(audit_has(
        &h,
        "account/unlink",
        "denied",
        "last_active_identity",
        "devtoday-local:drew"
    ));
    assert_eq!(
        h.identities
            .status("devtoday-local", "drew")
            .unwrap()
            .as_deref(),
        Some("active")
    );
}

#[tokio::test]
async fn account_session_cannot_unlink_another_accounts_door() {
    let h = harness().await;
    let cookie = local_session(&h).await;
    h.identities
        .link("google", "other-account-sub", "other-account", "test")
        .expect("seed another account identity");

    let response = h
        .client
        .post(format!("{}/account/doors/google/unlink", h.issuer))
        .header(header::COOKIE, &cookie)
        .form(&[("subject", "other-account-sub")])
        .send()
        .await
        .expect("attempt to unlink another account's door");
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
    assert_eq!(
        h.identities
            .status("google", "other-account-sub")
            .unwrap()
            .as_deref(),
        Some("active")
    );
}

#[tokio::test]
async fn account_door_link_callback_rejects_a_different_account_session() {
    let h = harness().await;
    let drew_cookie = local_session(&h).await;

    // Another account's door login enrolls MISMATCH_SUB into a
    // fresh read-only account and yields that account's session.
    set_mock_subject(&h, MISMATCH_SUB);
    let other_login = drive_door(&h).await;
    assert_eq!(other_login.status(), StatusCode::FOUND);
    let other_cookie = session_cookie(&other_login).expect("other account session");

    set_mock_subject(&h, MISMATCH_SUB);
    let start = h
        .client
        .post(format!("{}/account/doors/google/start", h.issuer))
        .header(header::COOKIE, &drew_cookie)
        .send()
        .await
        .expect("account door link start");
    assert_eq!(start.status(), StatusCode::FOUND);
    let upstream = h
        .client
        .get(location(&start))
        .send()
        .await
        .expect("upstream authorize");
    let callback = h
        .client
        .get(location(&upstream))
        .header(header::COOKIE, &other_cookie)
        .send()
        .await
        .expect("mismatched door callback");
    assert_eq!(callback.status(), StatusCode::FORBIDDEN);
    assert!(audit_has(
        &h,
        "account/link",
        "denied",
        "session_mismatch",
        &format!("google:{MISMATCH_SUB}")
    ));
    assert_ne!(
        h.identities
            .account_id_for("google", MISMATCH_SUB)
            .unwrap()
            .as_deref(),
        Some("drew"),
        "a different account session cannot bind the identity to Drew"
    );
}

#[tokio::test]
async fn local_login_establishes_session_that_lists_pending_claims() {
    let h = harness().await;
    register_claim(&h, "microsoft", "ms-sub", "drew");

    let cookie = local_session(&h).await;
    let (status, body) = get_pending(&h, Some(&cookie)).await;
    assert_eq!(status, 200);
    assert_eq!(body["account_id"], "drew");
    let pending = body["pending"].as_array().expect("pending list");
    assert_eq!(pending.len(), 1);
    assert_eq!(pending[0]["provider"], "microsoft");
    assert_eq!(pending[0]["subject"], "ms-sub");
    assert_eq!(pending[0]["claimed_via"], "email-match");
    assert!(audit_has(
        &h,
        "account",
        "allowed",
        "pending_listed",
        "devtoday-local:drew"
    ));
}

#[tokio::test]
async fn google_session_approves_claim_and_claimed_identity_then_signs_in_fully() {
    let h = harness().await;
    register_claim(&h, "google", PENDING_SUB, "drew");

    // Before approval the claimed identity is acknowledged at its
    // door but gets no code and no tokens.
    set_mock_subject(&h, PENDING_SUB);
    let resp = drive_door(&h).await;
    assert_eq!(resp.status(), 403, "pending identity denied at the door");
    assert!(audit_has(
        &h,
        "door/google",
        "denied",
        "identity_pending",
        &format!("google:{PENDING_SUB}")
    ));

    // The established Google session approves the claim.
    set_mock_subject(&h, GOOGLE_SUB);
    let resp = drive_door(&h).await;
    assert_eq!(resp.status(), 302, "established identity signs in");
    let cookie = session_cookie(&resp).expect("door login establishes a session");
    let (status, body) = post_decide(&h, Some(&cookie), "approve", "google", PENDING_SUB).await;
    assert_eq!(status, 200, "approve succeeds: {body}");
    assert_eq!(body["status"], "active");
    assert_eq!(
        h.identities
            .status("google", PENDING_SUB)
            .unwrap()
            .as_deref(),
        Some("active")
    );
    assert!(
        h.identities
            .events()
            .unwrap()
            .iter()
            .any(|e| e.event == "approve"
                && e.provider == "google"
                && e.subject == PENDING_SUB
                && e.actor == "established-session")
    );
    assert!(audit_has(
        &h,
        "account/approve",
        "allowed",
        "claim_approved",
        &format!("google:{PENDING_SUB}")
    ));

    // After approval the claimed identity signs in fully at its door.
    set_mock_subject(&h, PENDING_SUB);
    let resp = drive_door(&h).await;
    assert_eq!(resp.status(), 302, "approved identity signs in");
    let claims = exchange_and_verify(&h, &location(&resp)).await;
    assert_eq!(claims["sub"], "drew", "same account as the approver");
    assert_eq!(
        claims["preferred_username"],
        format!("google:{PENDING_SUB}")
    );
}

#[tokio::test]
async fn reject_from_session_retires_claim_and_door_stays_shut() {
    let h = harness().await;
    register_claim(&h, "google", REJECT_SUB, "drew");

    let cookie = local_session(&h).await;
    let (status, body) = post_decide(&h, Some(&cookie), "reject", "google", REJECT_SUB).await;
    assert_eq!(status, 200, "reject succeeds: {body}");
    assert_eq!(body["status"], "unlinked");
    assert_eq!(
        h.identities
            .status("google", REJECT_SUB)
            .unwrap()
            .as_deref(),
        Some("unlinked")
    );
    assert!(
        h.identities
            .events()
            .unwrap()
            .iter()
            .any(|e| e.event == "reject"
                && e.provider == "google"
                && e.subject == REJECT_SUB
                && e.actor == "established-session")
    );
    assert!(audit_has(
        &h,
        "account/reject",
        "allowed",
        "claim_rejected",
        &format!("google:{REJECT_SUB}")
    ));

    // The rejected identity stays shut out at its door.
    set_mock_subject(&h, REJECT_SUB);
    let resp = drive_door(&h).await;
    assert_eq!(resp.status(), 403, "rejected identity denied at the door");
    assert!(audit_has(
        &h,
        "door/google",
        "denied",
        "identity_unlinked",
        &format!("google:{REJECT_SUB}")
    ));
}

#[tokio::test]
async fn account_surface_without_session_is_denied_and_audited() {
    let h = harness().await;
    register_claim(&h, "google", PENDING_SUB, "drew");

    let (status, _) = get_pending(&h, None).await;
    assert_eq!(status, 401, "list without a session denied");
    let (status, _) = post_decide(&h, None, "approve", "google", PENDING_SUB).await;
    assert_eq!(status, 401, "approve without a session denied");
    let (status, _) = get_pending(&h, Some("__Host-idp_account_session=bogus-token")).await;
    assert_eq!(status, 401, "unknown session token denied");

    let denials = h
        .audit
        .entries()
        .unwrap()
        .iter()
        .filter(|e| e.endpoint == "account" && e.outcome == "denied" && e.reason == "no_session")
        .count();
    assert_eq!(denials, 3, "every no-session attempt audited");
    assert_eq!(
        h.identities
            .status("google", PENDING_SUB)
            .unwrap()
            .as_deref(),
        Some("pending"),
        "claim untouched by unauthenticated attempts"
    );
}

#[tokio::test]
async fn cross_account_claim_is_invisible_and_not_actionable() {
    let h = harness().await;
    register_claim(&h, "google", PENDING_SUB, "someone-else");

    let cookie = local_session(&h).await;
    let (status, body) = get_pending(&h, Some(&cookie)).await;
    assert_eq!(status, 200);
    assert_eq!(
        body["pending"].as_array().map(|a| a.len()),
        Some(0),
        "another account's claim is not listed"
    );
    let (status, _) = post_decide(&h, Some(&cookie), "approve", "google", PENDING_SUB).await;
    assert_eq!(status, 404, "another account's claim reads as not found");
    assert_eq!(
        h.identities
            .status("google", PENDING_SUB)
            .unwrap()
            .as_deref(),
        Some("pending"),
        "claim untouched by a foreign session"
    );
}

#[tokio::test]
async fn account_surface_rate_limit_trips() {
    let h = harness().await;
    let cookie = local_session(&h).await;

    // Approving a nonexistent claim is a 404 — until the per-account
    // budget (30/min) is spent, when the surface answers 429.
    let mut statuses = Vec::new();
    for _ in 0..31 {
        let (status, _) = post_decide(&h, Some(&cookie), "approve", "google", "no-such-sub").await;
        statuses.push(status);
    }
    assert!(
        statuses[..30].iter().all(|s| *s == StatusCode::NOT_FOUND),
        "first 30 attempts reach the claim check: {statuses:?}"
    );
    assert_eq!(statuses[30], StatusCode::TOO_MANY_REQUESTS);
    assert!(audit_has(
        &h,
        "account",
        "denied",
        "rate_limited",
        "devtoday-local:drew"
    ));
}

#[tokio::test]
async fn session_lists_own_doors_including_retained_unlinked_history() {
    let h = harness().await;
    let cookie = local_session(&h).await;

    // The seeded config account holds the local and google doors as
    // active links; unlink google so one door is retained as history.
    assert!(
        h.identities
            .unlink("google", GOOGLE_SUB, "operator-cli")
            .unwrap()
    );
    // A pending claim for the same account appears in the link read
    // too, distinct from its current doors.
    register_claim(&h, "google", PENDING_SUB, "drew");
    // A separately enrolled account must not leak its identity rows.
    h.identities
        .enroll("github", "other-account-sub", "test")
        .unwrap();

    let mut req = h.client.get(format!("{}/account/links", h.issuer));
    req = req.header(header::COOKIE, &cookie);
    let resp = req.send().await.expect("links list");
    assert_eq!(resp.status(), 200, "links list succeeds");
    assert_eq!(resp.headers()[header::CACHE_CONTROL], "no-store");
    let body: serde_json::Value = resp.json().await.expect("links json");
    assert_eq!(body["account_id"], "drew");

    let links = body["links"].as_array().expect("links array");
    assert!(
        links.iter().all(|l| l["subject"] != "other-account-sub"),
        "identity rows belonging to another account are not disclosed"
    );
    // Local door is active and still a live sign-in path.
    assert!(links.iter().any(|l| l["provider"] == "devtoday-local"
        && l["status"] == "active"
        && l["unlinked_at"].is_null()));
    // The unlinked Google door is retained with its unlink time —
    // history continuity the acceptance requires, not a vanished row.
    assert!(links.iter().any(|l| l["provider"] == "google"
        && l["subject"] == GOOGLE_SUB
        && l["status"] == "unlinked"
        && !l["unlinked_at"].is_null()));
    // A pending claim is present but distinguishable from a door.
    assert!(
        links
            .iter()
            .any(|l| l["subject"] == PENDING_SUB && l["status"] == "pending")
    );

    assert!(audit_has(
        &h,
        "account",
        "allowed",
        "links_listed",
        "devtoday-local:drew"
    ));
}

#[tokio::test]
async fn session_links_listing_without_session_is_denied() {
    let h = harness().await;
    let resp = h
        .client
        .get(format!("{}/account/links", h.issuer))
        .send()
        .await
        .expect("links list without session");
    assert_eq!(resp.status(), 401, "no session is denied");
    assert!(audit_has(&h, "account", "denied", "no_session", ""));
}

#[tokio::test]
async fn account_page_exposes_session_scoped_link_history_client() {
    let h = harness().await;

    let anonymous = h
        .client
        .get(format!("{}/account", h.issuer))
        .send()
        .await
        .expect("anonymous account page");
    assert_eq!(anonymous.status(), StatusCode::UNAUTHORIZED);
    assert!(audit_has(&h, "account", "denied", "no_session", ""));

    let cookie = local_session(&h).await;
    let page = h
        .client
        .get(format!("{}/account", h.issuer))
        .header(header::COOKIE, &cookie)
        .send()
        .await
        .expect("account page");
    assert_eq!(page.status(), StatusCode::OK);
    assert_eq!(
        page.headers()[header::CONTENT_TYPE],
        "text/html; charset=utf-8"
    );
    assert_eq!(page.headers()[header::CACHE_CONTROL], "no-store");
    let html = page.text().await.expect("account page html");

    // The UI delegates its rows to the existing, account-scoped API;
    // textContent is the rendering oracle for untrusted provider and
    // subject names (it cannot interpret a subject as markup).
    assert!(html.contains("fetch('/account/links'"));
    assert!(html.contains("cache: 'no-store'"));
    assert!(html.contains("cell.textContent = value == null"));
    assert!(html.contains("<form method=\"post\" action=\"/account/doors/google/start\">"));
    assert!(html.contains("<button type=\"submit\">Link Google</button>"));
    assert!(html.contains("/unlink"));
    assert!(html.contains("Unlink this sign-in door?"));
    assert!(!html.contains("innerHTML"));
}

#[tokio::test]
async fn session_establishment_rate_limit_stops_issuing_cookies() {
    let h = harness().await;
    // Ten logins establish sessions; the eleventh still signs in
    // (the RP flow is unaffected) but no new session is issued.
    let mut cookies = 0;
    for i in 0..11 {
        let resp = local_login(&h).await;
        assert_eq!(resp.status(), 302, "login {i} still succeeds");
        if session_cookie(&resp).is_some() {
            cookies += 1;
        }
    }
    assert_eq!(cookies, 10, "establishment capped at 10 per minute");
}
