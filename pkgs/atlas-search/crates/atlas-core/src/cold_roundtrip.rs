//! `cold-roundtrip-verify` — the §7 round-trip integrity check of
//! the #6042 cold-tier shard format, landed as a standalone tool
//! (#8230, follow-on 4 of 5).
//!
//! Design: `doc/2026-11-10T20-06-24Z_design_atlas_cold_tier_shard_format/`
//! (§7). The check is the acceptance shape for every implementation
//! follow-on of that design:
//!
//! > Export a set of versions hot → cold (pack per §4), restore
//! > them cold → hot into a scratch hot shard (§6), and compare:
//! > for every version, the reconstructed span byte sequence must
//! > be byte-identical to the hot original — compared per span by
//! > content hash and in aggregate by the version's `content_hash`.
//! > Vectors must be bit-identical f32 sequences. Manifest fields
//! > (identity, lineage summary, provenance, retention state) must
//! > survive the round trip with the §6 provenance additions as
//! > the only differences.
//!
//! [`cold_roundtrip_verify`] performs exactly that procedure over a
//! [`PackRequest`] (the hot side, in the writer's own input shape):
//! it snapshots the hot originals from the request, packs with the
//! landed shard writer ([`crate::cold_shard`], follow-on 1), opens
//! the shard with the landed restore importer ([`crate::cold`],
//! follow-on 2 — opening is §6 step 2's full checksum
//! verification), restores every version into a scratch
//! [`HotVersionStore`], and compares copies against copies. No
//! signed or served object is discarded anywhere in the round
//! trip: export copies, restore copies, and the check compares
//! copies against copies.
//!
//! A failure is an error, never a warning: the returned
//! [`RoundtripError`] names the version and — for a byte divergence
//! — the first divergent span. The writer's and the importer's
//! test suites both gate on this tool (their
//! `*_gates_on_cold_roundtrip_verify` tests), and the
//! `atlas-cold-roundtrip-verify` binary runs it as a standalone
//! check over [`sample_pack_request`].

use std::collections::BTreeMap;
use std::fmt;

use serde_json::json;

use crate::classify::sha256_hex;
use crate::cold::{
    ColdShard, HotVersionStore, RestoreOutcome, RestoredVersion, resolve_version,
};
use crate::cold_shard::{ColdShardError, PackRequest, SourceMark, SpanInput, VersionEntry, pack};
use crate::error::Result as AtlasResult;

// ---------------------------------------------------------------------------
// Run parameters and report
// ---------------------------------------------------------------------------

/// Caller-supplied facts for the restore half of one verification
/// run: the restore provenance the §6 step-5 record must carry, and
/// the hot tier's current vector model (the §6 step-6 flag compares
/// the shard's model against it; a mismatch is flagged in the
/// report, never a failure — restore never silently mixes models,
/// and it never refuses the version either).
#[derive(Debug, Clone)]
pub struct RoundtripRun {
    pub restore_run_id: String,
    pub restored_at: String,
    pub current_vector_model: String,
}

/// One version that passed every §7 comparison.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VerifiedVersion {
    pub file_id: String,
    pub version_seq: u64,
    pub content_hash: String,
    /// Occurrences compared per span by content hash.
    pub spans_checked: usize,
    /// Distinct occurrence spans whose vectors compared
    /// bit-identical (a span with no vector contributes none —
    /// absence is data, §3.2).
    pub vectors_checked: usize,
    /// §6 step 6: the shard's vector model differs from the hot
    /// tier's current model; the version restored with its
    /// original vectors, flagged.
    pub vector_model_mismatch: bool,
}

/// The §7 verdict for a whole shard: every version verified.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RoundtripReport {
    pub shard_id: String,
    pub versions: Vec<VerifiedVersion>,
}

impl RoundtripReport {
    pub fn spans_checked(&self) -> usize {
        self.versions.iter().map(|v| v.spans_checked).sum()
    }

    pub fn vectors_checked(&self) -> usize {
        self.versions.iter().map(|v| v.vectors_checked).sum()
    }
}

// ---------------------------------------------------------------------------
// Failure
// ---------------------------------------------------------------------------

/// A §7 failure. Every variant is a hard error: the check never
/// degrades to a warning. Divergence variants name the version and
/// the first divergent span, as §7 requires.
#[derive(Debug)]
pub enum RoundtripError {
    /// The writer refused the hot corpus (§4 packing rules).
    Pack(ColdShardError),
    /// The packed shard failed the importer's §6 step-2
    /// verification on open (checksums, layout, manifest parse).
    Open(String),
    /// A version's restore aborted inside §6 (step-4 content-hash
    /// gate, occurrence tiling, unknown span) or ended in an
    /// outcome other than a fresh restore into the empty scratch
    /// store.
    Restore {
        file_id: String,
        version_seq: u64,
        message: String,
    },
    /// A manifest field or a restored record's field differs from
    /// the hot original. `subject` is `shard manifest` or
    /// `version (file_id, version_seq)`.
    Field {
        subject: String,
        field: &'static str,
        expected: String,
        actual: String,
    },
    /// The restored bytes differ from the hot original; this is
    /// the first span at which they differ, compared by content
    /// hash. `span_index` counts occurrences in version order; a
    /// `span_ref` of `<trailing bytes>` means every span matched
    /// but the restored byte string runs long.
    DivergentSpan {
        file_id: String,
        version_seq: u64,
        span_index: usize,
        span_ref: String,
        expected_sha256: String,
        actual_sha256: String,
    },
    /// A span's vector is missing after the round trip or is not
    /// bit-identical to the hot original.
    DivergentVector {
        file_id: String,
        version_seq: u64,
        span_ref: String,
    },
}

