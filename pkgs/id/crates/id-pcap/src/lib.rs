//! ID-PCAP-v1 writer/reader library (issue #21453, spec §11 follow-on
//! slice 1).
//!
//! Implements the portable `*.idpcap` archive and the graph-native phase
//! object encoding of the ID-PCAP-v1 normative specification
//! (`doc/2026-12-15T15-00-00Z_design_id-pcap-v1/id-pcap-v1-spec.md`, landed
//! by PR #25984), together with the §5 BLAKE3 Merkle commitments:
//!
//! - archive framing (§2.2): magic, canonical-JSON manifest and phase
//!   records, concatenated receipt frames per phase (§6.4 — the frames
//!   are carried as bytes by this library; their issuance/verification
//!   binding to B19 is §11 slice 2, in [`receipts`]), and a blob section
//!   sorted ascending by digest with exactly the referenced blob set;
//! - manifest (§2.3) with `run_id` and genesis-anchor derivation;
//! - PhaseRecord (§4) as canonical JSON: sorted keys, no insignificant
//!   whitespace, duplicate keys refused on read through
//!   `id_core::json_unique`, unknown fields refused by typed decode;
//! - commitments (§5): input bundle, dependency closure, output bundle,
//!   provenance, and phase-record CIDs, all domain-separated BLAKE3 with
//!   a `u32` LE element count and per-element field encodings (digest
//!   fields as their 32 raw bytes, strings as `u32` LE byte length plus
//!   UTF-8 bytes, integers little-endian);
//! - graph-native phase objects (§2.1): `kind = "id.pcap.phase.v1"`, the
//!   canonical record as body, `prev_phase_receipt_cid` and one blob link
//!   per distinct referenced blob.
//!
//! Reader validation is structural (§9 steps 1, 2 and the blob half of
//! step 5): canonical parse, limit enforcement before allocation, chain
//! continuity, blob digest recomputation, and input-bundle commitment
//! recomputation. Receipt verification (§9 step 3) is the [`receipts`]
//! binding's job (§11 slice 2); scoped decryption (step 5) and
//! re-execution (steps 6–7) belong to the verifier slice (§11 slice 3)
//! and are out of scope here.
//!
//! The blob set an archive must carry is, for this library, exactly the
//! CIDs a reader can identify as blob references from the manifest and
//! records: the pipeline manifest CID, each phase's kernel module CID,
//! each input slot's blob CID, and each phase's `records_cid` and
//! `next_phase_plan_cid`. Derived values (`run_id`, genesis anchor,
//! bundle/closure/record CIDs) are commitments, not blobs.

use std::collections::BTreeMap;
use std::fmt;

use serde::{Deserialize, Serialize};

/// B19 receipt issuance/verification binding (spec §6, §11 slice 2),
/// behind the default-on `receipts` feature.
#[cfg(feature = "receipts")]
pub mod receipts;

/// First bytes of every `*.idpcap` archive (spec §2.2).
pub const PCAP_MAGIC: &[u8] = b"developing-today/id-phase-capture/v1\n";

/// The only schema token this library reads or writes.
pub const SCHEMA: &str = "id-pcap-v1";

/// The hash-profile token carried in the manifest (spec §2.3).
pub const HASH_PROFILE: &str = "blake3-v1";

/// Graph-native object kind for one phase (spec §2.1).
pub const PHASE_OBJECT_KIND: &str = "id.pcap.phase.v1";

/// Hard ceiling on phases per archive (spec §2.2).
pub const MAX_PHASES_CEILING: u32 = 1024;

/// Largest single blob accepted, in bytes (spec §2.2: 2^31).
pub const MAX_BLOB_BYTES: u64 = 1 << 31;

/// Largest manifest segment accepted, in bytes (reader-side guard).
pub const MAX_MANIFEST_BYTES: usize = 1 << 20;

/// Largest single phase-record segment accepted, in bytes (reader guard).
pub const MAX_RECORD_BYTES: usize = 16 << 20;

/// Largest receipts segment accepted per phase, in bytes (reader guard).
pub const MAX_RECEIPTS_BYTES: usize = 16 << 20;

const DOMAIN_RUN_ID: &[u8] = b"id-pcap-run-v1\0";
const DOMAIN_GENESIS: &[u8] = b"id-pcap-genesis-v1\0";
const DOMAIN_INPUT_BUNDLE: &[u8] = b"id-pcap-input-bundle-v1\0";
const DOMAIN_DEP_CLOSURE: &[u8] = b"id-pcap-dep-closure-v1\0";
const DOMAIN_OUTPUT_BUNDLE: &[u8] = b"id-pcap-output-bundle-v1\0";
const DOMAIN_PHASE_RECORD: &[u8] = b"id-pcap-phase-record-v1\0";
const DOMAIN_PROVENANCE: &[u8] = b"id-pcap-provenance-v1\0";

/// Errors returned by the writer, reader, and commitment functions.
#[derive(Debug, thiserror::Error)]
pub enum PcapError {
    /// A CID string was not `blake3:<64 lowercase hex>`.
    #[error("invalid CID {0:?}: expected blake3:<64 lowercase hex>")]
    InvalidCid(String),
    /// A JSON segment was malformed, had duplicate keys, carried an
    /// unknown field, or was not in canonical form.
    #[error("malformed JSON segment: {0}")]
    MalformedJson(String),
    /// The archive did not start with [`PCAP_MAGIC`].
    #[error("bad archive magic")]
    BadMagic,
    /// The archive ended before a declared segment was complete.
    #[error("archive truncated at {0}")]
    Truncated(&'static str),
    /// Bytes remained after the blob section (spec §2.2).
    #[error("trailing bytes after blob section")]
    TrailingBytes,
    /// A declared limit was exceeded (phases, blob size, segment size).
    #[error("limit exceeded: {0}")]
    LimitExceeded(String),
    /// A record or manifest named a schema other than [`SCHEMA`].
    #[error("unsupported schema {0:?}")]
    UnsupportedSchema(String),
    /// A blob's bytes did not hash to its declared digest.
    #[error("blob digest mismatch for {0}")]
    BlobDigestMismatch(Cid),
    /// A referenced blob is absent from the blob section.
    #[error("missing blob {0}")]
    MissingBlob(Cid),
    /// The blob section carries a blob nothing references.
    #[error("unreferenced blob {0}")]
    UnreferencedBlob(Cid),
    /// The blob section was not strictly ascending by digest.
    #[error("blob section not sorted ascending by digest")]
    BlobsNotSorted,
    /// Phase indices / `prev_phase_receipt_cid` do not form the chain
    /// required by spec §9 step 2.
    #[error("chain broken at phase {phase}: {detail}")]
    ChainBroken {
        /// Index of the phase at which continuity failed.
        phase: u64,
        /// What was expected versus found.
        detail: String,
    },
    /// A recomputed commitment differs from the recorded one.
    #[error("commitment mismatch for {what}: recorded {recorded}, recomputed {recomputed}")]
    CommitmentMismatch {
        /// Which commitment diverged (`input_bundle_cid`, …).
        what: &'static str,
        /// The CID recorded in the archive.
        recorded: Cid,
        /// The CID recomputed from the archive contents.
        recomputed: Cid,
    },
    /// Two entries that must be unique share a name/slot.
    #[error("duplicate {0}")]
    Duplicate(String),
}

impl PcapError {
    /// Returns a stable snake_case reason code for metrics, logs, and alerts.
    #[must_use]
    pub const fn code(&self) -> &'static str {
        match self {
            Self::InvalidCid(_) => "invalid_cid",
            Self::MalformedJson(_) => "malformed_json",
            Self::BadMagic => "bad_magic",
            Self::Truncated(_) => "truncated",
            Self::TrailingBytes => "trailing_bytes",
            Self::LimitExceeded(_) => "limit_exceeded",
            Self::UnsupportedSchema(_) => "unsupported_schema",
            Self::BlobDigestMismatch(_) => "blob_digest_mismatch",
            Self::MissingBlob(_) => "missing_blob",
            Self::UnreferencedBlob(_) => "unreferenced_blob",
            Self::BlobsNotSorted => "blobs_not_sorted",
            Self::ChainBroken { .. } => "chain_broken",
            Self::CommitmentMismatch { .. } => "commitment_mismatch",
            Self::Duplicate(_) => "duplicate",
        }
    }
}

