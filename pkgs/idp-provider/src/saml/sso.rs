//! SP-initiated Web Browser SSO (HTTP-Redirect in, HTTP-POST out).
//!
//! Protocol parsing and XML-DSig stay in samael/xmlsec. A parsed request is
//! bound to a short-lived, single-use server-side handle before the local-door
//! credential form is shown, so the browser cannot alter the ACS or request ID.

use super::{AuthenticationContext, MetadataSigner};
use crate::{
    AppState,
    flow::{FlowState, err_json},
    registry::{self, LOCAL_DOOR_PROVIDER},
};
use axum::{
    extract::{Form, OriginalUri, Query, State},
    http::StatusCode,
    response::{Html, IntoResponse, Response},
};
use base64::{Engine as _, engine::general_purpose::STANDARD as B64};
use chrono::{Duration, Utc};
use flate2::read::DeflateDecoder;
use samael::{
    attribute::{Attribute, AttributeValue},
    crypto::{CertificateDer, UrlVerifier},
    idp::verified_request::UnverifiedAuthnRequest,
};
use serde::Deserialize;
use std::{
    collections::{HashMap, HashSet},
    io::{Cursor, Read},
    sync::Mutex,
};
const MAX_REQUEST_BYTES: usize = 1024 * 1024;
const REQUEST_TTL_SECS: i64 = 300;
const MAX_CLOCK_SKEW_SECS: i64 = 60;

#[derive(Clone, Debug)]
pub struct PendingRequest {
    request_id: String,
    entity_id: String,
    acs_url: String,
    relay_state: Option<String>,
    expires_at: i64,
}

impl PendingRequest {
    pub(crate) fn entity_id(&self) -> &str {
        &self.entity_id
    }
    pub(crate) fn expires_at(&self) -> i64 {
        self.expires_at
    }
}

/// Ephemeral, process-local single-use state for SAML requests. The request ID
/// cache is intentionally separate from OIDC authorization codes and expires
/// after the protocol's five-minute request window.
#[derive(Default)]
pub struct SamlRuntime {
    pending: Mutex<HashMap<String, PendingRequest>>,
    seen_request_ids: Mutex<HashMap<String, i64>>,
}

impl SamlRuntime {
    fn park(&self, pending: PendingRequest) -> Result<String, &'static str> {
        let now = registry::now_unix();
        let mut seen = self
            .seen_request_ids
            .lock()
            .map_err(|_| "SAML replay cache unavailable")?;
        seen.retain(|_, expires| *expires > now);
        if seen.contains_key(&pending.request_id) {
            return Err("replayed AuthnRequest");
        }
        seen.insert(pending.request_id.clone(), now + REQUEST_TTL_SECS);
        drop(seen);

        let handle = registry::random_b64url(32);
        let mut requests = self
            .pending
            .lock()
            .map_err(|_| "SAML request store unavailable")?;
        requests.retain(|_, request| request.expires_at > now);
        requests.insert(handle.clone(), pending);
        Ok(handle)
    }

    pub(crate) fn consume(&self, handle: &str) -> Result<PendingRequest, &'static str> {
        let mut requests = self
            .pending
            .lock()
            .map_err(|_| "SAML request store unavailable")?;
        match requests.remove(handle) {
            Some(request) if request.expires_at >= registry::now_unix() => Ok(request),
            _ => Err("unknown_or_expired_request"),
        }
    }
}

#[derive(Debug, Default, Deserialize)]
pub struct SsoParams {
    #[serde(rename = "SAMLRequest")]
    saml_request: Option<String>,
    #[serde(rename = "RelayState")]
    relay_state: Option<String>,
    handle: Option<String>,
    login_id: Option<String>,
    credential: Option<String>,
}

struct ParsedRequest {
    request_id: String,
    entity_id: String,
    acs_url: String,
    relay_state: Option<String>,
}

