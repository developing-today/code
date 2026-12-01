//! Passkey session establishment tests (#18178, slice 3 of
//! #13973).
//!
//! Oracles: #13973 §5 slice 3's acceptance, run against the
//! maintained software authenticator (`SoftPasskey`) — a
//! standalone passkey alone reaches the account session; a
//! path-bound passkey reaches sessions for exactly its attached
//! providers and no others; a scope denial is audited in the
//! store's append-only history. The surface test drives the
//! same shapes over HTTP: the login finish mints the shared
//! account session (same store, same cookie) with the scoped
//! identity, without any prior session existing.

use idp_provider::passkeys::{
    BINDING_PATH, BINDING_STANDALONE, PasskeyRow, PasskeyService, PasskeyStore,
};
use url::Url;
use webauthn_authenticator_rs::{WebauthnAuthenticator, softpasskey::SoftPasskey};

const RP_ID: &str = "localhost";
const ORIGIN: &str = "http://localhost:8911";
const ACCOUNT: &str = "acct-owner";
const ACTOR: &str = "passkey-login";

fn service() -> PasskeyService {
    PasskeyService::new(
        RP_ID,
        ORIGIN,
        "Fleet IdP",
        PasskeyStore::open(None).expect("in-memory passkey store"),
    )
    .expect("passkey service")
}

fn authenticator() -> WebauthnAuthenticator<SoftPasskey> {
    WebauthnAuthenticator::new(SoftPasskey::new(true))
}

fn origin() -> Url {
    Url::parse(ORIGIN).expect("origin url")
}

/// Register one passkey for the account through the full
/// ceremony and return its credential id.
fn register(
    svc: &PasskeyService,
    auth: &mut WebauthnAuthenticator<SoftPasskey>,
    name: &str,
    binding: &str,
) -> String {
    let (ccr, state) = svc
        .begin_registration(ACCOUNT, "owner@example.com", "Owner")
        .expect("begin registration");
    let response = auth
        .do_registration(origin(), ccr)
        .expect("authenticator registration");
    let (provider, subject) = if binding == BINDING_PATH {
        (Some("google"), Some("google-subject-1"))
    } else {
        (None, None)
    };
    svc.finish_registration(
        ACCOUNT, &state, &response, name, binding, provider, subject, ACTOR,
    )
    .expect("finish registration")
    .credential_id
}

/// One full assertion ceremony against the account's active
/// credentials, finished for session establishment under
/// `provider`.
fn attempt(
    svc: &PasskeyService,
    auth: &mut WebauthnAuthenticator<SoftPasskey>,
    provider: Option<&str>,
) -> Result<(PasskeyRow, String), String> {
    let (rcr, state) = svc.begin_authentication(ACCOUNT).expect("begin auth");
    let assertion = auth
        .do_authentication(origin(), rcr)
        .expect("authenticator assertion");
    svc.finish_authentication_for_session(&state, &assertion, provider, ACTOR)
}

#[test]
fn standalone_passkey_alone_establishes_the_account_session() {
    // Oracle: #13973 §5.3 — a standalone passkey alone reaches
    // the account session; no sign-in path is involved.
    let svc = service();
    let mut auth = authenticator();
    let cred_id = register(&svc, &mut auth, "distinct key", BINDING_STANDALONE);

    let (row, identity_key) = attempt(&svc, &mut auth, None).expect("standalone establishes");
    assert_eq!(row.credential_id, cred_id);
    assert_eq!(row.account_id, ACCOUNT);
    assert_eq!(identity_key, format!("passkey:{cred_id}"));

    // Naming a path changes nothing: the standalone binding is
    // to the account only.
    let (_row, identity_key) =
        attempt(&svc, &mut auth, Some("google")).expect("standalone ignores the path");
    assert_eq!(identity_key, format!("passkey:{cred_id}"));

    let events = svc.store().events().expect("events");
    let names: Vec<&str> = events.iter().map(|e| e.event.as_str()).collect();
    assert_eq!(
        names,
        vec!["passkey_register", "passkey_auth", "passkey_auth"]
    );
}

#[test]
fn path_bound_passkey_reaches_exactly_its_attached_providers() {
    // Oracle: #13973 §5.3 — a path-bound passkey reaches
    // sessions for exactly its attached providers and no
    // others; denials are audited.
    let svc = service();
    let mut auth = authenticator();
    let cred_id = register(&svc, &mut auth, "laptop key", BINDING_PATH);
    // Registered path-bound to google; attach a second provider.
    assert!(
        svc.store()
            .attach_provider(&cred_id, "github", ACTOR)
            .expect("attach github")
    );

    let (_row, identity_key) =
        attempt(&svc, &mut auth, Some("google")).expect("bound provider establishes");
    assert_eq!(identity_key, format!("google:passkey:{cred_id}"));

    let (_row, identity_key) =
        attempt(&svc, &mut auth, Some("github")).expect("attached provider establishes");
    assert_eq!(identity_key, format!("github:passkey:{cred_id}"));

    // A provider the credential is not attached to: denied,
    // even though the assertion itself verifies.
    let err = attempt(&svc, &mut auth, Some("microsoft"))
        .expect_err("unattached provider must be denied");
    assert!(
        err.contains("not attached to provider microsoft"),
        "unexpected denial: {err}"
    );
    let events = svc.store().events().expect("events");
    assert_eq!(events.last().unwrap().event, "passkey_auth_denied");

    // No path at all: a path-bound credential cannot establish.
    let err = attempt(&svc, &mut auth, None).expect_err("path-bound needs its path");
    assert!(err.contains("path-bound"), "unexpected denial: {err}");
    let events = svc.store().events().expect("events");
    assert_eq!(events.last().unwrap().event, "passkey_auth_denied");
}