/// A BLAKE3 content identifier in text form: `blake3:<64 lowercase hex>`
/// (spec §3).
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Cid(String);

impl Cid {
    /// Wrap a raw 32-byte BLAKE3 digest without per-byte heap allocations.
    #[must_use]
    pub fn from_digest(digest: &[u8; 32]) -> Self {
        const HEX: &[u8; 16] = b"0123456789abcdef";
        let mut s = String::with_capacity(71);
        s.push_str("blake3:");
        for &byte in digest {
            s.push(HEX[(byte >> 4) as usize] as char);
            s.push(HEX[(byte & 0x0f) as usize] as char);
        }
        Self(s)
    }

    /// Parse and validate a text CID.
    pub fn parse(text: &str) -> Result<Self, PcapError> {
        let cid = Self(text.to_owned());
        cid.digest()?;
        Ok(cid)
    }

    /// The raw 32 digest bytes.
    pub fn digest(&self) -> Result<[u8; 32], PcapError> {
        let hex_part = self
            .0
            .strip_prefix("blake3:")
            .ok_or_else(|| PcapError::InvalidCid(self.0.clone()))?;
        if hex_part.len() != 64
            || !hex_part
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        {
            return Err(PcapError::InvalidCid(self.0.clone()));
        }
        let mut out = [0u8; 32];
        for (i, byte) in out.iter_mut().enumerate() {
            let pair = &hex_part[2 * i..2 * i + 2];
            *byte =
                u8::from_str_radix(pair, 16).map_err(|_| PcapError::InvalidCid(self.0.clone()))?;
        }
        Ok(out)
    }

    /// The text form, `blake3:<64 lowercase hex>`.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for Cid {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl fmt::Debug for Cid {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, f)
    }
}

/// Run-level redaction default (spec §2.3).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RedactionMode {
    /// Every slot is publicly replayable.
    PublicReplayable,
    /// Slots may carry scoped envelopes (spec §7.3).
    ScopedReplayable,
}

impl RedactionMode {
    /// Returns the snake_case wire name of this redaction mode.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::PublicReplayable => "public_replayable",
            Self::ScopedReplayable => "scoped_replayable",
        }
    }

    /// Returns `true` when slots may carry scoped envelopes.
    #[must_use]
    pub const fn is_scoped(self) -> bool {
        matches!(self, Self::ScopedReplayable)
    }
}

impl fmt::Display for RedactionMode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Slot visibility (spec §7.2).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Visibility {
    /// Plaintext blob, publicly replayable.
    Public,
    /// Contains salted redaction sentinels (spec §7.2).
    RedactedFields,
    /// B18 scoped-replayable AEAD envelope (spec §7.3).
    Scoped,
}

impl Visibility {
    /// Returns the snake_case wire name of this slot visibility.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Public => "public",
            Self::RedactedFields => "redacted_fields",
            Self::Scoped => "scoped",
        }
    }

    /// Returns `true` when the slot is publicly replayable plaintext.
    #[must_use]
    pub const fn is_public(self) -> bool {
        matches!(self, Self::Public)
    }
}

impl fmt::Display for Visibility {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Phase outcome (spec §4).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Outcome {
    /// Phase completed.
    Ok,
    /// Phase trapped.
    Trapped,
    /// Phase was rejected.
    Rejected,
}

impl Outcome {
    /// Returns the snake_case wire name of this phase outcome.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Ok => "ok",
            Self::Trapped => "trapped",
            Self::Rejected => "rejected",
        }
    }

    /// Returns `true` when the phase completed cleanly.
    #[must_use]
    pub const fn is_ok(self) -> bool {
        matches!(self, Self::Ok)
    }
}

impl fmt::Display for Outcome {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// The archive manifest (spec §2.3).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Manifest {
    /// Always [`SCHEMA`].
    pub schema: String,
    /// Derived per §2.3 from pipeline CID, logical time, gatherer key.
    pub run_id: Cid,
    /// CID of the L6 pipeline manifest that declared the phases.
    pub pipeline_manifest_cid: Cid,
    /// Expected `prev_phase_receipt_cid` of phase 0.
    pub genesis_anchor_cid: Cid,
    /// Logical creation time (seconds; the run's clock claim).
    pub created_at_logical: u64,
    /// Run-level redaction default.
    pub redaction_mode: RedactionMode,
    /// Pipeline-declared phase ceiling (hard ceiling 1024).
    pub max_phases: u32,
    /// Hash profile token; [`HASH_PROFILE`] in v1.
    pub hash_profile: String,
}

/// The guest ABI a kernel module targets (spec §4 `kernel.abi`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Abi {
    /// ABI family.
    pub family: String,
    /// ABI version within the family.
    pub version: u32,
}

