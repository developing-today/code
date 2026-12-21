//! SAML metadata for the minimal provider.
//!
//! SAML types and XML signature operations stay behind this module so the
//! provider's OIDC surface does not depend on the protocol library.

use axum::{
    extract::State,
    http::{StatusCode, header},
    response::{IntoResponse, Response},
};
use base64::{Engine as _, engine::general_purpose::STANDARD as B64};
use chrono::{Duration, Utc};
use rsa::{RsaPrivateKey, pkcs1::EncodeRsaPrivateKey};
use samael::{
    attribute::Attribute,
    crypto::{CertificateDer, Crypto, CryptoProvider},
    idp::response_builder::{ResponseAttribute, build_response_template},
    schema::{
        Assertion, AttributeStatement, AudienceRestriction, AuthnContext, AuthnContextClassRef,
        Conditions,
    },
    signature::{DigestAlgorithm, Signature},
    traits::ToXml,
};

pub mod sso;

const HTTP_POST: &str = "urn:oasis:names:tc:SAML:2.0:bindings:HTTP-POST";
const HTTP_REDIRECT: &str = "urn:oasis:names:tc:SAML:2.0:bindings:HTTP-Redirect";
const PERSISTENT_NAME_ID: &str = "urn:oasis:names:tc:SAML:2.0:nameid-format:persistent";

/// Authentication evidence supplied by the caller *after* verifying the login.
/// A provider name alone proves neither a password nor MFA. Upstream logins
/// without a verified, mapped assurance claim and unknown methods therefore
/// remain unspecified; do not infer transport protection from password use.
#[derive(Clone, Copy, Debug)]
pub enum AuthenticationContext {
    VerifiedLocalPassword,
    Upstream,
    Unknown,
}

impl AuthenticationContext {
    fn class_ref(self) -> &'static str {
        match self {
            Self::VerifiedLocalPassword => "urn:oasis:names:tc:SAML:2.0:ac:classes:Password",
            Self::Upstream | Self::Unknown => "urn:oasis:names:tc:SAML:2.0:ac:classes:unspecified",
        }
    }
}

/// One validated SAML signing key/certificate pair. Its `kid` is
/// the certificate's SHA-256 thumbprint — the same identity the
/// OIDC served set uses (the `x5t#S256` convention), so an operator
/// names a SAML key exactly the way they name an OIDC one.
#[derive(Clone)]
struct SamlSigningKey {
    kid: String,
    private_key_der: Vec<u8>,
    certificate_der: Vec<u8>,
}

impl SamlSigningKey {
    fn new(key: &RsaPrivateKey, certificate_der: Vec<u8>) -> Result<Self, String> {
        if certificate_der.is_empty() {
            return Err("SAML signing certificate is empty".into());
        }
        let private_key_der = key
            .to_pkcs1_der()
            .map_err(|e| format!("SAML RSA key encoding failed: {e}"))?
            .as_bytes()
            .to_vec();
        let certificate_pem = format!(
            "-----BEGIN CERTIFICATE-----\n{}\n-----END CERTIFICATE-----\n",
            B64.encode(&certificate_der)
        );
        let public_key = crate::jwk_from_cert_pem(&certificate_pem)?;
        let (modulus, exponent) =
            crate::signing::TokenSigner::new(key.clone(), "saml".into()).public_components();
        if crate::b64url(&modulus) != public_key.n || crate::b64url(&exponent) != public_key.e {
            return Err("SAML signing key does not match its published certificate".into());
        }
        Ok(Self {
            kid: crate::cert_thumbprint_sha256(&certificate_der),
            private_key_der,
            certificate_der,
        })
    }
}

/// The SAML signing keys as a *served set* (S4 rollover parity,
/// #13796, following the Slice 5 OIDC pattern in `signing`):
/// metadata publishes every certificate in the set, responses and
/// metadata are signed with the configured active key, and a key
/// rolls without an SP flag day — publish the successor alongside
/// the incumbent, flip the active key, then retire the incumbent
/// by removing it from the configured set.
#[derive(Clone)]
pub struct MetadataSigner {
    issuer: String,
    /// Every key in the served set, in configuration order.
    keys: Vec<SamlSigningKey>,
    /// The kid new signatures are made with.
    active_kid: String,
}

impl MetadataSigner {
    /// A signer holding exactly one key (the pre-rollover shape,
    /// and what tests use).
    pub fn new(
        issuer: impl Into<String>,
        key: &RsaPrivateKey,
        certificate_der: Vec<u8>,
    ) -> Result<Self, String> {
        Self::from_pairs(issuer, &[(key.clone(), certificate_der)], None)
    }

