//! did:plc audit-log verification (issue #13787 open question 1, answered
//! per the issue's own recommendation: option (b), verify the chain).
//!
//! plc.directory is trusted only for availability. For each log entry
//! this module checks, along the effective (non-nullified) chain:
//!
//! - the entry CID recomputes from the operation as served (DAG-CBOR of
//!   the operation JSON, `sig` included — the directory's own convention);
//! - `prev` links each operation to the previous entry's CID (genesis has
//!   `prev: null`);
//! - each operation's signature — over the DAG-CBOR of the operation with
//!   `sig` removed — verifies against a rotation key of the *previous*
//!   operation (the genesis operation is signed by one of its own
//!   rotation keys).
//!
//! The DID document is then derived from the final operation's state, so
//! the repo signing key and PDS endpoint a caller uses are the ones the
//! chain itself vouches for. Legacy `create` genesis operations (the
//! pre-`plc_operation` format) are mapped onto the same state shape.

use std::collections::BTreeMap;

use serde_json::Value as Json;
use sha2::{Digest, Sha256};

use crate::cbor::Value;
use crate::cid::Cid;
use crate::did::{AtprotoKey, DidDocument, Service, VerificationMethod};
use crate::error::{Error, Result};

/// One service entry inside a PLC operation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlcService {
    /// Service type (e.g. `AtprotoPersonalDataServer`).
    pub kind: String,
    /// Service endpoint URL.
    pub endpoint: String,
}

/// A parsed PLC operation (modern `plc_operation` or legacy `create`,
/// both normalized to this shape; `legacy_create` records the source).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlcOperation {
    /// The DID this operation updates.
    pub did: String,
    /// CID of the previous operation, or `None` for the genesis op.
    pub prev: Option<Cid>,
    /// Rotation keys, as parsed keys (the JSON carries did:key strings).
    pub rotation_keys: Vec<AtprotoKey>,
    /// Verification methods by name (e.g. `atproto` → did:key string).
    pub verification_methods: BTreeMap<String, String>,
    /// `alsoKnownAs` URIs.
    pub also_known_as: Vec<String>,
    /// Services by name (e.g. `atproto_pds`).
    pub services: BTreeMap<String, PlcService>,
    /// The operation signature (base64url-decoded, raw `r || s`).
    pub sig: Vec<u8>,
    /// True if the source JSON was a legacy `create` operation.
    pub legacy_create: bool,
}

/// One entry of a PLC audit log as served by the directory.
#[derive(Debug, Clone)]
pub struct PlcLogEntry {
    /// The DID the entry belongs to.
    pub did: String,
    /// The parsed operation.
    pub operation: PlcOperation,
    /// The operation JSON exactly as served (kept because the entry CID
    /// and the signature are computed over this form).
    pub operation_json: Json,
    /// The entry CID the directory claims.
    pub cid: Cid,
    /// Whether a later fork resolution nullified this entry.
    pub nullified: bool,
    /// The directory's `createdAt` timestamp string.
    pub created_at: String,
}

/// A PLC audit log whose effective chain verified end to end.
#[derive(Debug, Clone)]
pub struct VerifiedPlcLog {
    /// The DID.
    pub did: String,
    /// The DID document derived from the final effective operation.
    pub document: DidDocument,
    /// Number of effective (non-nullified) entries in the chain.
    pub effective_entries: usize,
}

fn base64url_decode(text: &str) -> Result<Vec<u8>> {
    let stripped = text.trim_end_matches('=');
    data_encoding::BASE64URL_NOPAD
        .decode(stripped.as_bytes())
        .map_err(|_| Error::InvalidDid(format!("signature is not base64url: {text:?}")))
}

fn json_string_list(value: Option<&Json>) -> Vec<String> {
    match value {
        Some(Json::Array(items)) => items
            .iter()
            .filter_map(|i| i.as_str().map(str::to_string))
            .collect(),
        _ => Vec::new(),
    }
}

