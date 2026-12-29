//! Account merge + profile repointing surface tests (#13975
//! slices 2b and 3b), driven over HTTP against a mock
//! Google-shaped upstream.
//!
//! Proven here (the slice 2 and slice 3 acceptance, over real
//! sessions): two auto-provisioned accounts for the same person
//! merge through a two-key flow (the primary's session offers, the
//! secondary's session claims, the primary's session confirms);
//! every identity of both accounts is reachable afterwards, both
//! histories record the merge, the secondary's sessions end, and a
//! sign-in through a former-secondary identity reaches the primary;
//! secondary-only roles need an explicit keep or drop; the picture
//! and summary repoint independently from the secondary's values
//! and back, each step in the account history; and an offer is
//! invisible to any session that is not party to it.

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
const PRIMARY_SUB: &str = "primary-google-sub";
const SECONDARY_SUB: &str = "secondary-google-sub";
const HELPER_SUB: &str = "helper-google-sub";
const STRANGER_SUB: &str = "stranger-google-sub";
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
            format!("google:{PRIMARY_SUB}"),
            format!("google:{SECONDARY_SUB}"),
            format!("google:{HELPER_SUB}"),
            format!("google:{STRANGER_SUB}"),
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

fn audit_has(h: &Harness, endpoint: &str, outcome: &str, reason: &str, identity: &str) -> bool {
    h.audit.entries().unwrap().iter().any(|e| {
        e.endpoint == endpoint
            && e.outcome == outcome
            && e.reason == reason
            && e.identity == identity
    })
}

/// Sign in at the Google door as `subject` and return the session
/// cookie the login established.
async fn google_session(h: &Harness, subject: &str) -> String {
    set_mock_subject(h, subject);
    let resp = drive_door(h).await;
    assert_eq!(resp.status(), 302, "google:{subject} signs in");
    session_cookie(&resp).expect("door login establishes a session")
}

async fn get_json(h: &Harness, path: &str, cookie: &str) -> (StatusCode, serde_json::Value) {
    let resp = h
        .client
        .get(format!("{}{path}", h.issuer))
        .header(header::COOKIE, cookie)
        .send()
        .await
        .expect("get");
    let status = resp.status();
    let body: serde_json::Value = resp.json().await.unwrap_or(serde_json::Value::Null);
    (status, body)
}

async fn post_form(
    h: &Harness,
    path: &str,
    cookie: &str,
    form: &[(&str, &str)],
) -> (StatusCode, serde_json::Value) {
    let resp = h
        .client
        .post(format!("{}{path}", h.issuer))
        .header(header::COOKIE, cookie)
        .form(form)
        .send()
        .await
        .expect("post");
    let status = resp.status();
    let body: serde_json::Value = resp.json().await.unwrap_or(serde_json::Value::Null);
    (status, body)
}

/// Open an offer from `cookie`'s account; returns the offer code.
async fn open_offer(h: &Harness, cookie: &str) -> String {
    let (status, body) = post_form(h, "/account/merge/offer", cookie, &[]).await;
    assert_eq!(status, 200, "offer opens: {body}");
    assert_eq!(body["status"], "open");
    assert_eq!(body["role"], "primary");
    body["offer"].as_str().expect("offer code").to_string()
}

fn primary_id() -> String {
    idp_provider::identities::enrolled_account_id("google", PRIMARY_SUB)
}

fn secondary_id() -> String {
    idp_provider::identities::enrolled_account_id("google", SECONDARY_SUB)
}

// ---------------- tests ----------------

