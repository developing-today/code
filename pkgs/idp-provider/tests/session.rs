//! Account-session + approval-surface tests (#13972 slice 3
//! remainder, #16655): the policy's example flow end to end over
//! real HTTP against mock upstreams.
//!
//! Proven here: a Google-established account (the mock Google
//! identity is one of the account's declared identities, seeded
//! active); a cold Microsoft sign-in whose verified email matches
//! the account registers a pending claim and gets NO access; the
//! session the Google login establishes lists the claim and
//! approves it — after which Microsoft signs in fully for the
//! same account; the rejection path denies the claim's later
//! sign-ins; "add a provider" from inside the session registers a
//! `session-add` claim the same way (GitHub in the example); a
//! session names exactly one account (another account's claims
//! are invisible and undisposable); registration and approval
//! rate limits bite; and every surface denies without a session.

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
const MS_SUB: &str = "drew-ms-oid";
const GITHUB_ID: i64 = 424242;
const OWNER_EMAIL: &str = "owner@example.test";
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
    // The audience is the client_id the provider presented at the
    // exchange, so one mock serves both OIDC doors (each with its
    // own registered client_id), like a real multi-app upstream.
    let aud = f
        .get("client_id")
        .cloned()
        .unwrap_or_else(|| "mock-google-client".to_string());
    let subject = m.subject.lock().unwrap().clone();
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

fn gh_authed(headers: &HeaderMap) -> bool {
    headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        == Some("Bearer mock-gh-token")
}