impl fmt::Display for RoundtripError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            RoundtripError::Pack(e) => write!(f, "pack failed: {e}"),
            RoundtripError::Open(m) => {
                write!(f, "packed shard failed verification on open: {m}")
            }
            RoundtripError::Restore {
                file_id,
                version_seq,
                message,
            } => write!(
                f,
                "restore of version ({file_id}, {version_seq}) failed: {message}"
            ),
            RoundtripError::Field {
                subject,
                field,
                expected,
                actual,
            } => write!(
                f,
                "{subject}: field {field} differs: expected {expected}, found {actual}"
            ),
            RoundtripError::DivergentSpan {
                file_id,
                version_seq,
                span_index,
                span_ref,
                expected_sha256,
                actual_sha256,
            } => write!(
                f,
                "version ({file_id}, {version_seq}): first divergent span is \
                 #{span_index} ({span_ref}): expected sha256 {expected_sha256}, \
                 restored sha256 {actual_sha256}"
            ),
            RoundtripError::DivergentVector {
                file_id,
                version_seq,
                span_ref,
            } => write!(
                f,
                "version ({file_id}, {version_seq}): vector for span {span_ref} \
                 is missing or not bit-identical after the round trip"
            ),
        }
    }
}

impl std::error::Error for RoundtripError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            RoundtripError::Pack(e) => Some(e),
            _ => None,
        }
    }
}

impl From<ColdShardError> for RoundtripError {
    fn from(e: ColdShardError) -> Self {
        RoundtripError::Pack(e)
    }
}

pub type RoundtripResult<T> = std::result::Result<T, RoundtripError>;

fn field(
    subject: &str,
    field: &'static str,
    expected: impl fmt::Display,
    actual: impl fmt::Display,
) -> RoundtripError {
    RoundtripError::Field {
        subject: subject.to_string(),
        field,
        expected: expected.to_string(),
        actual: actual.to_string(),
    }
}

fn version_subject(file_id: &str, version_seq: u64) -> String {
    format!("version ({file_id}, {version_seq})")
}

// ---------------------------------------------------------------------------
// Scratch hot store
// ---------------------------------------------------------------------------

/// The scratch hot shard of §7: an in-memory [`HotVersionStore`]
/// the restore half writes into, so the check compares the
/// restored copies against the hot originals without touching any
/// real store. Inserted records and mark-hot calls are kept for
/// the comparisons.
#[derive(Debug, Default)]
pub struct ScratchHotStore {
    pub inserted: Vec<RestoredVersion>,
    pub marked_hot: Vec<(String, u64)>,
}

impl HotVersionStore for ScratchHotStore {
    fn hot_content_hash(&self, file_id: &str, version_seq: u64) -> AtlasResult<Option<String>> {
        Ok(self
            .inserted
            .iter()
            .find(|v| v.file_id == file_id && v.version_seq == version_seq)
            .map(|v| v.content_hash.clone()))
    }

    fn insert_restored(&mut self, version: RestoredVersion) -> AtlasResult<()> {
        self.inserted.push(version);
        Ok(())
    }

    fn mark_hot(&mut self, file_id: &str, version_seq: u64) -> AtlasResult<()> {
        self.marked_hot.push((file_id.to_string(), version_seq));
        Ok(())
    }
}

// ---------------------------------------------------------------------------
// Hot ground truth
// ---------------------------------------------------------------------------

/// The hot original of one version, snapshotted from the
/// [`PackRequest`] before packing: its byte string (spans in
/// occurrence order — the importer's reconstruction tiles full
/// spans by `span_start`, so the original is the concatenation of
/// the full span bytes in that order), the span bytes per
/// occurrence for the per-span hash comparison, and the vectors
/// the restore must carry, keyed by span_ref in first-occurrence
/// order.
struct HotVersion {
    entry: VersionEntry,
    bytes: Vec<u8>,
    span_bytes: Vec<Vec<u8>>,
    vectors: Vec<(String, Vec<f32>)>,
}