/// Kernel binding of a phase (spec §4).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Kernel {
    /// `pure` (L1) or `reproducible_with_deps` (L2); anything else is
    /// unverifiable-by-construction (admission is the verifier's job).
    pub purity_level: String,
    /// CID of the kernel module blob.
    pub module_cid: Cid,
    /// Guest ABI descriptor.
    pub abi: Abi,
    /// Compiler digest token as recorded by the compile path.
    pub compiler_blake3: String,
    /// Platform tree hash as recorded by the compile path.
    pub platform_tree_hash: String,
    /// Whether the kernel's used capabilities are certified.
    pub used_caps_certified: bool,
}

/// Determinism profile a replay must instantiate (spec §4, §8).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RuntimeProfile {
    /// Profile identifier (e.g. the StrictV1 profile name).
    pub profile_id: String,
    /// Wasmtime version the profile pins.
    pub wasmtime_version: String,
    /// NaN canonicalization; must be `true` for bit-exact replay (§8).
    pub nan_canonicalization: bool,
    /// Relaxed SIMD; must be `false` for bit-exact replay (§8).
    pub relaxed_simd: bool,
    /// Memory-init copy-on-write; must be `false` (§8).
    pub memory_init_cow: bool,
    /// Wasm threads; must be `false` (§8).
    pub wasm_threads: bool,
    /// Memory ceiling in bytes, exactly as recorded.
    pub memory_max_bytes: u64,
    /// Fuel schedule version token.
    pub fuel_schedule_version: String,
    /// Fuel limit for the phase.
    pub fuel_limit: u64,
    /// Fuel actually spent, as recorded.
    pub fuel_spent: u64,
}

/// One input slot of a phase (spec §4, §5).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct InputSlot {
    /// Manifest-declared slot name; slots sort by this for §5.
    pub slot_name: String,
    /// Content type of the slot's blob.
    pub content_type: String,
    /// Slot visibility (§7).
    pub visibility: Visibility,
    /// CID of the slot's blob (the ciphertext CID for scoped slots).
    pub blob_cid: Cid,
    /// Byte length of the blob.
    pub byte_len: u64,
    /// `BLAKE3("id-pcap-provenance-v1\0" || canonical_provenance_json)`.
    pub provenance_digest: Cid,
    /// Plaintext commitment for scoped slots (§7.3); absent otherwise.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plaintext_commitment: Option<Cid>,
}

/// The `inputs` block of a phase record (spec §4).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Inputs {
    /// §5 input-bundle commitment over `slots`.
    pub input_bundle_cid: Cid,
    /// This phase's redaction mode (may tighten, never loosen, §2.3).
    pub redaction_mode: RedactionMode,
    /// The phase's input slots.
    pub slots: Vec<InputSlot>,
}

/// The `outputs` block of a phase record (spec §4).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Outputs {
    /// §5 output-bundle commitment.
    pub output_bundle_cid: Cid,
    /// CID of the output records blob.
    pub records_cid: Cid,
    /// CID of the next-phase plan blob.
    pub next_phase_plan_cid: Cid,
    /// Phase outcome.
    pub outcome: Outcome,
}

/// One phase record (spec §4). Exactly this field set; unknown fields
/// are refused on decode.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PhaseRecord {
    /// Always [`SCHEMA`].
    pub schema: String,
    /// The run this phase belongs to (as in the manifest).
    pub run_id: Cid,
    /// CID of the pipeline manifest that declared the phases.
    pub pipeline_manifest_cid: Cid,
    /// 0-based, strictly sequential.
    pub phase_index: u64,
    /// Manifest-declared phase name.
    pub phase_name: String,
    /// Previous phase's `phase_record_cid`, or the genesis anchor.
    pub prev_phase_receipt_cid: Cid,
    /// Kernel binding.
    pub kernel: Kernel,
    /// Determinism profile.
    pub runtime_profile: RuntimeProfile,
    /// Inputs block.
    pub inputs: Inputs,
    /// §5 dependency-closure commitment.
    pub dep_closure_cid: Cid,
    /// Outputs block.
    pub outputs: Outputs,
}

/// One phase of an archive: its record plus the concatenated B19
/// receipt frames (§6.4), carried opaquely by this library.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PhaseEntry {
    /// The phase record.
    pub record: PhaseRecord,
    /// Concatenated B19 receipt frames, self-delimiting (§6.4).
    pub receipts: Vec<u8>,
}

/// A complete capture: manifest, phases in order, and the blob set.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Archive {
    /// The archive manifest.
    pub manifest: Manifest,
    /// Phases in chain order.
    pub phases: Vec<PhaseEntry>,
    /// Blob bytes keyed by CID; written sorted ascending by digest.
    pub blobs: BTreeMap<Cid, Vec<u8>>,
}

/// The graph-native form of one phase (spec §2.1).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GraphPhaseObject {
    /// Always [`PHASE_OBJECT_KIND`].
    pub kind: String,
    /// The phase record; its canonical JSON is the object body.
    pub record: PhaseRecord,
    /// Link to the previous phase object (the record's own
    /// `prev_phase_receipt_cid`).
    pub prev_phase_receipt_cid: Cid,
    /// One link per distinct blob CID referenced by the record.
    pub blob_links: Vec<Cid>,
}

impl GraphPhaseObject {
    /// Build the graph object for a phase record.
    #[must_use]
    pub fn from_record(record: &PhaseRecord) -> Self {
        Self {
            kind: PHASE_OBJECT_KIND.to_owned(),
            prev_phase_receipt_cid: record.prev_phase_receipt_cid.clone(),
            blob_links: record.referenced_blob_cids(),
            record: record.clone(),
        }
    }

    /// The object's canonical body bytes: the record's canonical JSON.
    pub fn body_bytes(&self) -> Result<Vec<u8>, PcapError> {
        canonical_json_bytes(&self.record)
    }
}

impl PhaseRecord {
    /// The §5 phase-record CID: the chaining value and the subject of
    /// both receipt roles (§6).
    pub fn phase_record_cid(&self) -> Result<Cid, PcapError> {
        let bytes = canonical_json_bytes(self)?;
        let mut hasher = blake3::Hasher::new();
        hasher.update(DOMAIN_PHASE_RECORD);
        hasher.update(&bytes);
        Ok(Cid::from_digest(hasher.finalize().as_bytes()))
    }

    /// Blob CIDs this record references: kernel module, input slots,
    /// output records, next-phase plan (see crate docs for the set).
    #[must_use]
    pub fn referenced_blob_cids(&self) -> Vec<Cid> {
        let mut out = vec![
            self.kernel.module_cid.clone(),
            self.outputs.records_cid.clone(),
            self.outputs.next_phase_plan_cid.clone(),
        ];
        out.extend(self.inputs.slots.iter().map(|s| s.blob_cid.clone()));
        out.sort();
        out.dedup();
        out
    }
}

