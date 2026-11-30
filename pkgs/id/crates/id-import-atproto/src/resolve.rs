//! Identity resolution: handles and DIDs to verified identity material.
//!
//! Transport is injected (the id-import-notion pattern): a [`Fetcher`]
//! for HTTPS GETs and a [`DnsTxt`] for DNS TXT lookups, so the crate
//! itself never touches the network and every resolution path is testable
//! offline. Resolution rules, per the atproto identity spec:
//!
//! - **Handle → DID**: DNS TXT at `_atproto.<handle>` (`did=<did>`), or
//!   the HTTPS well-known `https://<handle>/.well-known/atproto-did`.
//!   The result is only accepted once the DID document lists the handle
//!   in `alsoKnownAs` (bidirectional verification).
//! - **did:plc**: the audit log is fetched and cryptographically verified
//!   ([`crate::plc::verify_log`]); the document is derived from the
//!   verified chain, never taken from the directory on trust.
//! - **did:web**: the document is fetched from
//!   `https://<host>/.well-known/did.json` (trust = DNS + TLS, as the
//!   method defines) and its `id` must match the DID.

use crate::did::{AtprotoKey, DidDocument};
use crate::error::{Error, Result};
use crate::plc;

/// An HTTPS GET transport, injected by the caller. Implementations must
/// return the response body for a 2xx response and an error otherwise
/// (redirect policy is the implementation's business).
pub trait Fetcher {
    /// Fetch `url`, returning the response body bytes.
    ///
    /// # Errors
    /// Returns an error string describing the transport failure.
    fn get(&mut self, url: &str) -> std::result::Result<Vec<u8>, String>;
}

/// A DNS TXT lookup transport, injected by the caller.
pub trait DnsTxt {
    /// Return the TXT record strings published at `name`.
    ///
    /// # Errors
    /// Returns an error string describing the lookup failure.
    fn lookup_txt(&mut self, name: &str) -> std::result::Result<Vec<String>, String>;
}

/// The default PLC directory base URL.
pub const PLC_DIRECTORY: &str = "https://plc.directory";

/// A fully resolved atproto identity: everything an ingest needs.
#[derive(Debug, Clone)]
pub struct ResolvedIdentity {
    /// The DID.
    pub did: String,
    /// The DID document (chain-derived for did:plc, fetched for did:web).
    pub document: DidDocument,
    /// The repo signing key from the document.
    pub repo_key: AtprotoKey,
    /// The PDS endpoint from the document.
    pub pds_endpoint: String,
}

fn identity_from_document(did: &str, document: DidDocument) -> Result<ResolvedIdentity> {
    if document.id != did {
        return Err(Error::DidMismatch {
            expected: did.to_string(),
            found: document.id.clone(),
        });
    }
    let repo_key = document.atproto_key()?;
    let pds_endpoint = document.pds_endpoint()?;
    Ok(ResolvedIdentity {
        did: did.to_string(),
        document,
        repo_key,
        pds_endpoint,
    })
}

/// Resolve a DID of any supported method (did:plc via the default PLC
/// directory, did:web) to its identity material.
///
/// # Errors
/// Returns an error on transport failure, an unsupported DID method, or
/// any verification failure.
pub fn resolve_did(fetcher: &mut dyn Fetcher, did: &str) -> Result<ResolvedIdentity> {
    resolve_did_with_plc_base(fetcher, did, PLC_DIRECTORY)
}

/// Like [`resolve_did`], with an explicit PLC directory base URL (for a
/// PLC mirror/replica endpoint).
///
/// # Errors
/// Returns an error on transport failure, an unsupported DID method, or
/// any verification failure.
pub fn resolve_did_with_plc_base(
    fetcher: &mut dyn Fetcher,
    did: &str,
    plc_base: &str,
) -> Result<ResolvedIdentity> {
    if did.starts_with("did:plc:") {
        resolve_did_plc(fetcher, did, plc_base)
    } else if did.starts_with("did:web:") {
        resolve_did_web(fetcher, did)
    } else {
        Err(Error::InvalidDid(format!(
            "unsupported DID method in {did:?} (only did:plc and did:web)"
        )))
    }
}

