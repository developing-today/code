//! Hosted export and import (spec §6; tracker #2852 slice 4, #3810).
//!
//! Implements the export format (§6.1) and the self-hosted node's
//! import verification (§6.2 steps 1–3) for hosted ID stores, over the
//! record types slices 1–2 landed in [`crate::hosted_binding`]. The
//! client-side-encryption choice (§7) is threaded through the export
//! from the binding record: [`ExportManifest::client_side_encryption`]
//! mirrors [`BindingRecord::client_side_encryption`], and a verified
//! import reports it so the importing node knows the payloads it is
//! about to ingest are ciphertext it cannot read without the user's
//! keys.
//!
//! ## What is here
//!
//! - [`ExportObject`] / [`ExportBlob`]: self-authenticating content.
//!   An object's bytes are a stored signed envelope (a p2panda
//!   header, the graph's native object form) carried verbatim; its
//!   hash is SHA-256 of those bytes and its signature is the
//!   envelope's own signature, over the canonical header encoding,
//!   by the envelope's author. A blob's hash is SHA-256 of its
//!   bytes. Objects carry the blob hashes they cite.
//! - [`ExportManifest`]: `{export_id, binding_id, iroh_id, created_at,
//!   object_count, blob_count, sha256 of the concatenated object
//!   hashes}` (§6.1 item 4), signed by the user's Iroh root key when
//!   available; when it is not (e.g. export during a lost-key rebind
//!   wait) the service signs instead and the manifest is marked
//!   `unkeyed_export`.
//! - [`build_export`]: assemble an export in canonical (hash) order
//!   from a binding record, its rebind records, objects, and blobs.
//! - [`verify_import`]: §6.2 verification, before anything is
//!   ingested. Every refusal is a typed [`ExportError`] naming the
//!   rule that failed; a partial or tampered export imports nothing.
//!
//! ## Production (slice 4b, #13157)
//!
//! The enumeration of a live per-user store and R2 blob fetching
//! live in the hosted data plane: `hosted-worker/src/export.ts`
//! enumerates the DO's applied events and fetches the blobs they
//! cite, and the DO's `GET /v1/bridge/export` route serves the sets
//! in the wire shape of these types for [`build_export`] to
//! assemble. [`ExportObject::from_envelope`] is the same mapping on
//! this side. The object-model mapping the wiring settles —
//! envelope bytes verbatim, SHA-256 as the export-layer digest,
//! the envelope's own signature as the object's signature, blob
//! citations resolved by content from BLAKE3 to SHA-256 — is
//! recorded in the spec as §6.3. Ingest itself (§6.2 step 4) lives
//! in [`crate::hosted_ingest`], downstream of a verified import.

use std::fmt as admission_fmt;
use std::path::Path;
use std::sync::Arc;

use ed25519_dalek::{Signature, Signer, SigningKey, VerifyingKey};
use id_core::admission_gate::{
    AdmissionContext, AdmissionGate, AdmissionReceipt, AdmissionRejection,
};
use id_core::signed_envelope::{Envelope, EnvelopeError};
use id_store::admission::{
    AdmissionPipeline, Annotation, FileOperationLedger, FileOutboxJournal, HookId,
    LifecycleRejection, OperationId, PipelineOutcome, QueuedOperation, Reauthorizer,
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::hosted_binding::{
    BindingRecord, BindingStatus, HostedBindingService, RebindRecord, hex_encode,
};

/// Domain separator for the manifest signature, so a manifest
/// signature can never be replayed as another record type's.
pub const EXPORT_MANIFEST_DOMAIN: &str = "hosted-export-manifest/v1";

fn sha256_hex(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    hex_encode(&hasher.finalize())
}

fn hex_decode(text: &str, len: usize) -> Option<Vec<u8>> {
    if text.len() != len * 2 {
        return None;
    }
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(len);
    for pair in bytes.as_chunks::<2>().0 {
        let hi = char::from(pair[0]).to_digit(16)?;
        let lo = char::from(pair[1]).to_digit(16)?;
        out.push(u8::try_from(hi * 16 + lo).ok()?);
    }
    Some(out)
}

fn verify_hex_signature(public_key_hex: &str, message: &[u8], signature_hex: &str) -> bool {
    let Some(key_bytes) = hex_decode(public_key_hex, 32) else {
        return false;
    };
    let Ok(key_array) = <[u8; 32]>::try_from(key_bytes) else {
        return false;
    };
    let Ok(verifying_key) = VerifyingKey::from_bytes(&key_array) else {
        return false;
    };
    let Some(sig_bytes) = hex_decode(signature_hex, 64) else {
        return false;
    };
    let Ok(sig_array) = <[u8; 64]>::try_from(sig_bytes) else {
        return false;
    };
    let Ok(signature) = Signature::from_slice(&sig_array) else {
        return false;
    };
    verifying_key.verify_strict(message, &signature).is_ok()
}

/// One signed graph object in an export (§6.1 item 1): self-
/// authenticating by construction. `bytes` is the stored signed
/// envelope verbatim (never re-encoded, never re-signed), `hash`
/// is SHA-256 of `bytes`, and `signature` is the envelope's own
/// signature over the canonical header encoding, by `signer`, the
/// envelope's author (§6.3).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExportObject {
    /// SHA-256 of `bytes`, hex.
    pub hash: String,
    /// The producing key (an Iroh root key in the binding chain), hex.
    pub signer: String,
    /// The envelope's own signature, hex.
    pub signature: String,
    /// Hashes of the blobs this object cites (§6.2 step 3), hex:
    /// SHA-256 names, resolved from the envelope's BLAKE3 content
    /// citations by content (§6.3).
    pub blob_refs: Vec<String>,
    /// The object bytes: the stored envelope, verbatim.
    pub bytes: Vec<u8>,
}

impl ExportObject {
    /// Map a stored envelope to its export object (§6.3). The
    /// envelope is decoded exactly as [`crate::chain::decode`]
    /// does, which verifies its signature; the author and signature
    /// are read from the envelope itself — nothing is re-signed,
    /// and a stored form that does not decode is refused rather
    /// than carried.
    ///
    /// `blob_refs` are the object's citations already resolved to
    /// SHA-256 blob names by content (see
    /// [`cited_content_hashes`]); resolving them needs the store's
    /// blobs, so it is the producer's step, not this mapping's.
    ///
    /// # Errors
    ///
    /// [`ExportError::ObjectSignatureInvalid`] when the bytes are
    /// not a verifiable signed envelope.
    pub fn from_envelope(bytes: Vec<u8>, blob_refs: Vec<String>) -> Result<Self, ExportError> {
        let event =
            crate::chain::decode(&bytes).map_err(|_| ExportError::ObjectSignatureInvalid)?;
        Ok(Self {
            hash: sha256_hex(&bytes),
            signer: hex_encode(event.header.verifying_key.as_bytes()),
            signature: hex_encode(&event.header.signature.to_bytes()),
            blob_refs,
            bytes,
        })
    }
}

/// The BLAKE3 content hashes an envelope cites: the `content` of
/// its document payload (`document.put`), and nothing else — in
/// the current `ChainExt` form one envelope cites at most one
/// content. The producer resolves each citation to the SHA-256
/// name of the blob whose bytes hash (BLAKE3) to it (§6.3).
///
/// # Errors
///
/// [`ExportError::ObjectSignatureInvalid`] when the bytes are not
/// a verifiable signed envelope.
pub fn cited_content_hashes(bytes: &[u8]) -> Result<Vec<String>, ExportError> {
    let event = crate::chain::decode(bytes).map_err(|_| ExportError::ObjectSignatureInvalid)?;
    Ok(match &event.header.extensions.document {
        Some(document) => vec![document.content.to_hex()],
        None => Vec::new(),
    })
}

/// One blob in an export (§6.1 item 2), carried by hash: `hash` is
/// SHA-256 of `bytes`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExportBlob {
    /// SHA-256 of `bytes`, hex.
    pub hash: String,
    /// The blob bytes.
    pub bytes: Vec<u8>,
}

impl ExportBlob {
    /// Build a blob from its bytes.
    #[must_use]
    pub fn new(bytes: Vec<u8>) -> Self {
        let hash = sha256_hex(&bytes);
        Self { hash, bytes }
    }
}

/// Source of the full-snapshot event set (#15538).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum EventLogResidency {
    /// Durable Object event log.
    Do,
    /// Per-tenant D1 event log.
    D1,
}

/// Event target emitted by the hosted full-snapshot producer.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExportEventWatermark {
    /// Store the snapshot was read from.
    pub residency: EventLogResidency,
    /// Applied-event count across all authors, NOT a sequence or bookmark.
    /// This contract does not describe delta exports.
    pub watermark: u64,
}

/// Authenticated replay targets for a two-source full snapshot (#15538).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExportWatermarks {
    /// Full-snapshot applied-event target.
    pub events: ExportEventWatermark,
    /// UserDO committed mutation head for the KV/meta snapshot.
    pub state: u64,
}

/// Format tag of the v1 state payload (#15538 state-payload design §6).
/// It is the payload's `format`, the [`state_digest`] domain and the
/// manifest's canonical-bytes extension tag; a v2 changes all three.
pub const HOSTED_STATE_FORMAT_V1: &str = "hosted-state/v1";

/// Longest key the UserDO `kv` table accepts, in bytes.
pub const STATE_KEY_MAX_LEN: usize = 128;

/// One UserDO `kv` row, carried verbatim.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StateKvEntry {
    /// Row key, `[A-Za-z0-9._-]{1,128}`.
    pub key: String,
    /// Row value: the UTF-8 text the UserDO stored. Under client-side
    /// encryption it is whatever the client wrote; the format never
    /// looks inside it.
    pub value: String,
}

/// The state half of a two-source full snapshot (#15538): the tenant's
/// UserDO `kv` rows at the signed state head. No `meta` row travels;
/// those are the producing object's own operational state.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExportState {
    /// Payload format tag. v1 is exactly [`HOSTED_STATE_FORMAT_V1`].
    pub format: String,
    /// The UserDO head these rows were read at. Must equal
    /// `manifest.watermarks.state`.
    pub watermark: u64,
    /// Every `kv` row, sorted by key bytes, keys unique.
    pub kv: Vec<StateKvEntry>,
}

/// True when `key` is a key the UserDO `kv` table could hold.
#[must_use]
pub fn state_key_valid(key: &str) -> bool {
    (1..=STATE_KEY_MAX_LEN).contains(&key.len())
        && key
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
}

/// True when every key is valid and the rows are strictly increasing
/// by key bytes (sorted, no duplicates).
fn state_entries_canonical(kv: &[StateKvEntry]) -> bool {
    kv.iter().all(|entry| state_key_valid(&entry.key))
        && kv
            .windows(2)
            .all(|pair| pair[0].key.as_bytes() < pair[1].key.as_bytes())
}

/// SHA-256 (hex) over the v1 state rows: the domain
/// [`HOSTED_STATE_FORMAT_V1`], then for each entry in order the 8-byte
/// big-endian length and bytes of its key, then of its value.
#[must_use]
pub fn state_digest(kv: &[StateKvEntry]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(HOSTED_STATE_FORMAT_V1.as_bytes());
    for entry in kv {
        hasher.update((entry.key.len() as u64).to_be_bytes());
        hasher.update(entry.key.as_bytes());
        hasher.update((entry.value.len() as u64).to_be_bytes());
        hasher.update(entry.value.as_bytes());
    }
    hex_encode(&hasher.finalize())
}

/// The export manifest (§6.1 item 4).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExportManifest {
    /// Opaque export ID, minted by the producer.
    pub export_id: String,
    /// The binding this export belongs to.
    pub binding_id: String,
    /// The binding's current Iroh root public key, hex.
    pub iroh_id: String,
    /// Export time (RFC 3339).
    pub created_at: String,
    /// Number of objects in the export.
    pub object_count: u64,
    /// Number of blobs in the export.
    pub blob_count: u64,
    /// SHA-256 of the concatenated object hash bytes, objects in
    /// canonical (hash) order, hex.
    pub objects_digest: String,
    /// True when the service signed because the user's key was
    /// unavailable (§6.1); §6.2 step 1 treats these differently.
    pub unkeyed_export: bool,
    /// The §7 client-side-encryption choice in force for the binding:
    /// when true, object payloads and blob contents are ciphertext.
    pub client_side_encryption: bool,
    /// Optional two-source full-snapshot replay targets. Absent on legacy
    /// event/blob-only exports; presence is authenticated, not inferred.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub watermarks: Option<ExportWatermarks>,
    /// Number of state rows, present exactly when the export carries
    /// a `state` section (#15538).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub state_count: Option<u64>,
    /// [`state_digest`] of the state rows, present exactly when the
    /// export carries a `state` section (#15538).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub state_digest: Option<String>,
    /// Signature over [`ExportManifest::canonical_bytes`], hex: the
    /// user's root key, or the service key when `unkeyed_export`.
    pub signature: String,
}