#[tokio::test]
async fn two_provisioned_accounts_merge_and_everything_stays_reachable() {
    let h = harness().await;
    // Two auto-provisioned accounts for one person, each with a
    // live session from its own sign-in.
    let secondary_cookie = google_session(&h, SECONDARY_SUB).await;
    let primary_cookie = google_session(&h, PRIMARY_SUB).await;
    let (primary, secondary) = (primary_id(), secondary_id());
    h.identities
        .set_attribute(&secondary, "picture", Some("secondary.png"), "test")
        .unwrap();
    h.identities
        .set_attribute(&secondary, "summary", Some("secondary summary"), "test")
        .unwrap();
    h.identities
        .set_attribute(&primary, "picture", Some("primary.png"), "test")
        .unwrap();

    // Offer (primary), claim (secondary), confirm (primary).
    let code = open_offer(&h, &primary_cookie).await;
    let (status, body) = post_form(
        &h,
        "/account/merge/claim",
        &secondary_cookie,
        &[("offer", code.as_str())],
    )
    .await;
    assert_eq!(status, 200, "claim succeeds: {body}");
    assert_eq!(body["role"], "secondary");
    assert_eq!(body["status"], "claimed");
    assert_eq!(body["preview"]["secondary"], secondary.as_str());
    assert_eq!(
        body["preview"]["secondary_only_roles"],
        serde_json::json!([])
    );
    assert_eq!(
        body["preview"]["identities"],
        serde_json::json!([{"provider": "google", "subject": SECONDARY_SUB}])
    );

    // The primary sees exactly which account claimed before it
    // confirms.
    let (status, body) = get_json(&h, "/account/merge", &primary_cookie).await;
    assert_eq!(status, 200);
    assert_eq!(body["offers"][0]["status"], "claimed");
    assert_eq!(body["offers"][0]["secondary"], secondary.as_str());

    let (status, body) = post_form(
        &h,
        "/account/merge/confirm",
        &primary_cookie,
        &[("offer", code.as_str())],
    )
    .await;
    assert_eq!(status, 200, "confirm succeeds: {body}");
    assert_eq!(body["status"], "merged");
    assert_eq!(
        body["repointed"],
        serde_json::json!([{"provider": "google", "subject": SECONDARY_SUB}])
    );

    // Every identity of both accounts now reads as the primary.
    for sub in [PRIMARY_SUB, SECONDARY_SUB] {
        assert_eq!(
            h.identities
                .account_id_for("google", sub)
                .unwrap()
                .as_deref(),
            Some(primary.as_str())
        );
    }
    // The secondary's session ended with the merge.
    let (status, _) = get_json(&h, "/account/profile", &secondary_cookie).await;
    assert_eq!(status, 401, "a merged secondary's session acts for nothing");
    // The offer is spent.
    let (_, body) = get_json(&h, "/account/merge", &primary_cookie).await;
    assert_eq!(body["offers"], serde_json::json!([]));

    // Both histories record the merge; the stored rows keep the
    // secondary's id and it resolves to the primary.
    let events = h.identities.account_events().unwrap();
    assert!(events.iter().any(|e| e.event == "merge-absorb"
        && e.account_id == primary
        && e.other_account_id == secondary
        && e.actor == "established-session"));
    assert!(events.iter().any(|e| e.event == "merge-into"
        && e.account_id == secondary
        && e.other_account_id == primary));
    assert!(
        h.identities
            .events()
            .unwrap()
            .iter()
            .any(|e| e.event == "merge" && e.subject == SECONDARY_SUB && e.account_id == primary)
    );
    assert_eq!(
        h.identities.resolve_account_id(&secondary).unwrap(),
        primary
    );
    for reason in ["merge_offered", "merge_confirmed"] {
        assert!(h.audit.entries().unwrap().iter().any(|e| e.reason == reason
            && e.outcome == "allowed"
            && e.identity == format!("google:{PRIMARY_SUB}")));
    }
    assert!(audit_has(
        &h,
        "account/merge/claim",
        "allowed",
        "merge_claimed",
        &format!("google:{SECONDARY_SUB}")
    ));

    // A sign-in through the former secondary identity reaches the
    // primary, in tokens and in the session it establishes.
    set_mock_subject(&h, SECONDARY_SUB);
    let resp = drive_door(&h).await;
    assert_eq!(resp.status(), 302, "former secondary identity signs in");
    let cookie = session_cookie(&resp).expect("session");
    let claims = exchange_and_verify(&h, &location(&resp)).await;
    assert_eq!(claims["sub"], primary.as_str());

    // Profile repointing: the primary's own values win until each
    // attribute is repointed, one by one, and back.
    let (status, body) = get_json(&h, "/account/profile", &cookie).await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["account_id"], primary.as_str());
    assert_eq!(
        body["sources"],
        serde_json::json!([primary.clone(), secondary.clone()])
    );
    assert_eq!(body["attributes"][1]["attribute"], "picture");
    assert_eq!(body["attributes"][1]["value"], "primary.png");

    for (attribute, source) in [
        ("picture", secondary.as_str()),
        ("summary", secondary.as_str()),
    ] {
        let (status, body) = post_form(
            &h,
            "/account/profile/repoint",
            &cookie,
            &[("attribute", attribute), ("source", source)],
        )
        .await;
        assert_eq!(status, 200, "{attribute} repoints: {body}");
        assert_eq!(body["changed"], true);
    }
    let row = h.identities.account(&primary).unwrap().unwrap();
    assert_eq!(row.picture.as_deref(), Some("secondary.png"));
    assert_eq!(row.summary.as_deref(), Some("secondary summary"));

    let (status, body) = post_form(
        &h,
        "/account/profile/repoint",
        &cookie,
        &[("attribute", "picture"), ("source", primary.as_str())],
    )
    .await;
    assert_eq!(status, 200, "picture repoints back: {body}");
    let row = h.identities.account(&primary).unwrap().unwrap();
    assert_eq!(row.picture.as_deref(), Some("primary.png"));
    assert_eq!(
        row.summary.as_deref(),
        Some("secondary summary"),
        "attributes move independently"
    );
    let repoints = h
        .identities
        .account_events()
        .unwrap()
        .into_iter()
        .filter(|e| e.event == "attribute-repoint" && e.account_id == primary)
        .count();
    assert_eq!(repoints, 3, "each repoint is in the account history");

    // A source that is not merged into the account, and an
    // unknown attribute, are refused.
    let (status, _) = post_form(
        &h,
        "/account/profile/repoint",
        &cookie,
        &[("attribute", "picture"), ("source", "drew")],
    )
    .await;
    assert_eq!(status, 404);
    let (status, _) = post_form(
        &h,
        "/account/profile/repoint",
        &cookie,
        &[("attribute", "email"), ("source", primary.as_str())],
    )
    .await;
    assert_eq!(status, 400);
}