/// Resolve a did:plc by fetching and verifying its audit log.
///
/// # Errors
/// Returns an error on transport failure or any chain verification
/// failure (see [`plc::verify_log`]).
pub fn resolve_did_plc(
    fetcher: &mut dyn Fetcher,
    did: &str,
    plc_base: &str,
) -> Result<ResolvedIdentity> {
    let url = format!("{}/{did}/log", plc_base.trim_end_matches('/'));
    let body = fetcher.get(&url).map_err(|message| Error::Fetch {
        url: url.clone(),
        message,
    })?;
    let log_json: serde_json::Value = serde_json::from_slice(&body)?;
    let verified = plc::verify_log(&log_json)?;
    if verified.did != did {
        return Err(Error::DidMismatch {
            expected: did.to_string(),
            found: verified.did,
        });
    }
    identity_from_document(did, verified.document)
}

/// Resolve a did:web by fetching its DID document.
///
/// # Errors
/// Returns an error on transport failure, a document whose `id` differs
/// from the DID, or a document without the atproto key/PDS entries.
pub fn resolve_did_web(fetcher: &mut dyn Fetcher, did: &str) -> Result<ResolvedIdentity> {
    let rest = did
        .strip_prefix("did:web:")
        .ok_or_else(|| Error::InvalidDid(format!("not a did:web: {did:?}")))?;
    let parts: Vec<&str> = rest.split(':').collect();
    let host = parts[0].replace("%3A", ":");
    if host.is_empty() {
        return Err(Error::InvalidDid(format!(
            "did:web with empty host: {did:?}"
        )));
    }
    let url = if parts.len() == 1 {
        format!("https://{host}/.well-known/did.json")
    } else {
        format!("https://{host}/{}/did.json", parts[1..].join("/"))
    };
    let body = fetcher.get(&url).map_err(|message| Error::Fetch {
        url: url.clone(),
        message,
    })?;
    let doc_json: serde_json::Value = serde_json::from_slice(&body)?;
    let document = DidDocument::from_json(&doc_json)?;
    identity_from_document(did, document)
}

/// Resolve a handle to a DID (without resolving the DID itself): DNS TXT
/// first, then the HTTPS well-known document.
///
/// # Errors
/// Returns an error if neither source names a DID.
pub fn resolve_handle(
    fetcher: &mut dyn Fetcher,
    dns: &mut dyn DnsTxt,
    handle: &str,
) -> Result<String> {
    let dns_name = format!("_atproto.{handle}");
    if let Ok(records) = dns.lookup_txt(&dns_name) {
        for record in &records {
            if let Some(did) = record.trim().strip_prefix("did=") {
                let did = did.trim();
                if did.starts_with("did:") {
                    return Ok(did.to_string());
                }
            }
        }
    }
    let url = format!("https://{handle}/.well-known/atproto-did");
    let body = fetcher.get(&url).map_err(|message| Error::Fetch {
        url: url.clone(),
        message,
    })?;
    let text = String::from_utf8_lossy(&body);
    let did = text.trim().to_string();
    if !did.starts_with("did:") || did.contains(char::is_whitespace) {
        return Err(Error::Handle(format!(
            "well-known atproto-did for {handle} is not a bare DID: {did:?}"
        )));
    }
    Ok(did)
}