impl Manifest {
    /// Blob CIDs the manifest references: the pipeline manifest CID.
    #[must_use]
    pub fn referenced_blob_cids(&self) -> Vec<Cid> {
        vec![self.pipeline_manifest_cid.clone()]
    }
}

impl Archive {
    /// Every blob CID the archive must carry (crate docs define the set).
    #[must_use]
    pub fn referenced_blob_cids(&self) -> Vec<Cid> {
        let mut out = self.manifest.referenced_blob_cids();
        for phase in &self.phases {
            out.extend(phase.record.referenced_blob_cids());
        }
        out.sort();
        out.dedup();
        out
    }
}

/// Derive a run's `run_id` (spec §2.3).
#[must_use]
pub fn derive_run_id(
    pipeline_manifest_cid: &Cid,
    created_at_logical: u64,
    gatherer_pubkey_bytes: &[u8; 32],
) -> Cid {
    let mut hasher = blake3::Hasher::new();
    hasher.update(DOMAIN_RUN_ID);
    if let Ok(digest) = pipeline_manifest_cid.digest() {
        hasher.update(&digest);
    }
    hasher.update(&created_at_logical.to_le_bytes());
    hasher.update(gatherer_pubkey_bytes);
    Cid::from_digest(hasher.finalize().as_bytes())
}

/// Derive the genesis anchor for a run (spec §2.3): the expected
/// `prev_phase_receipt_cid` of phase 0.
#[must_use]
pub fn genesis_anchor_cid(run_id: &Cid) -> Cid {
    let mut hasher = blake3::Hasher::new();
    hasher.update(DOMAIN_GENESIS);
    if let Ok(digest) = run_id.digest() {
        hasher.update(&digest);
    }
    Cid::from_digest(hasher.finalize().as_bytes())
}

/// The CID of a blob: plain BLAKE3 of its bytes (spec §2.2 blob section
/// carries the raw 32-byte BLAKE3 digest).
#[must_use]
pub fn blob_cid(bytes: &[u8]) -> Cid {
    Cid::from_digest(blake3::hash(bytes).as_bytes())
}

/// `provenance_digest` for a slot (spec §5): BLAKE3 over the domain and
/// the slot's canonical provenance JSON.
#[must_use]
pub fn provenance_digest(canonical_provenance_json: &[u8]) -> Cid {
    let mut hasher = blake3::Hasher::new();
    hasher.update(DOMAIN_PROVENANCE);
    hasher.update(canonical_provenance_json);
    Cid::from_digest(hasher.finalize().as_bytes())
}

fn put_string(hasher: &mut blake3::Hasher, value: &str) {
    let bytes = value.as_bytes();
    hasher.update(&(bytes.len() as u32).to_le_bytes());
    hasher.update(bytes);
}

fn put_cid(hasher: &mut blake3::Hasher, cid: &Cid) -> Result<(), PcapError> {
    hasher.update(&cid.digest()?);
    Ok(())
}

fn put_count(hasher: &mut blake3::Hasher, count: usize) -> Result<(), PcapError> {
    let count = u32::try_from(count)
        .map_err(|_| PcapError::LimitExceeded(format!("element count {count} exceeds u32")))?;
    hasher.update(&count.to_le_bytes());
    Ok(())
}

/// Compute the §5 input-bundle CID over `slots` (sorted by slot name).
pub fn compute_input_bundle_cid(slots: &[InputSlot]) -> Result<Cid, PcapError> {
    let mut sorted: Vec<&InputSlot> = slots.iter().collect();
    sorted.sort_by(|a, b| a.slot_name.cmp(&b.slot_name));
    for pair in sorted.windows(2) {
        if pair[0].slot_name == pair[1].slot_name {
            return Err(PcapError::Duplicate(format!(
                "input slot {:?}",
                pair[0].slot_name
            )));
        }
    }
    let mut hasher = blake3::Hasher::new();
    hasher.update(DOMAIN_INPUT_BUNDLE);
    put_count(&mut hasher, sorted.len())?;
    for slot in sorted {
        put_string(&mut hasher, &slot.slot_name);
        put_string(&mut hasher, &slot.content_type);
        put_string(&mut hasher, visibility_token(slot.visibility));
        put_cid(&mut hasher, &slot.blob_cid)?;
        hasher.update(&slot.byte_len.to_le_bytes());
        put_cid(&mut hasher, &slot.provenance_digest)?;
        match &slot.plaintext_commitment {
            Some(commitment) => put_cid(&mut hasher, commitment)?,
            None => {
                hasher.update(&[0u8; 32]);
            }
        }
    }
    Ok(Cid::from_digest(hasher.finalize().as_bytes()))
}

fn visibility_token(visibility: Visibility) -> &'static str {
    match visibility {
        Visibility::Public => "public",
        Visibility::RedactedFields => "redacted_fields",
        Visibility::Scoped => "scoped",
    }
}

/// One dependency-closure entry: a dep slot name and the dep's CID.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DepEntry {
    /// Dependency slot name; entries sort by this for §5.
    pub dep_slot: String,
    /// The dependency's CID.
    pub dep_cid: Cid,
}

/// Compute the §5 dependency-closure CID over `entries` (sorted by dep
/// slot). An empty closure hashes the domain with count 0.
pub fn compute_dep_closure_cid(entries: &[DepEntry]) -> Result<Cid, PcapError> {
    let mut sorted: Vec<&DepEntry> = entries.iter().collect();
    sorted.sort_by(|a, b| a.dep_slot.cmp(&b.dep_slot));
    for pair in sorted.windows(2) {
        if pair[0].dep_slot == pair[1].dep_slot {
            return Err(PcapError::Duplicate(format!(
                "dep slot {:?}",
                pair[0].dep_slot
            )));
        }
    }
    let mut hasher = blake3::Hasher::new();
    hasher.update(DOMAIN_DEP_CLOSURE);
    put_count(&mut hasher, sorted.len())?;
    for entry in sorted {
        put_string(&mut hasher, &entry.dep_slot);
        put_cid(&mut hasher, &entry.dep_cid)?;
    }
    Ok(Cid::from_digest(hasher.finalize().as_bytes()))
}

/// One output-bundle entry (spec §5).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OutputEntry {
    /// Output slot name; entries sort by this for §5.
    pub out_slot: String,
    /// Content type of the output blob.
    pub content_type: String,
    /// CID of the output blob.
    pub blob_cid: Cid,
    /// Byte length of the output blob.
    pub byte_len: u64,
}