#[test]
fn revoked_passkey_establishes_no_session() {
    // Oracle: #13973 §4 — revocation is immediate; a revoked
    // credential's assertions are denied with an audit record.
    let svc = service();
    let mut auth = authenticator();
    let cred_id = register(&svc, &mut auth, "key", BINDING_STANDALONE);

    let (rcr, state) = svc.begin_authentication(ACCOUNT).expect("begin auth");
    let assertion = auth
        .do_authentication(origin(), rcr)
        .expect("authenticator assertion");
    assert!(svc.store().revoke(&cred_id, ACTOR).expect("revoke"));

    let err = svc
        .finish_authentication_for_session(&state, &assertion, None, ACTOR)
        .expect_err("revoked credential must be denied");
    assert!(err.contains("revoked"), "unexpected denial: {err}");
    let events = svc.store().events().expect("events");
    assert_eq!(events.last().unwrap().event, "passkey_auth_denied");
}

#[cfg(test)]
mod surface {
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
    use webauthn_rs::prelude::{CreationChallengeResponse, RequestChallengeResponse};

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

    #[tokio::test]
    async fn passkey_login_mints_the_account_session() {
        // Oracle: #13973 §5.3 over HTTP — a standalone passkey
        // assertion, presented with no session at all, mints
        // the shared account session (cookie + store entry)
        // bound to the passkey's account and scoped identity.
        let h = harness().await;
        let mut auth = WebauthnAuthenticator::new(SoftPasskey::new(true));

        // Register a standalone passkey from a door-established
        // session (the slice-2 surface).
        let session_token = h
            .flow
            .sessions
            .create("drew", &format!("google:{GOOGLE_SUB}"))
            .expect("session");
        let cookie = format!("idp_account_session={session_token}");
        let begin = h
            .client
            .post(format!("{}/account/passkeys/register/begin", h.base))
            .header(reqwest::header::COOKIE, &cookie)
            .send()
            .await
            .expect("register begin");
        assert_eq!(begin.status(), reqwest::StatusCode::OK);
        let begin: serde_json::Value = begin.json().await.expect("begin json");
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
                ("name", "distinct key"),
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
        let cred_id = row["credential_id"]
            .as_str()
            .expect("cred id")
            .to_string();

        // An account with no active passkey cannot begin a
        // login (and the answer does not distinguish it from
        // an unknown account).
        let denied = h
            .client
            .post(format!("{}/account/passkeys/login/begin", h.base))
            .form(&[("account_id", "mallory")])
            .send()
            .await
            .expect("login begin for passkey-less account");
        assert_eq!(denied.status(), reqwest::StatusCode::BAD_REQUEST);

        // Login with NO session cookie: begin, assert, finish.
        let begin = h
            .client
            .post(format!("{}/account/passkeys/login/begin", h.base))
            .form(&[("account_id", "drew")])
            .send()
            .await
            .expect("login begin");
        assert_eq!(begin.status(), reqwest::StatusCode::OK);
        let begin: serde_json::Value = begin.json().await.expect("login begin json");
        let rcr: RequestChallengeResponse =
            serde_json::from_value(begin["request_challenge"].clone()).expect("rcr");
        let assertion = auth
            .do_authentication(Url::parse(ISSUER).expect("origin"), rcr)
            .expect("authenticator assertion");
        let finish = h
            .client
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
            .expect("login finish");
        assert_eq!(finish.status(), reqwest::StatusCode::OK);
        let set_cookie = finish
            .headers()
            .get(reqwest::header::SET_COOKIE)
            .expect("session cookie set")
            .to_str()
            .expect("cookie text")
            .to_string();
        assert!(set_cookie.starts_with("idp_account_session="));
        let token = set_cookie
            .split(';')
            .next()
            .expect("cookie pair")
            .split('=')
            .nth(1)
            .expect("token")
            .to_string();
        let body: serde_json::Value = finish.json().await.expect("login body");
        assert_eq!(body["account_id"], "drew");
        assert_eq!(body["identity_key"], format!("passkey:{cred_id}"));

        // The minted session is the shared store's: it resolves
        // to the passkey's account under the scoped identity.
        let session = h.flow.sessions.get(&token).expect("session resolves");
        assert_eq!(session.account_id, "drew");
        assert_eq!(session.identity_key, format!("passkey:{cred_id}"));
    }
}
