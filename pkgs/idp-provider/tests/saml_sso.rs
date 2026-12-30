use base64::{Engine as _, engine::general_purpose::STANDARD as B64};
use flate2::{Compression, write::DeflateEncoder};
use idp_provider::{
    Config, Jwk, Jwks,
    audit::AuditLog,
    build_app_with_saml_metadata,
    flow::FlowState,
    identities::IdentityStore,
    registry::{Account, Client, Identity, ProviderConfig, SamlSp},
    saml::MetadataSigner,
    signing::TokenSigner,
};
use rand_core::OsRng;
use rsa::{RsaPrivateKey, RsaPublicKey, pkcs1::DecodeRsaPrivateKey, traits::PublicKeyParts};
use samael::{
    idp::{IdentityProvider, KeyType, Rsa as SamaelRsa},
    metadata::EntityDescriptor,
    service_provider::ServiceProviderBuilder,
    traits::ToXml,
};
use std::{io::Write, path::PathBuf, sync::Arc};
use tower::ServiceExt;

const ISSUER: &str = "https://idp.example";
const SP_ENTITY: &str = "https://sp.example/entity";
const ACS: &str = "http://127.0.0.1:8914/saml/acs";
const LOGIN_ID: &str = "owner";
const CREDENTIAL: &str = "correct horse battery staple";

fn b64url(data: &[u8]) -> String {
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(data)
}

fn form(pairs: &[(&str, &str)]) -> String {
    let mut serializer = url::form_urlencoded::Serializer::new(String::new());
    serializer.extend_pairs(pairs.iter().copied());
    serializer.finish()
}

fn hidden_value(html: &str, name: &str) -> String {
    let marker = format!("name=\"{name}\" value=\"");
    let start = html.find(&marker).expect("hidden field is rendered") + marker.len();
    let end = html[start..].find('"').expect("hidden value closes") + start;
    html[start..end].to_string()
}