impl PlcOperation {
    /// Parse one operation from its JSON form.
    ///
    /// # Errors
    /// Returns [`Error::InvalidDid`] / [`Error::Missing`] on malformed
    /// operations (no `sig`, unparseable keys, wrong `type`).
    pub fn from_json(json: &Json) -> Result<Self> {
        let op_type = json.get("type").and_then(Json::as_str).unwrap_or_default();
        let did = json
            .get("did")
            .and_then(Json::as_str)
            .ok_or_else(|| Error::Missing("PLC operation has no `did`".to_string()))?
            .to_string();
        let prev = match json.get("prev") {
            None | Some(Json::Null) => None,
            Some(Json::String(s)) => Some(Cid::parse(s)?),
            Some(_) => {
                return Err(Error::InvalidDid(
                    "PLC operation `prev` is not a CID string or null".to_string(),
                ));
            }
        };
        let sig_text = json
            .get("sig")
            .and_then(Json::as_str)
            .ok_or_else(|| Error::Missing("PLC operation has no `sig`".to_string()))?;
        let sig = base64url_decode(sig_text)?;
        match op_type {
            "plc_operation" => {
                let mut rotation_keys = Vec::new();
                for key_text in json_string_list(json.get("rotationKeys")) {
                    rotation_keys.push(AtprotoKey::parse_did_key(&key_text)?);
                }
                if rotation_keys.is_empty() {
                    return Err(Error::Missing(
                        "PLC operation has no rotation keys".to_string(),
                    ));
                }
                let mut verification_methods = BTreeMap::new();
                if let Some(Json::Object(map)) = json.get("verificationMethods") {
                    for (name, value) in map {
                        if let Some(text) = value.as_str() {
                            verification_methods.insert(name.clone(), text.to_string());
                        }
                    }
                }
                let mut services = BTreeMap::new();
                if let Some(Json::Object(map)) = json.get("services") {
                    for (name, value) in map {
                        let kind = value
                            .get("type")
                            .and_then(Json::as_str)
                            .unwrap_or_default()
                            .to_string();
                        let endpoint = value
                            .get("endpoint")
                            .and_then(Json::as_str)
                            .unwrap_or_default()
                            .to_string();
                        services.insert(name.clone(), PlcService { kind, endpoint });
                    }
                }
                Ok(Self {
                    did,
                    prev,
                    rotation_keys,
                    verification_methods,
                    also_known_as: json_string_list(json.get("alsoKnownAs")),
                    services,
                    sig,
                    legacy_create: false,
                })
            }
            "create" => {
                // Legacy genesis format: signingKey is the repo key,
                // recoveryKey is the single rotation key, handle/service
                // are singular fields.
                let signing_key = json
                    .get("signingKey")
                    .and_then(Json::as_str)
                    .ok_or_else(|| Error::Missing("legacy create has no signingKey".to_string()))?
                    .to_string();
                let recovery_key =
                    json.get("recoveryKey")
                        .and_then(Json::as_str)
                        .ok_or_else(|| {
                            Error::Missing("legacy create has no recoveryKey".to_string())
                        })?;
                let handle = json
                    .get("handle")
                    .and_then(Json::as_str)
                    .unwrap_or_default()
                    .to_string();
                let endpoint = json
                    .get("service")
                    .and_then(Json::as_str)
                    .unwrap_or_default()
                    .to_string();
                let mut verification_methods = BTreeMap::new();
                verification_methods.insert("atproto".to_string(), signing_key);
                let mut services = BTreeMap::new();
                services.insert(
                    "atproto_pds".to_string(),
                    PlcService {
                        kind: "AtprotoPersonalDataServer".to_string(),
                        endpoint,
                    },
                );
                Ok(Self {
                    did,
                    prev,
                    rotation_keys: vec![AtprotoKey::parse_did_key(recovery_key)?],
                    verification_methods,
                    also_known_as: vec![format!("at://{handle}")],
                    services,
                    sig,
                    legacy_create: true,
                })
            }
            other => Err(Error::InvalidDid(format!(
                "unsupported PLC operation type {other:?}"
            ))),
        }
    }