impl ExportManifest {
    /// The canonical bytes the manifest signature covers: every field
    /// except the signature itself, domain-separated and
    /// length-prefixed per field.
    #[must_use]
    pub fn canonical_bytes(&self) -> Vec<u8> {
        let fields = [
            self.export_id.as_str(),
            self.binding_id.as_str(),
            self.iroh_id.as_str(),
            self.created_at.as_str(),
            &self.object_count.to_string(),
            &self.blob_count.to_string(),
            self.objects_digest.as_str(),
            if self.unkeyed_export {
                "unkeyed"
            } else {
                "keyed"
            },
            if self.client_side_encryption {
                "cse"
            } else {
                "plain"
            },
        ];
        let mut out = Vec::new();
        out.extend_from_slice(EXPORT_MANIFEST_DOMAIN.as_bytes());
        for field in fields {
            out.extend_from_slice(&(field.len() as u64).to_be_bytes());
            out.extend_from_slice(field.as_bytes());
        }
        // No extension when absent: legacy canonical bytes remain exact.
        if let Some(marks) = &self.watermarks {
            fingerprint_field(&mut out, "two-source-full-snapshot/v1");
            fingerprint_field(
                &mut out,
                match marks.events.residency {
                    EventLogResidency::Do => "do",
                    EventLogResidency::D1 => "d1",
                },
            );
            fingerprint_field(&mut out, &marks.events.watermark.to_string());
            fingerprint_field(&mut out, &marks.state.to_string());
        }
        // Likewise no state extension when absent, so a two-source
        // export without state keeps its exact canonical bytes.
        if self.state_count.is_some() || self.state_digest.is_some() {
            fingerprint_field(&mut out, HOSTED_STATE_FORMAT_V1);
            fingerprint_field(
                &mut out,
                &self
                    .state_count
                    .map_or_else(String::new, |count| count.to_string()),
            );
            fingerprint_field(&mut out, self.state_digest.as_deref().unwrap_or(""));
        }
        out
    }
}

/// A complete export (§6.1 items 1–4): manifest, objects, blobs, the
/// binding record (with full `history` and `challenge_transcript`),
/// any rebind records backing the history, and the producing
/// service's public key so import verification needs no hosted-service
/// access.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HostedExport {
    /// The signed manifest.
    pub manifest: ExportManifest,
    /// Objects in canonical (hash) order.
    pub objects: Vec<ExportObject>,
    /// Blobs, in hash order.
    pub blobs: Vec<ExportBlob>,
    /// The binding record (§1.2).
    pub binding: BindingRecord,
    /// Rebind records (§4.4) backing `binding.history` steps.
    pub rebind_records: Vec<RebindRecord>,
    /// Producing service's public key, hex: verifies the binding
    /// attestation, rebind records, and an `unkeyed_export` manifest.
    pub service_public_key: String,
    /// The UserDO `kv` half of a two-source full snapshot, when the
    /// producer carried it (#15538). Absent on legacy exports.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub state: Option<ExportState>,
}

/// A named import refusal (§6.2): verification failed at the named
/// rule and nothing was ingested.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ExportError {
    /// The manifest names a different binding or key than the
    /// binding record it travels with.
    ManifestBindingMismatch,
    /// The manifest's §7 client-side-encryption choice differs from
    /// the binding record's. The flag can only change by
    /// re-encrypting via export/import, so an export whose halves
    /// disagree does not describe one stored data set (§6.2 step 1,
    /// §7).
    CseChoiceMismatch,
    /// The manifest signature does not verify (against the user's
    /// root key, or the service key for an `unkeyed_export`).
    ManifestSignatureInvalid,
    /// An `unkeyed_export` presented without the operator's explicit
    /// untrusted-source confirmation (§6.2 step 1).
    UnkeyedNotConfirmed,
    /// The binding record's key signature does not verify against
    /// its own challenge transcript (§6.2 step 2).
    BindingKeySignatureInvalid,
    /// The binding record's service attestation does not verify
    /// against the export's pinned service key (§6.2 step 2).
    BindingAttestationInvalid,
    /// A `delayed-rebind` history step has no backing rebind record
    /// in the export, or a rebind record fails verification (§6.2
    /// step 2). Names the superseded key.
    HistoryUnbacked {
        /// The history entry's Iroh root public key, hex.
        iroh_id: String,
    },
    /// A rebind record belongs to a different binding.
    RebindRecordMismatch,
    /// Manifest counts do not match the received sets.
    CountMismatch,
    /// The manifest's concatenated-hash digest does not match the
    /// received objects (§6.2 step 3).
    ObjectsDigestMismatch,
    /// An object's hash is not SHA-256 of its bytes.
    ObjectHashMismatch,
    /// An object's signature does not verify, or its signer is not a
    /// key in the binding chain.
    ObjectSignatureInvalid,
    /// The same object hash appears twice.
    DuplicateObject,
    /// The same blob hash appears twice.
    DuplicateBlob,
    /// A blob's hash is not SHA-256 of its bytes (§6.2 step 3).
    BlobHashMismatch,
    /// A blob no verified object references (§6.2 step 3).
    UnreferencedBlob,
    /// An object cites a blob the export does not carry (§6.2 step 3).
    MissingBlob,
    /// An object's declared blob references do not match the
    /// content citations of its own verified envelope (§6.2
    /// step 3): a reference naming a carried blob whose bytes do
    /// not hash (BLAKE3) to one of the envelope's citations, or a
    /// citation whose resolved blob the references omit.
    /// `blob_refs` is covered by neither the envelope signature
    /// nor the manifest digest, so verification derives the
    /// citations from the envelope itself (#13289).
    BlobCitationMismatch,
    /// The export carries a `state` section but its manifest names no
    /// two-source watermarks, so the state head is unauthenticated.
    StateWithoutWatermarks,
    /// The `state` section and the manifest's `state_count` /
    /// `state_digest` are not both present or both absent.
    StateManifestMismatch,
    /// The state payload's format tag is not one this verifier reads;
    /// nothing is ingested rather than dropping the state.
    StateFormatUnsupported,
    /// The state payload's watermark is not the signed state head.
    StateWatermarkMismatch,
    /// The number of state rows is not the signed `state_count`.
    StateCountMismatch,
    /// The state rows do not hash to the signed `state_digest`.
    StateDigestMismatch,
    /// A state row is out of key order, duplicates a key, or has a key
    /// outside `[A-Za-z0-9._-]{1,128}`.
    StateEntryInvalid,
}

impl std::fmt::Display for ExportError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::ManifestBindingMismatch => {
                write!(
                    f,
                    "manifest does not name the binding record it travels with"
                )
            }
            Self::CseChoiceMismatch => {
                write!(
                    f,
                    "manifest's client-side-encryption choice differs from the binding record's"
                )
            }
            Self::ManifestSignatureInvalid => {
                write!(f, "manifest signature does not verify")
            }
            Self::UnkeyedNotConfirmed => {
                write!(
                    f,
                    "unkeyed_export refused: operator has not confirmed an \
                     untrusted-source import"
                )
            }
            Self::BindingKeySignatureInvalid => {
                write!(f, "binding record key signature does not verify")
            }
            Self::BindingAttestationInvalid => {
                write!(f, "binding record service attestation does not verify")
            }
            Self::HistoryUnbacked { iroh_id } => {
                write!(f, "history step for {iroh_id} has no backing rebind record")
            }
            Self::RebindRecordMismatch => {
                write!(f, "rebind record belongs to a different binding")
            }
            Self::CountMismatch => {
                write!(f, "manifest counts do not match the received sets")
            }
            Self::ObjectsDigestMismatch => {
                write!(
                    f,
                    "manifest objects digest does not match the received objects"
                )
            }
            Self::ObjectHashMismatch => {
                write!(f, "object hash is not the SHA-256 of its bytes")
            }
            Self::ObjectSignatureInvalid => {
                write!(
                    f,
                    "object signature does not verify under a binding-chain key"
                )
            }
            Self::DuplicateObject => write!(f, "duplicate object hash in export"),
            Self::DuplicateBlob => write!(f, "duplicate blob hash in export"),
            Self::BlobHashMismatch => {
                write!(f, "blob hash is not the SHA-256 of its bytes")
            }
            Self::UnreferencedBlob => {
                write!(f, "blob is not referenced by any verified object")
            }
            Self::MissingBlob => write!(f, "object cites a blob the export does not carry"),
            Self::BlobCitationMismatch => {
                write!(
                    f,
                    "object's blob references do not match its envelope's content citations"
                )
            }
            Self::StateWithoutWatermarks => {
                write!(f, "export carries state but its manifest has no watermarks")
            }
            Self::StateManifestMismatch => write!(
                f,
                "state section and manifest state count and digest are not both present"
            ),
            Self::StateFormatUnsupported => {
                write!(f, "state payload format is not hosted-state/v1")
            }
            Self::StateWatermarkMismatch => {
                write!(f, "state payload watermark is not the signed state head")
            }
            Self::StateCountMismatch => {
                write!(f, "state row count does not match the manifest")
            }
            Self::StateDigestMismatch => {
                write!(f, "state rows do not match the manifest state digest")
            }
            Self::StateEntryInvalid => write!(
                f,
                "state rows are out of order, duplicated, or have an invalid key"
            ),
        }
    }
}

impl std::error::Error for ExportError {}

/// What a successful [`verify_import`] established (§6.2 steps 1–3).
/// Ingest (step 4) proceeds under the platform's normal rules from
/// here; nothing in this type is a privileged write.
///
/// The token is opaque: it is only minted by [`verify_import`] and
/// is bound to the exact export it verified via
/// [`export_fingerprint`]. There is no public constructor and the
/// fields are not mutable, so a caller cannot construct or alter a
/// token into authorizing a different export — [`crate::hosted_ingest`]
/// refuses any token whose fingerprint does not match the export
/// handed in alongside it (#16054).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VerifiedImport {
    /// The binding the export belongs to.
    binding_id: String,
    /// The binding's `sub` assertion, as attested by the service.
    sub: String,
    /// The binding's current Iroh root public key, hex.
    iroh_id: String,
    /// Verified object count.
    object_count: u64,
    /// Verified blob count.
    blob_count: u64,
    /// True when the export was a service-signed `unkeyed_export`
    /// accepted under operator confirmation.
    unkeyed_export: bool,
    /// The §7 choice in force: payloads are client-side ciphertext.
    client_side_encryption: bool,
    /// Canonical fingerprint of the exact verified export
    /// ([`export_fingerprint`]).
    export_fingerprint: String,
    /// Authenticated full-snapshot targets, when present.
    watermarks: Option<ExportWatermarks>,
}

impl VerifiedImport {
    /// The binding the export belongs to.
    #[must_use]
    pub fn binding_id(&self) -> &str {
        &self.binding_id
    }

    /// The binding's `sub` assertion, as attested by the service.
    #[must_use]
    pub fn sub(&self) -> &str {
        &self.sub
    }

    /// The binding's current Iroh root public key, hex.
    #[must_use]
    pub fn iroh_id(&self) -> &str {
        &self.iroh_id
    }

    /// Verified object count.
    #[must_use]
    pub fn object_count(&self) -> u64 {
        self.object_count
    }

    /// Verified blob count.
    #[must_use]
    pub fn blob_count(&self) -> u64 {
        self.blob_count
    }

    /// True when the export was a service-signed `unkeyed_export`
    /// accepted under operator confirmation.
    #[must_use]
    pub fn unkeyed_export(&self) -> bool {
        self.unkeyed_export
    }

    /// The §7 choice in force: payloads are client-side ciphertext.
    #[must_use]
    pub fn client_side_encryption(&self) -> bool {
        self.client_side_encryption
    }

    /// Authenticated full-snapshot targets; no replay is implied by verification.
    #[must_use]
    pub fn watermarks(&self) -> Option<&ExportWatermarks> {
        self.watermarks.as_ref()
    }

    /// Canonical fingerprint of the exact verified export.
    #[must_use]
    pub fn export_fingerprint(&self) -> &str {
        &self.export_fingerprint
    }
}

/// SHA-256 of the concatenated object hash bytes, objects in
/// canonical (hash) order (§6.1 item 4).
fn objects_digest(objects: &[ExportObject]) -> String {
    let mut sorted: Vec<&ExportObject> = objects.iter().collect();
    sorted.sort_by(|a, b| a.hash.cmp(&b.hash));
    let mut hasher = Sha256::new();
    for object in sorted {
        if let Some(bytes) = hex_decode(&object.hash, 32) {
            hasher.update(bytes);
        }
    }
    hex_encode(&hasher.finalize())
}