/// Compute the §5 output-bundle CID: entries sorted by out slot, then
/// the records digest and next-phase-plan digest.
pub fn compute_output_bundle_cid(
    entries: &[OutputEntry],
    records_cid: &Cid,
    next_phase_plan_cid: &Cid,
) -> Result<Cid, PcapError> {
    let mut sorted: Vec<&OutputEntry> = entries.iter().collect();
    sorted.sort_by(|a, b| a.out_slot.cmp(&b.out_slot));
    for pair in sorted.windows(2) {
        if pair[0].out_slot == pair[1].out_slot {
            return Err(PcapError::Duplicate(format!(
                "output slot {:?}",
                pair[0].out_slot
            )));
        }
    }
    let mut hasher = blake3::Hasher::new();
    hasher.update(DOMAIN_OUTPUT_BUNDLE);
    put_count(&mut hasher, sorted.len())?;
    for entry in sorted {
        put_string(&mut hasher, &entry.out_slot);
        put_string(&mut hasher, &entry.content_type);
        put_cid(&mut hasher, &entry.blob_cid)?;
        hasher.update(&entry.byte_len.to_le_bytes());
    }
    put_cid(&mut hasher, records_cid)?;
    put_cid(&mut hasher, next_phase_plan_cid)?;
    Ok(Cid::from_digest(hasher.finalize().as_bytes()))
}

/// Serialize a value as canonical JSON (spec §2.2): UTF-8, object keys
/// sorted, no insignificant whitespace.
pub fn canonical_json_bytes<T: Serialize>(value: &T) -> Result<Vec<u8>, PcapError> {
    let value = serde_json::to_value(value)
        .map_err(|e| PcapError::MalformedJson(format!("serialize: {e}")))?;
    let mut out = String::new();
    write_canonical(&value, &mut out);
    Ok(out.into_bytes())
}

fn write_canonical(value: &serde_json::Value, out: &mut String) {
    match value {
        serde_json::Value::Object(map) => {
            let mut keys: Vec<&String> = map.keys().collect();
            keys.sort();
            out.push('{');
            for (i, key) in keys.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                if let Ok(encoded) = serde_json::to_string(key) {
                    out.push_str(&encoded);
                }
                out.push(':');
                if let Some(item) = map.get(*key) {
                    write_canonical(item, out);
                }
            }
            out.push('}');
        }
        serde_json::Value::Array(items) => {
            out.push('[');
            for (i, item) in items.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                write_canonical(item, out);
            }
            out.push(']');
        }
        other => {
            if let Ok(encoded) = serde_json::to_string(other) {
                out.push_str(&encoded);
            }
        }
    }
}