    /// The DAG-CBOR bytes this operation's signature covers: the
    /// operation JSON with `sig` removed, canonically encoded.
    fn signing_bytes(operation_json: &Json) -> Result<Vec<u8>> {
        let mut unsigned = operation_json.clone();
        if let Json::Object(map) = &mut unsigned {
            map.remove("sig");
        }
        Value::from_json(&unsigned)?.encode_canonical()
    }

    /// The CID the directory should claim for this operation: DAG-CBOR of
    /// the operation JSON as served, `sig` included.
    fn entry_cid(operation_json: &Json) -> Result<Cid> {
        Ok(Cid::for_bytes(
            &Value::from_json(operation_json)?.encode_canonical()?,
        ))
    }

    /// Derive the DID document this operation's state describes.
    fn to_document(&self) -> DidDocument {
        let verification_methods = self
            .verification_methods
            .iter()
            .map(|(name, did_key)| VerificationMethod {
                id: format!("{}#{name}", self.did),
                kind: "Multikey".to_string(),
                controller: self.did.clone(),
                public_key_multibase: did_key.strip_prefix("did:key:").map(str::to_string),
            })
            .collect();
        let services = self
            .services
            .iter()
            .map(|(name, svc)| Service {
                id: format!("{}#{name}", self.did),
                kind: svc.kind.clone(),
                endpoint: svc.endpoint.clone(),
            })
            .collect();
        DidDocument {
            id: self.did.clone(),
            also_known_as: self.also_known_as.clone(),
            verification_methods,
            services,
        }
    }
}

impl PlcLogEntry {
    /// Parse one audit-log entry from its JSON form.
    ///
    /// # Errors
    /// Returns an error if the entry lacks its `cid`/`operation` or the
    /// operation is malformed.
    pub fn from_json(json: &Json) -> Result<Self> {
        let did = json
            .get("did")
            .and_then(Json::as_str)
            .ok_or_else(|| Error::Missing("PLC log entry has no `did`".to_string()))?
            .to_string();
        let operation_json = json
            .get("operation")
            .cloned()
            .ok_or_else(|| Error::Missing("PLC log entry has no `operation`".to_string()))?;
        let operation = PlcOperation::from_json(&operation_json)?;
        let cid_text = json
            .get("cid")
            .and_then(Json::as_str)
            .ok_or_else(|| Error::Missing("PLC log entry has no `cid`".to_string()))?;
        Ok(Self {
            did,
            operation,
            operation_json,
            cid: Cid::parse(cid_text)?,
            nullified: json
                .get("nullified")
                .and_then(Json::as_bool)
                .unwrap_or(false),
            created_at: json
                .get("createdAt")
                .and_then(Json::as_str)
                .unwrap_or_default()
                .to_string(),
        })
    }
}

