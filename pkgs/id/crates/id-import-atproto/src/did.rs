//! DID keys and DID documents for atproto identities.
//!
//! atproto uses exactly two key types for repo signing and PLC rotation:
//! secp256k1 and NIST P-256, both as 33-byte compressed public keys,
//! written as `did:key` (multibase base58btc over a multicodec prefix) or
//! as `publicKeyMultibase` in DID documents (the same bytes, no `did:key:`
//! scheme prefix). Signatures are ECDSA over a sha-256 digest, in raw
//! `r || s` form, and must be low-S (atproto rejects malleable high-S
//! signatures); verification here enforces all of that.

use ecdsa::signature::hazmat::PrehashVerifier;
use serde_json::Value as Json;

use crate::error::{Error, Result};

const BASE58_ALPHABET: &[u8; 58] = b"123456789ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz";

/// Multicodec prefix bytes for secp256k1-pub (0xe7 as a varint).
const SEPC256K1_PREFIX: [u8; 2] = [0xe7, 0x01];
/// Multicodec prefix bytes for p256-pub (0x1200 as a varint).
const P256_PREFIX: [u8; 2] = [0x80, 0x24];

/// secp256k1 group order / 2 — signatures with `s` above this are high-S.
const SECP256K1_HALF_ORDER: [u8; 32] = [
    0x7f, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff,
    0x5d, 0x57, 0x6e, 0x73, 0x57, 0xa4, 0x50, 0x1d, 0xdf, 0xe9, 0x2f, 0x46, 0x68, 0x1b, 0x20, 0xa0,
];
/// P-256 group order / 2 — signatures with `s` above this are high-S.
const P256_HALF_ORDER: [u8; 32] = [
    0x7f, 0xff, 0xff, 0xff, 0x80, 0x00, 0x00, 0x00, 0x7f, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff,
    0xde, 0x73, 0x7d, 0x56, 0xd3, 0x8b, 0xcf, 0x42, 0x79, 0xdc, 0xe5, 0x61, 0x7a, 0xa9, 0x3a, 0x28,
];

/// An atproto public key (repo signing key or PLC rotation key).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AtprotoKey {
    /// secp256k1, 33-byte compressed encoding.
    Secp256k1([u8; 33]),
    /// NIST P-256, 33-byte compressed encoding.
    P256([u8; 33]),
}

impl AtprotoKey {
    /// Parse a full `did:key:z...` string.
    ///
    /// # Errors
    /// Returns [`Error::InvalidDid`] if the string is not a did:key of a
    /// supported key type.
    pub fn parse_did_key(did: &str) -> Result<Self> {
        let multibase = did
            .strip_prefix("did:key:")
            .ok_or_else(|| Error::InvalidDid(format!("not a did:key: {did:?}")))?;
        Self::from_public_key_multibase(multibase)
    }

    /// Parse a `publicKeyMultibase` value (`z` + base58btc of
    /// multicodec-prefixed compressed key bytes).
    ///
    /// # Errors
    /// Returns [`Error::InvalidDid`] on a wrong multibase, a wrong
    /// multicodec, or a wrong key length.
    pub fn from_public_key_multibase(multibase: &str) -> Result<Self> {
        let body = multibase.strip_prefix('z').ok_or_else(|| {
            Error::InvalidDid(format!(
                "public key multibase is not base58btc: {multibase:?}"
            ))
        })?;
        let bytes = base58_decode(body)?;
        Self::from_multicodec_bytes(&bytes)
    }

    /// Build a key from multicodec-prefixed compressed key bytes.
    ///
    /// # Errors
    /// Returns [`Error::InvalidDid`] for an unsupported multicodec or a
    /// key that is not 33 compressed bytes.
    pub fn from_multicodec_bytes(bytes: &[u8]) -> Result<Self> {
        if bytes.len() != 35 {
            return Err(Error::InvalidDid(format!(
                "multicodec key must be 35 bytes (2 prefix + 33 key), found {}",
                bytes.len()
            )));
        }
        let mut key = [0u8; 33];
        key.copy_from_slice(&bytes[2..]);
        if key[0] != 0x02 && key[0] != 0x03 {
            return Err(Error::InvalidDid(
                "public key is not in compressed form".to_string(),
            ));
        }
        if bytes[..2] == SEPC256K1_PREFIX {
            Ok(Self::Secp256k1(key))
        } else if bytes[..2] == P256_PREFIX {
            Ok(Self::P256(key))
        } else {
            Err(Error::InvalidDid(format!(
                "unsupported key multicodec prefix {:02x?}",
                &bytes[..2]
            )))
        }
    }

