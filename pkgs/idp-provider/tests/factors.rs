//! Two-factor sign-in tests (#13974, slice 1): the evaluation gate
//! in front of token issuance and the passkey second step.
//!
//! Oracles: #13974 slice 1 — an account with no policy signs in on
//! one factor exactly as before; an account with a policy parks
//! after its first factor (no code, no session) and completes only
//! when a distinct second factor fills the other slot; the same
//! path presented twice, a path outside the policy, and a reused
//! second-step handle are each denied and audited.
//!
//! The provider is served in-process over TCP, with the local door
//! as the first factor and a software authenticator (`SoftPasskey`)
//! as the second.

use idp_provider::audit::AuditLog;
use idp_provider::factors::FactorRef;
use idp_provider::flow::FlowState;
use idp_provider::identities::IdentityStore;
use idp_provider::registry::{Account, Client, Identity, ProviderConfig};
use idp_provider::signing::TokenSigner;
use idp_provider::{Config, Jwk, Jwks, b64url, build_app_with_flow};
use rand_core::OsRng;
use rsa::traits::PublicKeyParts;
use rsa::{RsaPrivateKey, RsaPublicKey};
use sha2::{Digest, Sha256};
use std::path::PathBuf;
use std::sync::Arc;
use url::Url;
use webauthn_authenticator_rs::{WebauthnAuthenticator, softpasskey::SoftPasskey};
use webauthn_rs::prelude::{CreationChallengeResponse, RequestChallengeResponse};

const ISSUER: &str = "http://localhost:8911";
const CLIENT_ID: &str = "test-rp";
const REDIRECT_URI: &str = "http://127.0.0.1:8912/callback";
const OWNER_CREDENTIAL: &str = "test-owner-credential";
const VERIFIER: &str = "test-verifier-0123456789-abcdefghijklmnopqrstuvwxyz";

struct Harness {
    base: String,
    client: reqwest::Client,
    flow: Arc<FlowState>,
    audit: Arc<AuditLog>,
}