#[tokio::test]
async fn secondary_only_roles_need_an_explicit_keep_or_drop() {
    let h = harness().await;
    // A non-config account holding a role the primary lacks. The
    // store has no other public way to make one; reseeding the real
    // config account afterwards restores it as the config account.
    let mut helper = Account {
        account_id: "helper".to_string(),
        display_name: "Helper".to_string(),
        email: None,
        roles: vec!["read-only".to_string(), "agent".to_string()],
        identities: vec![],
        local_credential_hash: String::new(),
    };
    h.identities.seed_account(&helper).unwrap();
    helper.account_id = "drew".to_string();
    helper.roles = ROLES.iter().map(|s| s.to_string()).collect();
    helper.email = Some("owner@example.test".to_string());
    helper.display_name = "Drew".to_string();
    h.identities.seed_account(&helper).unwrap();
    h.identities
        .link("google", HELPER_SUB, "helper", "test")
        .unwrap();

    let primary_cookie = google_session(&h, PRIMARY_SUB).await;
    let helper_cookie = google_session(&h, HELPER_SUB).await;
    let primary = primary_id();

    let code = open_offer(&h, &primary_cookie).await;
    let (status, body) = post_form(
        &h,
        "/account/merge/claim",
        &helper_cookie,
        &[("offer", code.as_str())],
    )
    .await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(
        body["preview"]["secondary_only_roles"],
        serde_json::json!(["agent"])
    );

    // No decision: refused, nothing written, the offer stays open.
    let (status, body) = post_form(
        &h,
        "/account/merge/confirm",
        &primary_cookie,
        &[("offer", code.as_str())],
    )
    .await;
    assert_eq!(status, 409, "undecided role refuses: {body}");
    assert!(
        body["error_description"]
            .as_str()
            .unwrap_or("")
            .contains("agent")
    );
    assert_eq!(h.identities.merged_into("helper").unwrap(), None);
    let (_, body) = get_json(&h, "/account/merge", &primary_cookie).await;
    assert_eq!(body["offers"][0]["status"], "claimed");

    // The claimant cannot confirm; the primary keeps the role.
    let (status, _) = post_form(
        &h,
        "/account/merge/confirm",
        &helper_cookie,
        &[("offer", code.as_str()), ("keep", "agent")],
    )
    .await;
    assert_eq!(status, 403, "only the primary's session confirms");
    let (status, body) = post_form(
        &h,
        "/account/merge/confirm",
        &primary_cookie,
        &[("offer", code.as_str()), ("keep", "agent")],
    )
    .await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["kept_roles"], serde_json::json!(["agent"]));
    let roles = h.identities.account(&primary).unwrap().unwrap().roles;
    assert!(roles.contains(&"agent".to_string()));
    assert_eq!(
        h.identities.merged_into("helper").unwrap().as_deref(),
        Some(primary.as_str())
    );
}