    /// The multicodec-prefixed compressed key bytes.
    #[must_use]
    pub fn to_multicodec_bytes(&self) -> Vec<u8> {
        let (prefix, key) = match self {
            Self::Secp256k1(key) => (SEPC256K1_PREFIX, key),
            Self::P256(key) => (P256_PREFIX, key),
        };
        let mut out = Vec::with_capacity(35);
        out.extend_from_slice(&prefix);
        out.extend_from_slice(key);
        out
    }

    /// The canonical `did:key:z...` string for this key.
    #[must_use]
    pub fn did_key(&self) -> String {
        format!("did:key:z{}", base58_encode(&self.to_multicodec_bytes()))
    }

    /// The compressed public key bytes.
    #[must_use]
    pub fn compressed_bytes(&self) -> &[u8; 33] {
        match self {
            Self::Secp256k1(key) | Self::P256(key) => key,
        }
    }

    /// Verify a raw `r || s` ECDSA signature over a sha-256 digest.
    ///
    /// # Errors
    /// Returns [`Error::Signature`] if the signature is malformed, is
    /// high-S, or does not verify against this key.
    pub fn verify(&self, digest: &[u8; 32], signature: &[u8]) -> Result<()> {
        if signature.len() != 64 {
            return Err(Error::Signature(format!(
                "signature must be 64 bytes (r || s), found {}",
                signature.len()
            )));
        }
        let mut s = [0u8; 32];
        s.copy_from_slice(&signature[32..]);
        let half_order = match self {
            Self::Secp256k1(_) => SECP256K1_HALF_ORDER,
            Self::P256(_) => P256_HALF_ORDER,
        };
        if s > half_order {
            return Err(Error::Signature(
                "signature is high-S; atproto requires low-S".to_string(),
            ));
        }
        let ok = match self {
            Self::Secp256k1(key) => {
                let vk = k256::ecdsa::VerifyingKey::from_sec1_bytes(key)
                    .map_err(|e| Error::Signature(format!("invalid secp256k1 key: {e}")))?;
                let sig = k256::ecdsa::Signature::from_slice(signature)
                    .map_err(|e| Error::Signature(format!("invalid signature: {e}")))?;
                vk.verify_prehash(digest, &sig).is_ok()
            }
            Self::P256(key) => {
                let vk = p256::ecdsa::VerifyingKey::from_sec1_bytes(key)
                    .map_err(|e| Error::Signature(format!("invalid P-256 key: {e}")))?;
                let sig = p256::ecdsa::Signature::from_slice(signature)
                    .map_err(|e| Error::Signature(format!("invalid signature: {e}")))?;
                vk.verify_prehash(digest, &sig).is_ok()
            }
        };
        if ok {
            Ok(())
        } else {
            Err(Error::Signature(
                "signature does not verify against the key".to_string(),
            ))
        }
    }
}

/// Decode base58btc (the multibase `z` alphabet).
///
/// # Errors
/// Returns [`Error::InvalidDid`] on characters outside the alphabet.
pub fn base58_decode(text: &str) -> Result<Vec<u8>> {
    let mut bytes: Vec<u8> = Vec::new();
    for ch in text.bytes() {
        let value = BASE58_ALPHABET
            .iter()
            .position(|&c| c == ch)
            .ok_or_else(|| Error::InvalidDid(format!("character {ch:?} is not base58")))?;
        let mut carry = value as u32;
        for byte in bytes.iter_mut().rev() {
            let cur = u32::from(*byte) * 58 + carry;
            *byte = (cur & 0xff) as u8;
            carry = cur >> 8;
        }
        while carry > 0 {
            bytes.insert(0, (carry & 0xff) as u8);
            carry >>= 8;
        }
    }
    // Leading '1's are leading zero bytes.
    let leading = text.bytes().take_while(|&c| c == b'1').count();
    let mut out = vec![0u8; leading];
    out.extend_from_slice(&bytes);
    Ok(out)
}