/// Parse a canonical JSON segment: duplicate keys refused via
/// `id_core::json_unique` (spec §2.2), unknown fields refused by the
/// typed decode, and the bytes must equal the canonical re-encoding.
fn parse_canonical<T>(bytes: &[u8], what: &'static str) -> Result<T, PcapError>
where
    T: serde::de::DeserializeOwned + Serialize,
{
    let text = std::str::from_utf8(bytes)
        .map_err(|_| PcapError::MalformedJson(format!("{what}: not UTF-8")))?;
    let value = id_core::json_unique::parse_json_without_duplicate_keys(text)
        .map_err(|e| PcapError::MalformedJson(format!("{what}: {e}")))?;
    let parsed: T = serde_json::from_value(value)
        .map_err(|e| PcapError::MalformedJson(format!("{what}: {e}")))?;
    if canonical_json_bytes(&parsed)? != bytes {
        return Err(PcapError::MalformedJson(format!(
            "{what}: not in canonical form"
        )));
    }
    Ok(parsed)
}

fn check_schema(schema: &str) -> Result<(), PcapError> {
    if schema == SCHEMA {
        Ok(())
    } else {
        Err(PcapError::UnsupportedSchema(schema.to_owned()))
    }
}

fn validate_limits(manifest: &Manifest, phase_count: usize) -> Result<(), PcapError> {
    if manifest.max_phases > MAX_PHASES_CEILING {
        return Err(PcapError::LimitExceeded(format!(
            "manifest max_phases {} exceeds hard ceiling {MAX_PHASES_CEILING}",
            manifest.max_phases
        )));
    }
    if phase_count > manifest.max_phases as usize {
        return Err(PcapError::LimitExceeded(format!(
            "phase_count {phase_count} exceeds manifest max_phases {}",
            manifest.max_phases
        )));
    }
    Ok(())
}

/// Validate chain continuity and per-phase structural commitments:
/// sequential indices, manifest binding, genesis/prev linkage (§9
/// step 2), genesis-anchor derivation, and each phase's input-bundle
/// commitment (§5).
pub fn validate_chain(archive: &Archive) -> Result<(), PcapError> {
    check_schema(&archive.manifest.schema)?;
    if archive.manifest.hash_profile != HASH_PROFILE {
        return Err(PcapError::UnsupportedSchema(format!(
            "hash_profile {:?}",
            archive.manifest.hash_profile
        )));
    }
    validate_limits(&archive.manifest, archive.phases.len())?;
    let expected_genesis = genesis_anchor_cid(&archive.manifest.run_id);
    if archive.manifest.genesis_anchor_cid != expected_genesis {
        return Err(PcapError::CommitmentMismatch {
            what: "genesis_anchor_cid",
            recorded: archive.manifest.genesis_anchor_cid.clone(),
            recomputed: expected_genesis,
        });
    }
    let mut expected_prev = archive.manifest.genesis_anchor_cid.clone();
    for (position, phase) in archive.phases.iter().enumerate() {
        let record = &phase.record;
        let index = record.phase_index;
        check_schema(&record.schema)?;
        if index != position as u64 {
            return Err(PcapError::ChainBroken {
                phase: index,
                detail: format!("phase_index {index} at position {position}"),
            });
        }
        if record.run_id != archive.manifest.run_id
            || record.pipeline_manifest_cid != archive.manifest.pipeline_manifest_cid
        {
            return Err(PcapError::ChainBroken {
                phase: index,
                detail: "record run_id/pipeline_manifest_cid differ from manifest".to_owned(),
            });
        }
        if record.prev_phase_receipt_cid != expected_prev {
            return Err(PcapError::ChainBroken {
                phase: index,
                detail: format!(
                    "prev_phase_receipt_cid {} != expected {expected_prev}",
                    record.prev_phase_receipt_cid
                ),
            });
        }
        let recomputed = compute_input_bundle_cid(&record.inputs.slots)?;
        if recomputed != record.inputs.input_bundle_cid {
            return Err(PcapError::CommitmentMismatch {
                what: "input_bundle_cid",
                recorded: record.inputs.input_bundle_cid.clone(),
                recomputed,
            });
        }
        expected_prev = record.phase_record_cid()?;
    }
    Ok(())
}

fn validate_blob_set(archive: &Archive) -> Result<(), PcapError> {
    for cid in archive.referenced_blob_cids() {
        if !archive.blobs.contains_key(&cid) {
            return Err(PcapError::MissingBlob(cid));
        }
    }
    let referenced = archive.referenced_blob_cids();
    for cid in archive.blobs.keys() {
        if !referenced.contains(cid) {
            return Err(PcapError::UnreferencedBlob(cid.clone()));
        }
    }
    for (cid, bytes) in &archive.blobs {
        if bytes.len() as u64 > MAX_BLOB_BYTES {
            return Err(PcapError::LimitExceeded(format!(
                "blob {cid} is {} bytes, over the 2^31 v1 ceiling",
                bytes.len()
            )));
        }
        if blob_cid(bytes) != *cid {
            return Err(PcapError::BlobDigestMismatch(cid.clone()));
        }
    }
    Ok(())
}

fn put_u32(out: &mut Vec<u8>, value: usize, what: &'static str) -> Result<(), PcapError> {
    let value = u32::try_from(value)
        .map_err(|_| PcapError::LimitExceeded(format!("{what} length exceeds u32")))?;
    out.extend_from_slice(&value.to_le_bytes());
    Ok(())
}

/// Serialize an archive to the §2.2 portable layout. The archive is
/// fully validated first (chain, limits, blob set and digests), so a
/// written archive always re-reads.
pub fn write_archive(archive: &Archive) -> Result<Vec<u8>, PcapError> {
    validate_chain(archive)?;
    validate_blob_set(archive)?;
    let mut out = Vec::new();
    out.extend_from_slice(PCAP_MAGIC);
    let manifest_bytes = canonical_json_bytes(&archive.manifest)?;
    put_u32(&mut out, manifest_bytes.len(), "manifest")?;
    out.extend_from_slice(&manifest_bytes);
    put_u32(&mut out, archive.phases.len(), "phase_count")?;
    for phase in &archive.phases {
        let record_bytes = canonical_json_bytes(&phase.record)?;
        put_u32(&mut out, record_bytes.len(), "record")?;
        out.extend_from_slice(&record_bytes);
        put_u32(&mut out, phase.receipts.len(), "receipts")?;
        out.extend_from_slice(&phase.receipts);
    }
    put_u32(&mut out, archive.blobs.len(), "blob_count")?;
    // BTreeMap over Cid orders by text form; the layout wants ascending
    // digest bytes, so sort explicitly by digest.
    let mut blobs: Vec<(&Cid, &Vec<u8>)> = archive.blobs.iter().collect();
    blobs.sort_by_key(|(cid, _)| cid.digest().unwrap_or([0u8; 32]));
    for (cid, bytes) in blobs {
        out.extend_from_slice(&cid.digest()?);
        out.extend_from_slice(&(bytes.len() as u64).to_le_bytes());
        out.extend_from_slice(bytes);
    }
    Ok(out)
}

struct Reader<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> Reader<'a> {
    fn take(&mut self, len: usize, what: &'static str) -> Result<&'a [u8], PcapError> {
        let end = self
            .pos
            .checked_add(len)
            .filter(|end| *end <= self.bytes.len())
            .ok_or(PcapError::Truncated(what))?;
        let slice = &self.bytes[self.pos..end];
        self.pos = end;
        Ok(slice)
    }

    fn u32(&mut self, what: &'static str) -> Result<usize, PcapError> {
        let raw = self.take(4, what)?;
        let mut buf = [0u8; 4];
        buf.copy_from_slice(raw);
        Ok(u32::from_le_bytes(buf) as usize)
    }

    fn u64(&mut self, what: &'static str) -> Result<u64, PcapError> {
        let raw = self.take(8, what)?;
        let mut buf = [0u8; 8];
        buf.copy_from_slice(raw);
        Ok(u64::from_le_bytes(buf))
    }
}

/// Parse and structurally validate a §2.2 portable archive.
pub fn read_archive(bytes: &[u8]) -> Result<Archive, PcapError> {
    let mut reader = Reader { bytes, pos: 0 };
    let magic = reader.take(PCAP_MAGIC.len(), "magic")?;
    if magic != PCAP_MAGIC {
        return Err(PcapError::BadMagic);
    }
    let manifest_len = reader.u32("manifest_len")?;
    if manifest_len > MAX_MANIFEST_BYTES {
        return Err(PcapError::LimitExceeded(format!(
            "manifest_len {manifest_len} exceeds {MAX_MANIFEST_BYTES}"
        )));
    }
    let manifest_bytes = reader.take(manifest_len, "manifest")?;
    let manifest: Manifest = parse_canonical(manifest_bytes, "manifest")?;
    check_schema(&manifest.schema)?;
    validate_limits(&manifest, 0)?;
    let phase_count = reader.u32("phase_count")?;
    validate_limits(&manifest, phase_count)?;
    let mut phases = Vec::with_capacity(phase_count);
    for _ in 0..phase_count {
        let record_len = reader.u32("record_len")?;
        if record_len > MAX_RECORD_BYTES {
            return Err(PcapError::LimitExceeded(format!(
                "record_len {record_len} exceeds {MAX_RECORD_BYTES}"
            )));
        }
        let record_bytes = reader.take(record_len, "phase record")?;
        let record: PhaseRecord = parse_canonical(record_bytes, "phase record")?;
        let receipts_len = reader.u32("receipts_len")?;
        if receipts_len > MAX_RECEIPTS_BYTES {
            return Err(PcapError::LimitExceeded(format!(
                "receipts_len {receipts_len} exceeds {MAX_RECEIPTS_BYTES}"
            )));
        }
        let receipts = reader.take(receipts_len, "receipts")?.to_vec();
        phases.push(PhaseEntry { record, receipts });
    }
    let blob_count = reader.u32("blob_count")?;
    let mut blobs = BTreeMap::new();
    let mut previous_digest: Option<[u8; 32]> = None;
    for _ in 0..blob_count {
        let digest_raw = reader.take(32, "blob digest")?;
        let mut digest = [0u8; 32];
        digest.copy_from_slice(digest_raw);
        if let Some(prev) = previous_digest
            && digest <= prev
        {
            return Err(PcapError::BlobsNotSorted);
        }
        previous_digest = Some(digest);
        let byte_len = reader.u64("blob byte_len")?;
        if byte_len > MAX_BLOB_BYTES {
            return Err(PcapError::LimitExceeded(format!(
                "blob byte_len {byte_len} exceeds the 2^31 v1 ceiling"
            )));
        }
        let byte_len = usize::try_from(byte_len)
            .map_err(|_| PcapError::LimitExceeded("blob byte_len exceeds usize".to_owned()))?;
        let blob = reader.take(byte_len, "blob bytes")?;
        let cid = Cid::from_digest(&digest);
        if blob_cid(blob) != cid {
            return Err(PcapError::BlobDigestMismatch(cid));
        }
        blobs.insert(cid, blob.to_vec());
    }
    if reader.pos != bytes.len() {
        return Err(PcapError::TrailingBytes);
    }
    let archive = Archive {
        manifest,
        phases,
        blobs,
    };
    validate_chain(&archive)?;
    validate_blob_set(&archive)?;
    Ok(archive)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cid_of(bytes: &[u8]) -> Cid {
        blob_cid(bytes)
    }

    fn slot(name: &str, blob: &[u8]) -> InputSlot {
        InputSlot {
            slot_name: name.to_owned(),
            content_type: "application/octet-stream".to_owned(),
            visibility: Visibility::Public,
            blob_cid: cid_of(blob),
            byte_len: blob.len() as u64,
            provenance_digest: provenance_digest(b"{\"source\":\"test\"}"),
            plaintext_commitment: None,
        }
    }

    fn record(
        run_id: &Cid,
        pipeline: &Cid,
        index: u64,
        prev: &Cid,
        slots: Vec<InputSlot>,
        blobs: &mut BTreeMap<Cid, Vec<u8>>,
    ) -> PhaseRecord {
        let module = b"kernel-module".to_vec();
        let records = b"records".to_vec();
        let plan = b"next-plan".to_vec();
        for blob in [&module, &records, &plan] {
            blobs.insert(cid_of(blob), blob.clone());
        }
        for s in &slots {
            blobs.entry(s.blob_cid.clone()).or_insert_with(|| {
                // Caller inserts real slot blobs before calling; this
                // fallback is replaced there. Kept total for safety.
                Vec::new()
            });
        }
        let dep_cid = compute_dep_closure_cid(&[]).unwrap_or_else(|_| cid_of(b"unreachable"));
        let out_cid = compute_output_bundle_cid(&[], &cid_of(&records), &cid_of(&plan))
            .unwrap_or_else(|_| cid_of(b"unreachable"));
        PhaseRecord {
            schema: SCHEMA.to_owned(),
            run_id: run_id.clone(),
            pipeline_manifest_cid: pipeline.clone(),
            phase_index: index,
            phase_name: format!("phase-{index}"),
            prev_phase_receipt_cid: prev.clone(),
            kernel: Kernel {
                purity_level: "pure".to_owned(),
                module_cid: cid_of(&module),
                abi: Abi {
                    family: "plaza".to_owned(),
                    version: 1,
                },
                compiler_blake3: "compiler".to_owned(),
                platform_tree_hash: "platform".to_owned(),
                used_caps_certified: true,
            },
            runtime_profile: RuntimeProfile {
                profile_id: "strict-v1".to_owned(),
                wasmtime_version: "49.0.7".to_owned(),
                nan_canonicalization: true,
                relaxed_simd: false,
                memory_init_cow: false,
                wasm_threads: false,
                memory_max_bytes: 1 << 26,
                fuel_schedule_version: "v1".to_owned(),
                fuel_limit: 1_000_000,
                fuel_spent: 42,
            },
            inputs: Inputs {
                input_bundle_cid: compute_input_bundle_cid(&slots)
                    .unwrap_or_else(|_| cid_of(b"unreachable")),
                redaction_mode: RedactionMode::PublicReplayable,
                slots,
            },
            dep_closure_cid: dep_cid,
            outputs: Outputs {
                output_bundle_cid: out_cid,
                records_cid: cid_of(&records),
                next_phase_plan_cid: cid_of(&plan),
                outcome: Outcome::Ok,
            },
        }
    }

    fn sample_archive(phases_wanted: u64) -> Archive {
        let pipeline_bytes = b"pipeline-manifest".to_vec();
        let pipeline = cid_of(&pipeline_bytes);
        let run_id = derive_run_id(&pipeline, 1_764_704_400, &[7u8; 32]);
        let genesis = genesis_anchor_cid(&run_id);
        let mut blobs = BTreeMap::new();
        blobs.insert(pipeline.clone(), pipeline_bytes);
        let mut phases = Vec::new();
        let mut prev = genesis.clone();
        for index in 0..phases_wanted {
            let input = format!("input-{index}").into_bytes();
            let s = slot("main", &input);
            blobs.insert(s.blob_cid.clone(), input);
            let rec = record(&run_id, &pipeline, index, &prev, vec![s], &mut blobs);
            prev = rec.phase_record_cid().unwrap_or_else(|_| cid_of(b"x"));
            phases.push(PhaseEntry {
                record: rec,
                receipts: vec![0xAA, 0xBB],
            });
        }
        Archive {
            manifest: Manifest {
                schema: SCHEMA.to_owned(),
                run_id,
                pipeline_manifest_cid: pipeline,
                genesis_anchor_cid: genesis,
                created_at_logical: 1_764_704_400,
                redaction_mode: RedactionMode::PublicReplayable,
                max_phases: 16,
                hash_profile: HASH_PROFILE.to_owned(),
            },
            phases,
            blobs,
        }
    }

    #[test]
    fn cid_text_round_trip() {
        let cid = cid_of(b"hello");
        let parsed = Cid::parse(cid.as_str()).unwrap_or_else(|_| cid_of(b"bad"));
        assert_eq!(parsed, cid);
        assert!(Cid::parse("blake3:XYZ").is_err());
        assert!(Cid::parse("sha256:abcd").is_err());
    }

    #[test]
    fn empty_dep_closure_is_domain_constant() {
        let mut hasher = blake3::Hasher::new();
        hasher.update(b"id-pcap-dep-closure-v1\0");
        hasher.update(&0u32.to_le_bytes());
        let expected = Cid::from_digest(hasher.finalize().as_bytes());
        let got = compute_dep_closure_cid(&[]).unwrap_or_else(|_| cid_of(b"bad"));
        assert_eq!(got, expected);
    }

    #[test]
    fn commitments_are_order_insensitive_but_content_sensitive() {
        let a = slot("a", b"one");
        let b = slot("b", b"two");
        let forward =
            compute_input_bundle_cid(&[a.clone(), b.clone()]).unwrap_or_else(|_| cid_of(b"x"));
        let reverse = compute_input_bundle_cid(&[b, a.clone()]).unwrap_or_else(|_| cid_of(b"x"));
        assert_eq!(forward, reverse);
        let mut changed = a;
        changed.byte_len += 1;
        let other = compute_input_bundle_cid(&[changed]).unwrap_or_else(|_| cid_of(b"x"));
        assert_ne!(
            other,
            compute_input_bundle_cid(&[slot("a", b"one")]).unwrap_or_else(|_| cid_of(b"x"))
        );
    }

    #[test]
    fn round_trip_single_and_three_phase() {
        for n in [1u64, 3] {
            let archive = sample_archive(n);
            let bytes = write_archive(&archive).unwrap_or_else(|_| Vec::new());
            assert!(!bytes.is_empty());
            let back = read_archive(&bytes).unwrap_or_else(|_| sample_archive(0));
            assert_eq!(back, archive);
        }
    }

    #[test]
    fn graph_object_matches_record() {
        let archive = sample_archive(1);
        let record = &archive.phases[0].record;
        let object = GraphPhaseObject::from_record(record);
        assert_eq!(object.kind, PHASE_OBJECT_KIND);
        assert_eq!(object.prev_phase_receipt_cid, record.prev_phase_receipt_cid);
        assert_eq!(
            object.body_bytes().unwrap_or_default(),
            canonical_json_bytes(record).unwrap_or_default()
        );
        assert!(object.blob_links.contains(&record.kernel.module_cid));
    }

    #[test]
    fn trailing_bytes_refused() {
        let archive = sample_archive(1);
        let mut bytes = write_archive(&archive).unwrap_or_default();
        bytes.push(0);
        assert!(matches!(
            read_archive(&bytes),
            Err(PcapError::TrailingBytes)
        ));
    }

    #[test]
    fn tampered_blob_refused() {
        let archive = sample_archive(1);
        let mut bytes = write_archive(&archive).unwrap_or_default();
        let last = bytes.len() - 1;
        bytes[last] ^= 0xFF;
        assert!(matches!(
            read_archive(&bytes),
            Err(PcapError::BlobDigestMismatch(_))
        ));
    }

    #[test]
    fn spliced_chain_refused() {
        let mut archive = sample_archive(2);
        archive.phases[1].record.prev_phase_receipt_cid = cid_of(b"forged");
        assert!(matches!(
            write_archive(&archive),
            Err(PcapError::ChainBroken { phase: 1, .. })
        ));
    }

    #[test]
    fn phase_count_over_manifest_limit_refused() {
        let mut archive = sample_archive(2);
        archive.manifest.max_phases = 1;
        assert!(matches!(
            write_archive(&archive),
            Err(PcapError::LimitExceeded(_))
        ));
    }

    #[test]
    fn duplicate_keys_and_unknown_fields_refused() {
        let archive = sample_archive(1);
        let bytes = write_archive(&archive).unwrap_or_default();
        // Rebuild with a duplicate-key manifest segment.
        let manifest_dup = br#"{"schema":"id-pcap-v1","schema":"id-pcap-v1"}"#;
        let mut forged = PCAP_MAGIC.to_vec();
        forged.extend_from_slice(&(manifest_dup.len() as u32).to_le_bytes());
        forged.extend_from_slice(manifest_dup);
        forged.extend_from_slice(
            &bytes[PCAP_MAGIC.len()
                + 4
                + canonical_json_bytes(&archive.manifest)
                    .unwrap_or_default()
                    .len()..],
        );
        assert!(matches!(
            read_archive(&forged),
            Err(PcapError::MalformedJson(_))
        ));
        // Unknown field in a record: canonical bytes no longer decode.
        let mut record_value =
            serde_json::to_value(&archive.phases[0].record).unwrap_or(serde_json::Value::Null);
        if let serde_json::Value::Object(map) = &mut record_value {
            map.insert("surprise".to_owned(), serde_json::Value::Bool(true));
        }
        assert!(
            parse_canonical::<PhaseRecord>(
                &canonical_json_bytes(&record_value).unwrap_or_default(),
                "phase record"
            )
            .is_err()
        );
    }

    #[test]
    fn run_id_and_genesis_are_deterministic() {
        let pipeline = cid_of(b"pipeline");
        let a = derive_run_id(&pipeline, 5, &[1u8; 32]);
        let b = derive_run_id(&pipeline, 5, &[1u8; 32]);
        assert_eq!(a, b);
        assert_ne!(a, derive_run_id(&pipeline, 6, &[1u8; 32]));
        assert_eq!(genesis_anchor_cid(&a), genesis_anchor_cid(&b));
    }

    #[test]
    fn cid_from_digest_encodes_lowercase_hex_and_roundtrips() {
        let mut raw = [0u8; 32];
        for (idx, slot) in raw.iter_mut().enumerate() {
            *slot = (idx as u8).wrapping_mul(9).wrapping_add(0x0a);
        }
        let cid = Cid::from_digest(&raw);
        assert_eq!(cid.as_str().len(), 71);
        assert!(cid.as_str().starts_with("blake3:"));
        assert_eq!(cid.digest().ok(), Some(raw));
    }

    #[test]
    fn pcap_error_codes_and_enum_observability_helpers() {
        assert_eq!(PcapError::BadMagic.code(), "bad_magic");
        assert_eq!(PcapError::TrailingBytes.code(), "trailing_bytes");
        assert_eq!(PcapError::BlobsNotSorted.code(), "blobs_not_sorted");
        assert_eq!(PcapError::Truncated("manifest").code(), "truncated");

        assert_eq!(
            RedactionMode::PublicReplayable.as_str(),
            "public_replayable"
        );
        assert_eq!(
            RedactionMode::PublicReplayable.to_string(),
            "public_replayable"
        );
        assert!(!RedactionMode::PublicReplayable.is_scoped());
        assert_eq!(
            RedactionMode::ScopedReplayable.as_str(),
            "scoped_replayable"
        );
        assert!(RedactionMode::ScopedReplayable.is_scoped());

        assert_eq!(Visibility::Public.as_str(), "public");
        assert_eq!(Visibility::Public.to_string(), "public");
        assert!(Visibility::Public.is_public());
        assert_eq!(Visibility::RedactedFields.as_str(), "redacted_fields");
        assert!(!Visibility::RedactedFields.is_public());
        assert_eq!(Visibility::Scoped.as_str(), "scoped");
        assert!(!Visibility::Scoped.is_public());

        assert_eq!(Outcome::Ok.as_str(), "ok");
        assert_eq!(Outcome::Ok.to_string(), "ok");
        assert!(Outcome::Ok.is_ok());
        assert_eq!(Outcome::Trapped.as_str(), "trapped");
        assert!(!Outcome::Trapped.is_ok());
        assert_eq!(Outcome::Rejected.as_str(), "rejected");
        assert!(!Outcome::Rejected.is_ok());
    }
}