#[tokio::test]
async fn offers_are_invisible_to_sessions_not_party_to_them() {
    let h = harness().await;
    let primary_cookie = google_session(&h, PRIMARY_SUB).await;
    let secondary_cookie = google_session(&h, SECONDARY_SUB).await;
    let stranger_cookie = google_session(&h, STRANGER_SUB).await;
    let owner_cookie = local_session(&h).await;

    // No session, no surface.
    let resp = h
        .client
        .post(format!("{}/account/merge/offer", h.issuer))
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status(), 401);

    let code = open_offer(&h, &primary_cookie).await;
    // The opener cannot claim its own offer.
    let (status, _) = post_form(
        &h,
        "/account/merge/claim",
        &primary_cookie,
        &[("offer", code.as_str())],
    )
    .await;
    assert_eq!(status, 400);
    // The config account can never be absorbed.
    let (status, body) = post_form(
        &h,
        "/account/merge/claim",
        &owner_cookie,
        &[("offer", code.as_str())],
    )
    .await;
    assert_eq!(status, 409, "{body}");
    // An unknown code is a 404.
    let (status, _) = post_form(
        &h,
        "/account/merge/claim",
        &secondary_cookie,
        &[("offer", "no-such-offer")],
    )
    .await;
    assert_eq!(status, 404);

    let (status, _) = post_form(
        &h,
        "/account/merge/claim",
        &secondary_cookie,
        &[("offer", code.as_str())],
    )
    .await;
    assert_eq!(status, 200);
    // Once claimed, the offer does not exist for anyone else.
    let (status, _) = post_form(
        &h,
        "/account/merge/claim",
        &stranger_cookie,
        &[("offer", code.as_str())],
    )
    .await;
    assert_eq!(status, 404);
    for path in ["/account/merge/confirm", "/account/merge/cancel"] {
        let (status, _) = post_form(&h, path, &stranger_cookie, &[("offer", code.as_str())]).await;
        assert_eq!(status, 404, "{path} by a stranger");
    }
    let (_, body) = get_json(&h, "/account/merge", &stranger_cookie).await;
    assert_eq!(body["offers"], serde_json::json!([]));
    assert!(audit_has(
        &h,
        "account/merge/cancel",
        "denied",
        "offer_not_found",
        &format!("google:{STRANGER_SUB}")
    ));

    // The claimant can back out; nothing merges.
    let (status, body) = post_form(
        &h,
        "/account/merge/cancel",
        &secondary_cookie,
        &[("offer", code.as_str())],
    )
    .await;
    assert_eq!(status, 200, "{body}");
    let (status, _) = post_form(
        &h,
        "/account/merge/confirm",
        &primary_cookie,
        &[("offer", code.as_str())],
    )
    .await;
    assert_eq!(status, 404);
    assert_eq!(h.identities.merged_into(&secondary_id()).unwrap(), None);
}