fn hot_version(
    entry: &VersionEntry,
    spans: &BTreeMap<String, Vec<u8>>,
    vectors: &BTreeMap<String, Vec<f32>>,
) -> HotVersion {
    let mut occurrences: Vec<&(String, usize, usize)> = entry.occurrences.iter().collect();
    occurrences.sort_by_key(|occ| occ.1);
    let mut bytes = Vec::new();
    let mut span_bytes = Vec::new();
    let mut seen: Vec<&str> = Vec::new();
    let mut version_vectors = Vec::new();
    for (span_ref, _, _) in &occurrences {
        // An occurrence naming a span the request does not carry
        // is a packing error; `pack` reports it before the ground
        // truth is ever compared, so a missing span contributes
        // nothing here.
        let span = spans.get(*span_ref).cloned().unwrap_or_default();
        bytes.extend_from_slice(&span);
        span_bytes.push(span);
        if !seen.contains(&span_ref.as_str()) {
            seen.push(span_ref.as_str());
            if let Some(vector) = vectors.get(*span_ref) {
                version_vectors.push((span_ref.to_string(), vector.clone()));
            }
        }
    }
    HotVersion {
        entry: entry.clone(),
        bytes,
        span_bytes,
        vectors: version_vectors,
    }
}

/// The first span at which `actual` differs from the expected span
/// sequence, as `(span_index, expected_sha256, actual_sha256)`.
/// `span_index == expected.len()` means every span matched but
/// `actual` has trailing bytes beyond the last span. `None` means
/// byte-identical.
fn first_divergent_span(
    expected: &[Vec<u8>],
    actual: &[u8],
) -> Option<(usize, String, String)> {
    let mut offset = 0usize;
    for (index, span) in expected.iter().enumerate() {
        let end = offset + span.len();
        let actual_span: &[u8] = if offset >= actual.len() {
            &[]
        } else if end > actual.len() {
            &actual[offset..]
        } else {
            &actual[offset..end]
        };
        if actual_span != span.as_slice() {
            return Some((index, sha256_hex(span), sha256_hex(actual_span)));
        }
        offset = end;
    }
    if actual.len() > offset {
        return Some((
            expected.len(),
            sha256_hex(&[]),
            sha256_hex(&actual[offset..]),
        ));
    }
    if actual.len() < offset {
        // Every present span matched but the string ends early;
        // the loop above already reports the first short span, so
        // this is unreachable — kept as a guard.
        return Some((expected.len(), sha256_hex(&[]), sha256_hex(&[])));
    }
    None
}

// ---------------------------------------------------------------------------
// The check
// ---------------------------------------------------------------------------

