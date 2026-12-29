//! Passkey binding + attachment surface tests (#17188, slice 2
//! of #13973): the `/account/passkeys` HTTP surface over an
//! established account session.
//!
//! Oracles: #13973 §5 slice 2's acceptance shapes, driven end to
//! end over HTTP with the maintained software authenticator —
//! a passkey registered from a session established via Google
//! binds to that sign-in path by default and starts attached to
//! it; the explicit standalone choice binds to the account only;
//! attach grows the attachment set to two providers and detach
//! shrinks it back; list / rename / revoke act on the session's
//! own credentials only — another account's session gets the
//! same 404 as a credential that does not exist, and no session
//! at all is a 401.

use idp_provider::audit::AuditLog;
use idp_provider::flow::FlowState;
use idp_provider::identities::IdentityStore;
use idp_provider::registry::{Account, Identity, ProviderConfig};
use idp_provider::signing::TokenSigner;
use idp_provider::{Config, Jwk, Jwks, b64url, build_app_with_flow};
use rand_core::OsRng;
use rsa::traits::PublicKeyParts;
use rsa::{RsaPrivateKey, RsaPublicKey};
use std::path::PathBuf;
use std::sync::Arc;
use url::Url;
use webauthn_authenticator_rs::{WebauthnAuthenticator, softpasskey::SoftPasskey};
use webauthn_rs::prelude::CreationChallengeResponse;

const ISSUER: &str = "http://localhost:8911";
const GOOGLE_SUB: &str = "drew-google-sub";

struct Harness {
    base: String,
    client: reqwest::Client,
    flow: Arc<FlowState>,
}

