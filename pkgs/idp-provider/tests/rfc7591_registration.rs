//! RFC 7591 (OAuth 2.0 Dynamic Client Registration) conformance
//! tests (#24888): the registration surface must —
//!
//! - expose NO dynamic registration endpoint: a client can never
//!   be registered by presenting an Initial Access Token, a
//!   software_statement, or anything else over HTTP. Registration
//!   is exclusively the operator-reviewed static provider config
//!   (`ProviderConfig::load`), so the RFC 7591 §3 endpoint
//!   protections hold by construction — there is no endpoint to
//!   protect, and the discovery document advertises none;
//! - give `software_statement` / Initial Access Token material NO
//!   precedence over the operator's unsigned config fields: such
//!   fields are not part of the config schema, are never retained,
//!   and a redirect_uri named only inside a statement payload is
//!   not honoured (RFC 7591 §2: a software statement's claims may
//!   only assert metadata the authorization server chooses to
//!   trust — this provider trusts none of it);
//! - bound registration lifetimes by the config alone: a client
//!   exists exactly while the operator's config lists it. There
//!   is no issued registration credential, no `client_id_issued_at`
//!   / expiry, and removing the config entry removes the client.
//!
//! Oracle: RFC 7591 §2 (client metadata, software_statement),
//! §3 (client registration endpoint, initial access tokens).
//! Positive controls (the statically registered client completes
//! the code flow; its configured redirect_uri is accepted) prove
//! the refusals are properties of the registration shapes, not of
//! the harness.

use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use idp_provider::audit::AuditLog;
use idp_provider::flow::FlowState;
use idp_provider::identities::IdentityStore;
use idp_provider::registry::{
    Account, Client, Identity, ProviderConfig, random_b64url, url_encode,
};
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
/// A redirect URI that appears ONLY inside the fake
/// software_statement payload in the config-precedence test.
const STATEMENT_ONLY_URI: &str = "http://127.0.0.1:9999/statement-callback";
const OWNER_CREDENTIAL: &str = "test-owner-credential";
const KID: &str = "test-kid";
const VERIFIER: &str = "rfc7591-test-verifier-0123456789-abcdefghij";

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