/// Domain separator for the import fingerprint, so a fingerprint
/// can never be replayed as another record type's hash.
pub const IMPORT_FINGERPRINT_DOMAIN: &str = "hosted-import-fingerprint/v1";

fn fingerprint_field(out: &mut Vec<u8>, field: &str) {
    out.extend_from_slice(&(field.len() as u64).to_be_bytes());
    out.extend_from_slice(field.as_bytes());
}

fn fingerprint_bytes(out: &mut Vec<u8>, bytes: &[u8]) {
    out.extend_from_slice(&(bytes.len() as u64).to_be_bytes());
    out.extend_from_slice(bytes);
}

/// Canonical fingerprint of the exact export: SHA-256 (hex) over a
/// domain-separated, length-prefixed transcript of the signed
/// manifest (canonical bytes and signature), the pinned service key,
/// the binding record with its full history, every rebind record,
/// and every object and blob entry.
///
/// Entry sets feed in canonical order with their lengths, so
/// carrying order is not significant but any added, removed, or
/// altered entry — bytes, carried signature, blob reference,
/// manifest field, or binding/history field — changes the
/// fingerprint. [`verify_import`] mints it alongside the token, and
/// [`crate::hosted_ingest::ingest_import`] recomputes it from the
/// export handed in: a token only authorizes the exact export that
/// minted it (#16054).
#[must_use]
pub fn export_fingerprint(export: &HostedExport) -> String {
    let mut out = Vec::new();
    out.extend_from_slice(IMPORT_FINGERPRINT_DOMAIN.as_bytes());
    // The signed manifest: its canonical bytes already cover the
    // export ID, binding and key identity, counts, objects digest,
    // and both trust flags; the signature authenticates them.
    fingerprint_bytes(&mut out, &export.manifest.canonical_bytes());
    fingerprint_field(&mut out, &export.manifest.signature);
    fingerprint_field(&mut out, &export.service_public_key);
    // The binding record with its history: every field, including
    // both signatures, so a token cannot move to a rebound or
    // otherwise mutated binding.
    let binding = &export.binding;
    fingerprint_field(&mut out, &binding.binding_id);
    fingerprint_field(&mut out, &binding.version.to_string());
    fingerprint_field(&mut out, &binding.sub);
    fingerprint_field(&mut out, &binding.account_id);
    fingerprint_field(&mut out, &binding.iroh_id);
    fingerprint_field(&mut out, &binding.bound_at);
    fingerprint_field(&mut out, &binding.challenge_id);
    let transcript = &binding.challenge_transcript;
    fingerprint_field(&mut out, &transcript.challenge_id);
    fingerprint_field(&mut out, &transcript.sub);
    fingerprint_field(&mut out, &transcript.iroh_id);
    fingerprint_field(&mut out, &transcript.service_id);
    fingerprint_field(&mut out, &transcript.nonce);
    fingerprint_field(&mut out, &transcript.issued_at);
    fingerprint_field(&mut out, &transcript.expires_at);
    fingerprint_field(&mut out, &binding.key_signature);
    fingerprint_field(&mut out, &binding.service_attestation);
    fingerprint_field(
        &mut out,
        match binding.status {
            BindingStatus::Active => "active",
            BindingStatus::RebindPending => "rebind-pending",
            BindingStatus::Superseded => "superseded",
        },
    );
    fingerprint_field(
        &mut out,
        if binding.client_side_encryption {
            "cse"
        } else {
            "plain"
        },
    );
    for entry in &binding.history {
        fingerprint_field(&mut out, &entry.iroh_id);
        fingerprint_field(&mut out, &entry.superseded_at);
        fingerprint_field(&mut out, &entry.via);
        fingerprint_field(&mut out, entry.rebind_record_id.as_deref().unwrap_or(""));
    }
    // Every rebind record backing the history: canonical bytes plus
    // both signatures.
    for record in &export.rebind_records {
        fingerprint_bytes(&mut out, &record.canonical_bytes());
        fingerprint_field(&mut out, &record.service_signature);
        fingerprint_field(&mut out, &record.new_key_countersignature);
    }
    // Every object entry: raw bytes (hashed here, not the carried
    // hash field, so tampered bytes cannot hide behind a re-labelled
    // hash) plus the carried signer, signature, and blob references
    // verification already bound to the envelope. Sorted by content
    // hash: carrying order is canonicalized away.
    let mut objects: Vec<&ExportObject> = export.objects.iter().collect();
    objects.sort_by(|a, b| sha256_hex(&a.bytes).cmp(&sha256_hex(&b.bytes)));
    for object in objects {
        fingerprint_bytes(&mut out, &object.bytes);
        fingerprint_field(&mut out, &object.signer);
        fingerprint_field(&mut out, &object.signature);
        for blob_ref in &object.blob_refs {
            fingerprint_field(&mut out, blob_ref);
        }
    }
    // Every blob entry, by the same canonical order.
    let mut blobs: Vec<&ExportBlob> = export.blobs.iter().collect();
    blobs.sort_by(|a, b| sha256_hex(&a.bytes).cmp(&sha256_hex(&b.bytes)));
    for blob in blobs {
        fingerprint_bytes(&mut out, &blob.bytes);
    }
    // The state half, when carried: format, head and every row, so a
    // token cannot move to an export whose state was swapped. Nothing
    // is appended when absent, keeping legacy fingerprints exact.
    if let Some(state) = &export.state {
        fingerprint_field(&mut out, "state");
        fingerprint_field(&mut out, &state.format);
        fingerprint_field(&mut out, &state.watermark.to_string());
        fingerprint_field(&mut out, &state.kv.len().to_string());
        for entry in &state.kv {
            fingerprint_field(&mut out, &entry.key);
            fingerprint_field(&mut out, &entry.value);
        }
    }
    hex_encode(&Sha256::digest(&out))
}

/// Assemble an export (§6.1) from a hosted store's contents.
///
/// Objects are stored in canonical (hash) order and blobs in hash
/// order. When `user_key` is present it signs the manifest; when it
/// is `None` (the user's key is unavailable, e.g. during a lost-key
/// rebind wait) the service signs and the manifest is marked
/// `unkeyed_export`. The §7 flag is taken from the binding record —
/// it can only change by re-encrypting via export/import, so the
/// export always states the choice the data was actually stored
/// under.
#[must_use]
pub fn build_export(
    service: &HostedBindingService,
    binding: &BindingRecord,
    rebind_records: Vec<RebindRecord>,
    mut objects: Vec<ExportObject>,
    mut blobs: Vec<ExportBlob>,
    user_key: Option<&SigningKey>,
    export_id: impl Into<String>,
    created_at: impl Into<String>,
) -> HostedExport {
    objects.sort_by(|a, b| a.hash.cmp(&b.hash));
    blobs.sort_by(|a, b| a.hash.cmp(&b.hash));
    let mut manifest = ExportManifest {
        export_id: export_id.into(),
        binding_id: binding.binding_id.clone(),
        iroh_id: binding.iroh_id.clone(),
        created_at: created_at.into(),
        object_count: objects.len() as u64,
        blob_count: blobs.len() as u64,
        objects_digest: objects_digest(&objects),
        unkeyed_export: user_key.is_none(),
        client_side_encryption: binding.client_side_encryption,
        watermarks: None,
        state_count: None,
        state_digest: None,
        signature: String::new(),
    };
    let signature = match user_key {
        Some(key) => key.sign(&manifest.canonical_bytes()).to_bytes(),
        None => service.sign_service_bytes(&manifest.canonical_bytes()),
    };
    manifest.signature = hex_encode(&signature);
    HostedExport {
        manifest,
        objects,
        blobs,
        binding: binding.clone(),
        rebind_records,
        service_public_key: hex_encode(&service.service_public_key()),
        state: None,
    }
}

/// Assemble a two-source full snapshot, authenticating the producer's
/// event and UserDO state targets. The wire shape matches the hosted
/// producer's `watermarks`; callers must pass them explicitly, not drop
/// them through the legacy event/blob-only builder.
///
/// # Errors
/// Returns [`ExportError::CountMismatch`] if the event target is not the
/// full snapshot's object count. Delta/bookmark semantics are unsupported.
#[allow(clippy::too_many_arguments)]
pub fn build_two_source_export(
    service: &HostedBindingService,
    binding: &BindingRecord,
    rebind_records: Vec<RebindRecord>,
    objects: Vec<ExportObject>,
    blobs: Vec<ExportBlob>,
    user_key: Option<&SigningKey>,
    export_id: impl Into<String>,
    created_at: impl Into<String>,
    watermarks: ExportWatermarks,
) -> Result<HostedExport, ExportError> {
    build_two_source_export_with_state(
        service,
        binding,
        rebind_records,
        objects,
        blobs,
        user_key,
        export_id,
        created_at,
        watermarks,
        None,
    )
}

/// [`build_two_source_export`] carrying the UserDO `kv` rows read at
/// `watermarks.state` (#15538). The rows are sorted by key bytes; the
/// manifest commits to their count and [`state_digest`] and the
/// payload's watermark is the signed state head. `None` builds the
/// state-less two-source export, byte-identical to
/// [`build_two_source_export`].
///
/// # Errors
/// Returns [`ExportError::CountMismatch`] as [`build_two_source_export`]
/// does, and [`ExportError::StateEntryInvalid`] when a key is invalid
/// or appears twice.
#[allow(clippy::too_many_arguments)]
pub fn build_two_source_export_with_state(
    service: &HostedBindingService,
    binding: &BindingRecord,
    rebind_records: Vec<RebindRecord>,
    objects: Vec<ExportObject>,
    blobs: Vec<ExportBlob>,
    user_key: Option<&SigningKey>,
    export_id: impl Into<String>,
    created_at: impl Into<String>,
    watermarks: ExportWatermarks,
    state_kv: Option<Vec<StateKvEntry>>,
) -> Result<HostedExport, ExportError> {
    if watermarks.events.watermark != objects.len() as u64 {
        return Err(ExportError::CountMismatch);
    }
    let state = match state_kv {
        Some(mut kv) => {
            kv.sort_by(|a, b| a.key.as_bytes().cmp(b.key.as_bytes()));
            if !state_entries_canonical(&kv) {
                return Err(ExportError::StateEntryInvalid);
            }
            Some(ExportState {
                format: HOSTED_STATE_FORMAT_V1.to_owned(),
                watermark: watermarks.state,
                kv,
            })
        }
        None => None,
    };
    let mut export = build_export(
        service,
        binding,
        rebind_records,
        objects,
        blobs,
        user_key,
        export_id,
        created_at,
    );
    export.manifest.watermarks = Some(watermarks);
    if let Some(state) = &state {
        export.manifest.state_count = Some(state.kv.len() as u64);
        export.manifest.state_digest = Some(state_digest(&state.kv));
    }
    export.state = state;
    let signature = match user_key {
        Some(key) => key.sign(&export.manifest.canonical_bytes()).to_bytes(),
        None => service.sign_service_bytes(&export.manifest.canonical_bytes()),
    };
    export.manifest.signature = hex_encode(&signature);
    Ok(export)
}

/// Step 3 for the state half (#15538): the `state` section, when
/// carried, is exactly the rows the signed manifest commits to.
fn verify_state(export: &HostedExport) -> Result<(), ExportError> {
    let manifest = &export.manifest;
    let Some(state) = &export.state else {
        if manifest.state_count.is_some() || manifest.state_digest.is_some() {
            return Err(ExportError::StateManifestMismatch);
        }
        return Ok(());
    };
    let Some(marks) = &manifest.watermarks else {
        return Err(ExportError::StateWithoutWatermarks);
    };
    let (Some(count), Some(digest)) = (manifest.state_count, &manifest.state_digest) else {
        return Err(ExportError::StateManifestMismatch);
    };
    if state.format != HOSTED_STATE_FORMAT_V1 {
        return Err(ExportError::StateFormatUnsupported);
    }
    if state.watermark != marks.state {
        return Err(ExportError::StateWatermarkMismatch);
    }
    if !state_entries_canonical(&state.kv) {
        return Err(ExportError::StateEntryInvalid);
    }
    if state.kv.len() as u64 != count {
        return Err(ExportError::StateCountMismatch);
    }
    if state_digest(&state.kv) != *digest {
        return Err(ExportError::StateDigestMismatch);
    }
    Ok(())
}