/// Encode bytes as base58btc.
#[must_use]
pub fn base58_encode(bytes: &[u8]) -> String {
    let leading = bytes.iter().take_while(|&&b| b == 0).count();
    let mut digits: Vec<u8> = Vec::new();
    for &byte in &bytes[leading..] {
        let mut carry = u32::from(byte);
        for digit in digits.iter_mut().rev() {
            let cur = u32::from(*digit) * 256 + carry;
            *digit = (cur % 58) as u8;
            carry = cur / 58;
        }
        while carry > 0 {
            digits.insert(0, (carry % 58) as u8);
            carry /= 58;
        }
    }
    let mut out = String::with_capacity(leading + digits.len());
    out.extend(std::iter::repeat_n('1', leading));
    for digit in digits {
        out.push(BASE58_ALPHABET[digit as usize] as char);
    }
    out
}

/// One `verificationMethod` entry of a DID document.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VerificationMethod {
    /// The method id (e.g. `did:plc:xyz#atproto`).
    pub id: String,
    /// The method type (e.g. `Multikey`).
    pub kind: String,
    /// The controlling DID.
    pub controller: String,
    /// The `publicKeyMultibase` value, when present.
    pub public_key_multibase: Option<String>,
}

/// One `service` entry of a DID document.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Service {
    /// The service id (e.g. `did:plc:xyz#atproto_pds`).
    pub id: String,
    /// The service type (e.g. `AtprotoPersonalDataServer`).
    pub kind: String,
    /// The service endpoint URL.
    pub endpoint: String,
}

/// A DID document, reduced to the fields atproto resolution needs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DidDocument {
    /// The document's own DID (`id`).
    pub id: String,
    /// `alsoKnownAs` URIs (handles appear as `at://<handle>`).
    pub also_known_as: Vec<String>,
    /// `verificationMethod` entries.
    pub verification_methods: Vec<VerificationMethod>,
    /// `service` entries.
    pub services: Vec<Service>,
}

impl DidDocument {
    /// Parse a DID document from its JSON form (the did:web and
    /// plc.directory document shapes).
    ///
    /// # Errors
    /// Returns [`Error::Missing`] if the document has no `id`, and
    /// [`Error::InvalidDid`] on structurally wrong fields.
    pub fn from_json(json: &Json) -> Result<Self> {
        let id = json
            .get("id")
            .and_then(Json::as_str)
            .ok_or_else(|| Error::Missing("DID document has no string `id`".to_string()))?
            .to_string();
        let also_known_as = match json.get("alsoKnownAs") {
            Some(Json::Array(items)) => items
                .iter()
                .filter_map(|i| i.as_str().map(str::to_string))
                .collect(),
            _ => Vec::new(),
        };
        let mut verification_methods = Vec::new();
        if let Some(Json::Array(items)) = json.get("verificationMethod") {
            for item in items {
                let vm_id = item
                    .get("id")
                    .and_then(Json::as_str)
                    .ok_or_else(|| Error::InvalidDid("verificationMethod without id".to_string()))?
                    .to_string();
                verification_methods.push(VerificationMethod {
                    id: vm_id,
                    kind: item
                        .get("type")
                        .and_then(Json::as_str)
                        .unwrap_or_default()
                        .to_string(),
                    controller: item
                        .get("controller")
                        .and_then(Json::as_str)
                        .unwrap_or_default()
                        .to_string(),
                    public_key_multibase: item
                        .get("publicKeyMultibase")
                        .and_then(Json::as_str)
                        .map(str::to_string),
                });
            }
        }
        let mut services = Vec::new();
        if let Some(Json::Array(items)) = json.get("service") {
            for item in items {
                let svc_id = item
                    .get("id")
                    .and_then(Json::as_str)
                    .ok_or_else(|| Error::InvalidDid("service without id".to_string()))?
                    .to_string();
                let endpoint = match item.get("serviceEndpoint") {
                    Some(Json::String(s)) => s.clone(),
                    Some(Json::Array(arr)) => arr
                        .first()
                        .and_then(Json::as_str)
                        .ok_or_else(|| {
                            Error::InvalidDid("serviceEndpoint array has no string".to_string())
                        })?
                        .to_string(),
                    _ => {
                        return Err(Error::InvalidDid(
                            "service without string serviceEndpoint".to_string(),
                        ));
                    }
                };
                services.push(Service {
                    id: svc_id,
                    kind: item
                        .get("type")
                        .and_then(Json::as_str)
                        .unwrap_or_default()
                        .to_string(),
                    endpoint,
                });
            }
        }
        Ok(Self {
            id,
            also_known_as,
            verification_methods,
            services,
        })
    }