/// Resolve a handle all the way to identity material, including the
/// bidirectional check: the DID document must claim the handle back.
///
/// # Errors
/// Returns an error on any resolution failure, or [`Error::Handle`] if
/// the resolved document does not list `at://<handle>`.
pub fn resolve_handle_identity(
    fetcher: &mut dyn Fetcher,
    dns: &mut dyn DnsTxt,
    handle: &str,
) -> Result<ResolvedIdentity> {
    let did = resolve_handle(fetcher, dns, handle)?;
    let identity = resolve_did(fetcher, &did)?;
    if !identity.document.handles().iter().any(|h| h == handle) {
        return Err(Error::Handle(format!(
            "DID document for {did} does not claim handle {handle} in alsoKnownAs"
        )));
    }
    Ok(identity)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;

    #[derive(Default)]
    struct FakeFetcher {
        routes: BTreeMap<String, Vec<u8>>,
    }
    impl Fetcher for FakeFetcher {
        fn get(&mut self, url: &str) -> std::result::Result<Vec<u8>, String> {
            self.routes
                .get(url)
                .cloned()
                .ok_or_else(|| format!("no route for {url}"))
        }
    }

    struct FakeDns {
        records: BTreeMap<String, Vec<String>>,
    }
    impl DnsTxt for FakeDns {
        fn lookup_txt(&mut self, name: &str) -> std::result::Result<Vec<String>, String> {
            Ok(self.records.get(name).cloned().unwrap_or_default())
        }
    }

    fn web_document(did: &str, handle: &str) -> Vec<u8> {
        // A deterministic P-256 key (seed 7) as the repo key.
        let sk = p256::ecdsa::SigningKey::from_slice(&[7u8; 32]).unwrap();
        let compressed = sk.verifying_key().to_encoded_point(true);
        let mut key_bytes = [0u8; 33];
        key_bytes.copy_from_slice(compressed.as_bytes());
        let multibase = crate::did::AtprotoKey::P256(key_bytes)
            .did_key()
            .strip_prefix("did:key:")
            .unwrap()
            .to_string();
        serde_json::to_vec(&serde_json::json!({
            "id": did,
            "alsoKnownAs": [format!("at://{handle}")],
            "verificationMethod": [{
                "id": format!("{did}#atproto"),
                "type": "Multikey",
                "controller": did,
                "publicKeyMultibase": multibase
            }],
            "service": [{
                "id": format!("{did}#atproto_pds"),
                "type": "AtprotoPersonalDataServer",
                "serviceEndpoint": "https://pds.example.com"
            }]
        }))
        .unwrap()
    }

    /// Oracle: did:web resolution fetches `/.well-known/did.json`,
    /// checks the document id, and extracts key + endpoint.
    #[test]
    fn did_web_resolution_extracts_identity() {
        let mut fetcher = FakeFetcher::default();
        fetcher.routes.insert(
            "https://example.com/.well-known/did.json".to_string(),
            web_document("did:web:example.com", "alice.example.com"),
        );
        let identity = resolve_did_web(&mut fetcher, "did:web:example.com").unwrap();
        assert_eq!(identity.did, "did:web:example.com");
        assert_eq!(identity.pds_endpoint, "https://pds.example.com");
    }

    /// Oracle: a document served for one DID cannot answer for another.
    #[test]
    fn did_web_rejects_mismatched_document_id() {
        let mut fetcher = FakeFetcher::default();
        fetcher.routes.insert(
            "https://example.com/.well-known/did.json".to_string(),
            web_document("did:web:other.example.com", "alice.example.com"),
        );
        assert!(matches!(
            resolve_did_web(&mut fetcher, "did:web:example.com"),
            Err(Error::DidMismatch { .. })
        ));
    }

    /// Oracle: handle resolution prefers the DNS TXT `did=` record, and
    /// full handle→identity resolution enforces the bidirectional claim.
    #[test]
    fn handle_resolution_dns_and_bidirectional_check() {
        let mut fetcher = FakeFetcher::default();
        fetcher.routes.insert(
            "https://example.com/.well-known/did.json".to_string(),
            web_document("did:web:example.com", "alice.example.com"),
        );
        let mut dns = FakeDns {
            records: BTreeMap::from([(
                "_atproto.alice.example.com".to_string(),
                vec!["did=did:web:example.com".to_string()],
            )]),
        };
        let did = resolve_handle(&mut fetcher, &mut dns, "alice.example.com").unwrap();
        assert_eq!(did, "did:web:example.com");
        let identity =
            resolve_handle_identity(&mut fetcher, &mut dns, "alice.example.com").unwrap();
        assert_eq!(identity.did, "did:web:example.com");

        // Same DID, but asked for a handle the document does not claim.
        let mut dns2 = FakeDns {
            records: BTreeMap::from([(
                "_atproto.mallory.example.com".to_string(),
                vec!["did=did:web:example.com".to_string()],
            )]),
        };
        assert!(matches!(
            resolve_handle_identity(&mut fetcher, &mut dns2, "mallory.example.com"),
            Err(Error::Handle(_))
        ));
    }

    /// Oracle: with no DNS record, the well-known document supplies the
    /// DID; a garbage body is rejected.
    #[test]
    fn handle_resolution_well_known_fallback() {
        let mut fetcher = FakeFetcher::default();
        fetcher.routes.insert(
            "https://alice.example.com/.well-known/atproto-did".to_string(),
            b"did:web:example.com\n".to_vec(),
        );
        let mut dns = FakeDns {
            records: BTreeMap::new(),
        };
        assert_eq!(
            resolve_handle(&mut fetcher, &mut dns, "alice.example.com").unwrap(),
            "did:web:example.com"
        );
        fetcher.routes.insert(
            "https://bad.example.com/.well-known/atproto-did".to_string(),
            b"not a did".to_vec(),
        );
        assert!(resolve_handle(&mut fetcher, &mut dns, "bad.example.com").is_err());
    }
}