/// Verify an export before ingesting anything (§6.2 steps 1–3).
///
/// `confirm_untrusted` is the node's operator explicitly confirming
/// an untrusted-source import; it is the ONLY way an `unkeyed_export`
/// is accepted, and it never substitutes for any signature, chain,
/// or integrity check.
///
/// # Errors
///
/// Returns the [`ExportError`] naming the first rule that failed;
/// checks run in the spec's order (manifest, binding chain,
/// integrity) and a failure anywhere imports nothing.
pub fn verify_import(
    export: &HostedExport,
    confirm_untrusted: bool,
) -> Result<VerifiedImport, ExportError> {
    let manifest = &export.manifest;
    let binding = &export.binding;
    let Some(service_key_bytes) = hex_decode(&export.service_public_key, 32) else {
        return Err(ExportError::BindingAttestationInvalid);
    };
    let Ok(service_key) = <[u8; 32]>::try_from(service_key_bytes) else {
        return Err(ExportError::BindingAttestationInvalid);
    };

    // Step 1: the manifest names this binding, and its signature
    // verifies under the right key for its trust class.
    if manifest.binding_id != binding.binding_id || manifest.iroh_id != binding.iroh_id {
        return Err(ExportError::ManifestBindingMismatch);
    }
    if manifest.unkeyed_export {
        if !verify_hex_signature(
            &export.service_public_key,
            &manifest.canonical_bytes(),
            &manifest.signature,
        ) {
            return Err(ExportError::ManifestSignatureInvalid);
        }
        if !confirm_untrusted {
            return Err(ExportError::UnkeyedNotConfirmed);
        }
    } else if !verify_hex_signature(
        &binding.iroh_id,
        &manifest.canonical_bytes(),
        &manifest.signature,
    ) {
        return Err(ExportError::ManifestSignatureInvalid);
    }
    // Step 1, §7: the manifest's CSE choice is part of naming the
    // binding's stored state. It is covered by the manifest
    // signature (canonical_bytes), and the binding record's own
    // flag is attested by the service; disagreement means the two
    // halves do not describe one stored data set — an export
    // stating the wrong choice misdirects every downstream reader
    // of the payloads (§7: the flag changes only by re-encrypting
    // via export/import).
    if manifest.client_side_encryption != binding.client_side_encryption {
        return Err(ExportError::CseChoiceMismatch);
    }

    // Step 2: the binding chain. The transcript is reconstructed
    // from the exported record itself, never fetched.
    if !HostedBindingService::verify_key_signature(binding) {
        return Err(ExportError::BindingKeySignatureInvalid);
    }
    if !HostedBindingService::verify_service_attestation(&service_key, binding) {
        return Err(ExportError::BindingAttestationInvalid);
    }
    for record in &export.rebind_records {
        if record.binding_id != binding.binding_id {
            return Err(ExportError::RebindRecordMismatch);
        }
        if !HostedBindingService::verify_rebind_record(&service_key, record) {
            return Err(ExportError::HistoryUnbacked {
                iroh_id: record.old_iroh_id.clone(),
            });
        }
    }
    for entry in &binding.history {
        if entry.via == "delayed-rebind" {
            let backed = entry.rebind_record_id.as_ref().is_some_and(|id| {
                export
                    .rebind_records
                    .iter()
                    .any(|r| &r.rebind_id == id && r.old_iroh_id == entry.iroh_id)
            });
            if !backed {
                return Err(ExportError::HistoryUnbacked {
                    iroh_id: entry.iroh_id.clone(),
                });
            }
        }
        // `old-key-signature` steps are backed by the rebind record's
        // countersignature chain when a record is included (verified
        // above); the fast path itself is the old key's signature
        // over the transfer, checked when the record was published.
    }

    // Step 3: integrity — counts and digest over the received set,
    // every object's hash and signature, every blob's hash, and
    // every object's references bound to the content citations of
    // its own verified envelope, all before ingest.
    if manifest.object_count != export.objects.len() as u64
        || manifest.blob_count != export.blobs.len() as u64
        || manifest
            .watermarks
            .as_ref()
            .is_some_and(|marks| marks.events.watermark != export.objects.len() as u64)
    {
        return Err(ExportError::CountMismatch);
    }
    if objects_digest(&export.objects) != manifest.objects_digest {
        return Err(ExportError::ObjectsDigestMismatch);
    }
    verify_state(export)?;
    let mut chain_keys: Vec<&str> = vec![binding.iroh_id.as_str()];
    chain_keys.extend(binding.history.iter().map(|e| e.iroh_id.as_str()));
    // Blob bytes are verified and indexed by citation identity
    // (BLAKE3 of the bytes, the name an envelope cites) before any
    // object is checked: an object's references are only
    // meaningful resolved against the content its envelope
    // actually cites (#13289).
    let mut blob_names_by_citation = std::collections::HashMap::new();
    let mut carried_blobs = std::collections::HashSet::new();
    for blob in &export.blobs {
        if sha256_hex(&blob.bytes) != blob.hash {
            return Err(ExportError::BlobHashMismatch);
        }
        if !carried_blobs.insert(blob.hash.clone()) {
            return Err(ExportError::DuplicateBlob);
        }
        blob_names_by_citation.insert(
            p2panda_core::Hash::digest(&blob.bytes).to_hex(),
            blob.hash.clone(),
        );
    }
    let mut seen_objects = std::collections::HashSet::new();
    let mut referenced_blobs = std::collections::HashSet::new();
    for object in &export.objects {
        if !seen_objects.insert(object.hash.clone()) {
            return Err(ExportError::DuplicateObject);
        }
        if sha256_hex(&object.bytes) != object.hash {
            return Err(ExportError::ObjectHashMismatch);
        }
        // The object's signature verifies in the object's own
        // scheme (§6.3): decoding the envelope as chain.rs does
        // verifies its signature over the canonical header
        // encoding; the decoded author must be the named signer, a
        // binding-chain key, and the decoded signature must be the
        // carried one.
        let event =
            crate::chain::decode(&object.bytes).map_err(|_| ExportError::ObjectSignatureInvalid)?;
        if hex_encode(event.header.verifying_key.as_bytes()) != object.signer
            || !chain_keys.contains(&object.signer.as_str())
            || hex_encode(&event.header.signature.to_bytes()) != object.signature
        {
            return Err(ExportError::ObjectSignatureInvalid);
        }
        // Bind the object's references to its envelope's own
        // citations, read from the decoded header above (the same
        // source `cited_content_hashes` reads): the references
        // must name exactly the carried blobs whose bytes hash to
        // the cited contents — no decoy, no extra, none omitted.
        let declared_refs: std::collections::HashSet<String> =
            object.blob_refs.iter().cloned().collect();
        // A reference naming a blob the export does not carry at
        // all is the plain missing-blob refusal, checked before
        // citation binding so a dangling reference is not masked
        // as a citation mismatch (#13444).
        if declared_refs.iter().any(|r| !carried_blobs.contains(r)) {
            return Err(ExportError::MissingBlob);
        }
        let cited: Vec<String> = match &event.header.extensions.document {
            Some(document) => vec![document.content.to_hex()],
            None => Vec::new(),
        };
        let mut resolved_refs = std::collections::HashSet::new();
        let mut resolved_count = 0usize;
        for citation in &cited {
            if let Some(name) = blob_names_by_citation.get(citation) {
                resolved_refs.insert(name.clone());
                resolved_count += 1;
            }
        }
        if declared_refs != resolved_refs {
            return Err(ExportError::BlobCitationMismatch);
        }
        if resolved_count != cited.len() {
            return Err(ExportError::MissingBlob);
        }
        for blob_ref in &object.blob_refs {
            referenced_blobs.insert(blob_ref.clone());
        }
    }
    for blob in &export.blobs {
        if !referenced_blobs.contains(&blob.hash) {
            return Err(ExportError::UnreferencedBlob);
        }
    }
    for referenced in &referenced_blobs {
        if !carried_blobs.contains(referenced) {
            return Err(ExportError::MissingBlob);
        }
    }

    Ok(VerifiedImport {
        binding_id: binding.binding_id.clone(),
        sub: binding.sub.clone(),
        iroh_id: binding.iroh_id.clone(),
        object_count: manifest.object_count,
        blob_count: manifest.blob_count,
        unkeyed_export: manifest.unkeyed_export,
        client_side_encryption: manifest.client_side_encryption,
        export_fingerprint: export_fingerprint(export),
        watermarks: manifest.watermarks.clone(),
    })
}

/// Signing domain of the hosted-export import carrier envelope
/// (P-ING-05, issue #10192): the payload is the UTF-8 JSON encoding
/// of a [`HostedExport`].
pub const HOSTED_IMPORT_DOMAIN: &str = "id/hosted-export/import";

/// Hosted export import ingress routed through the fixed admission
/// pipeline (P-ING-05, issue #10192).
///
/// The carrier gate enforces domain separation, JSON decoding of
/// [`HostedExport`], signer binding against the export's trust-class
/// signing key (`binding.iroh_id` for keyed exports,
/// `service_public_key` for `unkeyed_export`), and full
/// [`verify_import`] verification before any prepare hook runs, any
/// replay-ledger entry is written, or the commit closure executes.
pub struct HostedImportAdmission {
    pipeline: AdmissionPipeline,
}

impl admission_fmt::Debug for HostedImportAdmission {
    fn fmt(&self, f: &mut admission_fmt::Formatter<'_>) -> admission_fmt::Result {
        f.debug_struct("HostedImportAdmission")
            .finish_non_exhaustive()
    }
}

impl HostedImportAdmission {
    /// Builds an admission adapter over a ready pipeline. The
    /// pipeline's gate policy must admit [`HOSTED_IMPORT_DOMAIN`];
    /// any other domain is refused at the carrier gate.
    #[must_use]
    pub fn new(pipeline: AdmissionPipeline) -> Self {
        Self { pipeline }
    }

    /// Builds a durable hosted-import admission adapter persisting
    /// its operation ledger at `dir/admission-ledger` and outbox
    /// journal at `dir/admission-outbox`.
    #[must_use]
    pub fn durable(
        dir: impl AsRef<Path>,
        gate: AdmissionGate,
        reauthorizer: Arc<dyn Reauthorizer>,
    ) -> Self {
        let dir = dir.as_ref();
        let pipeline = AdmissionPipeline::new(
            gate,
            reauthorizer,
            Arc::new(FileOperationLedger::new(dir.join("admission-ledger"))),
            Arc::new(FileOutboxJournal::new(dir.join("admission-outbox"))),
        );
        Self::new(pipeline)
    }

    /// The underlying pipeline, for hook registration and outbox retry.
    #[must_use]
    pub fn pipeline(&self) -> &AdmissionPipeline {
        &self.pipeline
    }

    /// Admits a signed hosted-export import carrier through the
    /// fixed pipeline and runs `commit` only after carrier
    /// verification, envelope verification, replay checks, ordered
    /// prepare hooks, and commit-time reauthorization all succeed.
    ///
    /// # Errors
    ///
    /// Returns [`LifecycleRejection`] naming the stage that refused.
    pub fn admit_import<T>(
        &self,
        operation_id: OperationId,
        envelope: &Envelope,
        confirm_untrusted: bool,
        context: &AdmissionContext,
        commit: impl FnOnce(&HostedExport, &VerifiedImport) -> Result<T, String>,
    ) -> Result<HostedImportAdmissionOutcome<T>, LifecycleRejection> {
        let (export, verified) = check_import_carrier(envelope, confirm_untrusted)?;

        let mut result_slot: Option<T> = None;
        let outcome = self
            .pipeline
            .run(operation_id, envelope, context, |_commit| {
                let committed = commit(&export, &verified)?;
                result_slot = Some(committed);
                Ok(())
            })?;

        match outcome {
            PipelineOutcome::Committed {
                receipt,
                annotations,
                pending_outbox,
                follow_ups,
                policy_epoch,
            } => match result_slot {
                Some(result) => Ok(HostedImportAdmissionOutcome::Committed {
                    receipt,
                    annotations,
                    pending_outbox,
                    follow_ups,
                    policy_epoch,
                    verified,
                    result,
                }),
                None => Err(LifecycleRejection::CommitFailed {
                    problem: "the commit step did not record its import outcome".to_owned(),
                }),
            },
            PipelineOutcome::AlreadyCommitted { receipt } => {
                Ok(HostedImportAdmissionOutcome::AlreadyCommitted { receipt })
            }
        }
    }
}