/// Run `cold-roundtrip-verify` (§7) over one hot corpus: pack it
/// hot → cold with the shard writer, restore every version cold →
/// hot into a scratch store with the restore importer, and compare
/// spans, hashes, vectors, and manifest fields against the hot
/// originals. Returns the per-version report on success; the first
/// failure aborts the check with a [`RoundtripError`] naming the
/// version (and, for a byte divergence, the first divergent span).
pub fn cold_roundtrip_verify(
    req: &PackRequest,
    run: &RoundtripRun,
) -> RoundtripResult<RoundtripReport> {
    // Hot ground truth, snapshotted before packing (the writer
    // dedupes spans by span_ref, first wins — the snapshot does
    // the same).
    let mut span_map: BTreeMap<String, Vec<u8>> = BTreeMap::new();
    for span in &req.spans {
        span_map
            .entry(span.span_ref.clone())
            .or_insert_with(|| span.bytes.clone());
    }
    let mut vector_map: BTreeMap<String, Vec<f32>> = BTreeMap::new();
    for (span_ref, vector) in &req.vectors {
        vector_map
            .entry(span_ref.clone())
            .or_insert_with(|| vector.clone());
    }
    let hot: Vec<HotVersion> = req
        .versions
        .iter()
        .map(|entry| hot_version(entry, &span_map, &vector_map))
        .collect();

    // Hot → cold (§4), then the importer's §6 step-2 verification.
    let bytes = pack(req)?;
    let shard = ColdShard::open(&bytes).map_err(|e| RoundtripError::Open(e.to_string()))?;
    let manifest = shard.manifest();

    // Manifest fields survive (§7): shard-level identity,
    // provenance, and retention state as packed.
    let expected_shard_id = req
        .shard_id
        .clone()
        .unwrap_or_else(|| format!("shard-{}", req.versions.len()));
    let subject = "shard manifest";
    if manifest.shard_id != expected_shard_id {
        return Err(field(
            subject,
            "shard_id",
            expected_shard_id,
            &manifest.shard_id,
        ));
    }
    if manifest.format_version != crate::cold_shard::FORMAT_VERSION {
        return Err(field(
            subject,
            "format_version",
            crate::cold_shard::FORMAT_VERSION,
            manifest.format_version,
        ));
    }
    if manifest.corpus != req.corpus {
        return Err(field(subject, "corpus", &req.corpus, &manifest.corpus));
    }
    if manifest.tier != crate::cold_shard::TIER_COLD {
        return Err(field(
            subject,
            "tier",
            crate::cold_shard::TIER_COLD,
            &manifest.tier,
        ));
    }
    if manifest.created_at != req.created_at {
        return Err(field(
            subject,
            "created_at",
            &req.created_at,
            &manifest.created_at,
        ));
    }
    if manifest.created_by != req.created_by {
        return Err(field(
            subject,
            "created_by",
            &req.created_by,
            &manifest.created_by,
        ));
    }
    if manifest.span_codec != req.span_codec {
        return Err(field(
            subject,
            "span_codec",
            &req.span_codec,
            &manifest.span_codec,
        ));
    }
    if manifest.vector_model != req.vector_model {
        return Err(field(
            subject,
            "vector_model",
            &req.vector_model,
            &manifest.vector_model,
        ));
    }
    if manifest.vector_dimensions != req.vector_dimensions as u32 {
        return Err(field(
            subject,
            "vector_dimensions",
            req.vector_dimensions,
            manifest.vector_dimensions,
        ));
    }
    if manifest.vector_dtype != crate::cold_shard::VECTOR_DTYPE {
        return Err(field(
            subject,
            "vector_dtype",
            crate::cold_shard::VECTOR_DTYPE,
            &manifest.vector_dtype,
        ));
    }
    if manifest.retention.corpus_class != req.corpus_class {
        return Err(field(
            subject,
            "retention.corpus_class",
            &req.corpus_class,
            &manifest.retention.corpus_class,
        ));
    }
    if manifest.retention.state != crate::cold_shard::TIER_COLD {
        return Err(field(
            subject,
            "retention.state",
            crate::cold_shard::TIER_COLD,
            &manifest.retention.state,
        ));
    }
    if manifest.retention.cold_since != req.retention_cold_since {
        return Err(field(
            subject,
            "retention.cold_since",
            &req.retention_cold_since,
            &manifest.retention.cold_since,
        ));
    }
    if manifest.retention.retire_not_before != req.retention_retire_not_before {
        return Err(field(
            subject,
            "retention.retire_not_before",
            &req.retention_retire_not_before,
            &manifest.retention.retire_not_before,
        ));
    }
    if manifest.retention.trigger != req.retention_trigger {
        return Err(field(
            subject,
            "retention.trigger",
            &req.retention_trigger,
            &manifest.retention.trigger,
        ));
    }
    if manifest.provenance.hot_shard_id != req.provenance_hot_shard_id {
        return Err(field(
            subject,
            "provenance.hot_shard_id",
            &req.provenance_hot_shard_id,
            &manifest.provenance.hot_shard_id,
        ));
    }
    if manifest.provenance.export_run_id != req.provenance_export_run_id {
        return Err(field(
            subject,
            "provenance.export_run_id",
            &req.provenance_export_run_id,
            &manifest.provenance.export_run_id,
        ));
    }
    let expected_marks = serde_json::to_value(&req.source_marks).unwrap_or(json!([]));
    let actual_marks = serde_json::Value::Array(manifest.source_marks.clone());
    if actual_marks != expected_marks {
        return Err(field(
            subject,
            "source_marks",
            expected_marks,
            actual_marks,
        ));
    }

    // Cold → hot (§6) into the scratch store, then the per-version
    // §7 comparisons.
    let mut store = ScratchHotStore::default();
    let mut verified = Vec::new();
    for hot_version in &hot {
        let entry = &hot_version.entry;
        let file_id = entry.file_id.to_string();
        let subject = version_subject(&file_id, entry.version_seq);

        // The version's manifest entry survives with its identity
        // and content hash (§7 manifest fields).
        let cold_version = shard
            .version(&file_id, entry.version_seq)
            .ok_or_else(|| field(&subject, "presence in manifest", "present", "absent"))?;
        if cold_version.content_hash != entry.content_hash {
            return Err(field(
                &subject,
                "content_hash (manifest)",
                &entry.content_hash,
                &cold_version.content_hash,
            ));
        }
        if cold_version.path_at_version != entry.path_at_version {
            return Err(field(
                &subject,
                "path_at_version (manifest)",
                &entry.path_at_version,
                &cold_version.path_at_version,
            ));
        }
        if cold_version.ingested_at != entry.ingested_at {
            return Err(field(
                &subject,
                "ingested_at (manifest)",
                &entry.ingested_at,
                &cold_version.ingested_at,
            ));
        }

        // §6 step 1 resolves the version to this shard.
        resolve_version(std::slice::from_ref(&shard), &file_id, entry.version_seq).map_err(
            |e| RoundtripError::Restore {
                file_id: file_id.clone(),
                version_seq: entry.version_seq,
                message: e.to_string(),
            },
        )?;

        // §6 steps 4–7.
        let outcome = shard
            .restore_version(
                &mut store,
                &file_id,
                entry.version_seq,
                &run.current_vector_model,
                &run.restore_run_id,
                &run.restored_at,
            )
            .map_err(|e| RoundtripError::Restore {
                file_id: file_id.clone(),
                version_seq: entry.version_seq,
                message: e.to_string(),
            })?;
        if outcome != RestoreOutcome::Restored {
            return Err(RoundtripError::Restore {
                file_id: file_id.clone(),
                version_seq: entry.version_seq,
                message: format!(
                    "restore into an empty scratch store ended as {outcome:?}, not Restored"
                ),
            });
        }
        let restored = store
            .inserted
            .iter()
            .find(|v| v.file_id == file_id && v.version_seq == entry.version_seq)
            .ok_or_else(|| RoundtripError::Restore {
                file_id: file_id.clone(),
                version_seq: entry.version_seq,
                message: "restore reported Restored but the scratch store holds no record"
                    .to_string(),
            })?;

        // §7 bytes: byte-identical, per span by content hash and
        // in aggregate by content_hash.
        if restored.bytes != hot_version.bytes {
            let (span_index, expected_sha256, actual_sha256) =
                first_divergent_span(&hot_version.span_bytes, &restored.bytes).unwrap_or((
                    hot_version.span_bytes.len(),
                    sha256_hex(&[]),
                    sha256_hex(&[]),
                ));
            let span_ref = if span_index < entry.occurrences.len() {
                let mut occurrences: Vec<&(String, usize, usize)> =
                    entry.occurrences.iter().collect();
                occurrences.sort_by_key(|occ| occ.1);
                occurrences[span_index].0.clone()
            } else {
                "<trailing bytes>".to_string()
            };
            return Err(RoundtripError::DivergentSpan {
                file_id: file_id.clone(),
                version_seq: entry.version_seq,
                span_index,
                span_ref,
                expected_sha256,
                actual_sha256,
            });
        }
        if restored.content_hash != entry.content_hash {
            return Err(field(
                &subject,
                "content_hash",
                &entry.content_hash,
                &restored.content_hash,
            ));
        }

        // §7 identity: restored under the original identity.
        if restored.path_at_version != entry.path_at_version {
            return Err(field(
                &subject,
                "path_at_version",
                &entry.path_at_version,
                &restored.path_at_version,
            ));
        }

        // §7 lineage summary survives (the writer's flat spelling
        // normalises to the importer's shape; an all-empty summary
        // is no lineage).
        let expected_lineage = match (
            entry.lineage.predecessor_file_id,
            entry.lineage.predecessor_version_seq,
            entry.lineage.edge_kind.as_deref(),
        ) {
            (None, None, None) => None,
            (pred_file, pred_seq, edge) => Some((
                pred_file.map(|f| f.to_string()),
                pred_seq,
                edge.map(str::to_string),
            )),
        };
        let actual_lineage = restored.lineage.as_ref().map(|lineage| {
            (
                lineage.predecessor.as_ref().map(|p| p.file_id.clone()),
                lineage.predecessor.as_ref().map(|p| p.version_seq),
                lineage.edge.clone(),
            )
        });
        if actual_lineage != expected_lineage {
            return Err(field(
                &subject,
                "lineage",
                format!("{expected_lineage:?}"),
                format!("{actual_lineage:?}"),
            ));
        }

        // §7 vectors: bit-identical f32, one per distinct
        // occurrence span that carries one; absence preserved.
        if restored.vectors.len() != hot_version.vectors.len() {
            return Err(field(
                &subject,
                "vector count",
                hot_version.vectors.len(),
                restored.vectors.len(),
            ));
        }
        for (span_ref, expected_vector) in &hot_version.vectors {
            let restored_vector = restored
                .vectors
                .iter()
                .find(|rv| &rv.span_ref == span_ref)
                .ok_or_else(|| RoundtripError::DivergentVector {
                    file_id: file_id.clone(),
                    version_seq: entry.version_seq,
                    span_ref: span_ref.clone(),
                })?;
            let expected_bits: Vec<u32> =
                expected_vector.iter().map(|v| v.to_bits()).collect();
            let actual_bits: Vec<u32> =
                restored_vector.vector.iter().map(|v| v.to_bits()).collect();
            if actual_bits != expected_bits {
                return Err(RoundtripError::DivergentVector {
                    file_id: file_id.clone(),
                    version_seq: entry.version_seq,
                    span_ref: span_ref.clone(),
                });
            }
        }

        // §6 provenance additions are the only new facts on the
        // restored record, and they name this restore.
        if restored.provenance.source_shard_id != manifest.shard_id {
            return Err(field(
                &subject,
                "provenance.source_shard_id",
                &manifest.shard_id,
                &restored.provenance.source_shard_id,
            ));
        }
        if restored.provenance.export_run_id != req.provenance_export_run_id {
            return Err(field(
                &subject,
                "provenance.export_run_id",
                &req.provenance_export_run_id,
                &restored.provenance.export_run_id,
            ));
        }
        if restored.provenance.restore_run_id != run.restore_run_id {
            return Err(field(
                &subject,
                "provenance.restore_run_id",
                &run.restore_run_id,
                &restored.provenance.restore_run_id,
            ));
        }
        if restored.provenance.restored_at != run.restored_at {
            return Err(field(
                &subject,
                "provenance.restored_at",
                &run.restored_at,
                &restored.provenance.restored_at,
            ));
        }

        // §6 step 6 flag: reported, not fatal.
        let expected_mismatch = req.vector_model != run.current_vector_model;
        if restored.vector_model_mismatch != expected_mismatch {
            return Err(field(
                &subject,
                "vector_model_mismatch",
                expected_mismatch,
                restored.vector_model_mismatch,
            ));
        }

        // §6 step 7: marked hot after the insert.
        if !store
            .marked_hot
            .contains(&(file_id.clone(), entry.version_seq))
        {
            return Err(field(
                &subject,
                "marked hot",
                "marked",
                "not marked",
            ));
        }

        verified.push(VerifiedVersion {
            file_id,
            version_seq: entry.version_seq,
            content_hash: entry.content_hash.clone(),
            spans_checked: hot_version.span_bytes.len(),
            vectors_checked: hot_version.vectors.len(),
            vector_model_mismatch: restored.vector_model_mismatch,
        });
    }

    Ok(RoundtripReport {
        shard_id: manifest.shard_id.clone(),
        versions: verified,
    })
}