async fn harness() -> Harness {
    let mut rng = OsRng;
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
    let registry = ProviderConfig {
        saml_sps: vec![],
        account: Account {
            account_id: "drew".to_string(),
            display_name: "Drew".to_string(),
            email: Some("owner@example.test".to_string()),
            roles: vec!["owner".to_string()],
            identities: vec![Identity {
                provider: "google".to_string(),
                subject: GOOGLE_SUB.to_string(),
            }],
            local_credential_hash: String::new(),
        },
        allowlist: vec![format!("google:{GOOGLE_SUB}")],
        clients: vec![],
        doors: vec![],
        audit_db_path: None,
        identity_db_path: None,
    };
    let audit = Arc::new(AuditLog::open(None).expect("audit"));
    let identities = Arc::new(IdentityStore::open(None).expect("identity store"));
    let flow = Arc::new(FlowState::new(
        registry,
        TokenSigner::new(provider_key, kid),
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
    }
}

fn session_cookie(h: &Harness, account_id: &str, identity_key: &str) -> String {
    let token = h
        .flow
        .sessions
        .create(account_id, identity_key)
        .expect("session");
    format!("__Host-idp_account_session={token}")
}

/// Register one passkey through the HTTP ceremony and return the
/// stored row as the finish endpoint reported it.
async fn register_via_surface(
    h: &Harness,
    cookie: &str,
    auth: &mut WebauthnAuthenticator<SoftPasskey>,
    name: &str,
    standalone: bool,
) -> serde_json::Value {
    let begin = h
        .client
        .post(format!("{}/account/passkeys/register/begin", h.base))
        .header(reqwest::header::COOKIE, cookie)
        .send()
        .await
        .expect("begin request");
    assert_eq!(begin.status(), reqwest::StatusCode::OK);
    let begin: serde_json::Value = begin.json().await.expect("begin json");
    let handle = begin["handle"].as_str().expect("handle").to_string();
    let ccr: CreationChallengeResponse =
        serde_json::from_value(begin["creation_challenge"].clone()).expect("ccr");
    let response = auth
        .do_registration(Url::parse(ISSUER).expect("origin"), ccr)
        .expect("authenticator registration");
    let mut form = vec![
        ("handle", handle),
        ("name", name.to_string()),
        (
            "credential",
            serde_json::to_string(&response).expect("credential json"),
        ),
    ];
    if standalone {
        form.push(("standalone", "true".to_string()));
    }
    let finish = h
        .client
        .post(format!("{}/account/passkeys/register/finish", h.base))
        .header(reqwest::header::COOKIE, cookie)
        .form(&form)
        .send()
        .await
        .expect("finish request");
    assert_eq!(finish.status(), reqwest::StatusCode::OK);
    finish.json().await.expect("finish json")
}

async fn act(h: &Harness, cookie: &str, path: &str, form: &[(&str, &str)]) -> reqwest::Response {
    h.client
        .post(format!("{}{path}", h.base))
        .header(reqwest::header::COOKIE, cookie)
        .form(&form)
        .send()
        .await
        .expect("act request")
}

#[tokio::test]
async fn passkey_surface_binding_and_attachment_shapes() {
    let h = harness().await;
    let cookie = session_cookie(&h, "drew", &format!("google:{GOOGLE_SUB}"));
    let mut auth = WebauthnAuthenticator::new(SoftPasskey::new(true));

    // No session at all: the surface denies.
    let denied = h
        .client
        .get(format!("{}/account/passkeys", h.base))
        .send()
        .await
        .expect("list request");
    assert_eq!(denied.status(), reqwest::StatusCode::UNAUTHORIZED);

    // Default binding: the session's sign-in path (Google),
    // attached to that provider from registration.
    let row = register_via_surface(&h, &cookie, &mut auth, "laptop key", false).await;
    let cred_id = row["credential_id"].as_str().expect("cred id").to_string();
    assert_eq!(row["binding"], "path");
    assert_eq!(row["bound_provider"], "google");
    assert_eq!(row["bound_subject"], GOOGLE_SUB);
    assert_eq!(row["providers"], serde_json::json!(["google"]));
    assert_eq!(row["status"], "active");

    // The explicit distinct choice: standalone, attached nowhere.
    let solo = register_via_surface(&h, &cookie, &mut auth, "distinct key", true).await;
    assert_eq!(solo["binding"], "standalone");
    assert_eq!(solo["bound_provider"], serde_json::Value::Null);
    assert_eq!(solo["providers"], serde_json::json!([]));

    // Attach a second provider, then detach it again.
    let resp = act(
        &h,
        &cookie,
        "/account/passkeys/attach",
        &[("credential_id", &cred_id), ("provider", "microsoft")],
    )
    .await;
    assert_eq!(resp.status(), reqwest::StatusCode::OK);
    let row: serde_json::Value = resp.json().await.expect("attach json");
    assert_eq!(row["providers"], serde_json::json!(["google", "microsoft"]));

    let resp = act(
        &h,
        &cookie,
        "/account/passkeys/detach",
        &[("credential_id", &cred_id), ("provider", "microsoft")],
    )
    .await;
    assert_eq!(resp.status(), reqwest::StatusCode::OK);
    let row: serde_json::Value = resp.json().await.expect("detach json");
    assert_eq!(row["providers"], serde_json::json!(["google"]));

    // Rename and revoke through the surface.
    let resp = act(
        &h,
        &cookie,
        "/account/passkeys/rename",
        &[("credential_id", &cred_id), ("name", "work laptop key")],
    )
    .await;
    assert_eq!(resp.status(), reqwest::StatusCode::OK);
    let row: serde_json::Value = resp.json().await.expect("rename json");
    assert_eq!(row["name"], "work laptop key");

    let solo_id = solo["credential_id"].as_str().expect("solo id").to_string();
    let resp = act(
        &h,
        &cookie,
        "/account/passkeys/revoke",
        &[("credential_id", &solo_id)],
    )
    .await;
    assert_eq!(resp.status(), reqwest::StatusCode::OK);
    let row: serde_json::Value = resp.json().await.expect("revoke json");
    assert_eq!(row["status"], "revoked");

    // The listing shows both of the account's passkeys.
    let list = h
        .client
        .get(format!("{}/account/passkeys", h.base))
        .header(reqwest::header::COOKIE, &cookie)
        .send()
        .await
        .expect("list request");
    assert_eq!(list.status(), reqwest::StatusCode::OK);
    let list: serde_json::Value = list.json().await.expect("list json");
    assert_eq!(list["passkeys"].as_array().expect("rows").len(), 2);

    // Another account's session: the listing is empty and the
    // owner's credential is a 404, exactly as if it did not exist.
    let foreign = session_cookie(&h, "mallory", "google:mallory-sub");
    let list = h
        .client
        .get(format!("{}/account/passkeys", h.base))
        .header(reqwest::header::COOKIE, &foreign)
        .send()
        .await
        .expect("foreign list request");
    let list: serde_json::Value = list.json().await.expect("foreign list json");
    assert_eq!(list["passkeys"].as_array().expect("rows").len(), 0);

    let resp = act(
        &h,
        &foreign,
        "/account/passkeys/revoke",
        &[("credential_id", &cred_id)],
    )
    .await;
    assert_eq!(resp.status(), reqwest::StatusCode::NOT_FOUND);

    // The whole surface run is in the append-only history, in
    // order, under the established-session actor.
    let stored_events = h.flow.passkeys.store().events().expect("events");
    let events: Vec<&str> = stored_events.iter().map(|e| e.event.as_str()).collect();
    assert_eq!(
        events,
        vec![
            "passkey_register",
            "passkey_register",
            "passkey_attach",
            "passkey_detach",
            "passkey_rename",
            "passkey_revoke",
        ]
    );
}