fn denied(flow: &FlowState, reason: &str, sp: &str, identity: &str) -> Response {
    // Every SAML denial is recorded before the error response. A denial stays
    // denied if the append-only audit store itself is unavailable.
    let _ = flow.audit.record("saml", "denied", reason, sp, identity);
    err_json(StatusCode::FORBIDDEN, "access_denied", reason)
}

fn decode_redirect_request(encoded: &str) -> Result<String, &'static str> {
    if encoded.len() > MAX_REQUEST_BYTES {
        return Err("bad_request_signature");
    }
    let compressed = B64.decode(encoded).map_err(|_| "bad_request_signature")?;
    let mut decoder = DeflateDecoder::new(Cursor::new(compressed));
    let mut xml = Vec::new();
    decoder
        .take((MAX_REQUEST_BYTES + 1) as u64)
        .read_to_end(&mut xml)
        .map_err(|_| "bad_request_signature")?;
    if xml.is_empty() || xml.len() > MAX_REQUEST_BYTES {
        return Err("bad_request_signature");
    }
    String::from_utf8(xml).map_err(|_| "bad_request_signature")
}

fn query_has_duplicates(uri: &str) -> bool {
    let query = uri.split_once('?').map(|(_, q)| q).unwrap_or_default();
    let mut seen = HashSet::new();
    url::form_urlencoded::parse(query.as_bytes()).any(|(key, _)| !seen.insert(key.into_owned()))
}

fn verify_query_signature(uri: &str, cert_pem: Option<&str>) -> Result<bool, &'static str> {
    let query = uri.split_once('?').map(|(_, q)| q).unwrap_or_default();
    if query_has_duplicates(uri) {
        return Err("bad_request_signature");
    }
    let params = url::form_urlencoded::parse(query.as_bytes()).collect::<Vec<_>>();
    let has_sigalg = params.iter().any(|(key, _)| key == "SigAlg");
    let has_signature = params.iter().any(|(key, _)| key == "Signature");
    if !has_sigalg && !has_signature {
        return Ok(false);
    }
    if !has_sigalg || !has_signature {
        return Err("bad_request_signature");
    }
    let cert_pem = cert_pem.ok_or("bad_request_signature")?;
    let verifier =
        UrlVerifier::from_x509_cert_pem(cert_pem).map_err(|_| "bad_request_signature")?;
    let signed_url = url::Url::parse(&format!("http://idp.invalid{uri}"))
        .map_err(|_| "bad_request_signature")?;
    if verifier
        .verify_signed_request_url(&signed_url)
        .map_err(|_| "bad_request_signature")?
    {
        Ok(true)
    } else {
        Err("bad_request_signature")
    }
}

