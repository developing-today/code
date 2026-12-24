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
    let cookie = format!("__Host-idp_account_session={token}");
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

// ----------------------------------------------------------------
// Self-configuration (#13974, slice 2). Oracle: a user enables
// two-factor, signs in with the pair, changes the pair, and signs in
// with the new pair; a session that did not satisfy the active
// policy cannot change or clear it; a policy the account could
// never complete is refused.
// ----------------------------------------------------------------

/// The session cookie (`name=value`) a sign-in response set.
fn session_cookie(resp: &reqwest::Response) -> String {
    let header = resp.headers()[reqwest::header::SET_COOKIE]
        .to_str()
        .expect("cookie header");
    header.split(';').next().expect("cookie pair").to_string()
}

/// Complete a parked sign-in with a passkey assertion.
async fn passkey_second_step(
    h: &Harness,
    auth: &mut WebauthnAuthenticator<SoftPasskey>,
    handle: &str,
) -> reqwest::Response {
    let begin: serde_json::Value = h
        .client
        .post(format!("{}/factor/passkey/begin", h.base))
        .form(&[("factor_pending", handle)])
        .send()
        .await
        .expect("passkey step begin")
        .json()
        .await
        .expect("begin json");
    let rcr: RequestChallengeResponse =
        serde_json::from_value(begin["request_challenge"].clone()).expect("rcr");
    let assertion = auth
        .do_authentication(Url::parse(ISSUER).expect("origin"), rcr)
        .expect("authenticator assertion");
    h.client
        .post(format!("{}/factor/passkey/finish", h.base))
        .form(&[
            ("factor_pending", handle),
            ("handle", begin["handle"].as_str().expect("handle")),
            (
                "credential",
                &serde_json::to_string(&assertion).expect("assertion json"),
            ),
        ])
        .send()
        .await
        .expect("passkey step finish")
}

/// The local door then a passkey: the final response.
async fn two_factor_sign_in(
    h: &Harness,
    auth: &mut WebauthnAuthenticator<SoftPasskey>,
) -> reqwest::Response {
    let first = local_door(h, None).await;
    assert_eq!(first.status(), reqwest::StatusCode::OK, "first step parks");
    let handle = pending_handle(&first.text().await.expect("page"));
    passkey_second_step(h, auth, &handle).await
}

async fn factors_set(h: &Harness, cookie: &str, a: &str, b: &str) -> reqwest::Response {
    h.client
        .post(format!("{}/account/factors/set", h.base))
        .header(reqwest::header::COOKIE, cookie)
        .form(&[("slot_a", a), ("slot_b", b)])
        .send()
        .await
        .expect("factors set")
}

async fn factors_clear(h: &Harness, cookie: &str) -> reqwest::Response {
    h.client
        .post(format!("{}/account/factors/clear", h.base))
        .header(reqwest::header::COOKIE, cookie)
        .send()
        .await
        .expect("factors clear")
}

async fn factors_get(h: &Harness, cookie: &str) -> serde_json::Value {
    let resp = h
        .client
        .get(format!("{}/account/factors", h.base))
        .header(reqwest::header::COOKIE, cookie)
        .send()
        .await
        .expect("factors get");
    assert_eq!(resp.status(), reqwest::StatusCode::OK);
    resp.json().await.expect("factors json")
}

#[tokio::test]
async fn enable_sign_in_change_and_sign_in_with_the_new_pair() {
    let h = harness().await;
    let mut key1 = WebauthnAuthenticator::new(SoftPasskey::new(true));
    let mut key2 = WebauthnAuthenticator::new(SoftPasskey::new(true));
    let k1 = register_passkey(&h, &mut key1).await;
    let k2 = register_passkey(&h, &mut key2).await;
    let slot_local = "provider:devtoday-local:drew";
    let slot_k1 = format!("passkey:{k1}");
    let slot_k2 = format!("passkey:{k2}");

    // Single-factor sign-in, then enable two-factor from that session.
    let single = local_door(&h, None).await;
    assert_eq!(single.status(), reqwest::StatusCode::FOUND);
    let single_cookie = session_cookie(&single);
    let view = factors_get(&h, &single_cookie).await;
    assert!(view["policy"].is_null());
    let refs: Vec<_> = view["paths"]
        .as_array()
        .expect("paths")
        .iter()
        .map(|p| p["ref"].as_str().unwrap().to_string())
        .collect();
    assert!(refs.contains(&slot_local.to_string()));
    assert!(refs.contains(&slot_k1) && refs.contains(&slot_k2));
    let enabled = factors_set(&h, &single_cookie, slot_local, &slot_k1).await;
    assert_eq!(enabled.status(), reqwest::StatusCode::OK);
    let enabled: serde_json::Value = enabled.json().await.unwrap();
    assert_eq!(enabled["event"], "factor_policy_set");

    // The single-factor session cannot change or clear the policy it
    // did not satisfy.
    let refused = factors_set(&h, &single_cookie, slot_local, &slot_k2).await;
    assert_eq!(refused.status(), reqwest::StatusCode::FORBIDDEN);
    let refused = factors_clear(&h, &single_cookie).await;
    assert_eq!(refused.status(), reqwest::StatusCode::FORBIDDEN);
    assert!(audit_events(&h).contains(&"factor_change_requires_full_session".to_string()));
    assert_eq!(
        factors_get(&h, &single_cookie).await["policy"]["slot_b"],
        slot_k1
    );

    // The next sign-in needs the pair; its session may change it.
    let done = two_factor_sign_in(&h, &mut key1).await;
    assert_eq!(done.status(), reqwest::StatusCode::FOUND);
    let full_cookie = session_cookie(&done);
    assert_eq!(
        factors_get(&h, &full_cookie).await["session_satisfies_policy"],
        true
    );
    let changed = factors_set(&h, &full_cookie, slot_local, &slot_k2).await;
    assert_eq!(changed.status(), reqwest::StatusCode::OK);
    let changed: serde_json::Value = changed.json().await.unwrap();
    assert_eq!(changed["event"], "factor_policy_change");

    // The old pair no longer signs in; the new pair does.
    let old_pair = two_factor_sign_in(&h, &mut key1).await;
    assert_eq!(old_pair.status(), reqwest::StatusCode::FORBIDDEN);
    assert!(
        old_pair
            .headers()
            .get(reqwest::header::SET_COOKIE)
            .is_none()
    );
    let new_pair = two_factor_sign_in(&h, &mut key2).await;
    assert_eq!(new_pair.status(), reqwest::StatusCode::FOUND);
    let new_cookie = session_cookie(&new_pair);

    // A session from the new pair clears the policy; the next
    // sign-in is single-factor again.
    let cleared = factors_clear(&h, &new_cookie).await;
    assert_eq!(cleared.status(), reqwest::StatusCode::OK);
    let cleared: serde_json::Value = cleared.json().await.unwrap();
    assert_eq!(cleared["cleared"], true);
    let back = local_door(&h, None).await;
    assert_eq!(back.status(), reqwest::StatusCode::FOUND);

    let view = factors_get(&h, &session_cookie(&back)).await;
    assert!(view["policy"].is_null());
    let history: Vec<_> = view["history"]
        .as_array()
        .expect("history")
        .iter()
        .map(|e| {
            assert_eq!(e["actor"], "established-session");
            e["event"].as_str().unwrap().to_string()
        })
        .collect();
    assert_eq!(
        history,
        [
            "factor_policy_set",
            "factor_policy_change",
            "factor_policy_clear"
        ]
    );
}