// ---------------------------------------------------------------------------
// Sample corpus (the standalone tool's self-check fixture)
// ---------------------------------------------------------------------------

/// A deterministic hot corpus exercising the round trip's moving
/// parts: two versions of one file sharing a span (lineage with an
/// `edit` edge), a second file, a version with no spans at all, a
/// span with no vector (absence is data), and vectors on the rest.
/// The `atlas-cold-roundtrip-verify` binary verifies this corpus;
/// the writer and importer gate tests verify it too, so the tool
/// and the suites run the same corpus through the same check.
pub fn sample_pack_request(span_codec: &str) -> PackRequest {
    let span_a = b"hello ".to_vec();
    let span_b = b"world".to_vec();
    let span_c = b"!".to_vec();
    let span_d = b"cold tier, warm heart".to_vec();
    let ref_a = sha256_hex(&span_a);
    let ref_b = sha256_hex(&span_b);
    let ref_c = sha256_hex(&span_c);
    let ref_d = sha256_hex(&span_d);
    let v1_bytes = [span_a.clone(), span_b.clone()].concat();
    let v2_bytes = [span_a.clone(), span_c.clone()].concat();
    PackRequest {
        corpus: "code".to_string(),
        corpus_class: "code".to_string(),
        created_at: "2026-11-27T12:20:00Z".to_string(),
        created_by: "atlas-cold-roundtrip-verify".to_string(),
        shard_id: Some("shard-roundtrip-verify".to_string()),
        source_marks: vec![SourceMark {
            source_id: "git".to_string(),
            coords: json!({"repo": "developing-today/code"}),
        }],
        versions: vec![
            VersionEntry {
                file_id: 7,
                version_seq: 1,
                path_at_version: "a.txt".to_string(),
                content_hash: sha256_hex(&v1_bytes),
                ingested_at: "2026-11-01T00:00:00Z".to_string(),
                source_id: Some("git".to_string()),
                source_native_id: Some("aaa".to_string()),
                lineage: crate::cold_shard::LineageSummary::default(),
                occurrences: vec![(ref_a.clone(), 0, span_a.len()), (ref_b.clone(), 6, span_b.len())],
            },
            VersionEntry {
                file_id: 7,
                version_seq: 2,
                path_at_version: "a.txt".to_string(),
                content_hash: sha256_hex(&v2_bytes),
                ingested_at: "2026-11-02T00:00:00Z".to_string(),
                source_id: Some("git".to_string()),
                source_native_id: Some("bbb".to_string()),
                lineage: crate::cold_shard::LineageSummary {
                    predecessor_file_id: Some(7),
                    predecessor_version_seq: Some(1),
                    edge_kind: Some("edit".to_string()),
                },
                occurrences: vec![(ref_a.clone(), 0, span_a.len()), (ref_c.clone(), 6, span_c.len())],
            },
            VersionEntry {
                file_id: 9,
                version_seq: 1,
                path_at_version: "d.txt".to_string(),
                content_hash: sha256_hex(&span_d),
                ingested_at: "2026-11-03T00:00:00Z".to_string(),
                source_id: Some("git".to_string()),
                source_native_id: Some("ddd".to_string()),
                lineage: crate::cold_shard::LineageSummary::default(),
                occurrences: vec![(ref_d.clone(), 0, span_d.len())],
            },
            VersionEntry {
                file_id: 11,
                version_seq: 1,
                path_at_version: "empty.txt".to_string(),
                content_hash: sha256_hex(&[]),
                ingested_at: "2026-11-04T00:00:00Z".to_string(),
                source_id: None,
                source_native_id: None,
                lineage: crate::cold_shard::LineageSummary::default(),
                occurrences: vec![],
            },
        ],
        spans: vec![
            SpanInput {
                span_ref: ref_a.clone(),
                bytes: span_a,
            },
            SpanInput {
                span_ref: ref_b.clone(),
                bytes: span_b,
            },
            SpanInput {
                span_ref: ref_c.clone(),
                bytes: span_c,
            },
            SpanInput {
                span_ref: ref_d.clone(),
                bytes: span_d,
            },
        ],
        // span_c deliberately carries no vector.
        vectors: vec![
            (ref_a, vec![1.0, -2.5]),
            (ref_b, vec![0.5, 3.25]),
            (ref_d, vec![4.0, 0.0]),
        ],
        span_codec: span_codec.to_string(),
        vector_model: "embed-v1".to_string(),
        vector_dimensions: 2,
        retention_cold_since: "2026-11-20T00:00:00Z".to_string(),
        retention_retire_not_before: "2027-02-20T00:00:00Z".to_string(),
        retention_trigger: json!({"by_age_days": 90}),
        provenance_hot_shard_id: "hot-1".to_string(),
        provenance_export_run_id: "run-7".to_string(),
    }
}