    /// A signer holding several key/certificate pairs, signing
    /// with `active_kid` (default: the first pair). Fails when the
    /// set is empty, two pairs carry the same certificate, a key
    /// does not match its certificate, or the active kid is not in
    /// the set — the same fail-closed rules as the OIDC key set.
    pub fn from_pairs(
        issuer: impl Into<String>,
        pairs: &[(RsaPrivateKey, Vec<u8>)],
        active_kid: Option<&str>,
    ) -> Result<Self, String> {
        if pairs.is_empty() {
            return Err("SAML signing key set is empty".to_string());
        }
        let mut keys: Vec<SamlSigningKey> = Vec::new();
        for (key, certificate_der) in pairs {
            let pair = SamlSigningKey::new(key, certificate_der.clone())?;
            if keys.iter().any(|k| k.kid == pair.kid) {
                return Err(format!(
                    "duplicate SAML signing kid in key set: {}",
                    pair.kid
                ));
            }
            keys.push(pair);
        }
        let active_kid = match active_kid {
            Some(kid) => {
                if !keys.iter().any(|k| k.kid == kid) {
                    return Err(format!(
                        "active SAML signing kid {kid} is not in the key set"
                    ));
                }
                kid.to_string()
            }
            None => keys[0].kid.clone(),
        };
        Ok(Self {
            issuer: issuer.into().trim_end_matches('/').to_string(),
            keys,
            active_kid,
        })
    }

    /// The active signing kid (the certificate thumbprint new
    /// signatures are made under).
    pub fn kid(&self) -> &str {
        &self.active_kid
    }

    /// Every kid in the served set, in configuration order.
    pub fn kids(&self) -> Vec<&str> {
        self.keys.iter().map(|k| k.kid.as_str()).collect()
    }

    /// The pair new signatures are made with.
    fn active(&self) -> &SamlSigningKey {
        self.keys
            .iter()
            .find(|k| k.kid == self.active_kid)
            .expect("active key is in the set by construction")
    }