fn parse_request(
    flow: &FlowState,
    issuer_url: &str,
    uri: &str,
    encoded: &str,
    relay_state: Option<String>,
    is_redirect: bool,
) -> Result<ParsedRequest, (&'static str, String)> {
    if relay_state.as_ref().is_some_and(|value| value.len() > 80) {
        return Err(("bad_request_signature", String::new()));
    }
    let xml = if is_redirect {
        decode_redirect_request(encoded).map_err(|reason| (reason, String::new()))?
    } else {
        if encoded.len() > MAX_REQUEST_BYTES {
            return Err(("bad_request_signature", String::new()));
        }
        B64.decode(encoded)
            .map_err(|_| ("bad_request_signature", String::new()))
            .and_then(|bytes| {
                String::from_utf8(bytes).map_err(|_| ("bad_request_signature", String::new()))
            })?
    };
    let request = UnverifiedAuthnRequest::from_xml(&xml)
        .map_err(|_| ("bad_request_signature", String::new()))?;
    let request_fields = request.request.clone();
    let entity_id = request_fields
        .issuer_value()
        .filter(|value| !value.is_empty())
        .ok_or_else(|| ("sp_not_registered", String::new()))?;
    let sp = flow
        .registry
        .saml_sp(&entity_id)
        .ok_or_else(|| ("sp_not_registered", entity_id.clone()))?;

    let signed_query = if is_redirect {
        verify_query_signature(uri, sp.request_signing_certificate.as_deref())
            .map_err(|reason| (reason, entity_id.clone()))?
    } else {
        false
    };
    let signed_xml = request_fields.signature.is_some();
    if signed_xml {
        let cert_pem = sp
            .request_signing_certificate
            .as_deref()
            .ok_or_else(|| ("bad_request_signature", entity_id.clone()))?;
        let cert_der = crate::pem_to_der(cert_pem)
            .map_err(|_| ("bad_request_signature", entity_id.clone()))?;
        request
            .try_verify_with_cert(&CertificateDer::from(cert_der))
            .map_err(|_| ("bad_request_signature", entity_id.clone()))?;
    }
    if sp.require_signed_requests && !signed_query && !signed_xml {
        return Err(("bad_request_signature", entity_id));
    }

    let now = Utc::now();
    let age = (now - request_fields.issue_instant).num_seconds();
    if request_fields.version != "2.0"
        || request_fields.id.trim().is_empty()
        || age > REQUEST_TTL_SECS
        || age < -MAX_CLOCK_SKEW_SECS
        || request_fields.destination.as_deref() != Some(issuer_url)
        || request_fields
            .protocol_binding
            .as_deref()
            .is_some_and(|binding| binding != "urn:oasis:names:tc:SAML:2.0:bindings:HTTP-POST")
    {
        return Err(("bad_request_signature", entity_id));
    }

    let acs_url = request_fields
        .assertion_consumer_service_url
        .clone()
        .or_else(|| {
            request_fields
                .assertion_consumer_service_index
                .and_then(|i| sp.acs_urls.get(i).cloned())
        })
        .or_else(|| {
            if sp.acs_urls.len() == 1 {
                sp.acs_urls.first().cloned()
            } else {
                None
            }
        })
        .ok_or_else(|| ("acs_mismatch", entity_id.clone()))?;
    if !sp.accepts_acs(&acs_url) {
        return Err(("acs_mismatch", entity_id));
    }

    Ok(ParsedRequest {
        request_id: request_fields.id,
        entity_id,
        acs_url,
        relay_state,
    })
}

fn login_form(flow: &FlowState, handle: &str, error: Option<&str>) -> Response {
    let doors = flow
        .doors
        .iter()
        .filter(|door| door.enabled())
        .map(|door| {
            format!(
                "<p><a href=\"/saml/door/{}/start?handle={}\">Continue with {}</a></p>",
                html_escape(&registry::url_encode(door.name())),
                html_escape(handle),
                html_escape(&door.config.display_name)
            )
        })
        .collect::<String>();
    let error = error
        .map(|e| format!("<p role=\"alert\">{}</p>", html_escape(e)))
        .unwrap_or_default();
    Html(format!(
        "<!doctype html><html><body><h1>Sign in</h1>{error}<form method=\"post\" action=\"/saml/sso\"><input type=\"hidden\" name=\"handle\" value=\"{}\"><label>Login ID <input name=\"login_id\" autocomplete=\"username\" required></label><label>Credential <input type=\"password\" name=\"credential\" autocomplete=\"current-password\" required></label><button type=\"submit\">Continue</button></form>{doors}</body></html>",
        html_escape(handle)
    )).into_response()
}