fn sample_run(current_vector_model: &str) -> RoundtripRun {
    RoundtripRun {
        restore_run_id: "restore-roundtrip-verify".to_string(),
        restored_at: "2026-11-27T00:00:00Z".to_string(),
        current_vector_model: current_vector_model.to_string(),
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    // Oracle: design §7 — for the sample corpus, the packed shard
    // restores byte-identically (per span and in aggregate),
    // vectors bit-identically, manifest fields intact, under both
    // span codecs the format spells.
    #[test]
    fn cold_roundtrip_verify_accepts_the_sample_corpus() {
        for codec in ["none", "zstd"] {
            let req = sample_pack_request(codec);
            let report = cold_roundtrip_verify(&req, &sample_run("embed-v1"))
                .unwrap_or_else(|e| panic!("sample corpus ({codec}) must verify: {e}"));
            assert_eq!(report.shard_id, "shard-roundtrip-verify");
            assert_eq!(report.versions.len(), 4);
            // Occurrences: 2 + 2 + 1 + 0.
            assert_eq!(report.spans_checked(), 5);
            // Distinct vectored spans per version: 2 + 1 + 1 + 0
            // (span_c carries no vector; absence is preserved).
            assert_eq!(report.vectors_checked(), 4);
            assert!(
                report.versions.iter().all(|v| !v.vector_model_mismatch),
                "same model both sides: no mismatch flag"
            );
        }
    }

    // Oracle: §6 step 6 — a model difference is flagged on the
    // restored versions, never a verification failure and never
    // silently mixed.
    #[test]
    fn cold_roundtrip_verify_flags_vector_model_mismatch_without_failing() {
        let req = sample_pack_request("none");
        let report = cold_roundtrip_verify(&req, &sample_run("embed-v2"))
            .expect("a model difference flags, it does not fail the round trip");
        assert!(
            report.versions.iter().all(|v| v.vector_model_mismatch),
            "every restored version carries the mismatch flag"
        );
    }

    // Oracle: §6 step 4 — a version whose carried content_hash
    // disagrees with its spans aborts its restore before any hot
    // write; the check surfaces that abort naming the version.
    #[test]
    fn cold_roundtrip_verify_rejects_a_version_whose_content_hash_disagrees() {
        let mut req = sample_pack_request("none");
        req.versions[0].content_hash = sha256_hex(b"not the version's bytes");
        let err = cold_roundtrip_verify(&req, &sample_run("embed-v1"))
            .expect_err("a disagreeing content_hash must fail the check");
        let message = err.to_string();
        assert!(
            message.contains("(7, 1)"),
            "failure names the version: {message}"
        );
    }

    // Oracle: §6 step 3 — occurrences tile the version with full
    // spans; a partial-span occurrence is a defect the restore
    // refuses, and the check names the version rather than
    // papering over it.
    #[test]
    fn cold_roundtrip_verify_rejects_a_partial_span_occurrence() {
        let mut req = sample_pack_request("none");
        // Span A is 6 bytes; claim it contributes only 3.
        req.versions[0].occurrences[0].2 = 3;
        let err = cold_roundtrip_verify(&req, &sample_run("embed-v1"))
            .expect_err("a partial-span occurrence must fail the check");
        assert!(
            err.to_string().contains("(7, 1)"),
            "failure names the version: {err}"
        );
    }

    // Oracle: §7's failure shape — the comparison names the FIRST
    // divergent span, by position.
    #[test]
    fn first_divergent_span_names_the_span_that_differs() {
        let expected = vec![b"aa".to_vec(), b"bb".to_vec(), b"cc".to_vec()];
        assert!(first_divergent_span(&expected, b"aabbcc").is_none());
        let (index, _, _) = first_divergent_span(&expected, b"aaXXcc").expect("span 1 differs");
        assert_eq!(index, 1);
        let (index, _, _) = first_divergent_span(&expected, b"aabb").expect("span 2 truncated");
        assert_eq!(index, 2);
        let (index, _, _) =
            first_divergent_span(&expected, b"aabbccdd").expect("trailing bytes");
        assert_eq!(index, 3);
    }

    proptest! {
        // Oracle: design §7 as an invariant — for any well-formed
        // hot corpus (versions tiling full spans, content hashes
        // carried verbatim), pack → restore reproduces it exactly:
        // byte-identical spans, bit-identical vectors, manifest
        // fields intact. The generator builds corpora the way the
        // hot tier would hand them to the mover.
        #[test]
        fn cold_roundtrip_verify_roundtrips_generated_corpora(
            span_sets in prop::collection::vec(
                prop::collection::vec(any::<u8>(), 1..40),
                1..6,
            ),
            version_shapes in prop::collection::vec(
                prop::collection::vec(0..6usize, 1..5),
                1..4,
            ),
            vector_bits in prop::collection::vec(any::<u32>(), 0..12),
            zstd in any::<bool>(),
        ) {
            let spans: Vec<SpanInput> = span_sets
                .iter()
                .map(|bytes| SpanInput {
                    span_ref: sha256_hex(bytes),
                    bytes: bytes.clone(),
                })
                .collect();
            // Distinct span_refs only (the hot tier keys spans by
            // their content hash; identical bytes are one span).
            let mut distinct: Vec<SpanInput> = Vec::new();
            for span in spans {
                if !distinct.iter().any(|s| s.span_ref == span.span_ref) {
                    distinct.push(span);
                }
            }
            let span_bytes: BTreeMap<String, Vec<u8>> = distinct
                .iter()
                .map(|s| (s.span_ref.clone(), s.bytes.clone()))
                .collect();

            let mut versions = Vec::new();
            for (index, shape) in version_shapes.iter().enumerate() {
                let mut occurrences = Vec::new();
                let mut content = Vec::new();
                let mut start = 0usize;
                for pick in shape {
                    let span = &distinct[pick % distinct.len()];
                    occurrences.push((span.span_ref.clone(), start, span.bytes.len()));
                    content.extend_from_slice(&span.bytes);
                    start += span.bytes.len();
                }
                versions.push(VersionEntry {
                    file_id: (index + 1) as u64,
                    version_seq: 1,
                    path_at_version: format!("file-{index}.txt"),
                    content_hash: sha256_hex(&content),
                    ingested_at: "2026-11-05T00:00:00Z".to_string(),
                    source_id: None,
                    source_native_id: None,
                    lineage: crate::cold_shard::LineageSummary::default(),
                    occurrences,
                });
            }

            // Vectors for a prefix of the distinct spans, two f32
            // lanes each built from raw bits (NaN payloads
            // included: bit-identity is the comparison).
            let mut vectors = Vec::new();
            let mut bit_iter = vector_bits.iter().copied();
            for span in distinct.iter().take(3) {
                let (Some(b0), Some(b1)) = (bit_iter.next(), bit_iter.next()) else {
                    break;
                };
                vectors.push((
                    span.span_ref.clone(),
                    vec![f32::from_bits(b0), f32::from_bits(b1)],
                ));
            }
            let vectored: BTreeMap<String, Vec<f32>> = vectors.iter().cloned().collect();

            let req = PackRequest {
                corpus: "code".to_string(),
                corpus_class: "code".to_string(),
                created_at: "2026-11-27T12:20:00Z".to_string(),
                created_by: "proptest".to_string(),
                shard_id: Some("shard-proptest".to_string()),
                source_marks: vec![],
                versions,
                spans: distinct,
                vectors,
                span_codec: if zstd { "zstd" } else { "none" }.to_string(),
                vector_model: "embed-v1".to_string(),
                vector_dimensions: 2,
                retention_cold_since: "2026-11-20T00:00:00Z".to_string(),
                retention_retire_not_before: "2027-02-20T00:00:00Z".to_string(),
                retention_trigger: json!({}),
                provenance_hot_shard_id: "hot-1".to_string(),
                provenance_export_run_id: "run-proptest".to_string(),
            };

            let report = cold_roundtrip_verify(&req, &sample_run("embed-v1"))
                .expect("a well-formed corpus round-trips");
            prop_assert_eq!(report.versions.len(), req.versions.len());
            let expected_spans: usize = req.versions.iter().map(|v| v.occurrences.len()).sum();
            prop_assert_eq!(report.spans_checked(), expected_spans);
            let expected_vectors: usize = req
                .versions
                .iter()
                .map(|v| {
                    let mut seen: Vec<&str> = Vec::new();
                    for (span_ref, _, _) in &v.occurrences {
                        if !seen.contains(&span_ref.as_str())
                            && vectored.contains_key(span_ref)
                        {
                            seen.push(span_ref.as_str());
                        }
                    }
                    seen.len()
                })
                .sum();
            prop_assert_eq!(report.vectors_checked(), expected_vectors);
            let _ = span_bytes;
        }
    }
}