    /// Build a signed POST response for one validated SP-initiated request.
    /// Both the assertion and response are separately signed with the pinned
    /// RSA-SHA256/XML-DSig implementation selected by the provider design.
    pub fn signed_response(
        &self,
        account_id: &str,
        audience: &str,
        acs_url: &str,
        request_id: &str,
        attributes: &[Attribute],
        authentication: AuthenticationContext,
    ) -> Result<String, String> {
        let certificate = CertificateDer::from(self.active().certificate_der.clone());
        let empty_attributes: [ResponseAttribute<'_>; 0] = [];
        let mut response = build_response_template(
            &certificate,
            account_id,
            audience,
            &self.issuer,
            acs_url,
            request_id,
            &empty_attributes,
        );
        let mut assertion = response
            .assertion
            .take()
            .ok_or("samael response builder omitted the assertion")?;
        // Set the authenticated method before serializing/signing either XML
        // element: samael's template otherwise always reports unspecified.
        let statements = assertion
            .authn_statements
            .as_mut()
            .filter(|statements| !statements.is_empty())
            .ok_or("samael response builder omitted the authentication statement")?;
        for statement in statements {
            statement.authn_context = Some(AuthnContext {
                value: Some(AuthnContextClassRef {
                    value: Some(authentication.class_ref().to_string()),
                }),
            });
        }
        let now = Utc::now();
        let expires = now + Duration::minutes(5);
        if let Some(subject) = assertion.subject.as_mut() {
            if let Some(name_id) = subject.name_id.as_mut() {
                name_id.format = Some(PERSISTENT_NAME_ID.to_string());
            }
            if let Some(confirmations) = subject.subject_confirmations.as_mut() {
                for confirmation in confirmations {
                    if let Some(data) = confirmation.subject_confirmation_data.as_mut() {
                        data.not_before = Some(now - Duration::seconds(60));
                        data.not_on_or_after = Some(expires);
                        data.recipient = Some(acs_url.to_string());
                        data.in_response_to = Some(request_id.to_string());
                    }
                }
            }
        }
        assertion.conditions = Some(Conditions {
            not_before: Some(now - Duration::seconds(60)),
            not_on_or_after: Some(expires),
            audience_restrictions: Some(vec![AudienceRestriction {
                audience: vec![audience.to_string()],
            }]),
            one_time_use: None,
            proxy_restriction: None,
        });
        assertion.attribute_statements = Some(vec![AttributeStatement {
            attributes: attributes.to_vec(),
        }]);
        assertion.signature = Some(Signature::template(&assertion.id, &certificate));
        if let Some(signature) = &mut assertion.signature {
            plain_key_info(signature, &self.active().certificate_der);
        }
        set_sha256_digest(&mut assertion.signature);
        let assertion_xml = assertion
            .to_string()
            .map_err(|e| format!("SAML assertion serialization failed: {e}"))?;
        let signed_assertion_xml = Crypto::sign_xml(assertion_xml, &self.active().private_key_der)
            .map_err(|e| format!("SAML assertion signing failed: {e}"))?;
        let signed_assertion = signed_assertion_xml
            .parse::<Assertion>()
            .map_err(|e| format!("signed SAML assertion parse failed: {e}"))?;
        response.assertion = Some(signed_assertion);
        if let Some(signature) = &mut response.signature {
            plain_key_info(signature, &self.active().certificate_der);
        }
        set_sha256_digest(&mut response.signature);
        let response_xml = response
            .to_string()
            .map_err(|e| format!("SAML response serialization failed: {e}"))?;
        Crypto::sign_xml(response_xml, &self.active().private_key_der)
            .map_err(|e| format!("SAML response signing failed: {e}"))
    }

    /// Build an IdP metadata document advertising the profile selected in
    /// the SAML design record and sign the root EntityDescriptor with
    /// XML-DSig. Every certificate in the served set is published as
    /// its own `KeyDescriptor` — the rollover overlap shape, so an SP
    /// that refreshes metadata learns the successor certificate
    /// before the active key flips to it — and the document itself
    /// is signed with the active key.
    pub fn metadata_xml(&self) -> Result<String, String> {
        let issuer = xml_escape(&self.issuer);
        let key_descriptors = self
            .keys
            .iter()
            .map(|key| {
                format!(
                    "<md:KeyDescriptor use=\"signing\"><ds:KeyInfo><ds:X509Data><ds:X509Certificate>{}</ds:X509Certificate></ds:X509Data></ds:KeyInfo></md:KeyDescriptor>",
                    B64.encode(&key.certificate_der)
                )
            })
            .collect::<String>();
        let id = format!("_{}", crate::registry::random_b64url(18));
        let mut signature_template = Signature::template(
            &id,
            &CertificateDer::from(self.active().certificate_der.clone()),
        );
        plain_key_info(&mut signature_template, &self.active().certificate_der);
        for reference in &mut signature_template.signed_info.reference {
            reference.digest_method.algorithm = DigestAlgorithm::Sha256;
        }
        let signature = signature_template
            .to_string()
            .map_err(|e| format!("SAML metadata signature template failed: {e:?}"))?;
        let unsigned = format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\
             <md:EntityDescriptor xmlns:md=\"urn:oasis:names:tc:SAML:2.0:metadata\" xmlns:ds=\"http://www.w3.org/2000/09/xmldsig#\" ID=\"{id}\" entityID=\"{issuer}\">\
               {signature}\
               <md:IDPSSODescriptor protocolSupportEnumeration=\"urn:oasis:names:tc:SAML:2.0:protocol\" WantAuthnRequestsSigned=\"false\">\
                 {key_descriptors}\
                 <md:NameIDFormat>{PERSISTENT_NAME_ID}</md:NameIDFormat>\
                 <md:SingleSignOnService Binding=\"{HTTP_REDIRECT}\" Location=\"{issuer}/saml/sso\"/>\
                 <md:SingleSignOnService Binding=\"{HTTP_POST}\" Location=\"{issuer}/saml/sso\"/>\
               </md:IDPSSODescriptor>\
             </md:EntityDescriptor>"
        );
        Crypto::sign_xml(unsigned.as_bytes(), &self.active().private_key_der)
            .map_err(|e| format!("SAML metadata signing failed: {e}"))
    }
}

/// samael's `Signature::template` embeds the certificate as MIME
/// base64 (line-wrapped, `BASE64_MIME` in samael's cert encoding),
/// while every other certificate this provider publishes — the
/// metadata `KeyDescriptor`s — uses the plain single-line encoding,
/// and consumers look for the certificate in that form. Rewrite the
/// template's `KeyInfo` certificates to the plain encoding before
/// signing. `KeyInfo` sits outside `SignedInfo`, so the rewrite
/// cannot affect the signature itself. (Root cause of #17525: the
/// flip path signed with the correct new key, but the response's
/// embedded certificate was MIME-wrapped, so the new certificate
/// was not recognisable in the signed response.)
fn plain_key_info(signature: &mut Signature, certificate_der: &[u8]) {
    if let Some(key_infos) = &mut signature.key_info {
        for key_info in key_infos {
            if let Some(x509_data) = &mut key_info.x509_data {
                x509_data.certificates = vec![B64.encode(certificate_der)];
            }
        }
    }
}