fn html_escape(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

fn challenge(flow: &FlowState, runtime: &SamlRuntime, request: ParsedRequest) -> Response {
    let pending = PendingRequest {
        request_id: request.request_id,
        entity_id: request.entity_id.clone(),
        acs_url: request.acs_url,
        relay_state: request.relay_state,
        expires_at: registry::now_unix() + REQUEST_TTL_SECS,
    };
    let handle = match runtime.park(pending) {
        Ok(handle) => handle,
        Err("replayed AuthnRequest") => {
            return denied(flow, "bad_request_signature", &request.entity_id, "");
        }
        Err(_) => {
            return err_json(
                StatusCode::INTERNAL_SERVER_ERROR,
                "server_error",
                "SAML request store unavailable",
            );
        }
    };
    let _ = flow.audit.record(
        "saml",
        "challenge",
        "login_form_served",
        &request.entity_id,
        "",
    );
    login_form(flow, &handle, None)
}

fn get_sso_inner(state: &AppState, uri: &str, params: SsoParams) -> Response {
    let Some(flow) = &state.flow else {
        return err_json(
            StatusCode::SERVICE_UNAVAILABLE,
            "server_error",
            "SAML SSO is not configured",
        );
    };
    if state.saml_metadata.is_none() {
        return err_json(
            StatusCode::SERVICE_UNAVAILABLE,
            "server_error",
            "SAML SSO is not configured",
        );
    }
    let Some(encoded) = params.saml_request else {
        return denied(flow, "bad_request_signature", "", "");
    };
    let issuer_url = format!("{}/saml/sso", state.config.issuer.trim_end_matches('/'));
    match parse_request(flow, &issuer_url, uri, &encoded, params.relay_state, true) {
        Ok(request) => challenge(flow, &state.saml_runtime, request),
        Err((reason, sp)) => denied(flow, reason, &sp, ""),
    }
}

pub async fn get_sso(
    State(state): State<AppState>,
    OriginalUri(uri): OriginalUri,
    Query(params): Query<SsoParams>,
) -> Response {
    get_sso_inner(&state, &uri.to_string(), params)
}

pub async fn post_sso(
    State(state): State<AppState>,
    OriginalUri(uri): OriginalUri,
    Form(params): Form<SsoParams>,
) -> Response {
    let (Some(flow), Some(signer)) = (&state.flow, &state.saml_metadata) else {
        return err_json(
            StatusCode::SERVICE_UNAVAILABLE,
            "server_error",
            "SAML SSO is not configured",
        );
    };
    if let Some(handle) = params.handle.clone() {
        return complete_login(flow, &state.saml_runtime, signer, &handle, params);
    }
    let Some(encoded) = params.saml_request else {
        return denied(flow, "bad_request_signature", "", "");
    };
    let issuer_url = format!("{}/saml/sso", state.config.issuer.trim_end_matches('/'));
    match parse_request(
        flow,
        &issuer_url,
        &uri.to_string(),
        &encoded,
        params.relay_state,
        false,
    ) {
        Ok(request) => challenge(flow, &state.saml_runtime, request),
        Err((reason, sp)) => denied(flow, reason, &sp, ""),
    }
}

fn complete_login(
    flow: &FlowState,
    runtime: &SamlRuntime,
    signer: &MetadataSigner,
    handle: &str,
    params: SsoParams,
) -> Response {
    let request = match runtime.consume(handle) {
        Ok(request) => request,
        Err(reason) => return denied(flow, reason, "", ""),
    };
    let login_id = params.login_id.unwrap_or_default();
    let identity = format!("{LOCAL_DOOR_PROVIDER}:{login_id}");
    if !flow.registry.is_allowlisted(&identity) {
        return denied(flow, "not_allowlisted", &request.entity_id, &identity);
    }
    let account_id = match flow
        .identities
        .account_id_for(LOCAL_DOOR_PROVIDER, &login_id)
    {
        Ok(Some(id))
            if id == flow.registry.account.account_id
                && flow.identities.is_active(LOCAL_DOOR_PROVIDER, &login_id) =>
        {
            id
        }
        _ => return denied(flow, "identity_unlinked", &request.entity_id, &identity),
    };
    if !registry::verify_credential(
        params.credential.as_deref().unwrap_or(""),
        &flow.registry.account.local_credential_hash,
    ) {
        return denied(flow, "bad_credential", &request.entity_id, &identity);
    }
    issue_response(
        flow,
        signer,
        request,
        &account_id,
        &identity,
        AuthenticationContext::VerifiedLocalPassword,
        None,
    )
}

pub(crate) fn complete_upstream(
    flow: &FlowState,
    signer: &MetadataSigner,
    request: PendingRequest,
    account_id: &str,
    identity: &str,
    door: &str,
) -> Response {
    issue_response(
        flow,
        signer,
        request,
        account_id,
        identity,
        AuthenticationContext::Upstream,
        Some(door),
    )
}

fn issue_response(
    flow: &FlowState,
    signer: &MetadataSigner,
    request: PendingRequest,
    account_id: &str,
    identity: &str,
    authentication: AuthenticationContext,
    door: Option<&str>,
) -> Response {
    if request.expires_at < registry::now_unix() {
        return denied(
            flow,
            "unknown_or_expired_request",
            &request.entity_id,
            identity,
        );
    }
    let account = match flow.account_by_id(account_id) {
        Some(account) => account,
        None => return denied(flow, "identity_unlinked", &request.entity_id, identity),
    };
    // SAML cannot yet continue a second factor. Neither local nor upstream
    // first factors may bypass policy; an unreadable policy fails closed.
    match flow
        .factor_policies
        .as_deref()
        .map(|store| store.policy(&account.account_id))
    {
        Some(Ok(None)) => {}
        Some(Ok(Some(_))) => {
            return denied(
                flow,
                "factor_policy_requires_second_factor",
                &request.entity_id,
                identity,
            );
        }
        _ => {
            return denied(
                flow,
                "factor_policy_unavailable",
                &request.entity_id,
                identity,
            );
        }
    }
    let sp = match flow.registry.saml_sp(&request.entity_id) {
        Some(sp) => sp,
        None => return denied(flow, "sp_not_registered", &request.entity_id, &identity),
    };
    if !sp.accepts_acs(&request.acs_url) {
        return denied(flow, "acs_mismatch", &request.entity_id, identity);
    }
    let attributes = response_attributes(sp, &account.roles, &account.display_name);
    let response_xml = match signer.signed_response(
        &account.account_id,
        &request.entity_id,
        &request.acs_url,
        &request.request_id,
        &attributes,
        authentication,
    ) {
        Ok(xml) => xml,
        Err(error) => {
            eprintln!("idp-provider: SAML response signing failed: {error}");
            return err_json(
                StatusCode::INTERNAL_SERVER_ERROR,
                "server_error",
                "SAML response unavailable",
            );
        }
    };
    if flow
        .audit
        .record(
            "saml",
            "allowed",
            "assertion_issued",
            &request.entity_id,
            &identity,
        )
        .is_err()
    {
        return err_json(
            StatusCode::INTERNAL_SERVER_ERROR,
            "server_error",
            "audit log unavailable",
        );
    }
    if let Some(door) = door {
        if flow
            .audit
            .record(
                &format!("door/{door}"),
                "allowed",
                "saml_assertion_issued",
                &request.entity_id,
                identity,
            )
            .is_err()
        {
            return err_json(
                StatusCode::INTERNAL_SERVER_ERROR,
                "server_error",
                "audit log unavailable",
            );
        }
    }
    let encoded_response = B64.encode(response_xml.as_bytes());
    let relay_state = request
        .relay_state
        .as_deref()
        .map(|value| {
            format!(
                "<input type=\"hidden\" name=\"RelayState\" value=\"{}\">",
                html_escape(value)
            )
        })
        .unwrap_or_default();
    Html(format!(
        "<!doctype html><html><body><form id=\"saml-post\" method=\"post\" action=\"{}\"><input type=\"hidden\" name=\"SAMLResponse\" value=\"{}\">{relay_state}<noscript><button type=\"submit\">Continue</button></noscript></form><script>document.getElementById('saml-post').submit()</script></body></html>",
        html_escape(&request.acs_url), html_escape(&encoded_response)
    )).into_response()
}

fn response_attributes(
    sp: &registry::SamlSp,
    roles: &[String],
    display_name: &str,
) -> Vec<Attribute> {
    let mut attributes = Vec::new();
    for name in &sp.released_attributes {
        match name.as_str() {
            "roles" => attributes.push(Attribute {
                friendly_name: None,
                name: Some("roles".into()),
                name_format: None,
                values: roles
                    .iter()
                    .map(|role| AttributeValue {
                        attribute_type: Some("xs:string".into()),
                        value: Some(role.clone()),
                    })
                    .collect(),
            }),
            "displayName" => attributes.push(Attribute {
                friendly_name: None,
                name: Some("displayName".into()),
                name_format: None,
                values: vec![AttributeValue {
                    attribute_type: Some("xs:string".into()),
                    value: Some(display_name.to_string()),
                }],
            }),
            _ => {}
        }
    }
    attributes
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::saml::MetadataSigner;
    use rsa::{RsaPrivateKey, pkcs1::DecodeRsaPrivateKey};
    use samael::{
        idp::{IdentityProvider, KeyType, Rsa},
        metadata::EntityDescriptor,
        service_provider::ServiceProviderBuilder,
    };

    #[test]
    fn local_samael_sp_accepts_signed_assertion_and_rejects_tampering() {
        // Oracle: samael's local SP verifies the XML-DSig response and
        // validates the audience, recipient, request correlation and lifetime.
        let idp = IdentityProvider::generate_new(KeyType::Rsa(Rsa::Rsa2048)).unwrap();
        let cert = idp
            .create_certificate(&samael::idp::CertificateParams {
                common_name: "test-idp",
                issuer_name: "test-idp",
                days_until_expiration: 1,
            })
            .unwrap();
        let key = RsaPrivateKey::from_pkcs1_der(&idp.export_private_key_der().unwrap()).unwrap();
        let signer =
            MetadataSigner::new("https://idp.example", &key, cert.der_data().to_vec()).unwrap();
        let roles = vec!["owner".to_string(), "orchestrator".to_string()];
        let sp_config = registry::SamlSp {
            entity_id: "https://sp.example/entity".to_string(),
            acs_urls: vec!["http://127.0.0.1:8080/acs".to_string()],
            request_signing_certificate: None,
            released_attributes: vec!["roles".into(), "displayName".into()],
            require_signed_requests: false,
        };
        // Exhaustive finite-model oracle: only locally verified password
        // evidence justifies Password. Neither upstream nor unknown evidence
        // justifies a password, protected transport, or MFA class.
        for (authentication, expected_class) in [
            (
                AuthenticationContext::VerifiedLocalPassword,
                "urn:oasis:names:tc:SAML:2.0:ac:classes:Password",
            ),
            (
                AuthenticationContext::Upstream,
                "urn:oasis:names:tc:SAML:2.0:ac:classes:unspecified",
            ),
            (
                AuthenticationContext::Unknown,
                "urn:oasis:names:tc:SAML:2.0:ac:classes:unspecified",
            ),
        ] {
            let xml = signer
                .signed_response(
                    "account-123",
                    &sp_config.entity_id,
                    &sp_config.acs_urls[0],
                    "_request-1",
                    &response_attributes(&sp_config, &roles, "Example User"),
                    authentication,
                )
                .unwrap();
            let metadata: EntityDescriptor = signer.metadata_xml().unwrap().parse().unwrap();
            let sp = ServiceProviderBuilder::default()
                .entity_id(Some(sp_config.entity_id.clone()))
                .acs_url(Some(sp_config.acs_urls[0].clone()))
                .idp_metadata(metadata)
                .build()
                .unwrap();
            let request_ids = ["_request-1"];
            let assertion = sp.parse_xml_response(&xml, Some(&request_ids)).unwrap();
            // Inspect the assertion returned by the cryptographic SP verifier, not
            // unsigned text or a helper that merely repeats the mapping logic.
            let statements = assertion.authn_statements.as_ref().unwrap();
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
                Some(expected_class),
            );
            // Oracle: XML-DSig must cover the authentication claim. Editing
            // just the class URI without re-signing must fail SP verification.
            let other_class = if expected_class.ends_with(":Password") {
                "urn:oasis:names:tc:SAML:2.0:ac:classes:unspecified"
            } else {
                "urn:oasis:names:tc:SAML:2.0:ac:classes:Password"
            };
            let tampered_context = xml.replace(expected_class, other_class);
            assert_ne!(tampered_context, xml);
            assert!(
                sp.parse_xml_response(&tampered_context, Some(&request_ids))
                    .is_err()
            );
            let name_id = assertion.subject.unwrap().name_id.unwrap();
            assert_eq!(name_id.value, "account-123");
            assert_eq!(
                name_id.format.as_deref(),
                Some("urn:oasis:names:tc:SAML:2.0:nameid-format:persistent")
            );
            let conditions = assertion.conditions.unwrap();
            let audience = conditions.audience_restrictions.unwrap()[0].audience[0].clone();
            assert_eq!(audience, sp_config.entity_id);
            let attrs = assertion.attribute_statements.unwrap().remove(0).attributes;
            let roles_attr = attrs
                .iter()
                .find(|attr| attr.name.as_deref() == Some("roles"))
                .unwrap();
            assert_eq!(
                roles_attr
                    .values
                    .iter()
                    .filter_map(|v| v.value.as_deref())
                    .collect::<Vec<_>>(),
                ["owner", "orchestrator"]
            );

            let tampered = xml.replace(
            "</saml2p:Response>",
            "<saml2:Assertion ID=\"_wrapped\" Version=\"2.0\" IssueInstant=\"2026-01-01T00:00:00Z\"><saml2:Issuer>https://idp.example</saml2:Issuer></saml2:Assertion></saml2p:Response>",
        );
            assert!(
                sp.parse_xml_response(&tampered, Some(&request_ids))
                    .is_err()
            );
        }
    }

    #[test]
    fn opaque_handles_follow_single_use_reference_model() {
        // Oracle: a two-entry set model. Exhaust every four-action sequence of
        // consume-local/transfer-upstream/unknown/expire; either consumer removes
        // the same handle and neither path can resurrect it or alter its fields.
        for sequence in 0..256_u32 {
            let runtime = SamlRuntime::default();
            let mut expected = [true, true];
            let mut handles = Vec::new();
            for i in 0..2 {
                handles.push(
                    runtime
                        .park(PendingRequest {
                            request_id: format!("_request-{i}"),
                            entity_id: format!("sp-{i}"),
                            acs_url: format!("https://sp-{i}.example/acs"),
                            relay_state: Some(format!("relay-{i}")),
                            expires_at: registry::now_unix() + REQUEST_TTL_SECS,
                        })
                        .unwrap(),
                );
            }
            let mut actions = sequence;
            for _ in 0..4 {
                let action = actions % 4;
                actions /= 4;
                match action {
                    0 | 1 => {
                        let i = action as usize;
                        let consumed = runtime.consume(&handles[i]);
                        assert_eq!(consumed.is_ok(), expected[i]);
                        expected[i] = false;
                        if let Ok(request) = consumed {
                            assert_eq!(request.request_id, format!("_request-{i}"));
                            assert_eq!(request.entity_id, format!("sp-{i}"));
                            assert_eq!(request.acs_url, format!("https://sp-{i}.example/acs"));
                            assert_eq!(request.relay_state, Some(format!("relay-{i}")));
                        }
                    }
                    2 => assert!(runtime.consume("not-a-handle").is_err()),
                    _ => {
                        for request in runtime.pending.lock().unwrap().values_mut() {
                            request.expires_at = registry::now_unix() - 1;
                        }
                        expected = [false, false];
                    }
                }
            }
        }
    }

    #[test]
    fn authn_request_ids_and_login_handles_are_single_use() {
        let runtime = SamlRuntime::default();
        let pending = PendingRequest {
            request_id: "_same-request".to_string(),
            entity_id: "sp".to_string(),
            acs_url: "http://127.0.0.1/acs".to_string(),
            relay_state: None,
            expires_at: registry::now_unix() + REQUEST_TTL_SECS,
        };
        let handle = runtime.park(pending.clone()).unwrap();
        assert_eq!(runtime.park(pending).unwrap_err(), "replayed AuthnRequest");
        assert!(runtime.consume(&handle).is_ok());
        assert_eq!(
            runtime.consume(&handle).unwrap_err(),
            "unknown_or_expired_request"
        );
    }
}