fn provider_with(clients: Vec<Client>) -> axum::Router {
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
        clients,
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

fn provider() -> axum::Router {
    provider_with(vec![Client {
        binding_ids: Default::default(),
        client_id: CLIENT_ID.to_string(),
        name: "Test RP".to_string(),
        redirect_uris: vec![REDIRECT_URI.to_string()],
    }])
}

fn form_body(pairs: &[(&str, &str)]) -> String {
    pairs
        .iter()
        .map(|(k, v)| format!("{}={}", url_encode(k), url_encode(v)))
        .collect::<Vec<_>>()
        .join("&")
}

async fn send(app: &axum::Router, req: Request<Body>) -> (StatusCode, serde_json::Value, String) {
    let resp = app.clone().oneshot(req).await.unwrap();
    let status = resp.status();
    let bytes = axum::body::to_bytes(resp.into_body(), usize::MAX)
        .await
        .unwrap();
    let text = String::from_utf8_lossy(&bytes).into_owned();
    let body = serde_json::from_str(&text).unwrap_or(serde_json::Value::Null);
    (status, body, text)
}

async fn post_json(
    app: &axum::Router,
    uri: &str,
    authorization: Option<&str>,
    payload: serde_json::Value,
) -> (StatusCode, serde_json::Value, String) {
    let mut builder = Request::builder()
        .method("POST")
        .uri(uri)
        .header(header::CONTENT_TYPE, "application/json");
    if let Some(auth) = authorization {
        builder = builder.header(header::AUTHORIZATION, auth);
    }
    send(app, builder.body(Body::from(payload.to_string())).unwrap()).await
}

async fn authorize(
    app: &axum::Router,
    client_id: &str,
    redirect_uri: &str,
) -> (StatusCode, serde_json::Value, Option<String>) {
    let challenge = b64url(&Sha256::digest(VERIFIER.as_bytes()));
    let pairs = [
        ("response_type", "code"),
        ("client_id", client_id),
        ("redirect_uri", redirect_uri),
        ("scope", "openid"),
        ("state", "rfc7591-test"),
        ("nonce", "rfc7591-test"),
        ("login_id", "drew"),
        ("credential", OWNER_CREDENTIAL),
        ("code_challenge", challenge.as_str()),
        ("code_challenge_method", "S256"),
    ];
    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/authorize")
                .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
                .body(Body::from(form_body(&pairs)))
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

/// Write a provider config JSON document to a fresh temp file and
/// load it through the operator's real config path.
fn load_config(document: serde_json::Value) -> ProviderConfig {
    let path = std::env::temp_dir().join(format!("idp-rfc7591-{}.json", random_b64url(12)));
    std::fs::write(&path, document.to_string()).unwrap();
    let result = ProviderConfig::load(&path);
    let _ = std::fs::remove_file(&path);
    result.expect("config loads")
}

fn base_config(clients: serde_json::Value) -> serde_json::Value {
    serde_json::json!({
        "account": {
            "account_id": "drew",
            "display_name": "Drew",
            "roles": ["owner"],
            "identities": [{"provider": "devtoday-local", "subject": "drew"}],
            "local_credential_hash": ""
        },
        "allowlist": ["devtoday-local:drew"],
        "clients": clients
    })
}

#[tokio::test]
async fn no_dynamic_registration_endpoint_is_routed() {
    let app = provider();
    // An RFC 7591 §3.1 registration request body, complete with the
    // metadata an attacker would want registered.
    let registration_request = serde_json::json!({
        "redirect_uris": ["http://127.0.0.1:9999/callback"],
        "client_name": "attacker-registered",
        "grant_types": ["authorization_code"],
        "response_types": ["code"],
        "software_statement": "eyJhbGciOiJub25lIn0.eyJpc3MiOiJhdHRhY2tlciJ9."
    });
    for path in [
        "/register",
        "/connect/register",
        "/oauth/register",
        "/oauth2/register",
        "/registration",
        "/clients",
    ] {
        // With a (forged) Initial Access Token, as RFC 7591 §3.2.1
        // deployments would require...
        let (status, _, _) = post_json(
            &app,
            path,
            Some("Bearer forged-initial-access-token"),
            registration_request.clone(),
        )
        .await;
        assert_eq!(status, StatusCode::NOT_FOUND, "POST {path} with IAT");
        // ...and with no credential at all.
        let (status, _, _) = post_json(&app, path, None, registration_request.clone()).await;
        assert_eq!(status, StatusCode::NOT_FOUND, "POST {path} unauthenticated");
    }

    // Nothing was registered as a side effect: the metadata above
    // named no client_id the provider honours, and the registered
    // set is still exactly the operator's one client — an authorize
    // request for any other client_id is refused as unknown.
    let (status, body, _) = authorize(&app, "attacker-registered", REDIRECT_URI).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["error"], "invalid_client");
}

#[tokio::test]
async fn discovery_advertises_no_registration_endpoint() {
    let app = provider();
    let (status, body, text) = send(
        &app,
        Request::builder()
            .method("GET")
            .uri("/.well-known/openid-configuration")
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(
        body.get("registration_endpoint").is_none(),
        "discovery must not advertise a registration endpoint: {body}"
    );
    assert!(
        !text.contains("register"),
        "discovery document mentions registration: {text}"
    );
    // Positive control: the endpoints that DO exist are advertised.
    assert_eq!(
        body["authorization_endpoint"],
        format!("{ISSUER}/authorize")
    );
    assert_eq!(body["token_endpoint"], format!("{ISSUER}/token"));
}

#[tokio::test]
async fn statement_and_token_fields_have_no_precedence_over_config() {
    // The operator's config entry for CLIENT_ID, carrying a forged
    // software_statement whose payload asserts a DIFFERENT
    // redirect_uri, plus initial-access-token and lifetime fields.
    // None of these are in the config schema.
    let statement_payload = b64url(
        serde_json::json!({
            "iss": "untrusted-issuer",
            "redirect_uris": [STATEMENT_ONLY_URI],
            "client_name": "Statement Name"
        })
        .to_string()
        .as_bytes(),
    );
    let software_statement = format!("eyJhbGciOiJub25lIn0.{statement_payload}.");
    let mut document = base_config(serde_json::json!([{
        "client_id": CLIENT_ID,
        "name": "Test RP",
        "redirect_uris": [REDIRECT_URI],
        "software_statement": software_statement,
        "initial_access_token": "forged-initial-access-token",
        "client_id_issued_at": 1,
        "client_secret_expires_at": 1
    }]));
    // A "client" mentioned only inside a top-level statement field.
    document["software_statement"] =
        serde_json::json!(format!("ghost-client redirect_uris {STATEMENT_ONLY_URI}"));
    let config = load_config(document);

    // The statement/token/lifetime fields registered nothing extra
    // and were not retained: the loaded client is exactly the
    // operator's unsigned entry.
    let client = config
        .client(CLIENT_ID)
        .expect("operator-registered client loads");
    assert_eq!(client.redirect_uris, vec![REDIRECT_URI.to_string()]);
    assert!(config.client("ghost-client").is_none());

    // Precedence, behaviourally: the statement-asserted redirect
    // URI is refused; only the configured one is honoured.
    let app = provider_with(config.clients.clone());
    let (status, body, _) = authorize(&app, CLIENT_ID, STATEMENT_ONLY_URI).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["error"], "invalid_request");
    let (status, _, location) = authorize(&app, CLIENT_ID, REDIRECT_URI).await;
    assert_eq!(status, StatusCode::FOUND, "configured redirect_uri works");
    assert!(location.expect("code redirect").contains("code="));
}

#[tokio::test]
async fn registration_lifetime_is_the_config_listing_alone() {
    // Listed in the operator config: the client authorizes.
    let listed = load_config(base_config(serde_json::json!([{
        "client_id": CLIENT_ID,
        "name": "Test RP",
        "redirect_uris": [REDIRECT_URI]
    }])));
    let app = provider_with(listed.clients.clone());
    let (status, _, location) = authorize(&app, CLIENT_ID, REDIRECT_URI).await;
    assert_eq!(status, StatusCode::FOUND);
    assert!(location.expect("code redirect").contains("code="));

    // The same deployment with the entry removed (the operator's
    // revocation act — there is no protocol-level expiry to wait
    // for and no issued credential that could outlive it): the
    // client is immediately and entirely unknown.
    let removed = load_config(base_config(serde_json::json!([])));
    assert!(removed.client(CLIENT_ID).is_none());
    let app = provider_with(removed.clients.clone());
    let (status, body, _) = authorize(&app, CLIENT_ID, REDIRECT_URI).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["error"], "invalid_client");
}