async fn harness() -> Harness {
    let mut rng = OsRng;
    let key = RsaPrivateKey::new(&mut rng, 2048).expect("provider key");
    let pubkey = RsaPublicKey::from(&key);
    let kid = "test-kid".to_string();
    let jwks = Jwks {
        keys: vec![Jwk {
            kty: "RSA".to_string(),
            use_: "sig".to_string(),
            alg: "RS256".to_string(),
            kid: kid.clone(),
            x5t_s256: kid.clone(),
            n: b64url(&pubkey.n().to_bytes_be()),
            e: b64url(&pubkey.e().to_bytes_be()),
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
            roles: vec!["owner".to_string()],
            identities: vec![Identity {
                provider: "devtoday-local".to_string(),
                subject: "drew".to_string(),
            }],
            local_credential_hash: credential_hash,
        },
        allowlist: vec!["devtoday-local:drew".to_string()],
        clients: vec![Client {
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
        TokenSigner::new(key, kid),
        audit.clone(),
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
    let app = build_app_with_flow(config, jwks, Some(flow.clone()));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind provider");
    let base = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    Harness {
        base,
        client: reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .unwrap(),
        flow,
        audit,
    }
}

fn challenge() -> String {
    b64url(&Sha256::digest(VERIFIER.as_bytes()))
}

fn set_policy(h: &Harness, a: &str, b: &str) {
    h.flow
        .factor_policies
        .as_ref()
        .expect("factor policy store")
        .set_policy(
            "drew",
            &FactorRef::parse(a).expect("slot a"),
            &FactorRef::parse(b).expect("slot b"),
            "test",
        )
        .expect("set policy");
}

/// Sign in at the local door, optionally as the second step of a
/// parked sign-in.
async fn local_door(h: &Harness, factor_pending: Option<&str>) -> reqwest::Response {
    let challenge = challenge();
    let mut form = vec![
        ("response_type", "code"),
        ("client_id", CLIENT_ID),
        ("redirect_uri", REDIRECT_URI),
        ("scope", "openid profile"),
        ("state", "state-123"),
        ("nonce", "nonce-456"),
        ("code_challenge", challenge.as_str()),
        ("code_challenge_method", "S256"),
        ("login_id", "drew"),
        ("credential", OWNER_CREDENTIAL),
    ];
    if let Some(handle) = factor_pending {
        form.push(("factor_pending", handle));
    }
    h.client
        .post(format!("{}/authorize", h.base))
        .form(&form)
        .send()
        .await
        .expect("authorize")
}

/// The parked sign-in's handle, read from the second-step page's
/// hidden field.
fn pending_handle(page: &str) -> String {
    let marker = "name=\"factor_pending\" value=\"";
    let start = page.find(marker).expect("factor_pending field") + marker.len();
    let end = start + page[start..].find('"').expect("field end");
    page[start..end].to_string()
}

fn audit_events(h: &Harness) -> Vec<String> {
    h.audit
        .entries()
        .expect("audit entries")
        .into_iter()
        .map(|e| e.reason)
        .collect()
}

/// Register a standalone passkey for the owner through the account
/// surface; returns its credential id.
async fn register_passkey(h: &Harness, auth: &mut WebauthnAuthenticator<SoftPasskey>) -> String {
    let token = h
        .flow
        .sessions
        .create("drew", "devtoday-local:drew")
        .expect("session");
    let cookie = format!("idp_account_session={token}");
    let begin: serde_json::Value = h
        .client
        .post(format!("{}/account/passkeys/register/begin", h.base))
        .header(reqwest::header::COOKIE, &cookie)
        .send()
        .await
        .expect("register begin")
        .json()
        .await
        .expect("begin json");
    let ccr: CreationChallengeResponse =
        serde_json::from_value(begin["creation_challenge"].clone()).expect("ccr");
    let response = auth
        .do_registration(Url::parse(ISSUER).expect("origin"), ccr)
        .expect("authenticator registration");
    let finish = h
        .client
        .post(format!("{}/account/passkeys/register/finish", h.base))
        .header(reqwest::header::COOKIE, &cookie)
        .form(&[
            ("handle", begin["handle"].as_str().expect("handle")),
            ("name", "second factor key"),
            ("standalone", "true"),
            (
                "credential",
                &serde_json::to_string(&response).expect("credential json"),
            ),
        ])
        .send()
        .await
        .expect("register finish");
    assert_eq!(finish.status(), reqwest::StatusCode::OK);
    let row: serde_json::Value = finish.json().await.expect("row json");
    row["credential_id"].as_str().expect("cred id").to_string()
}

#[tokio::test]
async fn no_policy_keeps_single_factor_sign_in() {
    let h = harness().await;
    let resp = local_door(&h, None).await;
    assert_eq!(resp.status(), reqwest::StatusCode::FOUND);
    let location = resp.headers()[reqwest::header::LOCATION].to_str().unwrap();
    assert!(location.starts_with(&format!("{REDIRECT_URI}?code=")));
    assert!(resp.headers().get(reqwest::header::SET_COOKIE).is_some());
}

#[tokio::test]
async fn policy_parks_first_factor_and_passkey_completes() {
    let h = harness().await;
    let mut auth = WebauthnAuthenticator::new(SoftPasskey::new(true));
    let cred_id = register_passkey(&h, &mut auth).await;
    set_policy(&h, "provider:devtoday-local:drew", "any-passkey");

    // First factor: parked, with no code and no session.
    let first = local_door(&h, None).await;
    assert_eq!(first.status(), reqwest::StatusCode::OK);
    assert!(first.headers().get(reqwest::header::LOCATION).is_none());
    assert!(first.headers().get(reqwest::header::SET_COOKIE).is_none());
    let page = first.text().await.expect("page");
    assert!(page.contains("Second sign-in step"));
    assert!(page.contains("/factor/passkey/begin"));
    let handle = pending_handle(&page);
    assert!(audit_events(&h).contains(&"factor_step_satisfied".to_string()));

    // Second factor: a passkey assertion for the parked sign-in.
    let begin = h
        .client
        .post(format!("{}/factor/passkey/begin", h.base))
        .form(&[("factor_pending", handle.as_str())])
        .send()
        .await
        .expect("passkey step begin");
    assert_eq!(begin.status(), reqwest::StatusCode::OK);
    let begin: serde_json::Value = begin.json().await.expect("begin json");
    let rcr: RequestChallengeResponse =
        serde_json::from_value(begin["request_challenge"].clone()).expect("rcr");
    let assertion = auth
        .do_authentication(Url::parse(ISSUER).expect("origin"), rcr)
        .expect("authenticator assertion");
    let finish = h
        .client
        .post(format!("{}/factor/passkey/finish", h.base))
        .form(&[
            ("factor_pending", handle.as_str()),
            ("handle", begin["handle"].as_str().expect("handle")),
            (
                "credential",
                &serde_json::to_string(&assertion).expect("assertion json"),
            ),
        ])
        .send()
        .await
        .expect("passkey step finish");
    assert_eq!(finish.status(), reqwest::StatusCode::FOUND);
    assert!(finish.headers().get(reqwest::header::SET_COOKIE).is_some());
    let location = finish.headers()[reqwest::header::LOCATION]
        .to_str()
        .unwrap()
        .to_string();
    assert!(location.starts_with(&format!("{REDIRECT_URI}?code=")));
    assert!(location.ends_with("&state=state-123"));
    let events = audit_events(&h);
    assert!(events.contains(&"factor_second_satisfied".to_string()));
    assert!(!cred_id.is_empty());

    // The code redeems at the token endpoint like any other.
    let code = location
        .split("code=")
        .nth(1)
        .unwrap()
        .split('&')
        .next()
        .unwrap();
    let token = h
        .client
        .post(format!("{}/token", h.base))
        .form(&[
            ("grant_type", "authorization_code"),
            ("code", code),
            ("redirect_uri", REDIRECT_URI),
            ("client_id", CLIENT_ID),
            ("code_verifier", VERIFIER),
        ])
        .send()
        .await
        .expect("token");
    assert_eq!(token.status(), reqwest::StatusCode::OK);

    // The second-step handle is single-use.
    let reuse = local_door(&h, Some(&handle)).await;
    assert_eq!(reuse.status(), reqwest::StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn same_path_twice_is_denied() {
    let h = harness().await;
    set_policy(&h, "provider:devtoday-local:drew", "any-other-provider");
    let first = local_door(&h, None).await;
    assert_eq!(first.status(), reqwest::StatusCode::OK);
    let handle = pending_handle(&first.text().await.unwrap());

    let again = local_door(&h, Some(&handle)).await;
    assert_eq!(again.status(), reqwest::StatusCode::FORBIDDEN);
    assert!(again.headers().get(reqwest::header::SET_COOKIE).is_none());
    assert!(audit_events(&h).contains(&"factor_repeated".to_string()));

    // A refused second step uses the parked sign-in up.
    let reuse = local_door(&h, Some(&handle)).await;
    assert_eq!(reuse.status(), reqwest::StatusCode::BAD_REQUEST);
    assert!(audit_events(&h).contains(&"factor_pending_unknown".to_string()));
}

#[tokio::test]
async fn path_outside_the_policy_is_denied() {
    let h = harness().await;
    set_policy(&h, "provider:google:drew-google-sub", "any-passkey");
    let resp = local_door(&h, None).await;
    assert_eq!(resp.status(), reqwest::StatusCode::FORBIDDEN);
    assert!(resp.headers().get(reqwest::header::SET_COOKIE).is_none());
    assert!(audit_events(&h).contains(&"factor_not_in_policy".to_string()));
}

#[tokio::test]
async fn passkey_step_refused_when_the_open_slot_is_not_a_passkey() {
    let h = harness().await;
    set_policy(
        &h,
        "provider:devtoday-local:drew",
        "provider:google:drew-google-sub",
    );
    let first = local_door(&h, None).await;
    assert_eq!(first.status(), reqwest::StatusCode::OK);
    let page = first.text().await.unwrap();
    assert!(!page.contains("/factor/passkey/begin"));
    let handle = pending_handle(&page);
    let begin = h
        .client
        .post(format!("{}/factor/passkey/begin", h.base))
        .form(&[("factor_pending", handle.as_str())])
        .send()
        .await
        .expect("passkey step begin");
    assert_eq!(begin.status(), reqwest::StatusCode::BAD_REQUEST);
}