/// Verify a whole PLC audit log (the JSON array the directory serves at
/// `/{did}/log`) and derive the current DID document from its final
/// effective operation.
///
/// # Errors
/// Returns [`Error::PlcChain`] naming the first entry whose CID,
/// `prev` link, or signature fails, and [`Error::Missing`] for an empty
/// or fully nullified log.
pub fn verify_log(log_json: &Json) -> Result<VerifiedPlcLog> {
    let entries_json = log_json
        .as_array()
        .ok_or_else(|| Error::Missing("PLC audit log is not a JSON array".to_string()))?;
    let mut entries = Vec::with_capacity(entries_json.len());
    for entry_json in entries_json {
        entries.push(PlcLogEntry::from_json(entry_json)?);
    }
    let effective: Vec<&PlcLogEntry> = entries.iter().filter(|e| !e.nullified).collect();
    let first = effective
        .first()
        .ok_or_else(|| Error::Missing("PLC audit log has no effective entries".to_string()))?;
    let did = first.did.clone();

    for (index, entry) in effective.iter().enumerate() {
        let chain_err = |message: String| Error::PlcChain { index, message };
        if entry.did != did || entry.operation.did != did {
            return Err(chain_err(format!(
                "entry DID {} / operation DID {} does not match log DID {did}",
                entry.did, entry.operation.did
            )));
        }
        // Entry CID recomputes from the operation as served.
        let computed = PlcOperation::entry_cid(&entry.operation_json)
            .map_err(|e| chain_err(format!("cannot recompute entry CID: {e}")))?;
        if computed != entry.cid {
            return Err(chain_err(format!(
                "entry CID mismatch: directory claims {}, operation hashes to {computed}",
                entry.cid
            )));
        }
        // prev linkage along the effective chain.
        let expected_prev = if index == 0 {
            None
        } else {
            Some(effective[index - 1].cid)
        };
        if entry.operation.prev != expected_prev {
            return Err(chain_err(format!(
                "prev link mismatch: operation says {:?}, expected {expected_prev:?}",
                entry.operation.prev
            )));
        }
        // Signature: genesis signs with its own rotation keys; later ops
        // sign with the previous op's rotation keys.
        let signing_keys: &[AtprotoKey] = if index == 0 {
            &entry.operation.rotation_keys
        } else {
            &effective[index - 1].operation.rotation_keys
        };
        let signing_bytes = PlcOperation::signing_bytes(&entry.operation_json)
            .map_err(|e| chain_err(format!("cannot encode signing bytes: {e}")))?;
        let digest: [u8; 32] = Sha256::digest(&signing_bytes).into();
        let verified = signing_keys
            .iter()
            .any(|key| key.verify(&digest, &entry.operation.sig).is_ok());
        if !verified {
            return Err(chain_err(
                "operation signature does not verify against the prior rotation keys".to_string(),
            ));
        }
    }

    let last = effective[effective.len() - 1];
    Ok(VerifiedPlcLog {
        did,
        document: last.operation.to_document(),
        effective_entries: effective.len(),
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use ecdsa::signature::hazmat::PrehashSigner;

    use super::*;
    use crate::did::AtprotoKey;

    struct KeyMaterial {
        sk: p256::ecdsa::SigningKey,
        key: AtprotoKey,
    }

    fn key_material(seed: u8) -> KeyMaterial {
        let sk = p256::ecdsa::SigningKey::from_slice(&[seed; 32]).unwrap();
        let compressed = sk.verifying_key().to_encoded_point(true);
        let mut bytes = [0u8; 33];
        bytes.copy_from_slice(compressed.as_bytes());
        KeyMaterial {
            sk,
            key: AtprotoKey::P256(bytes),
        }
    }

    /// Build one signed plc_operation JSON: sign the unsigned form, then
    /// attach the signature. Returns the operation JSON (with sig).
    fn signed_op(
        did: &str,
        prev: Option<Cid>,
        rotation: &[&KeyMaterial],
        signer: &KeyMaterial,
        handle: &str,
        repo_key: &KeyMaterial,
    ) -> Json {
        let mut op = serde_json::json!({
            "type": "plc_operation",
            "did": did,
            "prev": prev.map(|c| c.to_string()),
            "rotationKeys": rotation.iter().map(|k| k.key.did_key()).collect::<Vec<_>>(),
            "verificationMethods": {"atproto": repo_key.key.did_key()},
            "alsoKnownAs": [format!("at://{handle}")],
            "services": {"atproto_pds": {"type": "AtprotoPersonalDataServer", "endpoint": "https://pds.example.com"}},
        });
        let signing_bytes = PlcOperation::signing_bytes(&op).unwrap();
        let digest: [u8; 32] = Sha256::digest(&signing_bytes).into();
        let sig: p256::ecdsa::Signature = signer.sk.sign_prehash(&digest).unwrap();
        // Real PLC operations carry low-S signatures (atproto requires
        // them, and `AtprotoKey::verify` enforces it); normalize so the
        // fixture signs the way a real client would — a raw high-S
        // signature is rejected at the signer's own entry, before the
        // chain property under test is ever reached.
        let sig = sig.normalize_s().unwrap_or(sig);
        op["sig"] = Json::String(data_encoding::BASE64URL_NOPAD.encode(&sig.to_bytes()));
        op
    }

    fn entry(did: &str, op: Json, nullified: bool) -> Json {
        let cid = PlcOperation::entry_cid(&op).unwrap();
        serde_json::json!({
            "did": did,
            "operation": op,
            "cid": cid.to_string(),
            "nullified": nullified,
            "createdAt": "2026-01-01T00:00:00.000Z",
        })
    }

    fn two_op_log() -> (Json, KeyMaterial, KeyMaterial) {
        let did = "did:plc:testsubject";
        let rot_a = key_material(3);
        let rot_b = key_material(4);
        let repo = key_material(5);
        let genesis = signed_op(did, None, &[&rot_a], &rot_a, "alice.example.com", &repo);
        let genesis_cid = PlcOperation::entry_cid(&genesis).unwrap();
        // Second op rotates rotation keys to rot_b, signed by rot_a.
        let second = signed_op(
            did,
            Some(genesis_cid),
            &[&rot_b],
            &rot_a,
            "alice.example.com",
            &repo,
        );
        (
            Json::Array(vec![entry(did, genesis, false), entry(did, second, false)]),
            rot_b,
            repo,
        )
    }

    /// Oracle: a self-built two-operation chain (genesis + one rotation)
    /// verifies, and the derived document carries the final op's repo key,
    /// handle, and PDS endpoint.
    #[test]
    fn verifies_a_two_op_chain_and_derives_the_document() {
        let (log, _rot_b, repo) = two_op_log();
        let verified = verify_log(&log).unwrap();
        assert_eq!(verified.did, "did:plc:testsubject");
        assert_eq!(verified.effective_entries, 2);
        assert_eq!(verified.document.atproto_key().unwrap(), repo.key);
        assert_eq!(verified.document.handles(), vec!["alice.example.com"]);
        assert_eq!(
            verified.document.pds_endpoint().unwrap(),
            "https://pds.example.com"
        );
    }

    /// Oracle: an operation whose contents were altered after signing
    /// (with the entry CID honestly recomputed, so only the signature can
    /// catch it) fails chain verification at that entry.
    #[test]
    fn rejects_an_op_altered_after_signing() {
        let (mut log, _, _) = two_op_log();
        let mut second = log[1]["operation"].clone();
        second["alsoKnownAs"] = serde_json::json!(["at://mallory.example.com"]);
        log[1] = entry("did:plc:testsubject", second, false);
        let err = verify_log(&log).unwrap_err();
        assert!(matches!(err, Error::PlcChain { index: 1, .. }), "{err:?}");
    }

    /// Oracle: an operation whose `prev` points anywhere but the prior
    /// entry's CID fails, even when correctly signed for its contents.
    #[test]
    fn rejects_a_broken_prev_link() {
        let did = "did:plc:testsubject";
        let rot = key_material(3);
        let repo = key_material(5);
        let genesis = signed_op(did, None, &[&rot], &rot, "a.example.com", &repo);
        let wrong_prev = Cid::for_bytes(b"not the genesis");
        let second = signed_op(did, Some(wrong_prev), &[&rot], &rot, "a.example.com", &repo);
        let log = Json::Array(vec![entry(did, genesis, false), entry(did, second, false)]);
        let err = verify_log(&log).unwrap_err();
        assert!(matches!(err, Error::PlcChain { index: 1, .. }), "{err:?}");
    }

    /// Oracle: nullified (fork-loser) entries are excluded from the
    /// effective chain — a log whose only continuation was nullified
    /// still verifies on its surviving prefix.
    #[test]
    fn nullified_entries_are_excluded_from_the_chain() {
        let (mut log, _, _) = two_op_log();
        // Append a nullified third entry with garbage linkage; it must be
        // ignored rather than failing the log.
        let mut bogus = log[1]["operation"].clone();
        bogus["prev"] = Json::String(Cid::for_bytes(b"bogus").to_string());
        log.as_array_mut()
            .unwrap()
            .push(entry("did:plc:testsubject", bogus, true));
        let verified = verify_log(&log).unwrap();
        assert_eq!(verified.effective_entries, 2);
    }
}