    /// The handles this document claims (the `at://` entries of
    /// `alsoKnownAs`, scheme stripped).
    #[must_use]
    pub fn handles(&self) -> Vec<String> {
        self.also_known_as
            .iter()
            .filter_map(|aka| aka.strip_prefix("at://").map(str::to_string))
            .collect()
    }

    /// The repo signing key: the verification method whose id fragment is
    /// `atproto`.
    ///
    /// # Errors
    /// Returns [`Error::Missing`] if there is no such method or it carries
    /// no usable `publicKeyMultibase`.
    pub fn atproto_key(&self) -> Result<AtprotoKey> {
        let vm = self
            .verification_methods
            .iter()
            .find(|vm| vm.id == "#atproto" || vm.id.ends_with("#atproto"))
            .ok_or_else(|| {
                Error::Missing(format!("DID document {} has no #atproto key", self.id))
            })?;
        let multibase = vm.public_key_multibase.as_deref().ok_or_else(|| {
            Error::Missing(format!(
                "#atproto method {} has no publicKeyMultibase",
                vm.id
            ))
        })?;
        AtprotoKey::from_public_key_multibase(multibase)
    }

    /// The PDS endpoint: the service whose id fragment is `atproto_pds`.
    ///
    /// # Errors
    /// Returns [`Error::Missing`] if there is no such service.
    pub fn pds_endpoint(&self) -> Result<String> {
        self.services
            .iter()
            .find(|svc| svc.id == "#atproto_pds" || svc.id.ends_with("#atproto_pds"))
            .map(|svc| svc.endpoint.clone())
            .ok_or_else(|| {
                Error::Missing(format!(
                    "DID document {} has no #atproto_pds service",
                    self.id
                ))
            })
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use ecdsa::signature::hazmat::PrehashSigner;
    use sha2::{Digest, Sha256};

    use super::*;

    fn p256_keypair() -> (p256::ecdsa::SigningKey, AtprotoKey) {
        let sk = p256::ecdsa::SigningKey::from_slice(&[7u8; 32]).unwrap();
        let vk = sk.verifying_key();
        let compressed = vk.to_encoded_point(true);
        let mut bytes = [0u8; 33];
        bytes.copy_from_slice(compressed.as_bytes());
        (sk, AtprotoKey::P256(bytes))
    }

    fn secp_keypair() -> (k256::ecdsa::SigningKey, AtprotoKey) {
        let sk = k256::ecdsa::SigningKey::from_slice(&[9u8; 32]).unwrap();
        let vk = sk.verifying_key();
        let compressed = vk.to_encoded_point(true);
        let mut bytes = [0u8; 33];
        bytes.copy_from_slice(compressed.as_bytes());
        (sk, AtprotoKey::Secp256k1(bytes))
    }

    /// Oracle: a did:key string built from a known key parses back to the
    /// same key, and the multibase body matches the did:key spec's
    /// construction (z + base58btc(multicodec || compressed key)).
    #[test]
    fn did_key_roundtrips_for_both_curves() {
        let (_, p) = p256_keypair();
        assert_eq!(AtprotoKey::parse_did_key(&p.did_key()).unwrap(), p);
        let (_, k) = secp_keypair();
        assert_eq!(AtprotoKey::parse_did_key(&k.did_key()).unwrap(), k);
        // secp256k1 did:keys start zQ3s (0xe7 0x01 prefix); P-256 with zDn.
        assert!(k.did_key().starts_with("did:key:zQ3s"), "{}", k.did_key());
        assert!(p.did_key().starts_with("did:key:zDn"), "{}", p.did_key());
    }

    /// Oracle: signatures made by the matching signing key verify; the
    /// same signature under the other curve's key, or over a different
    /// digest, does not.
    #[test]
    fn verify_accepts_own_signature_and_rejects_others() {
        let digest: [u8; 32] = Sha256::digest(b"commit bytes").into();
        let (sk, key) = p256_keypair();
        let sig: p256::ecdsa::Signature = sk.sign_prehash(&digest).unwrap();
        key.verify(&digest, &sig.to_bytes()).unwrap();
        let other_digest: [u8; 32] = Sha256::digest(b"other bytes").into();
        assert!(key.verify(&other_digest, &sig.to_bytes()).is_err());
        let (_, other_key) = secp_keypair();
        assert!(other_key.verify(&digest, &sig.to_bytes()).is_err());

        let (sk2, key2) = secp_keypair();
        let sig2: k256::ecdsa::Signature = sk2.sign_prehash(&digest).unwrap();
        key2.verify(&digest, &sig2.to_bytes()).unwrap();
    }

    /// Oracle: negating s (s' = n − s) yields the malleable high-S twin of
    /// a valid signature; atproto verification must reject it even though
    /// plain ECDSA would accept it.
    #[test]
    fn verify_rejects_high_s_signatures() {
        fn negate_s(sig: &[u8], order: [u8; 32]) -> Vec<u8> {
            let mut out = sig.to_vec();
            // s' = order - s (big-endian subtraction)
            let mut borrow = 0i32;
            for i in (0..32).rev() {
                let d = i32::from(order[i]) - i32::from(sig[32 + i]) - borrow;
                if d < 0 {
                    out[32 + i] = (d + 256) as u8;
                    borrow = 1;
                } else {
                    out[32 + i] = d as u8;
                    borrow = 0;
                }
            }
            out
        }
        const SECP_ORDER: [u8; 32] = [
            0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff,
            0xff, 0xfe, 0xba, 0xae, 0xdc, 0xe6, 0xaf, 0x48, 0xa0, 0x3b, 0xbf, 0xd2, 0x5e, 0x8c,
            0xd0, 0x36, 0x41, 0x41,
        ];
        let digest: [u8; 32] = Sha256::digest(b"x").into();
        let (sk, key) = secp_keypair();
        let sig: k256::ecdsa::Signature = sk.sign_prehash(&digest).unwrap();
        let bytes = sig.to_bytes();
        key.verify(&digest, &bytes).unwrap();
        let high = negate_s(&bytes, SECP_ORDER);
        assert!(key.verify(&digest, &high).is_err());
    }

    /// Oracle: base58btc matches the published "hello world" vector and
    /// round-trips leading zero bytes.
    #[test]
    fn base58_matches_known_vector() {
        assert_eq!(base58_encode(b"hello world"), "StV1DL6CwTryKyV");
        assert_eq!(base58_decode("StV1DL6CwTryKyV").unwrap(), b"hello world");
        assert_eq!(
            base58_decode(&base58_encode(&[0, 0, 1, 2])).unwrap(),
            vec![0, 0, 1, 2]
        );
    }

    /// Oracle: a DID document JSON of the plc.directory shape yields its
    /// atproto key and PDS endpoint; a document without them errors.
    #[test]
    fn document_extracts_atproto_key_and_pds() {
        let (_, key) = p256_keypair();
        let doc_json = serde_json::json!({
            "id": "did:plc:xyz",
            "alsoKnownAs": ["at://alice.example.com"],
            "verificationMethod": [{
                "id": "did:plc:xyz#atproto",
                "type": "Multikey",
                "controller": "did:plc:xyz",
                "publicKeyMultibase": key.did_key().strip_prefix("did:key:").unwrap()
            }],
            "service": [{
                "id": "did:plc:xyz#atproto_pds",
                "type": "AtprotoPersonalDataServer",
                "serviceEndpoint": "https://pds.example.com"
            }]
        });
        let doc = DidDocument::from_json(&doc_json).unwrap();
        assert_eq!(doc.atproto_key().unwrap(), key);
        assert_eq!(doc.pds_endpoint().unwrap(), "https://pds.example.com");
        assert_eq!(doc.handles(), vec!["alice.example.com".to_string()]);

        let bare = DidDocument::from_json(&serde_json::json!({"id": "did:web:x"})).unwrap();
        assert!(bare.atproto_key().is_err());
        assert!(bare.pds_endpoint().is_err());
    }
}