/// The outcome of one pipeline-backed hosted-export import admission.
#[derive(Debug)]
pub enum HostedImportAdmissionOutcome<T> {
    /// The import committed in this run.
    Committed {
        /// The fixed-gate receipt.
        receipt: AdmissionReceipt,
        /// Prepare-phase annotations in deterministic hook order.
        annotations: Vec<Annotation>,
        /// Outbox hooks whose delivery is pending retry.
        pending_outbox: Vec<HookId>,
        /// Follow-up operations requested by hooks during this run.
        follow_ups: Vec<QueuedOperation>,
        /// The policy epoch reauthorization judged at commit.
        policy_epoch: u64,
        /// The verified import summary produced by [`verify_import`].
        verified: VerifiedImport,
        /// The caller's commit-step result.
        result: T,
    },
    /// The operation was already committed by an earlier run; no
    /// hook ran and `commit` was not invoked again.
    AlreadyCommitted {
        /// The original admission's receipt.
        receipt: AdmissionReceipt,
    },
}

fn check_import_carrier(
    envelope: &Envelope,
    confirm_untrusted: bool,
) -> Result<(HostedExport, VerifiedImport), LifecycleRejection> {
    if envelope.body.domain != HOSTED_IMPORT_DOMAIN {
        return Err(LifecycleRejection::Gate(AdmissionRejection::Malformed(
            EnvelopeError::Field {
                field: "domain",
                problem: "is not the hosted import carrier domain",
            },
        )));
    }
    let export: HostedExport = serde_json::from_slice(&envelope.payload).map_err(|_| {
        LifecycleRejection::Gate(AdmissionRejection::Malformed(EnvelopeError::Field {
            field: "payload",
            problem: "is not a decodable hosted export JSON payload",
        }))
    })?;
    let expected_key_hex = if export.manifest.unkeyed_export {
        export.service_public_key.as_str()
    } else {
        export.binding.iroh_id.as_str()
    };
    if hex_encode(&envelope.body.key) != expected_key_hex {
        return Err(LifecycleRejection::Gate(
            AdmissionRejection::SignerBinding {
                signer_id: envelope.body.signer_id.clone(),
                problem: "the envelope signer does not match the export authority key",
            },
        ));
    }
    let verified = verify_import(&export, confirm_untrusted).map_err(map_export_error)?;
    Ok((export, verified))
}