#[tokio::test]
async fn policies_the_account_cannot_complete_are_refused() {
    let h = harness().await;
    let single = local_door(&h, None).await;
    let cookie = session_cookie(&single);
    let local = "provider:devtoday-local:drew";
    // No passkey is held, so nothing can fill a passkey slot.
    let resp = factors_set(&h, &cookie, local, "any-passkey").await;
    assert_eq!(resp.status(), reqwest::StatusCode::BAD_REQUEST);
    // A provider identity the account does not hold.
    let resp = factors_set(&h, &cookie, local, "provider:google:not-mine").await;
    assert_eq!(resp.status(), reqwest::StatusCode::BAD_REQUEST);
    // The same specific path twice.
    let resp = factors_set(&h, &cookie, local, local).await;
    assert_eq!(resp.status(), reqwest::StatusCode::BAD_REQUEST);
    // Not a factor reference at all.
    let resp = factors_set(&h, &cookie, local, "*").await;
    assert_eq!(resp.status(), reqwest::StatusCode::BAD_REQUEST);
    let events = audit_events(&h);
    assert!(events.contains(&"factor_policy_unsatisfiable".to_string()));
    assert!(events.contains(&"factor_ref_invalid".to_string()));
    assert!(factors_get(&h, &cookie).await["policy"].is_null());
    // Nothing on the surface works without a session.
    let resp = factors_set(&h, "__Host-idp_account_session=nope", local, "any-passkey").await;
    assert_eq!(resp.status(), reqwest::StatusCode::UNAUTHORIZED);
}

/// A passkey account login (`/account/passkeys/login`): the final
/// response.
async fn passkey_account_login(
    h: &Harness,
    auth: &mut WebauthnAuthenticator<SoftPasskey>,
) -> reqwest::Response {
    let begin: serde_json::Value = h
        .client
        .post(format!("{}/account/passkeys/login/begin", h.base))
        .form(&[("account_id", "drew")])
        .send()
        .await
        .expect("login begin")
        .json()
        .await
        .expect("login begin json");
    let rcr: RequestChallengeResponse =
        serde_json::from_value(begin["request_challenge"].clone()).expect("rcr");
    let assertion = auth
        .do_authentication(Url::parse(ISSUER).expect("origin"), rcr)
        .expect("authenticator assertion");
    h.client
        .post(format!("{}/account/passkeys/login/finish", h.base))
        .form(&[
            ("handle", begin["handle"].as_str().expect("handle")),
            (
                "credential",
                &serde_json::to_string(&assertion).expect("assertion json"),
            ),
        ])
        .send()
        .await
        .expect("login finish")
}

#[tokio::test]
async fn a_passkey_alone_opens_no_account_session_under_a_policy() {
    let h = harness().await;
    let mut key = WebauthnAuthenticator::new(SoftPasskey::new(true));
    register_passkey(&h, &mut key).await;

    // No policy: a passkey account login opens a session, as before.
    let open = passkey_account_login(&h, &mut key).await;
    assert_eq!(open.status(), reqwest::StatusCode::OK);
    assert!(open.headers().get(reqwest::header::SET_COOKIE).is_some());

    // With a policy, the same login is refused and sets no cookie.
    set_policy(&h, "provider:devtoday-local:drew", "any-passkey");
    let refused = passkey_account_login(&h, &mut key).await;
    assert_eq!(refused.status(), reqwest::StatusCode::FORBIDDEN);
    assert!(refused.headers().get(reqwest::header::SET_COOKIE).is_none());
    assert!(audit_events(&h).contains(&"factor_policy_requires_second_factor".to_string()));

    // The two-factor sign-in still opens the account session.
    let full = two_factor_sign_in(&h, &mut key).await;
    assert_eq!(full.status(), reqwest::StatusCode::FOUND);
    assert!(full.headers().get(reqwest::header::SET_COOKIE).is_some());
}