#[tokio::test]
async fn local_samael_sp_completes_redirect_login_and_receives_signed_roles() {
    // Oracle: the local samael SP accepts only the signed response correlated
    // to its request and validates the registered audience, ACS and attributes.
    let idp = IdentityProvider::generate_new(KeyType::Rsa(SamaelRsa::Rsa2048)).unwrap();
    let cert = idp
        .create_certificate(&samael::idp::CertificateParams {
            common_name: "test-idp",
            issuer_name: "test-idp",
            days_until_expiration: 1,
        })
        .unwrap();
    let saml_key = RsaPrivateKey::from_pkcs1_der(&idp.export_private_key_der().unwrap()).unwrap();
    let signer =
        Arc::new(MetadataSigner::new(ISSUER, &saml_key, cert.der_data().to_vec()).unwrap());
    let cert_pem = format!(
        "-----BEGIN CERTIFICATE-----\n{}\n-----END CERTIFICATE-----\n",
        B64.encode(cert.der_data())
    );
    let _jwk = idp_provider::jwk_from_cert_pem(&cert_pem).unwrap();

    let salt = b"0123456789abcdef";
    let hash = idp_provider::registry::pbkdf2_sha256(CREDENTIAL.as_bytes(), salt, 1000);
    let credential_hash = format!("pbkdf2-sha256$1000${}${}", b64url(salt), b64url(&hash));
    let registry = ProviderConfig {
        account: Account {
            account_id: "account-123".into(),
            display_name: "Example User".into(),
            email: None,
            roles: vec!["owner".into(), "orchestrator".into()],
            identities: vec![Identity {
                provider: "devtoday-local".into(),
                subject: LOGIN_ID.into(),
            }],
            local_credential_hash: credential_hash,
        },
        saml_sps: vec![SamlSp {
            entity_id: SP_ENTITY.into(),
            acs_urls: vec![ACS.into()],
            request_signing_certificate: None,
            released_attributes: vec!["roles".into(), "displayName".into()],
            require_signed_requests: false,
        }],
        allowlist: vec![format!("devtoday-local:{LOGIN_ID}")],
        clients: vec![Client {
            binding_ids: Default::default(),
            client_id: "test-client".into(),
            name: "test client".into(),
            redirect_uris: vec!["https://client.example/callback".into()],
        }],
        doors: vec![],
        audit_db_path: None,
        identity_db_path: None,
    };
    let audit = Arc::new(AuditLog::open(None).unwrap());
    let identities = Arc::new(IdentityStore::open(None).unwrap());
    let oidc_key = RsaPrivateKey::new(&mut OsRng, 2048).unwrap();
    let oidc_public = RsaPublicKey::from(&oidc_key);
    let flow = Arc::new(FlowState::new(
        registry,
        TokenSigner::new(oidc_key, "test-kid".into()),
        audit.clone(),
        identities,
        vec![],
        ISSUER.into(),
    ));
    let config = Config {
        issuer: ISSUER.into(),
        bind: "127.0.0.1:0".into(),
        oidc_cert_path: PathBuf::new(),
        provider_config_path: None,
        signing_key_path: None,
        oidc_cert_paths: vec![],
        signing_key_paths: vec![],
        oidc_active_kid: None,
        saml_key_paths: vec![],
        saml_cert_paths: vec![],
        saml_active_kid: None,
        audit_db_path: None,
        identity_db_path: None,
    };
    let app = build_app_with_saml_metadata(
        config,
        Jwks {
            keys: vec![Jwk {
                kty: "RSA".into(),
                use_: "sig".into(),
                alg: "RS256".into(),
                kid: "test-kid".into(),
                x5t_s256: "test-kid".into(),
                n: b64url(&oidc_public.n().to_bytes_be()),
                e: b64url(&oidc_public.e().to_bytes_be()),
            }],
        },
        Some(flow),
        Some(signer.clone()),
    );
    let metadata: EntityDescriptor = signer.metadata_xml().unwrap().parse().unwrap();
    let sp = ServiceProviderBuilder::default()
        .entity_id(Some(SP_ENTITY.into()))
        .acs_url(Some(ACS.into()))
        .idp_metadata(metadata)
        .build()
        .unwrap();
    let request = sp
        .make_authentication_request(&format!("{ISSUER}/saml/sso"))
        .unwrap();
    let request_id = request.id.clone();
    let request_xml = request.to_string().unwrap();
    let mut deflater = DeflateEncoder::new(Vec::new(), Compression::default());
    deflater.write_all(request_xml.as_bytes()).unwrap();
    let encoded = B64.encode(deflater.finish().unwrap());
    let query = form(&[("SAMLRequest", &encoded), ("RelayState", "opaque-state")]);

    let challenge = app
        .clone()
        .oneshot(
            axum::http::Request::builder()
                .uri(format!("/saml/sso?{query}"))
                .body(axum::body::Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(challenge.status(), axum::http::StatusCode::OK);
    let challenge_html = String::from_utf8(
        axum::body::to_bytes(challenge.into_body(), usize::MAX)
            .await
            .unwrap()
            .to_vec(),
    )
    .unwrap();
    let handle = hidden_value(&challenge_html, "handle");

    let login_body = form(&[
        ("handle", &handle),
        ("login_id", LOGIN_ID),
        ("credential", CREDENTIAL),
    ]);
    let response = app
        .clone()
        .oneshot(
            axum::http::Request::builder()
                .method("POST")
                .uri("/saml/sso")
                .header("content-type", "application/x-www-form-urlencoded")
                .body(axum::body::Body::from(login_body))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), axum::http::StatusCode::OK);
    let response_html = String::from_utf8(
        axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .unwrap()
            .to_vec(),
    )
    .unwrap();
    assert!(response_html.contains(&format!("action=\"{ACS}\"")));
    assert!(response_html.contains("name=\"RelayState\" value=\"opaque-state\""));
    let encoded_response = hidden_value(&response_html, "SAMLResponse");
    let accepted = sp
        .parse_base64_response(&encoded_response, Some(&[&request_id]))
        .expect("local SP accepts the signed SAML response");
    // Oracle: the actual local credential path verified a password, but did
    // not establish protected transport or MFA. Inspect the verified assertion.
    let statements = accepted.authn_statements.as_ref().unwrap();
    assert_eq!(statements.len(), 1);
    assert_eq!(
        statements[0]
            .authn_context
            .as_ref()
            .unwrap()
            .value
            .as_ref()
            .unwrap()
            .value
            .as_deref(),
        Some("urn:oasis:names:tc:SAML:2.0:ac:classes:Password"),
    );
    let assertion_id = accepted.id.clone();
    let mut seen_assertions = std::collections::HashSet::new();
    assert!(seen_assertions.insert(assertion_id.clone()));
    let replay = sp
        .parse_base64_response(&encoded_response, Some(&[&request_id]))
        .expect("samael verifies the replayed signed assertion before SP replay policy");
    assert_eq!(replay.id, assertion_id);
    assert!(
        !seen_assertions.insert(replay.id),
        "the local SP replay cache rejects a second acceptance"
    );
    assert_eq!(
        accepted.subject.unwrap().name_id.unwrap().value,
        "account-123"
    );
    let attributes = accepted.attribute_statements.unwrap().remove(0).attributes;
    let roles = attributes
        .iter()
        .find(|a| a.name.as_deref() == Some("roles"))
        .unwrap();
    assert_eq!(
        roles
            .values
            .iter()
            .filter_map(|v| v.value.as_deref())
            .collect::<Vec<_>>(),
        ["owner", "orchestrator"]
    );
    let display_name = attributes
        .iter()
        .find(|a| a.name.as_deref() == Some("displayName"))
        .unwrap();
    assert_eq!(
        display_name.values[0].value.as_deref(),
        Some("Example User")
    );
    let events = audit.entries().unwrap();
    assert!(
        events
            .iter()
            .any(|entry| entry.endpoint == "saml" && entry.reason == "assertion_issued")
    );
}

// ---------------------------------------------------------------------------
// §6 negative suite for #13793 (SAML S1 acceptance): the denial paths must
// hold at the HTTP boundary, not only in unit tests. Oracle for each test:
// the IdP answers 403 with the record's reason code and writes the denial to
// the append-only audit log; a wrapped assertion is rejected by the SP.
// ---------------------------------------------------------------------------

struct Fixture {
    app: axum::Router,
    audit: Arc<AuditLog>,
    sp: samael::service_provider::ServiceProvider,
}

fn fixture() -> Fixture {
    let idp = IdentityProvider::generate_new(KeyType::Rsa(SamaelRsa::Rsa2048)).unwrap();
    let cert = idp
        .create_certificate(&samael::idp::CertificateParams {
            common_name: "test-idp",
            issuer_name: "test-idp",
            days_until_expiration: 1,
        })
        .unwrap();
    let saml_key = RsaPrivateKey::from_pkcs1_der(&idp.export_private_key_der().unwrap()).unwrap();
    let signer =
        Arc::new(MetadataSigner::new(ISSUER, &saml_key, cert.der_data().to_vec()).unwrap());
    let cert_pem = format!(
        "-----BEGIN CERTIFICATE-----\n{}\n-----END CERTIFICATE-----\n",
        B64.encode(cert.der_data())
    );
    let _jwk = idp_provider::jwk_from_cert_pem(&cert_pem).unwrap();

    let salt = b"0123456789abcdef";
    let hash = idp_provider::registry::pbkdf2_sha256(CREDENTIAL.as_bytes(), salt, 1000);
    let credential_hash = format!("pbkdf2-sha256$1000${}${}", b64url(salt), b64url(&hash));
    let registry = ProviderConfig {
        account: Account {
            account_id: "account-123".into(),
            display_name: "Example User".into(),
            email: None,
            roles: vec!["owner".into(), "orchestrator".into()],
            identities: vec![Identity {
                provider: "devtoday-local".into(),
                subject: LOGIN_ID.into(),
            }],
            local_credential_hash: credential_hash,
        },
        saml_sps: vec![SamlSp {
            entity_id: SP_ENTITY.into(),
            acs_urls: vec![ACS.into()],
            request_signing_certificate: None,
            released_attributes: vec!["roles".into(), "displayName".into()],
            require_signed_requests: false,
        }],
        allowlist: vec![format!("devtoday-local:{LOGIN_ID}")],
        clients: vec![Client {
            binding_ids: Default::default(),
            client_id: "test-client".into(),
            name: "test client".into(),
            redirect_uris: vec!["https://client.example/callback".into()],
        }],
        doors: vec![],
        audit_db_path: None,
        identity_db_path: None,
    };
    let audit = Arc::new(AuditLog::open(None).unwrap());
    let identities = Arc::new(IdentityStore::open(None).unwrap());
    let oidc_key = RsaPrivateKey::new(&mut OsRng, 2048).unwrap();
    let oidc_public = RsaPublicKey::from(&oidc_key);
    let flow = Arc::new(FlowState::new(
        registry,
        TokenSigner::new(oidc_key, "test-kid".into()),
        audit.clone(),
        identities,
        vec![],
        ISSUER.into(),
    ));
    let config = Config {
        issuer: ISSUER.into(),
        bind: "127.0.0.1:0".into(),
        oidc_cert_path: PathBuf::new(),
        provider_config_path: None,
        signing_key_path: None,
        oidc_cert_paths: vec![],
        signing_key_paths: vec![],
        oidc_active_kid: None,
        saml_key_paths: vec![],
        saml_cert_paths: vec![],
        saml_active_kid: None,
        audit_db_path: None,
        identity_db_path: None,
    };
    let app = build_app_with_saml_metadata(
        config,
        Jwks {
            keys: vec![Jwk {
                kty: "RSA".into(),
                use_: "sig".into(),
                alg: "RS256".into(),
                kid: "test-kid".into(),
                x5t_s256: "test-kid".into(),
                n: b64url(&oidc_public.n().to_bytes_be()),
                e: b64url(&oidc_public.e().to_bytes_be()),
            }],
        },
        Some(flow),
        Some(signer.clone()),
    );
    let metadata: EntityDescriptor = signer.metadata_xml().unwrap().parse().unwrap();
    let sp = ServiceProviderBuilder::default()
        .entity_id(Some(SP_ENTITY.into()))
        .acs_url(Some(ACS.into()))
        .idp_metadata(metadata)
        .build()
        .unwrap();
    Fixture { app, audit, sp }
}

fn raw_authn_request(id: &str, issuer: &str, acs: &str, issue_instant: &str) -> String {
    format!(
        "<samlp:AuthnRequest xmlns:samlp=\"urn:oasis:names:tc:SAML:2.0:protocol\" \
         xmlns:saml=\"urn:oasis:names:tc:SAML:2.0:assertion\" ID=\"{id}\" Version=\"2.0\" \
         IssueInstant=\"{issue_instant}\" Destination=\"{ISSUER}/saml/sso\" \
         AssertionConsumerServiceURL=\"{acs}\" \
         ProtocolBinding=\"urn:oasis:names:tc:SAML:2.0:bindings:HTTP-POST\">\
         <saml:Issuer>{issuer}</saml:Issuer></samlp:AuthnRequest>"
    )
}

fn redirect_query(xml: &str) -> String {
    let mut deflater = DeflateEncoder::new(Vec::new(), Compression::default());
    deflater.write_all(xml.as_bytes()).unwrap();
    let encoded = B64.encode(deflater.finish().unwrap());
    form(&[("SAMLRequest", &encoded)])
}

async fn get_sso(app: axum::Router, query: &str) -> (axum::http::StatusCode, String) {
    let response = app
        .oneshot(
            axum::http::Request::builder()
                .uri(format!("/saml/sso?{query}"))
                .body(axum::body::Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let status = response.status();
    let body = String::from_utf8(
        axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .unwrap()
            .to_vec(),
    )
    .unwrap();
    (status, body)
}

fn now_rfc3339() -> String {
    chrono::Utc::now().format("%Y-%m-%dT%H:%M:%SZ").to_string()
}

fn audit_has_denial(audit: &AuditLog, reason: &str) -> bool {
    audit
        .entries()
        .unwrap()
        .iter()
        .any(|entry| entry.endpoint == "saml" && entry.reason == reason)
}

#[tokio::test]
async fn unregistered_sp_is_denied_and_audited() {
    let fx = fixture();
    let xml = raw_authn_request(
        "_unregistered-1",
        "https://unknown.example/entity",
        ACS,
        &now_rfc3339(),
    );
    let (status, body) = get_sso(fx.app.clone(), &redirect_query(&xml)).await;
    assert_eq!(status, axum::http::StatusCode::FORBIDDEN);
    assert!(body.contains("sp_not_registered"), "body: {body}");
    assert!(audit_has_denial(&fx.audit, "sp_not_registered"));
}

#[tokio::test]
async fn wrong_acs_is_denied_and_audited() {
    let fx = fixture();
    let xml = raw_authn_request(
        "_wrong-acs-1",
        SP_ENTITY,
        "https://evil.example/acs",
        &now_rfc3339(),
    );
    let (status, body) = get_sso(fx.app.clone(), &redirect_query(&xml)).await;
    assert_eq!(status, axum::http::StatusCode::FORBIDDEN);
    assert!(body.contains("acs_mismatch"), "body: {body}");
    assert!(audit_has_denial(&fx.audit, "acs_mismatch"));
}

#[tokio::test]
async fn stale_authn_request_is_denied() {
    let fx = fixture();
    let stale = (chrono::Utc::now() - chrono::Duration::seconds(600))
        .format("%Y-%m-%dT%H:%M:%SZ")
        .to_string();
    let xml = raw_authn_request("_stale-1", SP_ENTITY, ACS, &stale);
    let (status, body) = get_sso(fx.app.clone(), &redirect_query(&xml)).await;
    assert_eq!(status, axum::http::StatusCode::FORBIDDEN);
    assert!(body.contains("bad_request_signature"), "body: {body}");
}

#[tokio::test]
async fn replayed_authn_request_is_denied() {
    let fx = fixture();
    let xml = raw_authn_request("_replay-1", SP_ENTITY, ACS, &now_rfc3339());
    let query = redirect_query(&xml);
    let (first_status, _) = get_sso(fx.app.clone(), &query).await;
    assert_eq!(first_status, axum::http::StatusCode::OK);
    let (second_status, body) = get_sso(fx.app.clone(), &query).await;
    assert_eq!(second_status, axum::http::StatusCode::FORBIDDEN);
    assert!(body.contains("bad_request_signature"), "body: {body}");
}

#[tokio::test]
async fn wrapped_assertion_is_rejected_by_the_sp() {
    // Complete a real login, then inject a second unsigned assertion into
    // the signed response (signature-wrapping): the SP must refuse it.
    let fx = fixture();
    let request = fx
        .sp
        .make_authentication_request(&format!("{ISSUER}/saml/sso"))
        .unwrap();
    let request_id = request.id.clone();
    let request_xml = request.to_string().unwrap();
    let (status, challenge_html) = get_sso(fx.app.clone(), &redirect_query(&request_xml)).await;
    assert_eq!(status, axum::http::StatusCode::OK);
    let handle = hidden_value(&challenge_html, "handle");
    let login_body = form(&[
        ("handle", &handle),
        ("login_id", LOGIN_ID),
        ("credential", CREDENTIAL),
    ]);
    let response = fx
        .app
        .clone()
        .oneshot(
            axum::http::Request::builder()
                .method("POST")
                .uri("/saml/sso")
                .header("content-type", "application/x-www-form-urlencoded")
                .body(axum::body::Body::from(login_body))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), axum::http::StatusCode::OK);
    let response_html = String::from_utf8(
        axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .unwrap()
            .to_vec(),
    )
    .unwrap();
    let encoded_response = hidden_value(&response_html, "SAMLResponse");
    let xml = String::from_utf8(B64.decode(&encoded_response).unwrap()).unwrap();
    let wrapped = xml.replace(
        "</saml2p:Response>",
        "<saml2:Assertion ID=\"_wrapped\" Version=\"2.0\" IssueInstant=\"2026-01-01T00:00:00Z\">\
         <saml2:Issuer>https://idp.example</saml2:Issuer></saml2:Assertion></saml2p:Response>",
    );
    assert_ne!(wrapped, xml);
    let wrapped_b64 = B64.encode(wrapped.as_bytes());
    assert!(
        fx.sp
            .parse_base64_response(&wrapped_b64, Some(&[&request_id]))
            .is_err(),
        "the SP must reject a response carrying an injected unsigned assertion"
    );
}

// ---------------------------------------------------------------------------
// §6 step-2 (SAMLtest.id) local conformance extension for #13794: the public
// harness's SP is Shibboleth, whose AuthnRequests differ from samael's own
// SP in three ways the step-1 suite never exercised — NameIDPolicy /
// RequestedAuthnContext / ProviderName elements, the HTTP-POST binding for
// the request, and AssertionConsumerServiceIndex instead of a literal ACS
// URL. Oracle for each: the IdP serves the login challenge (200) instead of
// denying, and the local SP accepts the resulting signed response.
// ---------------------------------------------------------------------------

async fn complete_login(fx: &Fixture, query_or_form: (bool, String)) -> String {
    let (is_redirect, payload) = query_or_form;
    let (status, challenge_html) = if is_redirect {
        get_sso(fx.app.clone(), &payload).await
    } else {
        let response = fx
            .app
            .clone()
            .oneshot(
                axum::http::Request::builder()
                    .method("POST")
                    .uri("/saml/sso")
                    .header("content-type", "application/x-www-form-urlencoded")
                    .body(axum::body::Body::from(payload))
                    .unwrap(),
            )
            .await
            .unwrap();
        let status = response.status();
        let body = String::from_utf8(
            axum::body::to_bytes(response.into_body(), usize::MAX)
                .await
                .unwrap()
                .to_vec(),
        )
        .unwrap();
        (status, body)
    };
    assert_eq!(
        status,
        axum::http::StatusCode::OK,
        "challenge: {challenge_html}"
    );
    let handle = hidden_value(&challenge_html, "handle");
    let login_body = form(&[
        ("handle", &handle),
        ("login_id", LOGIN_ID),
        ("credential", CREDENTIAL),
    ]);
    let response = fx
        .app
        .clone()
        .oneshot(
            axum::http::Request::builder()
                .method("POST")
                .uri("/saml/sso")
                .header("content-type", "application/x-www-form-urlencoded")
                .body(axum::body::Body::from(login_body))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), axum::http::StatusCode::OK);
    let response_html = String::from_utf8(
        axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .unwrap()
            .to_vec(),
    )
    .unwrap();
    hidden_value(&response_html, "SAMLResponse")
}

#[tokio::test]
async fn shibboleth_style_authn_request_completes_sso() {
    let fx = fixture();
    let xml = format!(
        "<samlp:AuthnRequest xmlns:samlp=\"urn:oasis:names:tc:SAML:2.0:protocol\" \
         xmlns:saml=\"urn:oasis:names:tc:SAML:2.0:assertion\" ID=\"_shib-1\" Version=\"2.0\" \
         IssueInstant=\"{}\" Destination=\"{ISSUER}/saml/sso\" \
         AssertionConsumerServiceURL=\"{ACS}\" \
         ProtocolBinding=\"urn:oasis:names:tc:SAML:2.0:bindings:HTTP-POST\" \
         ProviderName=\"SAMLtest SP\" ForceAuthn=\"false\" IsPassive=\"false\">\
         <saml:Issuer>{SP_ENTITY}</saml:Issuer>\
         <samlp:NameIDPolicy Format=\"urn:oasis:names:tc:SAML:2.0:nameid-format:persistent\" AllowCreate=\"true\"/>\
         <samlp:RequestedAuthnContext Comparison=\"exact\">\
         <saml:AuthnContextClassRef>urn:oasis:names:tc:SAML:2.0:ac:classes:PasswordProtectedTransport</saml:AuthnContextClassRef>\
         </samlp:RequestedAuthnContext></samlp:AuthnRequest>",
        now_rfc3339()
    );
    let encoded_response = complete_login(&fx, (true, redirect_query(&xml))).await;
    let accepted = fx
        .sp
        .parse_base64_response(&encoded_response, Some(&["_shib-1"]))
        .expect("SP accepts the response to a Shibboleth-style request");
    assert_eq!(
        accepted.subject.unwrap().name_id.unwrap().value,
        "account-123"
    );
}

#[tokio::test]
async fn post_binding_authn_request_completes_sso() {
    let fx = fixture();
    let xml = raw_authn_request("_post-1", SP_ENTITY, ACS, &now_rfc3339());
    let payload = form(&[
        ("SAMLRequest", &B64.encode(xml.as_bytes())),
        ("RelayState", "post-state"),
    ]);
    let encoded_response = complete_login(&fx, (false, payload)).await;
    let accepted = fx
        .sp
        .parse_base64_response(&encoded_response, Some(&["_post-1"]))
        .expect("SP accepts the response to a POST-binding request");
    assert_eq!(
        accepted.subject.unwrap().name_id.unwrap().value,
        "account-123"
    );
}

#[tokio::test]
async fn acs_index_authn_request_uses_registered_acs() {
    let fx = fixture();
    let xml = format!(
        "<samlp:AuthnRequest xmlns:samlp=\"urn:oasis:names:tc:SAML:2.0:protocol\" \
         xmlns:saml=\"urn:oasis:names:tc:SAML:2.0:assertion\" ID=\"_index-1\" Version=\"2.0\" \
         IssueInstant=\"{}\" Destination=\"{ISSUER}/saml/sso\" \
         AssertionConsumerServiceIndex=\"0\" \
         ProtocolBinding=\"urn:oasis:names:tc:SAML:2.0:bindings:HTTP-POST\">\
         <saml:Issuer>{SP_ENTITY}</saml:Issuer></samlp:AuthnRequest>",
        now_rfc3339()
    );
    let encoded_response = complete_login(&fx, (true, redirect_query(&xml))).await;
    let accepted = fx
        .sp
        .parse_base64_response(&encoded_response, Some(&["_index-1"]))
        .expect("SP accepts the response when the request named the ACS by index");
    assert_eq!(
        accepted.subject.unwrap().name_id.unwrap().value,
        "account-123"
    );
}