fn map_export_error(err: ExportError) -> LifecycleRejection {
    let rejection = match err {
        ExportError::ManifestSignatureInvalid
        | ExportError::BindingKeySignatureInvalid
        | ExportError::BindingAttestationInvalid
        | ExportError::ObjectSignatureInvalid => AdmissionRejection::BadSignature,
        ExportError::UnkeyedNotConfirmed => AdmissionRejection::Policy {
            problem: err.to_string(),
        },
        _ => AdmissionRejection::Malformed(EnvelopeError::Field {
            field: "payload",
            problem: "failed hosted export verification",
        }),
    };
    LifecycleRejection::Gate(rejection)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use crate::hosted_binding::{
        Challenge, REBIND_VIA_DELAYED, REBIND_VIA_OLD_KEY, parse_rfc3339,
        rebind_authorization_bytes,
    };

    const SUB: &str = "google-subject-1";
    const CREATED: &str = "2026-11-13T00:00:00Z";

    fn root_key(seed: u8) -> SigningKey {
        SigningKey::from_bytes(&[seed; 32])
    }

    fn service() -> HostedBindingService {
        HostedBindingService::with_seed("hosted.example", [9u8; 32])
    }

    fn bind(service: &mut HostedBindingService, seed: u8, cse: Option<bool>) -> BindingRecord {
        service.signup_account(SUB, None, "free").unwrap();
        service
            .complete_browser_ceremony(SUB, &root_key(seed), cse)
            .unwrap()
    }

    fn panda_key(key: &SigningKey) -> p2panda_core::SigningKey {
        p2panda_core::SigningKey::from_bytes(&key.to_bytes())
    }

    fn ext(kind: &str, document: Option<crate::documents::DocumentRef>) -> crate::chain::ChainExt {
        crate::chain::ChainExt {
            kind: kind.to_owned(),
            group: None,
            after: Vec::new(),
            tag: None,
            document,
            removes: None,
            note: None,
            link: None,
            checkpoint: None,
            rotation: None,
            chat: None,
            anchor: None,
            thread: None,
        }
    }

    /// A signed envelope authored by `key`, in the form the store
    /// holds it.
    fn envelope(
        key: &SigningKey,
        seq: u32,
        backlink: Option<p2panda_core::Hash>,
        ext: crate::chain::ChainExt,
    ) -> crate::chain::Event {
        crate::chain::sign(&panda_key(key), seq, backlink, None, ext).unwrap()
    }

    fn message_object(key: &SigningKey) -> ExportObject {
        let event = envelope(key, 0, None, ext("message", None));
        ExportObject::from_envelope(event.bytes, Vec::new()).unwrap()
    }

    /// A `document.put` object citing `content`, with the citation
    /// resolved to `blob`'s SHA-256 name as the producer resolves
    /// it (§6.3): the envelope cites the content's BLAKE3, the
    /// export names the blob by SHA-256.
    fn document_object(key: &SigningKey, blob: &ExportBlob, content: &[u8]) -> ExportObject {
        let document = crate::documents::DocumentRef::for_bytes("text/plain", content).unwrap();
        let event = envelope(key, 0, None, ext("document.put", Some(document)));
        assert_eq!(
            cited_content_hashes(&event.bytes).unwrap(),
            vec![p2panda_core::Hash::digest(content).to_hex()]
        );
        ExportObject::from_envelope(event.bytes, vec![blob.hash.clone()]).unwrap()
    }

    fn sample_export(cse: Option<bool>) -> (HostedBindingService, HostedExport) {
        let mut svc = service();
        let binding = bind(&mut svc, 21, cse);
        let content = b"blob payload";
        let blob = ExportBlob::new(content.to_vec());
        let object = document_object(&root_key(21), &blob, content);
        let export = build_export(
            &svc,
            &binding,
            Vec::new(),
            vec![object],
            vec![blob],
            Some(&root_key(21)),
            "export-1",
            CREATED,
        );
        (svc, export)
    }

    #[test]
    fn unsigned_two_source_watermarks_are_refused() {
        // Oracle: adding unauthenticated replay targets must invalidate the
        // manifest, not silently erase them during JSON decoding (#15538).
        let (_, export) = sample_export(None);
        let mut wire = serde_json::to_value(&export).unwrap();
        wire["manifest"]["watermarks"] = serde_json::json!({
            "events": { "residency": "d1", "watermark": 1 },
            "state": 42
        });
        let altered: HostedExport = serde_json::from_value(wire).unwrap();
        assert_eq!(
            verify_import(&altered, false),
            Err(ExportError::ManifestSignatureInvalid)
        );
    }

    #[test]
    fn two_source_targets_round_trip_and_every_mutation_breaks_authentication() {
        // Oracle: the exact signed full-snapshot targets survive the wire;
        // changing either target, source, or presence breaks verification.
        let (svc, legacy) = sample_export(None);
        let legacy_bytes = legacy.manifest.canonical_bytes();
        let mut legacy_wire = serde_json::to_value(&legacy).unwrap();
        legacy_wire["manifest"]
            .as_object_mut()
            .unwrap()
            .remove("watermarks");
        let decoded: HostedExport = serde_json::from_value(legacy_wire).unwrap();
        assert_eq!(decoded.manifest.canonical_bytes(), legacy_bytes);
        assert!(verify_import(&decoded, false).is_ok());

        for residency in [EventLogResidency::Do, EventLogResidency::D1] {
            for state in [0, 1, u64::MAX] {
                let marks = ExportWatermarks {
                    events: ExportEventWatermark {
                        residency,
                        watermark: 1,
                    },
                    state,
                };
                let export = build_two_source_export(
                    &svc,
                    &legacy.binding,
                    vec![],
                    legacy.objects.clone(),
                    legacy.blobs.clone(),
                    Some(&root_key(21)),
                    "two-source",
                    CREATED,
                    marks.clone(),
                )
                .unwrap();
                let wire = serde_json::to_vec(&export).unwrap();
                let decoded: HostedExport = serde_json::from_slice(&wire).unwrap();
                assert_eq!(
                    verify_import(&decoded, false).unwrap().watermarks(),
                    Some(&marks)
                );
                let mut variants = vec![decoded.clone(); 4];
                variants[0].manifest.watermarks.as_mut().unwrap().state ^= 1;
                variants[1]
                    .manifest
                    .watermarks
                    .as_mut()
                    .unwrap()
                    .events
                    .watermark += 1;
                variants[2]
                    .manifest
                    .watermarks
                    .as_mut()
                    .unwrap()
                    .events
                    .residency = match residency {
                    EventLogResidency::Do => EventLogResidency::D1,
                    EventLogResidency::D1 => EventLogResidency::Do,
                };
                variants[3].manifest.watermarks = None;
                for altered in variants {
                    assert_eq!(
                        verify_import(&altered, false),
                        Err(ExportError::ManifestSignatureInvalid)
                    );
                    assert_ne!(export_fingerprint(&decoded), export_fingerprint(&altered));
                }
            }
        }
    }

    proptest::proptest! {
        #[test]
        fn signed_state_target_cannot_be_substituted(state in proptest::prelude::any::<u64>()) {
            // Oracle: changing any bit of a signed state target changes the
            // canonical transcript and invalidates the signature.
            let (svc, legacy) = sample_export(None);
            let mut export = build_two_source_export(
                &svc, &legacy.binding, vec![], legacy.objects, legacy.blobs,
                Some(&root_key(21)), "generated", CREATED,
                ExportWatermarks {
                    events: ExportEventWatermark { residency: EventLogResidency::D1, watermark: 1 },
                    state,
                },
            ).unwrap();
            proptest::prop_assert!(verify_import(&export, false).is_ok());
            export.manifest.watermarks.as_mut().unwrap().state = state ^ 1;
            proptest::prop_assert_eq!(verify_import(&export, false), Err(ExportError::ManifestSignatureInvalid));
        }
    }

    #[test]
    fn signed_full_snapshot_count_must_match_received_events() {
        // Oracle: this producer contract is an applied-event count, not a
        // per-chain sequence/bookmark. A signed contradictory count refuses.
        let (svc, mut export) = sample_export(None);
        export.manifest.watermarks = Some(ExportWatermarks {
            events: ExportEventWatermark {
                residency: EventLogResidency::D1,
                watermark: 2,
            },
            state: 3,
        });
        export.manifest.signature = hex_encode(
            &root_key(21)
                .sign(&export.manifest.canonical_bytes())
                .to_bytes(),
        );
        assert_eq!(
            verify_import(&export, false),
            Err(ExportError::CountMismatch)
        );
        assert_eq!(
            build_two_source_export(
                &svc,
                &export.binding,
                vec![],
                export.objects.clone(),
                export.blobs.clone(),
                Some(&root_key(21)),
                "invalid",
                CREATED,
                export.manifest.watermarks.unwrap(),
            ),
            Err(ExportError::CountMismatch)
        );
    }

    #[test]
    fn export_import_round_trip() {
        let (_svc, export) = sample_export(None);
        let verified = verify_import(&export, false).unwrap();
        assert_eq!(verified.binding_id(), export.binding.binding_id);
        assert_eq!(verified.sub(), SUB);
        assert_eq!(verified.object_count(), 1);
        assert_eq!(verified.blob_count(), 1);
        assert!(!verified.unkeyed_export());
        // CSE defaults ON at binding (#2046 ruling) and the export
        // states the choice the data was stored under (§7).
        assert!(verified.client_side_encryption());
    }

    #[test]
    fn cse_choice_is_threaded_from_the_binding() {
        let (_svc, export) = sample_export(Some(false));
        assert!(!export.manifest.client_side_encryption);
        let verified = verify_import(&export, false).unwrap();
        assert!(!verified.client_side_encryption());
    }

    #[test]
    fn manifest_cse_choice_mismatching_the_binding_is_refused() {
        // §7: the flag can only change by re-encrypting via
        // export/import, so a manifest stating a different choice
        // than the binding record it travels with does not name
        // that binding (§6.2 step 1). Stating encryption under a
        // binding that stored plaintext would decrypt wrong;
        // stating plaintext under an encrypted binding downgrades
        // opaque payloads — the import refuses, and ingests
        // nothing.
        let (_svc, mut export) = sample_export(Some(false));
        assert!(!export.binding.client_side_encryption);
        export.manifest.client_side_encryption = true;
        // Re-sign so only the choice rule can fail: this is the
        // misassembled pair (or the re-signed forgery), not a
        // tampered manifest.
        export.manifest.signature = hex_encode(
            &root_key(21)
                .sign(&export.manifest.canonical_bytes())
                .to_bytes(),
        );
        assert_eq!(
            verify_import(&export, false),
            Err(ExportError::CseChoiceMismatch)
        );
        // The other direction — CSE binding claimed as plaintext —
        // is refused the same way.
        let (_svc, mut cse_export) = sample_export(None);
        assert!(cse_export.binding.client_side_encryption);
        cse_export.manifest.client_side_encryption = false;
        cse_export.manifest.signature = hex_encode(
            &root_key(21)
                .sign(&cse_export.manifest.canonical_bytes())
                .to_bytes(),
        );
        assert_eq!(
            verify_import(&cse_export, false),
            Err(ExportError::CseChoiceMismatch)
        );
    }

    #[test]
    fn flipping_the_manifest_cse_flag_without_resigning_is_refused() {
        // The CSE choice is inside the manifest's canonical bytes,
        // so a flag flip without the key fails the signature first
        // — the choice is authenticated, not decorative.
        let (_svc, mut export) = sample_export(None);
        export.manifest.client_side_encryption = false;
        assert_eq!(
            verify_import(&export, false),
            Err(ExportError::ManifestSignatureInvalid)
        );
    }

    #[test]
    fn tampered_manifest_is_refused() {
        let (_svc, mut export) = sample_export(None);
        export.manifest.created_at = "2026-01-01T00:00:00Z".to_string();
        assert_eq!(
            verify_import(&export, false),
            Err(ExportError::ManifestSignatureInvalid)
        );
    }

    #[test]
    fn tampered_object_is_refused() {
        let (_svc, mut export) = sample_export(None);
        export.objects[0].bytes = b"forged payload".to_vec();
        assert_eq!(
            verify_import(&export, false),
            Err(ExportError::ObjectHashMismatch)
        );
    }

    #[test]
    fn forged_object_signature_is_refused() {
        // A valid envelope whose carried signature field names a
        // different signature: the field is not decorative (§6.3).
        let (_svc, mut export) = sample_export(None);
        export.objects[0].signature = hex_encode(&[7u8; 64]);
        assert_eq!(
            verify_import(&export, false),
            Err(ExportError::ObjectSignatureInvalid)
        );
    }

    #[test]
    fn substituted_blob_is_refused() {
        // Object signatures and the objects digest do not cover blob
        // bytes; the blob hash check (§6.2 step 3) is what catches a
        // swapped blob.
        let (_svc, mut export) = sample_export(None);
        export.blobs[0].bytes = b"substituted".to_vec();
        assert_eq!(
            verify_import(&export, false),
            Err(ExportError::BlobHashMismatch)
        );
    }

    #[test]
    fn unreferenced_blob_is_refused() {
        let (_svc, mut export) = sample_export(None);
        let extra = ExportBlob::new(b"smuggled".to_vec());
        export.blobs.push(extra);
        export.manifest.blob_count = 2;
        // Re-sign so only the blob rule can fail.
        export.manifest.signature = hex_encode(
            &root_key(21)
                .sign(&export.manifest.canonical_bytes())
                .to_bytes(),
        );
        assert_eq!(
            verify_import(&export, false),
            Err(ExportError::UnreferencedBlob)
        );
    }

    #[test]
    fn unkeyed_export_needs_operator_confirmation() {
        let mut svc = service();
        let binding = bind(&mut svc, 21, None);
        let object = message_object(&root_key(21));
        let export = build_export(
            &svc,
            &binding,
            Vec::new(),
            vec![object],
            Vec::new(),
            None,
            "export-unkeyed",
            CREATED,
        );
        assert!(export.manifest.unkeyed_export);
        assert_eq!(
            verify_import(&export, false),
            Err(ExportError::UnkeyedNotConfirmed)
        );
        let verified = verify_import(&export, true).unwrap();
        assert!(verified.unkeyed_export());
    }

    #[test]
    fn unkeyed_export_with_forged_service_signature_is_refused() {
        let mut svc = service();
        let binding = bind(&mut svc, 21, None);
        let mut export = build_export(
            &svc,
            &binding,
            Vec::new(),
            Vec::new(),
            Vec::new(),
            None,
            "export-unkeyed",
            CREATED,
        );
        export.manifest.signature = hex_encode(
            &root_key(99)
                .sign(&export.manifest.canonical_bytes())
                .to_bytes(),
        );
        assert_eq!(
            verify_import(&export, true),
            Err(ExportError::ManifestSignatureInvalid)
        );
    }

    #[test]
    fn object_from_a_key_outside_the_chain_is_refused() {
        let mut svc = service();
        let binding = bind(&mut svc, 21, None);
        let foreign = message_object(&root_key(77));
        let export = build_export(
            &svc,
            &binding,
            Vec::new(),
            vec![foreign],
            Vec::new(),
            Some(&root_key(21)),
            "export-foreign",
            CREATED,
        );
        assert_eq!(
            verify_import(&export, false),
            Err(ExportError::ObjectSignatureInvalid)
        );
    }

    #[test]
    fn envelope_mapping_is_verbatim() {
        // §6.3: the export object is the stored envelope — hash is
        // SHA-256 of the envelope bytes, signer its author,
        // signature the envelope's own; nothing re-signed.
        let key = root_key(21);
        let event = envelope(&key, 0, None, ext("message", None));
        let object = ExportObject::from_envelope(event.bytes.clone(), Vec::new()).unwrap();
        assert_eq!(object.bytes, event.bytes);
        assert_eq!(object.hash, sha256_hex(&event.bytes));
        assert_eq!(object.signer, hex_encode(&key.verifying_key().to_bytes()));
        assert_eq!(
            object.signature,
            hex_encode(&event.header.signature.to_bytes())
        );
        assert_eq!(
            cited_content_hashes(&event.bytes).unwrap(),
            [] as [String; 0]
        );
        // Bytes that are not a verifiable envelope are refused.
        assert_eq!(
            ExportObject::from_envelope(b"not an envelope".to_vec(), Vec::new()),
            Err(ExportError::ObjectSignatureInvalid)
        );
    }

    #[test]
    fn export_fingerprint_covers_every_entry_and_ignores_order() {
        // #16054: the fingerprint binds the signed manifest, the
        // binding record, and every entry — but not the carrying
        // order, which the export format canonicalizes away.
        let mut svc = service();
        let binding = bind(&mut svc, 21, None);
        let key = root_key(21);
        let blob_a = ExportBlob::new(b"content a".to_vec());
        let blob_b = ExportBlob::new(b"content b".to_vec());
        let object_a = document_object(&key, &blob_a, b"content a");
        let object_b = document_object(&key, &blob_b, b"content b");
        let export = build_export(
            &svc,
            &binding,
            Vec::new(),
            vec![object_a, object_b],
            vec![blob_a, blob_b],
            Some(&key),
            "export-fp",
            CREATED,
        );
        let base = export_fingerprint(&export);
        // Carrying order is canonicalized: reversing the carried
        // sets changes nothing.
        let mut reordered = export.clone();
        reordered.objects.reverse();
        reordered.blobs.reverse();
        assert_eq!(export_fingerprint(&reordered), base);
        // Any covered change — manifest, binding, object bytes,
        // blob bytes — changes the fingerprint.
        let mut tampered = export.clone();
        tampered.manifest.created_at = "2026-01-01T00:00:00Z".to_string();
        assert_ne!(export_fingerprint(&tampered), base);
        let mut tampered = export.clone();
        tampered.binding.sub = "someone-else".to_string();
        assert_ne!(export_fingerprint(&tampered), base);
        let mut tampered = export.clone();
        tampered.objects[0].bytes = b"forged".to_vec();
        assert_ne!(export_fingerprint(&tampered), base);
        let mut tampered = export.clone();
        tampered.blobs[0].bytes = b"forged".to_vec();
        assert_ne!(export_fingerprint(&tampered), base);
    }

    #[test]
    fn produced_sets_fixture_verifies() {
        // The cross-language contract (slice 4b): the hosted-worker
        // suite seeds a per-user DO from the seed-7 key and pins
        // the produced sets to this fixture; here the same sets,
        // assembled with a binding whose root key is that key, must
        // pass verify_import with matching counts and digest.
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/hosted-worker/test/fixtures/hosted-export-sets.json"
        );
        let text = std::fs::read_to_string(path).unwrap();
        let wire: serde_json::Value = serde_json::from_str(&text).unwrap();
        let objects: Vec<ExportObject> = serde_json::from_value(wire["objects"].clone()).unwrap();
        let blobs: Vec<ExportBlob> = serde_json::from_value(wire["blobs"].clone()).unwrap();

        let mut svc = service();
        let binding = bind(&mut svc, 7, None);
        let export = build_export(
            &svc,
            &binding,
            Vec::new(),
            objects,
            blobs,
            Some(&root_key(7)),
            "export-fixture",
            CREATED,
        );
        assert_eq!(
            export.manifest.objects_digest,
            wire["objects_digest"].as_str().unwrap()
        );
        let verified = verify_import(&export, false).unwrap();
        assert_eq!(
            verified.object_count(),
            wire["object_count"].as_u64().unwrap()
        );
        assert_eq!(verified.blob_count(), wire["blob_count"].as_u64().unwrap());
        assert_eq!(verified.object_count(), 4);
        assert_eq!(verified.blob_count(), 2);
    }

    #[test]
    fn decoy_blob_is_refused() {
        // #13289: the envelope cites the real content; the export
        // carries unrelated decoy bytes and names them in
        // `blob_refs`. `blob_refs` is covered by neither the
        // envelope signature nor the manifest digest, so trusting
        // it lets a signed object pass verification while its cited
        // content is absent. Verification must resolve the citation
        // against blob bytes itself.
        let mut svc = service();
        let binding = bind(&mut svc, 21, None);
        let decoy = ExportBlob::new(b"decoy bytes".to_vec());
        let object = document_object(&root_key(21), &decoy, b"the real content");
        let export = build_export(
            &svc,
            &binding,
            Vec::new(),
            vec![object],
            vec![decoy],
            Some(&root_key(21)),
            "export-decoy",
            CREATED,
        );
        assert_eq!(
            verify_import(&export, false),
            Err(ExportError::BlobCitationMismatch)
        );
    }

    #[test]
    fn cited_blob_missing_is_refused() {
        // The object cites content the export does not carry at
        // all: no blob bytes hash to the envelope's citation.
        let (_svc, mut export) = sample_export(None);
        export.blobs.clear();
        export.objects[0].blob_refs.clear();
        export.manifest.blob_count = 0;
        // Re-sign so only the blob rule can fail.
        export.manifest.signature = hex_encode(
            &root_key(21)
                .sign(&export.manifest.canonical_bytes())
                .to_bytes(),
        );
        assert_eq!(verify_import(&export, false), Err(ExportError::MissingBlob));
    }

    #[test]
    fn extra_blob_reference_is_refused() {
        // One object's `blob_refs` also name a second object's
        // blob: a reference its own envelope never makes. The
        // manifest digest covers object hashes, not references, so
        // only citation binding catches the inconsistency.
        let mut svc = service();
        let binding = bind(&mut svc, 21, None);
        let blob_a = ExportBlob::new(b"content a".to_vec());
        let blob_b = ExportBlob::new(b"content b".to_vec());
        let mut object_a = document_object(&root_key(21), &blob_a, b"content a");
        object_a.blob_refs.push(blob_b.hash.clone());
        let object_b = document_object(&root_key(21), &blob_b, b"content b");
        let export = build_export(
            &svc,
            &binding,
            Vec::new(),
            vec![object_a, object_b],
            vec![blob_a, blob_b],
            Some(&root_key(21)),
            "export-extra-ref",
            CREATED,
        );
        assert_eq!(
            verify_import(&export, false),
            Err(ExportError::BlobCitationMismatch)
        );
    }

    #[test]
    fn rebind_history_export_verifies() {
        // A store with a rebind history: objects authored by the
        // old root key and by the current one both verify, backed
        // by the rebind record (§6.2 step 2, §4.4).
        use crate::hosted_binding::{REBIND_VIA_DELAYED, RebindRecord};
        const T0: u64 = 1_700_000_000;
        let mut svc = service();
        svc.set_now_override(Some(T0));
        let binding = bind(&mut svc, 21, None);
        let new_key = root_key(22);

        let challenge = svc
            .request_challenge(SUB, &new_key.verifying_key().to_bytes())
            .unwrap();
        let proof = new_key.sign(&HostedBindingService::canonical_transcript(&challenge));
        let (request, _) = svc
            .request_delayed_rebind(SUB, &challenge.challenge_id, &proof.to_bytes())
            .unwrap();
        let probe = RebindRecord {
            rebind_id: String::new(),
            binding_id: binding.binding_id.clone(),
            old_iroh_id: binding.iroh_id.clone(),
            new_iroh_id: hex_encode(&new_key.verifying_key().to_bytes()),
            effective_at: String::new(),
            via: REBIND_VIA_DELAYED.to_owned(),
            service_signature: String::new(),
            new_key_countersignature: String::new(),
        };
        let counter = new_key.sign(&probe.countersign_bytes()).to_bytes();
        svc.set_now_override(Some(T0 + crate::hosted_binding::REBIND_WAITING_PERIOD_SECS));
        let (updated, record) = svc.effect_due_rebind(&request.rebind_id, &counter).unwrap();
        assert_eq!(updated.history.len(), 1);

        let objects = vec![message_object(&root_key(21)), message_object(&new_key)];
        let export = build_export(
            &svc,
            &updated,
            vec![record],
            objects,
            Vec::new(),
            Some(&new_key),
            "export-rebind",
            CREATED,
        );
        let verified = verify_import(&export, false).unwrap();
        assert_eq!(verified.object_count(), 2);
        assert_eq!(verified.blob_count(), 0);
        assert_eq!(verified.iroh_id(), updated.iroh_id);
    }
    // -- binding-record history (§6.2 step 2) -------------------------------

    const OTHER_SUB: &str = "other-subject-9";

    /// A fresh §3 challenge for `key` on `sub`, with the proof signature.
    fn challenged(
        service: &mut HostedBindingService,
        sub: &str,
        key: &SigningKey,
    ) -> (Challenge, [u8; 64]) {
        let iroh_id = key.verifying_key().to_bytes();
        let challenge = service.request_challenge(sub, &iroh_id).unwrap();
        let proof = key
            .sign(&HostedBindingService::canonical_transcript(&challenge))
            .to_bytes();
        (challenge, proof)
    }

    /// Drive a delayed rebind to effect: request, wait out the 30-day
    /// period, countersign, effect. Returns the updated binding (whose
    /// history names the old key) and the published rebind record.
    fn rebind_delayed(
        service: &mut HostedBindingService,
        sub: &str,
        new_key: &SigningKey,
    ) -> (BindingRecord, RebindRecord) {
        let (challenge, proof) = challenged(service, sub, new_key);
        let (request, _) = service
            .request_delayed_rebind(sub, &challenge.challenge_id, &proof)
            .unwrap();
        let effective = parse_rfc3339(&request.effective_at).unwrap();
        service.set_now_override(Some(effective + 1));
        let probe = RebindRecord {
            rebind_id: String::new(),
            binding_id: request.binding_id.clone(),
            old_iroh_id: request.old_iroh_id.clone(),
            new_iroh_id: request.new_iroh_id.clone(),
            effective_at: String::new(),
            via: REBIND_VIA_DELAYED.to_owned(),
            service_signature: String::new(),
            new_key_countersignature: String::new(),
        };
        let countersignature = new_key.sign(&probe.countersign_bytes()).to_bytes();
        service
            .effect_due_rebind(&request.rebind_id, &countersignature)
            .unwrap()
    }

    /// Drive the §4.1 fast path: the old key authorizes the transfer from
    /// a fresh challenge and the new key countersigns. Effect is
    /// immediate; the history step needs no backing record in the export.
    fn rebind_fast(
        service: &mut HostedBindingService,
        sub: &str,
        old_key: &SigningKey,
        new_key: &SigningKey,
    ) -> (BindingRecord, RebindRecord) {
        let binding = service.binding_for_sub(sub).unwrap().clone();
        let (challenge, proof) = challenged(service, sub, new_key);
        let auth = old_key
            .sign(&rebind_authorization_bytes(
                &binding.binding_id,
                &challenge.iroh_id,
                &challenge.challenge_id,
            ))
            .to_bytes();
        let probe = RebindRecord {
            rebind_id: String::new(),
            binding_id: binding.binding_id.clone(),
            old_iroh_id: binding.iroh_id.clone(),
            new_iroh_id: hex_encode(&new_key.verifying_key().to_bytes()),
            effective_at: String::new(),
            via: REBIND_VIA_OLD_KEY.to_owned(),
            service_signature: String::new(),
            new_key_countersignature: String::new(),
        };
        let countersignature = new_key.sign(&probe.countersign_bytes()).to_bytes();
        service
            .rebind_with_old_key_authorization(
                sub,
                None,
                &challenge.challenge_id,
                &proof,
                &auth,
                &countersignature,
            )
            .unwrap()
    }

    /// Flip the last hex digit of `hex` to a different valid hex digit,
    /// so the value stays well-formed but no longer matches.
    fn flip_last_hex(hex: &str) -> String {
        let mut out = hex.to_owned();
        let last = out.pop().unwrap();
        out.push(if last == '0' { '1' } else { '0' });
        out
    }

    /// An export object over a freshly signed envelope by `key`
    /// (§6.3: the envelope is the object; the document content
    /// keeps objects from the same key distinct, and `blob_refs`
    /// is the export-layer citation set the verifier checks
    /// against the carried blobs).
    fn signed_object(key: &SigningKey, content: &[u8], blob_refs: Vec<String>) -> ExportObject {
        let document = crate::documents::DocumentRef::for_bytes("text/plain", content).unwrap();
        let event = envelope(key, 0, None, ext("document.put", Some(document)));
        ExportObject::from_envelope(event.bytes, blob_refs).unwrap()
    }

    #[test]
    fn delayed_rebind_history_round_trip() {
        let mut svc = service();
        let old_key = root_key(21);
        let new_key = root_key(22);
        bind(&mut svc, 21, None);
        let (binding, record) = rebind_delayed(&mut svc, SUB, &new_key);
        assert_eq!(binding.history.len(), 1);
        assert_eq!(binding.history[0].via, "delayed-rebind");

        // Objects from both sides of the rotation stay verifiable: the
        // binding chain in step 2 admits every key in the history.
        let blob = ExportBlob::new(b"written before the rebind".to_vec());
        let old_object = document_object(&old_key, &blob, b"written before the rebind");
        let new_object = message_object(&new_key);
        let export = build_export(
            &svc,
            &binding,
            vec![record],
            vec![old_object, new_object],
            vec![blob],
            Some(&new_key),
            "export-rebound",
            CREATED,
        );
        let verified = verify_import(&export, false).unwrap();
        assert_eq!(verified.object_count(), 2);
        assert_eq!(verified.blob_count(), 1);
        assert_eq!(verified.iroh_id(), binding.iroh_id);
    }

    #[test]
    fn fast_path_history_verifies_without_backing_records() {
        let mut svc = service();
        let old_key = root_key(21);
        let new_key = root_key(22);
        bind(&mut svc, 21, None);
        let (binding, _record) = rebind_fast(&mut svc, SUB, &old_key, &new_key);
        assert_eq!(binding.history[0].via, "old-key-signature");
        // The fast path is the old key's signature over the transfer,
        // checked at publication: the export carries no backing record.
        let object = message_object(&old_key);
        let export = build_export(
            &svc,
            &binding,
            Vec::new(),
            vec![object],
            Vec::new(),
            Some(&new_key),
            "export-fast",
            CREATED,
        );
        verify_import(&export, false).unwrap();
    }

    #[test]
    fn delayed_history_without_backing_record_is_refused() {
        let mut svc = service();
        bind(&mut svc, 21, None);
        let (binding, _record) = rebind_delayed(&mut svc, SUB, &root_key(22));
        let object = signed_object(&root_key(22), b"post-rotation", Vec::new());
        let export = build_export(
            &svc,
            &binding,
            Vec::new(),
            vec![object],
            Vec::new(),
            Some(&root_key(22)),
            "export-unbacked",
            CREATED,
        );
        assert_eq!(
            verify_import(&export, false),
            Err(ExportError::HistoryUnbacked {
                iroh_id: binding.history[0].iroh_id.clone(),
            })
        );
    }

    #[test]
    fn rebind_record_for_another_binding_is_refused() {
        let mut svc = service();
        bind(&mut svc, 21, None);
        let (binding, mut record) = rebind_delayed(&mut svc, SUB, &root_key(22));
        // A well-formed, service-signed record that belongs to a
        // different binding: only the binding-ID check can catch it.
        record.binding_id = "binding-from-elsewhere".to_owned();
        let export = build_export(
            &svc,
            &binding,
            vec![record],
            Vec::new(),
            Vec::new(),
            Some(&root_key(22)),
            "export-foreign-record",
            CREATED,
        );
        assert_eq!(
            verify_import(&export, false),
            Err(ExportError::RebindRecordMismatch)
        );
    }

    #[test]
    fn tampered_rebind_record_is_refused() {
        let mut svc = service();
        bind(&mut svc, 21, None);
        let (binding, mut record) = rebind_delayed(&mut svc, SUB, &root_key(22));
        record.service_signature = flip_last_hex(&record.service_signature);
        let export = build_export(
            &svc,
            &binding,
            vec![record],
            Vec::new(),
            Vec::new(),
            Some(&root_key(22)),
            "export-tampered-record",
            CREATED,
        );
        assert_eq!(
            verify_import(&export, false),
            Err(ExportError::HistoryUnbacked {
                iroh_id: binding.history[0].iroh_id.clone(),
            })
        );
    }

    // -- remaining step 1–3 refusals ----------------------------------------

    #[test]
    fn manifest_for_another_binding_is_refused() {
        let mut svc = service();
        let binding = bind(&mut svc, 21, None);
        svc.signup_account(OTHER_SUB, None, "free").unwrap();
        let other = svc
            .complete_browser_ceremony(OTHER_SUB, &root_key(23), None)
            .unwrap();
        let export = build_export(
            &svc,
            &binding,
            Vec::new(),
            Vec::new(),
            Vec::new(),
            Some(&root_key(21)),
            "export-mismatch",
            CREATED,
        );
        let mut swapped = export;
        swapped.binding = other;
        assert_eq!(
            verify_import(&swapped, false),
            Err(ExportError::ManifestBindingMismatch)
        );
    }

    #[test]
    fn tampered_binding_key_signature_is_refused() {
        let (_svc, mut export) = sample_export(None);
        export.binding.key_signature = flip_last_hex(&export.binding.key_signature);
        assert_eq!(
            verify_import(&export, false),
            Err(ExportError::BindingKeySignatureInvalid)
        );
    }

    #[test]
    fn tampered_service_attestation_is_refused() {
        let (_svc, mut export) = sample_export(None);
        export.binding.service_attestation = flip_last_hex(&export.binding.service_attestation);
        assert_eq!(
            verify_import(&export, false),
            Err(ExportError::BindingAttestationInvalid)
        );
    }

    #[test]
    fn count_mismatch_is_refused() {
        let (_svc, mut export) = sample_export(None);
        // One more object than the manifest counts: the manifest
        // signature still verifies, so only the count rule can fail.
        export
            .objects
            .push(signed_object(&root_key(21), b"smuggled", Vec::new()));
        assert_eq!(
            verify_import(&export, false),
            Err(ExportError::CountMismatch)
        );
    }

    #[test]
    fn stale_objects_digest_is_refused() {
        let (_svc, mut export) = sample_export(None);
        // Swap in a different well-formed object from the same key:
        // counts still match, but the manifest digest is stale.
        export.objects[0] = signed_object(&root_key(21), b"replacement", Vec::new());
        export.blobs.clear();
        export.manifest.blob_count = 0;
        // Re-sign over the unchanged (now stale) counts and digest.
        export.manifest.signature = hex_encode(
            &root_key(21)
                .sign(&export.manifest.canonical_bytes())
                .to_bytes(),
        );
        assert_eq!(
            verify_import(&export, false),
            Err(ExportError::ObjectsDigestMismatch)
        );
    }

    #[test]
    fn duplicate_object_is_refused() {
        let (_svc, mut export) = sample_export(None);
        export.objects.push(export.objects[0].clone());
        export.manifest.object_count = 2;
        export.manifest.objects_digest = objects_digest(&export.objects);
        export.manifest.signature = hex_encode(
            &root_key(21)
                .sign(&export.manifest.canonical_bytes())
                .to_bytes(),
        );
        assert_eq!(
            verify_import(&export, false),
            Err(ExportError::DuplicateObject)
        );
    }

    #[test]
    fn duplicate_blob_is_refused() {
        let (_svc, mut export) = sample_export(None);
        // Clone the one valid blob record: its hash still verifies,
        // and the manifest is re-signed over the updated count, so
        // only the duplicate rule can fail.
        export.blobs.push(export.blobs[0].clone());
        export.manifest.blob_count = 2;
        export.manifest.signature = hex_encode(
            &root_key(21)
                .sign(&export.manifest.canonical_bytes())
                .to_bytes(),
        );
        assert_eq!(
            verify_import(&export, false),
            Err(ExportError::DuplicateBlob)
        );
    }

    #[test]
    fn missing_blob_is_refused() {
        let mut svc = service();
        let binding = bind(&mut svc, 21, None);
        // The object cites a blob the export does not carry.
        let object = signed_object(&root_key(21), b"cites the void", vec!["ab".repeat(32)]);
        let export = build_export(
            &svc,
            &binding,
            Vec::new(),
            vec![object],
            Vec::new(),
            Some(&root_key(21)),
            "export-missing-blob",
            CREATED,
        );
        assert_eq!(verify_import(&export, false), Err(ExportError::MissingBlob));
    }

    // -- canonical form and the wire ----------------------------------------

    #[test]
    fn export_is_canonical_and_survives_the_wire() {
        let mut svc = service();
        let binding = bind(&mut svc, 21, None);
        let blob_b = ExportBlob::new(b"bbb".to_vec());
        let blob_a = ExportBlob::new(b"a".to_vec());
        let obj_b = signed_object(&root_key(21), b"bbb", vec![blob_b.hash.clone()]);
        let obj_a = signed_object(&root_key(21), b"a", vec![blob_a.hash.clone()]);
        // Deliberately scrambled input order.
        let export = build_export(
            &svc,
            &binding,
            Vec::new(),
            vec![obj_b, obj_a],
            vec![blob_b, blob_a],
            Some(&root_key(21)),
            "export-canonical",
            CREATED,
        );
        // Stored in canonical (hash) order regardless of input order.
        assert!(export.objects.windows(2).all(|w| w[0].hash <= w[1].hash));
        assert!(export.blobs.windows(2).all(|w| w[0].hash <= w[1].hash));
        // Identical by canonical object/hash set after a JSON round trip.
        let wire = serde_json::to_string(&export).unwrap();
        let received: HostedExport = serde_json::from_str(&wire).unwrap();
        assert_eq!(received, export);
        let verified = verify_import(&received, false).unwrap();
        assert_eq!(verified.object_count(), 2);
        assert_eq!(verified.blob_count(), 2);
    }

    // ---- #15538 state payload (state-payload design §9) ----

    fn kv(key: &str, value: &str) -> StateKvEntry {
        StateKvEntry {
            key: key.to_owned(),
            value: value.to_owned(),
        }
    }

    fn state_marks(state: u64) -> ExportWatermarks {
        ExportWatermarks {
            events: ExportEventWatermark {
                residency: EventLogResidency::D1,
                watermark: 1,
            },
            state,
        }
    }

    /// A signed two-source export over `sample_export`'s one object,
    /// carrying `rows` at state head 7.
    fn state_export(rows: Vec<StateKvEntry>) -> HostedExport {
        let (svc, legacy) = sample_export(None);
        build_two_source_export_with_state(
            &svc,
            &legacy.binding,
            vec![],
            legacy.objects,
            legacy.blobs,
            Some(&root_key(21)),
            "with-state",
            CREATED,
            state_marks(7),
            Some(rows),
        )
        .unwrap()
    }

    fn resign(export: &mut HostedExport) {
        export.manifest.signature = hex_encode(
            &root_key(21)
                .sign(&export.manifest.canonical_bytes())
                .to_bytes(),
        );
    }

    fn golden_manifest() -> ExportManifest {
        ExportManifest {
            export_id: "golden-export".to_owned(),
            binding_id: "binding-golden".to_owned(),
            iroh_id: "ab".repeat(32),
            created_at: "2026-12-09T00:00:00Z".to_owned(),
            object_count: 3,
            blob_count: 1,
            objects_digest: "cd".repeat(32),
            unkeyed_export: false,
            client_side_encryption: true,
            watermarks: None,
            state_count: None,
            state_digest: None,
            signature: String::new(),
        }
    }

    #[test]
    fn manifests_without_state_keep_their_exact_canonical_bytes() {
        // Oracle: hashes computed independently from the pre-#15538
        // encoding. A legacy manifest and a two-source manifest without
        // state must not move a byte, so every existing signature holds.
        let mut manifest = golden_manifest();
        assert_eq!(
            hex_encode(&Sha256::digest(manifest.canonical_bytes())),
            "34b47bdabda3a4dec67baedc26751032e2ae5d9e9d1d7ad54383ff318dc4060b"
        );
        manifest.watermarks = Some(ExportWatermarks {
            events: ExportEventWatermark {
                residency: EventLogResidency::D1,
                watermark: 3,
            },
            state: 7,
        });
        assert_eq!(
            hex_encode(&Sha256::digest(manifest.canonical_bytes())),
            "eb5bc9c48155b189a1178db61da71df1b6e2634365b6a891d2d14eb99d60a03f"
        );
        // The state extension is the design's exact layout.
        let rows = vec![kv("a.b", "1"), kv("z_z", "two")];
        assert_eq!(
            state_digest(&rows),
            "6e1616d8e9832a7a6efe84f570503f03ce819251459662e8e6884a5135577096"
        );
        manifest.state_count = Some(2);
        manifest.state_digest = Some(state_digest(&rows));
        assert_eq!(
            hex_encode(&Sha256::digest(manifest.canonical_bytes())),
            "1b478b73337c149f4d7e0ffd19314a5ee1b64c740ec58709c1d0251f88f03239"
        );
    }

    #[test]
    fn state_less_exports_verify_and_omit_state_on_the_wire() {
        let (svc, legacy) = sample_export(None);
        let wire = serde_json::to_value(&legacy).unwrap();
        assert!(wire.get("state").is_none());
        assert!(wire["manifest"].get("state_count").is_none());
        assert!(wire["manifest"].get("state_digest").is_none());
        let plain = build_two_source_export(
            &svc,
            &legacy.binding,
            vec![],
            legacy.objects.clone(),
            legacy.blobs.clone(),
            Some(&root_key(21)),
            "plain",
            CREATED,
            state_marks(7),
        )
        .unwrap();
        let none = build_two_source_export_with_state(
            &svc,
            &legacy.binding,
            vec![],
            legacy.objects.clone(),
            legacy.blobs.clone(),
            Some(&root_key(21)),
            "plain",
            CREATED,
            state_marks(7),
            None,
        )
        .unwrap();
        assert_eq!(plain, none);
        assert!(plain.state.is_none());
        assert!(verify_import(&plain, false).is_ok());
    }

    #[test]
    fn state_rows_round_trip_sorted_and_signed() {
        let export = state_export(vec![kv("zeta", "last"), kv("Alpha", "A"), kv("a-b", "")]);
        let state = export.state.as_ref().unwrap();
        assert_eq!(state.format, HOSTED_STATE_FORMAT_V1);
        assert_eq!(state.watermark, 7);
        let keys: Vec<&str> = state.kv.iter().map(|e| e.key.as_str()).collect();
        assert_eq!(keys, ["Alpha", "a-b", "zeta"]);
        assert_eq!(export.manifest.state_count, Some(3));
        assert_eq!(
            export.manifest.state_digest.as_deref(),
            Some(state_digest(&state.kv).as_str())
        );
        let wire = serde_json::to_vec(&export).unwrap();
        let decoded: HostedExport = serde_json::from_slice(&wire).unwrap();
        assert_eq!(decoded, export);
        assert!(verify_import(&decoded, false).is_ok());
        // An empty kv table is a valid, signed state half.
        assert!(verify_import(&state_export(Vec::new()), false).is_ok());
    }

    #[test]
    fn state_payload_rejects_unknown_fields() {
        let export = state_export(vec![kv("k", "v")]);
        let mut wire = serde_json::to_value(&export).unwrap();
        wire["state"]["meta"] = serde_json::json!([{ "key": "store_seq", "value": "9" }]);
        assert!(serde_json::from_value::<HostedExport>(wire.clone()).is_err());
        let mut wire = serde_json::to_value(&export).unwrap();
        wire["state"]["kv"][0]["extra"] = serde_json::json!(1);
        assert!(serde_json::from_value::<HostedExport>(wire).is_err());
    }

    #[test]
    fn signed_state_fields_cannot_be_altered() {
        let export = state_export(vec![kv("k", "v")]);
        let mut count = export.clone();
        count.manifest.state_count = Some(2);
        let mut digest = export.clone();
        digest.manifest.state_digest = Some("00".repeat(32));
        for altered in [count, digest] {
            assert_eq!(
                verify_import(&altered, false),
                Err(ExportError::ManifestSignatureInvalid)
            );
        }
    }

    #[test]
    fn swapped_state_changes_the_fingerprint() {
        let export = state_export(vec![kv("k", "v")]);
        let mut swapped = export.clone();
        swapped.state.as_mut().unwrap().kv[0].value = "w".to_owned();
        assert_ne!(export_fingerprint(&export), export_fingerprint(&swapped));
        let mut legacy = export.clone();
        legacy.state = None;
        assert_ne!(export_fingerprint(&export), export_fingerprint(&legacy));
    }

    #[test]
    fn state_without_watermarks_is_refused() {
        let mut export = state_export(vec![kv("k", "v")]);
        export.manifest.watermarks = None;
        resign(&mut export);
        assert_eq!(
            verify_import(&export, false),
            Err(ExportError::StateWithoutWatermarks)
        );
    }

    #[test]
    fn state_and_manifest_fields_must_travel_together() {
        // Manifest commits to state the export does not carry.
        let mut dropped = state_export(vec![kv("k", "v")]);
        dropped.state = None;
        assert_eq!(
            verify_import(&dropped, false),
            Err(ExportError::StateManifestMismatch)
        );
        // State carried, manifest commits to none (signed that way).
        let mut uncommitted = state_export(vec![kv("k", "v")]);
        uncommitted.manifest.state_count = None;
        uncommitted.manifest.state_digest = None;
        resign(&mut uncommitted);
        assert_eq!(
            verify_import(&uncommitted, false),
            Err(ExportError::StateManifestMismatch)
        );
        // Only one of the two signed fields.
        let mut half = state_export(vec![kv("k", "v")]);
        half.manifest.state_digest = None;
        resign(&mut half);
        assert_eq!(
            verify_import(&half, false),
            Err(ExportError::StateManifestMismatch)
        );
    }

    #[test]
    fn unknown_state_format_is_refused_not_dropped() {
        let mut export = state_export(vec![kv("k", "v")]);
        export.state.as_mut().unwrap().format = "hosted-state/v2".to_owned();
        assert_eq!(
            verify_import(&export, false),
            Err(ExportError::StateFormatUnsupported)
        );
    }

    #[test]
    fn state_watermark_must_be_the_signed_head() {
        let mut export = state_export(vec![kv("k", "v")]);
        export.state.as_mut().unwrap().watermark ^= 1;
        assert_eq!(
            verify_import(&export, false),
            Err(ExportError::StateWatermarkMismatch)
        );
    }

    #[test]
    fn state_rows_must_match_the_signed_count_and_digest() {
        let mut extra = state_export(vec![kv("k", "v")]);
        extra.state.as_mut().unwrap().kv.push(kv("l", "w"));
        assert_eq!(
            verify_import(&extra, false),
            Err(ExportError::StateCountMismatch)
        );
        let mut changed = state_export(vec![kv("k", "v")]);
        changed.state.as_mut().unwrap().kv[0].value = "w".to_owned();
        assert_eq!(
            verify_import(&changed, false),
            Err(ExportError::StateDigestMismatch)
        );
    }

    #[test]
    fn malformed_state_rows_are_refused() {
        let long = "k".repeat(STATE_KEY_MAX_LEN + 1);
        let cases: Vec<Vec<StateKvEntry>> = vec![
            vec![kv("b", "1"), kv("a", "2")],
            vec![kv("a", "1"), kv("a", "1")],
            vec![kv("a b", "1")],
            vec![kv("", "1")],
            vec![kv(&long, "1")],
            vec![kv("caf\u{e9}", "1")],
        ];
        for rows in cases {
            let mut export = state_export(vec![kv("k", "v")]);
            export.state.as_mut().unwrap().kv = rows.clone();
            assert_eq!(
                verify_import(&export, false),
                Err(ExportError::StateEntryInvalid),
                "{rows:?}"
            );
        }
        assert!(state_key_valid(&"k".repeat(STATE_KEY_MAX_LEN)));
        // The producer refuses the same rows rather than signing them.
        let (svc, legacy) = sample_export(None);
        for rows in [vec![kv("a", "1"), kv("a", "2")], vec![kv("a b", "1")]] {
            assert_eq!(
                build_two_source_export_with_state(
                    &svc,
                    &legacy.binding,
                    vec![],
                    legacy.objects.clone(),
                    legacy.blobs.clone(),
                    Some(&root_key(21)),
                    "bad",
                    CREATED,
                    state_marks(7),
                    Some(rows),
                ),
                Err(ExportError::StateEntryInvalid)
            );
        }
    }
}