async fn mock_gh_user(State(m): State<Arc<MockState>>, headers: HeaderMap) -> Response {
    if !gh_authed(&headers) {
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
    if !gh_authed(&headers) {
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
    let oidc_door = |name: &str, client_id: &str, subject_claim: Option<&str>| UpstreamDoor {
        name: name.to_string(),
        kind: "oidc".to_string(),
        display_name: name.to_string(),
        client_id: client_id.to_string(),
        client_secret_env: "UNUSED_IN_TESTS".to_string(),
        authorize_url: format!("{mock_base}/oidc/authorize"),
        token_url: format!("{mock_base}/oidc/token"),
        jwks_uri: Some(format!("{mock_base}/oidc/jwks")),
        userinfo_url: None,
        issuer: Some(mock_base.clone()),
        subject_claim: subject_claim.map(|s| s.to_string()),
        scopes: vec!["openid".to_string()],
    };
    let registry = ProviderConfig {
        saml_sps: vec![],
        account: Account {
            account_id: "drew".to_string(),
            display_name: "Drew".to_string(),
            email: Some(OWNER_EMAIL.to_string()),
            roles: ROLES.iter().map(|s| s.to_string()).collect(),
            // The owner's declared identity set: local + Google +
            // GitHub seed active. Microsoft is deliberately NOT
            // declared — it is the new provider of the example
            // flow, arriving cold.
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
        allowlist: vec![
            "devtoday-local:drew".to_string(),
            format!("google:{GOOGLE_SUB}"),
            format!("github:{GITHUB_ID}"),
            // A second person's Google identity: allowlisted but
            // not declared, so its first login enrolls its own
            // account (used by the cross-account test).
            "google:other-person-sub".to_string(),
        ],
        clients: vec![Client {
            client_id: CLIENT_ID.to_string(),
            name: "Test RP".to_string(),
            redirect_uris: vec![RP_REDIRECT.to_string()],
        }],
        doors: vec![
            oidc_door("google", "mock-google-client", None),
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
            oidc_door("microsoft", "mock-ms-client", Some("oid")),
        ],
        audit_db_path: None,
        identity_db_path: None,
    };
    let audit = Arc::new(AuditLog::open(None).expect("audit"));
    let identities = Arc::new(IdentityStore::open(None).expect("identity store"));
    let doors = registry
        .doors
        .iter()
        .map(|d| DoorRuntime {
            config: d.clone(),
            client_secret: Some("mock-secret".to_string()),
        })
        .collect();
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
        idp_provider::registry::url_encode(RP_REDIRECT)
    )
}

fn location(resp: &reqwest::Response) -> String {
    resp.headers()
        .get(header::LOCATION)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_string()
}

/// The session credential a door-login response carries, if any.
fn session_cookie(resp: &reqwest::Response) -> Option<String> {
    resp.headers()
        .get_all(header::SET_COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .find_map(|v| {
            v.split(';')
                .next()
                .and_then(|pair| pair.strip_prefix("idp_account_session="))
                .map(|s| s.to_string())
        })
}

/// Drive one full RP door login (start -> upstream -> callback).
async fn drive_door(h: &Harness, door: &str) -> reqwest::Response {
    let q = authorize_query();
    let resp = h
        .client
        .get(format!("{}/door/{door}/start?{q}", h.issuer))
        .send()
        .await
        .expect("door start");
    assert_eq!(resp.status(), 302, "door start should redirect upstream");
    follow_upstream(h, resp, door).await
}

/// Follow a provider redirect to the mock upstream and back to
/// the provider callback.
async fn follow_upstream(h: &Harness, resp: reqwest::Response, door: &str) -> reqwest::Response {
    let upstream_url = location(&resp);
    assert!(
        upstream_url.contains("/authorize"),
        "upstream redirect: {upstream_url}"
    );
    let resp = h
        .client
        .get(&upstream_url)
        .send()
        .await
        .expect("upstream authorize");
    assert_eq!(resp.status(), 302, "upstream should redirect back");
    let callback_url = location(&resp);
    assert!(
        callback_url.contains(&format!("/door/{door}/callback")),
        "callback url: {callback_url}"
    );
    h.client
        .get(&callback_url)
        .send()
        .await
        .expect("door callback")
}

async fn exchange_doc(h: &Harness, loc: &str) -> serde_json::Value {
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
    resp.json().await.expect("token json")
}

async fn exchange_and_verify(h: &Harness, loc: &str) -> serde_json::Value {
    let doc = exchange_doc(h, loc).await;
    let id_token = doc["id_token"].as_str().expect("id token");
    let parts: Vec<&str> = id_token.split('.').collect();
    assert_eq!(parts.len(), 3);
    let sig_bytes = B64URL.decode(parts[2]).unwrap();
    let signature = Signature::try_from(sig_bytes.as_slice()).unwrap();
    VerifyingKey::<Sha256>::new(h.provider_pubkey.clone())
        .verify(format!("{}.{}", parts[0], parts[1]).as_bytes(), &signature)
        .expect("id token signature verifies");
    serde_json::from_slice(&B64URL.decode(parts[1]).unwrap()).unwrap()
}

/// Establish the owner's account session via the Google door and
/// return the session credential.
async fn owner_session(h: &Harness) -> String {
    *h.mock.subject.lock().unwrap() = GOOGLE_SUB.to_string();
    let resp = drive_door(h, "google").await;
    assert_eq!(resp.status(), 302, "google login succeeds");
    let claims = exchange_and_verify(h, &location(&resp)).await;
    assert_eq!(claims["sub"], "drew");
    session_cookie(&resp).expect("an active door login establishes an account session")
}

fn audit_has(h: &Harness, endpoint: &str, outcome: &str, reason: &str, identity: &str) -> bool {
    h.audit.entries().unwrap().iter().any(|e| {
        e.endpoint == endpoint
            && e.outcome == outcome
            && e.reason == reason
            && e.identity == identity
    })
}

async fn claims_with(h: &Harness, session: Option<&str>) -> reqwest::Response {
    let mut req = h.client.get(format!("{}/account/claims", h.issuer));
    if let Some(s) = session {
        req = req.header(header::COOKIE, format!("idp_account_session={s}"));
    }
    req.send().await.expect("claims list")
}

async fn dispose(
    h: &Harness,
    session: &str,
    act: &str,
    provider: &str,
    subject: &str,
) -> reqwest::Response {
    h.client
        .post(format!("{}/account/claims/{act}", h.issuer))
        .header(
            header::AUTHORIZATION,
            format!("Bearer {session}"),
        )
        .json(&serde_json::json!({"provider": provider, "subject": subject}))
        .send()
        .await
        .expect("claim disposition")
}

/// A cold Microsoft sign-in carrying the owner's verified email:
/// registers the pending claim and is denied without a code.
async fn cold_microsoft_claim(h: &Harness) {
    *h.mock.subject.lock().unwrap() = MS_SUB.to_string();
    *h.mock.email.lock().unwrap() = Some(OWNER_EMAIL.to_string());
    *h.mock.email_verified.lock().unwrap() = true;
    let resp = drive_door(h, "microsoft").await;
    assert_eq!(resp.status(), StatusCode::FORBIDDEN, "pending claim denied");
    assert!(location(&resp).is_empty(), "no code for a pending claim");
    assert_eq!(
        h.identities
            .status("microsoft", MS_SUB)
            .unwrap()
            .as_deref(),
        Some("pending")
    );
}

// ---------------- tests ----------------

#[tokio::test]
async fn example_flow_microsoft_claim_approved_then_signs_in_fully() {
    let h = harness().await;
    let session = owner_session(&h).await;

    // The session names the account it acts for.
    let resp = h
        .client
        .get(format!("{}/account/session", h.issuer))
        .header(header::COOKIE, format!("idp_account_session={session}"))
        .send()
        .await
        .expect("session info");
    assert_eq!(resp.status(), 200);
    let info: serde_json::Value = resp.json().await.unwrap();
    assert_eq!(info["account_id"], "drew");
    assert_eq!(info["identity"], format!("google:{GOOGLE_SUB}"));

    cold_microsoft_claim(&h).await;

    // The claim is listed for the session's account, with its
    // provenance.
    let resp = claims_with(&h, Some(&session)).await;
    assert_eq!(resp.status(), 200);
    let doc: serde_json::Value = resp.json().await.unwrap();
    let claims = doc["claims"].as_array().expect("claims array");
    assert_eq!(claims.len(), 1);
    assert_eq!(claims[0]["provider"], "microsoft");
    assert_eq!(claims[0]["subject"], MS_SUB);
    assert_eq!(claims[0]["claimed_via"], "email-match");

    // Approve from the established session.
    let resp = dispose(&h, &session, "approve", "microsoft", MS_SUB).await;
    assert_eq!(resp.status(), 200, "approve succeeds");
    let doc: serde_json::Value = resp.json().await.unwrap();
    assert_eq!(doc["status"], "active");
    assert!(h.identities.is_active("microsoft", MS_SUB));

    // History + audit both carry the disposition.
    let events = h.identities.events().unwrap();
    assert!(events.iter().any(|e| e.event == "register"
        && e.provider == "microsoft"
        && e.subject == MS_SUB
        && e.actor == "email-match"));
    assert!(events.iter().any(|e| e.event == "approve"
        && e.provider == "microsoft"
        && e.subject == MS_SUB
        && e.account_id == "drew"
        && e.actor == "established-session"));
    assert!(audit_has(
        &h,
        "account",
        "allowed",
        "claim_approved",
        &format!("microsoft:{MS_SUB}")
    ));

    // Microsoft now signs in fully, for the same account — even
    // though the identity was never on the config allowlist:
    // the approval is its trust act.
    let resp = drive_door(&h, "microsoft").await;
    assert_eq!(resp.status(), 302, "approved identity signs in");
    let claims = exchange_and_verify(&h, &location(&resp)).await;
    assert_eq!(claims["sub"], "drew", "same account as Google");
    assert_eq!(claims["preferred_username"], format!("microsoft:{MS_SUB}"));
    assert_eq!(claims["roles"], serde_json::json!(ROLES));
}

#[tokio::test]
async fn example_flow_claim_rejected_then_sign_in_denied() {
    let h = harness().await;
    let session = owner_session(&h).await;

    // A cold GitHub sign-in with a new id and the owner's verified
    // email registers the claim the same way.
    const NEW_GH: i64 = GITHUB_ID + 55;
    *h.mock.github_id.lock().unwrap() = NEW_GH;
    *h.mock.email.lock().unwrap() = Some(OWNER_EMAIL.to_string());
    *h.mock.email_verified.lock().unwrap() = true;
    let resp = drive_door(&h, "github").await;
    assert_eq!(resp.status(), StatusCode::FORBIDDEN);
    assert_eq!(
        h.identities
            .status("github", &NEW_GH.to_string())
            .unwrap()
            .as_deref(),
        Some("pending")
    );

    let resp = dispose(&h, &session, "reject", "github", &NEW_GH.to_string()).await;
    assert_eq!(resp.status(), 200, "reject succeeds");
    let doc: serde_json::Value = resp.json().await.unwrap();
    assert_eq!(doc["status"], "unlinked");
    let events = h.identities.events().unwrap();
    assert!(events.iter().any(|e| e.event == "reject"
        && e.provider == "github"
        && e.subject == NEW_GH.to_string()
        && e.actor == "established-session"));
    assert!(audit_has(
        &h,
        "account",
        "allowed",
        "claim_rejected",
        &format!("github:{NEW_GH}")
    ));

    // The rejected identity's later sign-ins are denied, with no
    // code and no silent re-registration.
    let resp = drive_door(&h, "github").await;
    assert_eq!(resp.status(), StatusCode::FORBIDDEN);
    assert!(location(&resp).is_empty());
    assert!(audit_has(
        &h,
        "door/github",
        "denied",
        "identity_unlinked",
        &format!("github:{NEW_GH}")
    ));
    assert_eq!(
        h.identities
            .status("github", &NEW_GH.to_string())
            .unwrap()
            .as_deref(),
        Some("unlinked"),
        "rejection is sticky"
    );
}

#[tokio::test]
async fn session_add_registers_claim_born_authenticated() {
    let h = harness().await;
    let session = owner_session(&h).await;

    // Without a session the add surface does not exist.
    let resp = h
        .client
        .get(format!("{}/account/add/github", h.issuer))
        .send()
        .await
        .expect("add without session");
    assert_eq!(resp.status(), StatusCode::UNAUTHORIZED);

    // From inside the session, add GitHub with a new id: the
    // returning identity registers as a session-add claim against
    // the session's account — no allowlist entry, no email match
    // involved.
    const NEW_GH: i64 = GITHUB_ID + 777;
    *h.mock.github_id.lock().unwrap() = NEW_GH;
    *h.mock.email.lock().unwrap() = None;
    let resp = h
        .client
        .get(format!("{}/account/add/github", h.issuer))
        .header(header::COOKIE, format!("idp_account_session={session}"))
        .send()
        .await
        .expect("session-add start");
    assert_eq!(resp.status(), 302, "session-add redirects upstream");
    let resp = follow_upstream(&h, resp, "github").await;
    assert_eq!(resp.status(), 302, "callback returns to the claims surface");
    assert!(
        location(&resp).contains("/account/claims"),
        "back to claims: {}",
        location(&resp)
    );
    let row = h
        .identities
        .list()
        .unwrap()
        .into_iter()
        .find(|r| r.provider == "github" && r.subject == NEW_GH.to_string())
        .expect("claim row exists");
    assert_eq!(row.status, "pending");
    assert_eq!(row.account_id, "drew");
    assert_eq!(row.claimed_via.as_deref(), Some("session-add"));
    assert!(audit_has(
        &h,
        "door/github",
        "challenge",
        "claim_registered",
        &format!("github:{NEW_GH}")
    ));

    // Approve it, and the added provider signs in fully.
    let resp = dispose(&h, &session, "approve", "github", &NEW_GH.to_string()).await;
    assert_eq!(resp.status(), 200);
    let resp = drive_door(&h, "github").await;
    assert_eq!(resp.status(), 302, "session-added identity signs in");
    let claims = exchange_and_verify(&h, &location(&resp)).await;
    assert_eq!(claims["sub"], "drew");
}

#[tokio::test]
async fn account_surface_denies_without_session() {
    let h = harness().await;
    cold_microsoft_claim(&h).await;

    let resp = claims_with(&h, None).await;
    assert_eq!(resp.status(), StatusCode::UNAUTHORIZED, "claims need a session");
    let resp = claims_with(&h, Some("bogus-token")).await;
    assert_eq!(resp.status(), StatusCode::UNAUTHORIZED, "bogus session denied");
    let resp = h
        .client
        .post(format!("{}/account/claims/approve", h.issuer))
        .json(&serde_json::json!({"provider": "microsoft", "subject": MS_SUB}))
        .send()
        .await
        .expect("approve without session");
    assert_eq!(resp.status(), StatusCode::UNAUTHORIZED);
    // Nothing moved: the claim is still pending, undisposed.
    assert_eq!(
        h.identities
            .status("microsoft", MS_SUB)
            .unwrap()
            .as_deref(),
        Some("pending")
    );
    assert!(audit_has(&h, "account", "denied", "no_session", ""));
}

#[tokio::test]
async fn session_names_one_account_only() {
    let h = harness().await;
    let owner = owner_session(&h).await;
    cold_microsoft_claim(&h).await;

    // A second person signs in at Google: allowlisted but not
    // declared, so they enroll into their own account — and get a
    // session for THAT account.
    *h.mock.subject.lock().unwrap() = "other-person-sub".to_string();
    *h.mock.email.lock().unwrap() = None;
    let resp = drive_door(&h, "google").await;
    assert_eq!(resp.status(), 302, "second person enrolls and signs in");
    let claims = exchange_and_verify(&h, &location(&resp)).await;
    assert_ne!(claims["sub"], "drew", "their own account, not the owner's");
    let other = session_cookie(&resp).expect("enrolled login also establishes a session");

    // Their claims list is empty, and the owner's claim is not
    // disposable from their session — it reads as not found.
    let resp = claims_with(&h, Some(&other)).await;
    let doc: serde_json::Value = resp.json().await.unwrap();
    assert_eq!(doc["claims"].as_array().unwrap().len(), 0);
    let resp = dispose(&h, &other, "approve", "microsoft", MS_SUB).await;
    assert_eq!(resp.status(), StatusCode::NOT_FOUND, "another account's claim is invisible");
    assert_eq!(
        h.identities
            .status("microsoft", MS_SUB)
            .unwrap()
            .as_deref(),
        Some("pending"),
        "still pending for the owner to dispose"
    );

    // The owner's session still sees and can dispose of it.
    let resp = claims_with(&h, Some(&owner)).await;
    let doc: serde_json::Value = resp.json().await.unwrap();
    assert_eq!(doc["claims"].as_array().unwrap().len(), 1);
}

#[tokio::test]
async fn registration_rate_limit_stops_claim_spam() {
    let h = harness().await;
    *h.mock.email.lock().unwrap() = Some(OWNER_EMAIL.to_string());
    *h.mock.email_verified.lock().unwrap() = true;
    // Five distinct cold Microsoft subjects register claims
    // against the owner's account (the per-account window).
    for i in 0..5 {
        let sub = format!("spam-sub-{i}");
        *h.mock.subject.lock().unwrap() = sub.clone();
        let resp = drive_door(&h, "microsoft").await;
        assert_eq!(resp.status(), StatusCode::FORBIDDEN);
        assert_eq!(
            h.identities.status("microsoft", &sub).unwrap().as_deref(),
            Some("pending"),
            "claim {i} registered"
        );
    }
    // The sixth is refused by the rate limit: denied, audited,
    // and — the point — never registered.
    *h.mock.subject.lock().unwrap() = "spam-sub-6".to_string();
    let resp = drive_door(&h, "microsoft").await;
    assert_eq!(resp.status(), StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(
        h.identities.status("microsoft", "spam-sub-6").unwrap(),
        None,
        "rate-limited registration leaves no row"
    );
    assert!(audit_has(
        &h,
        "door/microsoft",
        "denied",
        "claim_rate_limited",
        "microsoft:spam-sub-6"
    ));
}

#[tokio::test]
async fn approval_rate_limit_bounds_dispose_attempts() {
    let h = harness().await;
    let session = owner_session(&h).await;
    // Twenty dispose attempts against a claim that does not exist
    // are answered (404); the twenty-first is rate-limited.
    for i in 0..20 {
        let resp = dispose(&h, &session, "approve", "microsoft", "no-such-sub").await;
        assert_eq!(resp.status(), StatusCode::NOT_FOUND, "attempt {i} answered");
    }
    let resp = dispose(&h, &session, "approve", "microsoft", "no-such-sub").await;
    assert_eq!(resp.status(), StatusCode::TOO_MANY_REQUESTS);
    assert!(audit_has(
        &h,
        "account",
        "denied",
        "approval_rate_limited",
        &format!("google:{GOOGLE_SUB}")
    ));
}