fn set_sha256_digest(signature: &mut Option<Signature>) {
    if let Some(signature) = signature {
        for reference in &mut signature.signed_info.reference {
            reference.digest_method.algorithm = DigestAlgorithm::Sha256;
        }
    }
}

pub async fn metadata(State(state): State<crate::AppState>) -> Response {
    let Some(signer) = state.saml_metadata else {
        return (
            StatusCode::SERVICE_UNAVAILABLE,
            "SAML signing is not configured",
        )
            .into_response();
    };
    match signer.metadata_xml() {
        Ok(xml) => (
            StatusCode::OK,
            [(header::CONTENT_TYPE, "application/samlmetadata+xml")],
            xml,
        )
            .into_response(),
        Err(error) => {
            eprintln!("idp-provider: SAML metadata signing failed: {error}");
            (StatusCode::INTERNAL_SERVER_ERROR, "metadata unavailable").into_response()
        }
    }
}

fn xml_escape(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

#[cfg(test)]
mod tests {
    use super::*;
    use rsa::pkcs1::DecodeRsaPrivateKey;
    use samael::{
        crypto::{Crypto, CryptoProvider},
        idp::{IdentityProvider, KeyType, Rsa},
    };
    use tower::ServiceExt;

    #[test]
    fn signed_metadata_advertises_the_configured_idp_profile() {
        // The oracle is samael's XML-DSig verifier: metadata must verify with
        // the matching test certificate and expose the settled bindings.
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
        let signed = signer.metadata_xml().unwrap();
        Crypto::verify_signed_xml(&signed, &cert, Some("ID")).unwrap();
        assert!(signed.contains(PERSISTENT_NAME_ID));
        assert!(signed.contains(HTTP_REDIRECT));
        assert!(signed.contains(HTTP_POST));
        assert!(signed.contains("https://idp.example/saml/sso"));
        assert!(signed.contains("http://www.w3.org/2001/04/xmlenc#sha256"));
        assert!(!signed.contains("http://www.w3.org/2000/09/xmldsig#sha1"));
    }

    #[test]
    fn metadata_escapes_the_issuer_before_signing() {
        let idp = IdentityProvider::generate_new(KeyType::Rsa(Rsa::Rsa2048)).unwrap();
        let cert = idp
            .create_certificate(&samael::idp::CertificateParams {
                common_name: "test-idp",
                issuer_name: "test-idp",
                days_until_expiration: 1,
            })
            .unwrap();
        let key = RsaPrivateKey::from_pkcs1_der(&idp.export_private_key_der().unwrap()).unwrap();
        let signer = MetadataSigner::new(
            "https://idp.example/?a=1&b=2",
            &key,
            cert.der_data().to_vec(),
        )
        .unwrap();
        let signed = signer.metadata_xml().unwrap();
        assert!(signed.contains("a=1&amp;b=2"));
        Crypto::verify_signed_xml(&signed, &cert, Some("ID")).unwrap();
    }

    #[tokio::test]
    async fn metadata_endpoint_returns_signed_metadata() {
        let idp = IdentityProvider::generate_new(KeyType::Rsa(Rsa::Rsa2048)).unwrap();
        let cert = idp
            .create_certificate(&samael::idp::CertificateParams {
                common_name: "test-idp",
                issuer_name: "test-idp",
                days_until_expiration: 1,
            })
            .unwrap();
        let key = RsaPrivateKey::from_pkcs1_der(&idp.export_private_key_der().unwrap()).unwrap();
        let cert_pem = format!(
            "-----BEGIN CERTIFICATE-----\n{}\n-----END CERTIFICATE-----\n",
            B64.encode(cert.der_data())
        );
        let jwks = crate::jwks_from_cert_pem(&cert_pem).unwrap();
        let signer =
            MetadataSigner::new("https://idp.example", &key, cert.der_data().to_vec()).unwrap();
        let app = crate::build_app_with_saml_metadata(
            crate::Config {
                issuer: "https://idp.example".into(),
                bind: "127.0.0.1:0".into(),
                oidc_cert_path: Default::default(),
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
            },
            jwks,
            None,
            Some(std::sync::Arc::new(signer)),
        );
        let response = app
            .oneshot(
                axum::http::Request::builder()
                    .uri("/saml/metadata")
                    .body(axum::body::Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            response.headers()[header::CONTENT_TYPE],
            "application/samlmetadata+xml"
        );
        let body = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .unwrap();
        let xml = String::from_utf8(body.to_vec()).unwrap();
        Crypto::verify_signed_xml(&xml, &cert, Some("ID")).unwrap();
        assert!(xml.contains("https://idp.example/saml/sso"));
    }
}
