//! Closed canonical CBOR persistence codecs and key-matches-body tamper checks
//! for all 6 `redb` maintenance tables in [`super`].

use std::collections::BTreeMap;
use std::ops::Bound;

use id_core::canonical_cbor::{Value, decode_canonical, encode_canonical};
use id_core::graph::journal::JournalId;
use id_core::graph::journal_reconcile::{
    ForkBranchSelector, ForkResolutionId, JournalForkResolution, WriterKeyFence,
};
use id_core::id_shape::{ContentId, DIGEST_BYTES, HashProfile};
use id_core::signed_envelope::EnvelopeId;
use id_core::tuple::{TupleEncoder, TupleValue, decode as decode_tuple};
use redb::ReadableTable;

use crate::graph_journal_store::storage_err;

use super::types::{
    ArchivedForkEntry, JournalMaintenanceError, JournalPinReason, JournalRetentionPin,
};

pub(crate) const SCHEMA_HANDOVER_RECORD: &str = "id.gj-handover-record/v1";
pub(crate) const SCHEMA_PRUNE_TOMBSTONE: &str = "id.gj-prune-tombstone/v1";
pub(crate) const SCHEMA_RETENTION_PIN: &str = "id.gj-retention-pin/v1";
pub(crate) const SCHEMA_WRITER_FENCE: &str = "id.gj-writer-fence/v1";
pub(crate) const SCHEMA_FORK_RESOLUTION: &str = "id.gj-fork-resolution/v1";
pub(crate) const SCHEMA_FORK_ARCHIVE: &str = "id.gj-fork-archive/v1";

/// Persisted row in `gj_handovers_v1`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct PersistedHandoverRecord {
    pub(crate) journal_id: JournalId,
    pub(crate) from_epoch: u64,
    pub(crate) to_epoch: u64,
    pub(crate) anchor_seq: u64,
    pub(crate) anchor_entry_id: EnvelopeId,
    pub(crate) anchor_chain_acc_hash: [u8; DIGEST_BYTES],
    pub(crate) handover_cbor: Vec<u8>,
}

/// Persisted row in `gj_prune_tombstones_v1`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct PersistedPruneTombstone {
    pub(crate) journal_id: JournalId,
    pub(crate) pruned_through_seq: u64,
    pub(crate) anchor_checkpoint_id: Option<EnvelopeId>,
    pub(crate) anchor_entry_id: EnvelopeId,
    pub(crate) anchor_chain_acc_hash: [u8; DIGEST_BYTES],
    pub(crate) witness_epoch: u64,
    pub(crate) tombstone_cbor: Vec<u8>,
    pub(crate) entries_deleted: u64,
    pub(crate) index_rows_deleted: u64,
    pub(crate) pruned_blob_refs: Vec<EnvelopeId>,
}

/// Persisted row in `gj_writer_fences_v1`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct PersistedWriterKeyFence {
    pub(crate) journal_id: JournalId,
    pub(crate) fenced_signer: [u8; 32],
    pub(crate) resolution_id: ForkResolutionId,
    pub(crate) common_ancestor_seq: u64,
    pub(crate) fenced_after_seq: u64,
    pub(crate) fork_proof_digest: [u8; DIGEST_BYTES],
    pub(crate) committed_surviving_ids: Vec<EnvelopeId>,
    pub(crate) fence_cbor: Vec<u8>,
}

/// Persisted row in `gj_fork_resolutions_v1`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct PersistedForkResolution {
    pub(crate) journal_id: JournalId,
    pub(crate) resolution_seq: u64,
    pub(crate) resolution_id: ForkResolutionId,
    pub(crate) fork_proof_digest: [u8; DIGEST_BYTES],
    pub(crate) fork_seq: u64,
    pub(crate) surviving_branch: ForkBranchSelector,
    pub(crate) winning_entry_id: EnvelopeId,
    pub(crate) winning_head_id: EnvelopeId,
    pub(crate) winning_head_seq: u64,
    pub(crate) winning_chain_acc_hash: [u8; DIGEST_BYTES],
    pub(crate) losing_entry_id: EnvelopeId,
    pub(crate) fenced_signer: [u8; 32],
    pub(crate) successor_epoch: u64,
    pub(crate) resolution_cbor: Vec<u8>,
    pub(crate) archived_entry_ids: Vec<EnvelopeId>,
    pub(crate) reintegration_entry_ids: Vec<EnvelopeId>,
}

struct StoreCborMap {
    entries: BTreeMap<String, Value>,
}

impl StoreCborMap {
    fn decode_closed(bytes: &[u8], allowed: &[&str]) -> Result<Self, JournalMaintenanceError> {
        let value = decode_canonical(bytes)?;
        let Value::Map(pairs) = value else {
            return Err(JournalMaintenanceError::CorruptRecord(
                "expected canonical CBOR map".to_owned(),
            ));
        };
        let mut entries = BTreeMap::new();
        for (k, v) in pairs {
            let Value::Text(name) = k else {
                return Err(JournalMaintenanceError::CorruptRecord(
                    "map keys must be UTF-8 text".to_owned(),
                ));
            };
            if !allowed.contains(&name.as_str()) {
                return Err(JournalMaintenanceError::CorruptRecord(format!(
                    "unknown field `{name}`"
                )));
            }
            if entries.insert(name, v).is_some() {
                return Err(JournalMaintenanceError::CorruptRecord(
                    "duplicate map key".to_owned(),
                ));
            }
        }
        Ok(Self { entries })
    }

    fn req_text(&mut self, field: &str) -> Result<String, JournalMaintenanceError> {
        match self.entries.remove(field) {
            Some(Value::Text(s)) => Ok(s),
            _ => Err(JournalMaintenanceError::CorruptRecord(format!(
                "missing or invalid text field `{field}`"
            ))),
        }
    }

    fn req_u64(&mut self, field: &str) -> Result<u64, JournalMaintenanceError> {
        match self.entries.remove(field) {
            Some(Value::UInt(v)) => Ok(v),
            _ => Err(JournalMaintenanceError::CorruptRecord(format!(
                "missing or invalid u64 field `{field}`"
            ))),
        }
    }

    fn opt_u64(&mut self, field: &str) -> Result<Option<u64>, JournalMaintenanceError> {
        match self.entries.remove(field) {
            None => Ok(None),
            Some(Value::UInt(v)) => Ok(Some(v)),
            Some(_) => Err(JournalMaintenanceError::CorruptRecord(format!(
                "invalid optional u64 field `{field}`"
            ))),
        }
    }

    fn req_vec(&mut self, field: &str) -> Result<Vec<u8>, JournalMaintenanceError> {
        match self.entries.remove(field) {
            Some(Value::Bytes(b)) => Ok(b),
            _ => Err(JournalMaintenanceError::CorruptRecord(format!(
                "missing or invalid bytes field `{field}`"
            ))),
        }
    }

    fn opt_bytes32(
        &mut self,
        field: &str,
    ) -> Result<Option<[u8; DIGEST_BYTES]>, JournalMaintenanceError> {
        match self.entries.remove(field) {
            None => Ok(None),
            Some(Value::Bytes(b)) => {
                let arr: [u8; DIGEST_BYTES] = b.try_into().map_err(|_err| {
                    JournalMaintenanceError::CorruptRecord(format!("field `{field}` must be 32B"))
                })?;
                Ok(Some(arr))
            }
            Some(_) => Err(JournalMaintenanceError::CorruptRecord(format!(
                "invalid optional bytes field `{field}`"
            ))),
        }
    }

    fn req_bytes32(&mut self, field: &str) -> Result<[u8; DIGEST_BYTES], JournalMaintenanceError> {
        self.req_vec(field)?.try_into().map_err(|_err| {
            JournalMaintenanceError::CorruptRecord(format!("field `{field}` must be 32 bytes"))
        })
    }

    fn req_envelope_vec(
        &mut self,
        field: &str,
    ) -> Result<Vec<EnvelopeId>, JournalMaintenanceError> {
        let Some(Value::Array(items)) = self.entries.remove(field) else {
            return Err(JournalMaintenanceError::CorruptRecord(format!(
                "missing or invalid envelope array `{field}`"
            )));
        };
        let mut out = Vec::with_capacity(items.len());
        for item in items {
            let Value::Bytes(b) = item else {
                return Err(JournalMaintenanceError::CorruptRecord(format!(
                    "array `{field}` elements must be 32-byte digests"
                )));
            };
            let arr: [u8; DIGEST_BYTES] = b.try_into().map_err(|_err| {
                JournalMaintenanceError::CorruptRecord(format!(
                    "array `{field}` element must be 32 bytes"
                ))
            })?;
            out.push(env_id(arr));
        }
        Ok(out)
    }

    fn finish(self) -> Result<(), JournalMaintenanceError> {
        if let Some((k, _)) = self.entries.into_iter().next() {
            return Err(JournalMaintenanceError::CorruptRecord(format!(
                "unexpected trailing field `{k}`"
            )));
        }
        Ok(())
    }
}

fn env_id(bytes: [u8; DIGEST_BYTES]) -> EnvelopeId {
    EnvelopeId::from_content_id(ContentId::new(HashProfile::RawBlake3_256, bytes))
}

fn cbor_map(entries: Vec<(&str, Value)>) -> Result<Vec<u8>, JournalMaintenanceError> {
    let val = Value::Map(
        entries
            .into_iter()
            .map(|(k, v)| (Value::Text(k.to_owned()), v))
            .collect(),
    );
    Ok(encode_canonical(&val)?)
}

fn encode_env_vec(ids: &[EnvelopeId]) -> Value {
    Value::Array(
        ids.iter()
            .map(|id| Value::Bytes(id.content_id().digest().to_vec()))
            .collect(),
    )
}

fn check_schema(found: &str, expected: &str) -> Result<(), JournalMaintenanceError> {
    if found != expected {
        return Err(JournalMaintenanceError::CorruptRecord(format!(
            "unexpected schema `{found}` (expected `{expected}`)"
        )));
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// 1. PersistedHandoverRecord
// ---------------------------------------------------------------------------

pub(crate) fn encode_handover_record(
    rec: &PersistedHandoverRecord,
) -> Result<Vec<u8>, JournalMaintenanceError> {
    cbor_map(vec![
        ("schema", Value::Text(SCHEMA_HANDOVER_RECORD.to_owned())),
        (
            "journal_id",
            Value::Bytes(rec.journal_id.content_id().digest().to_vec()),
        ),
        ("from_epoch", Value::UInt(rec.from_epoch)),
        ("to_epoch", Value::UInt(rec.to_epoch)),
        ("anchor_seq", Value::UInt(rec.anchor_seq)),
        (
            "anchor_entry_id",
            Value::Bytes(rec.anchor_entry_id.content_id().digest().to_vec()),
        ),
        (
            "anchor_chain_acc_hash",
            Value::Bytes(rec.anchor_chain_acc_hash.to_vec()),
        ),
        ("handover_cbor", Value::Bytes(rec.handover_cbor.clone())),
    ])
}

pub(crate) fn decode_handover_record(
    bytes: &[u8],
    expected_journal: &JournalId,
    expected_to_epoch: u64,
) -> Result<PersistedHandoverRecord, JournalMaintenanceError> {
    let mut m = StoreCborMap::decode_closed(
        bytes,
        &[
            "schema",
            "journal_id",
            "from_epoch",
            "to_epoch",
            "anchor_seq",
            "anchor_entry_id",
            "anchor_chain_acc_hash",
            "handover_cbor",
        ],
    )?;
    check_schema(&m.req_text("schema")?, SCHEMA_HANDOVER_RECORD)?;
    let rec = PersistedHandoverRecord {
        journal_id: env_id(m.req_bytes32("journal_id")?),
        from_epoch: m.req_u64("from_epoch")?,
        to_epoch: m.req_u64("to_epoch")?,
        anchor_seq: m.req_u64("anchor_seq")?,
        anchor_entry_id: env_id(m.req_bytes32("anchor_entry_id")?),
        anchor_chain_acc_hash: m.req_bytes32("anchor_chain_acc_hash")?,
        handover_cbor: m.req_vec("handover_cbor")?,
    };
    m.finish()?;
    if rec.journal_id != *expected_journal || rec.to_epoch != expected_to_epoch {
        return Err(JournalMaintenanceError::CorruptRecord(
            "handover record key does not match decoded body".to_owned(),
        ));
    }
    Ok(rec)
}

// ---------------------------------------------------------------------------
// 2. PersistedPruneTombstone
// ---------------------------------------------------------------------------

pub(crate) fn encode_prune_tombstone(
    rec: &PersistedPruneTombstone,
) -> Result<Vec<u8>, JournalMaintenanceError> {
    let mut fields = vec![
        ("schema", Value::Text(SCHEMA_PRUNE_TOMBSTONE.to_owned())),
        (
            "journal_id",
            Value::Bytes(rec.journal_id.content_id().digest().to_vec()),
        ),
        ("pruned_through_seq", Value::UInt(rec.pruned_through_seq)),
        (
            "anchor_entry_id",
            Value::Bytes(rec.anchor_entry_id.content_id().digest().to_vec()),
        ),
        (
            "anchor_chain_acc_hash",
            Value::Bytes(rec.anchor_chain_acc_hash.to_vec()),
        ),
        ("witness_epoch", Value::UInt(rec.witness_epoch)),
        ("tombstone_cbor", Value::Bytes(rec.tombstone_cbor.clone())),
        ("entries_deleted", Value::UInt(rec.entries_deleted)),
        ("index_rows_deleted", Value::UInt(rec.index_rows_deleted)),
        ("pruned_blob_refs", encode_env_vec(&rec.pruned_blob_refs)),
    ];
    if let Some(cp_id) = rec.anchor_checkpoint_id {
        fields.push((
            "anchor_checkpoint_id",
            Value::Bytes(cp_id.content_id().digest().to_vec()),
        ));
    }
    cbor_map(fields)
}

pub(crate) fn decode_prune_tombstone(
    bytes: &[u8],
    expected_journal: &JournalId,
) -> Result<PersistedPruneTombstone, JournalMaintenanceError> {
    let mut m = StoreCborMap::decode_closed(
        bytes,
        &[
            "schema",
            "journal_id",
            "pruned_through_seq",
            "anchor_checkpoint_id",
            "anchor_entry_id",
            "anchor_chain_acc_hash",
            "witness_epoch",
            "tombstone_cbor",
            "entries_deleted",
            "index_rows_deleted",
            "pruned_blob_refs",
        ],
    )?;
    check_schema(&m.req_text("schema")?, SCHEMA_PRUNE_TOMBSTONE)?;
    let rec = PersistedPruneTombstone {
        journal_id: env_id(m.req_bytes32("journal_id")?),
        pruned_through_seq: m.req_u64("pruned_through_seq")?,
        anchor_checkpoint_id: m.opt_bytes32("anchor_checkpoint_id")?.map(env_id),
        anchor_entry_id: env_id(m.req_bytes32("anchor_entry_id")?),
        anchor_chain_acc_hash: m.req_bytes32("anchor_chain_acc_hash")?,
        witness_epoch: m.req_u64("witness_epoch")?,
        tombstone_cbor: m.req_vec("tombstone_cbor")?,
        entries_deleted: m.req_u64("entries_deleted")?,
        index_rows_deleted: m.req_u64("index_rows_deleted")?,
        pruned_blob_refs: m.req_envelope_vec("pruned_blob_refs")?,
    };
    m.finish()?;
    if rec.journal_id != *expected_journal {
        return Err(JournalMaintenanceError::CorruptRecord(
            "prune tombstone key does not match decoded journal_id".to_owned(),
        ));
    }
    Ok(rec)
}

// ---------------------------------------------------------------------------
// 3. JournalRetentionPin
// ---------------------------------------------------------------------------

pub(crate) fn encode_retention_pin(
    pin: &JournalRetentionPin,
) -> Result<Vec<u8>, JournalMaintenanceError> {
    pin.validate()?;
    let mut fields = vec![
        ("schema", Value::Text(SCHEMA_RETENTION_PIN.to_owned())),
        (
            "journal_id",
            Value::Bytes(pin.journal_id.content_id().digest().to_vec()),
        ),
        ("pin_id", Value::Text(pin.pin_id.clone())),
        ("retain_from_seq", Value::UInt(pin.retain_from_seq)),
        ("reason", Value::Text(pin.reason.as_str().to_owned())),
        ("created_mono_ms", Value::UInt(pin.created_mono_ms)),
    ];
    if let Some(exp) = pin.expires_at_mono_ms {
        fields.push(("expires_at_mono_ms", Value::UInt(exp)));
    }
    cbor_map(fields)
}

pub(crate) fn decode_retention_pin(
    bytes: &[u8],
    expected_journal: &JournalId,
    expected_pin_id: &str,
) -> Result<JournalRetentionPin, JournalMaintenanceError> {
    let mut m = StoreCborMap::decode_closed(
        bytes,
        &[
            "schema",
            "journal_id",
            "pin_id",
            "retain_from_seq",
            "reason",
            "created_mono_ms",
            "expires_at_mono_ms",
        ],
    )?;
    check_schema(&m.req_text("schema")?, SCHEMA_RETENTION_PIN)?;
    let pin = JournalRetentionPin {
        journal_id: env_id(m.req_bytes32("journal_id")?),
        pin_id: m.req_text("pin_id")?,
        retain_from_seq: m.req_u64("retain_from_seq")?,
        reason: JournalPinReason::parse(&m.req_text("reason")?)?,
        created_mono_ms: m.req_u64("created_mono_ms")?,
        expires_at_mono_ms: m.opt_u64("expires_at_mono_ms")?,
    };
    m.finish()?;
    pin.validate()?;
    if pin.journal_id != *expected_journal || pin.pin_id != expected_pin_id {
        return Err(JournalMaintenanceError::CorruptRecord(
            "retention pin key does not match decoded body".to_owned(),
        ));
    }
    Ok(pin)
}

// ---------------------------------------------------------------------------
// 4. PersistedWriterKeyFence
// ---------------------------------------------------------------------------

pub(crate) fn encode_writer_fence(
    rec: &PersistedWriterKeyFence,
) -> Result<Vec<u8>, JournalMaintenanceError> {
    cbor_map(vec![
        ("schema", Value::Text(SCHEMA_WRITER_FENCE.to_owned())),
        (
            "journal_id",
            Value::Bytes(rec.journal_id.content_id().digest().to_vec()),
        ),
        ("fenced_signer", Value::Bytes(rec.fenced_signer.to_vec())),
        (
            "resolution_id",
            Value::Bytes(rec.resolution_id.as_bytes().to_vec()),
        ),
        ("common_ancestor_seq", Value::UInt(rec.common_ancestor_seq)),
        ("fenced_after_seq", Value::UInt(rec.fenced_after_seq)),
        (
            "fork_proof_digest",
            Value::Bytes(rec.fork_proof_digest.to_vec()),
        ),
        (
            "committed_surviving_ids",
            encode_env_vec(&rec.committed_surviving_ids),
        ),
        ("fence_cbor", Value::Bytes(rec.fence_cbor.clone())),
    ])
}

pub(crate) fn decode_writer_fence(
    bytes: &[u8],
    expected_journal: &JournalId,
    expected_signer: &[u8; 32],
) -> Result<PersistedWriterKeyFence, JournalMaintenanceError> {
    let mut m = StoreCborMap::decode_closed(
        bytes,
        &[
            "schema",
            "journal_id",
            "fenced_signer",
            "resolution_id",
            "common_ancestor_seq",
            "fenced_after_seq",
            "fork_proof_digest",
            "committed_surviving_ids",
            "fence_cbor",
        ],
    )?;
    check_schema(&m.req_text("schema")?, SCHEMA_WRITER_FENCE)?;
    let rec = PersistedWriterKeyFence {
        journal_id: env_id(m.req_bytes32("journal_id")?),
        fenced_signer: m.req_bytes32("fenced_signer")?,
        resolution_id: ForkResolutionId::new(m.req_bytes32("resolution_id")?),
        common_ancestor_seq: m.req_u64("common_ancestor_seq")?,
        fenced_after_seq: m.req_u64("fenced_after_seq")?,
        fork_proof_digest: m.req_bytes32("fork_proof_digest")?,
        committed_surviving_ids: m.req_envelope_vec("committed_surviving_ids")?,
        fence_cbor: m.req_vec("fence_cbor")?,
    };
    m.finish()?;
    if rec.journal_id != *expected_journal || rec.fenced_signer != *expected_signer {
        return Err(JournalMaintenanceError::CorruptRecord(
            "writer fence key does not match decoded body".to_owned(),
        ));
    }
    Ok(rec)
}

// ---------------------------------------------------------------------------
// 5. PersistedForkResolution
// ---------------------------------------------------------------------------

pub(crate) fn encode_fork_resolution(
    rec: &PersistedForkResolution,
) -> Result<Vec<u8>, JournalMaintenanceError> {
    cbor_map(vec![
        ("schema", Value::Text(SCHEMA_FORK_RESOLUTION.to_owned())),
        (
            "journal_id",
            Value::Bytes(rec.journal_id.content_id().digest().to_vec()),
        ),
        ("resolution_seq", Value::UInt(rec.resolution_seq)),
        (
            "resolution_id",
            Value::Bytes(rec.resolution_id.as_bytes().to_vec()),
        ),
        (
            "fork_proof_digest",
            Value::Bytes(rec.fork_proof_digest.to_vec()),
        ),
        ("fork_seq", Value::UInt(rec.fork_seq)),
        (
            "surviving_branch",
            Value::Text(rec.surviving_branch.as_str().to_owned()),
        ),
        (
            "winning_entry_id",
            Value::Bytes(rec.winning_entry_id.content_id().digest().to_vec()),
        ),
        (
            "winning_head_id",
            Value::Bytes(rec.winning_head_id.content_id().digest().to_vec()),
        ),
        ("winning_head_seq", Value::UInt(rec.winning_head_seq)),
        (
            "winning_chain_acc_hash",
            Value::Bytes(rec.winning_chain_acc_hash.to_vec()),
        ),
        (
            "losing_entry_id",
            Value::Bytes(rec.losing_entry_id.content_id().digest().to_vec()),
        ),
        ("fenced_signer", Value::Bytes(rec.fenced_signer.to_vec())),
        ("successor_epoch", Value::UInt(rec.successor_epoch)),
        ("resolution_cbor", Value::Bytes(rec.resolution_cbor.clone())),
        (
            "archived_entry_ids",
            encode_env_vec(&rec.archived_entry_ids),
        ),
        (
            "reintegration_entry_ids",
            encode_env_vec(&rec.reintegration_entry_ids),
        ),
    ])
}

pub(crate) fn decode_fork_resolution(
    bytes: &[u8],
    expected_journal: &JournalId,
    expected_res_seq: u64,
) -> Result<PersistedForkResolution, JournalMaintenanceError> {
    let mut m = StoreCborMap::decode_closed(
        bytes,
        &[
            "schema",
            "journal_id",
            "resolution_seq",
            "resolution_id",
            "fork_proof_digest",
            "fork_seq",
            "surviving_branch",
            "winning_entry_id",
            "winning_head_id",
            "winning_head_seq",
            "winning_chain_acc_hash",
            "losing_entry_id",
            "fenced_signer",
            "successor_epoch",
            "resolution_cbor",
            "archived_entry_ids",
            "reintegration_entry_ids",
        ],
    )?;
    check_schema(&m.req_text("schema")?, SCHEMA_FORK_RESOLUTION)?;
    let rec = PersistedForkResolution {
        journal_id: env_id(m.req_bytes32("journal_id")?),
        resolution_seq: m.req_u64("resolution_seq")?,
        resolution_id: ForkResolutionId::new(m.req_bytes32("resolution_id")?),
        fork_proof_digest: m.req_bytes32("fork_proof_digest")?,
        fork_seq: m.req_u64("fork_seq")?,
        surviving_branch: ForkBranchSelector::parse(&m.req_text("surviving_branch")?)?,
        winning_entry_id: env_id(m.req_bytes32("winning_entry_id")?),
        winning_head_id: env_id(m.req_bytes32("winning_head_id")?),
        winning_head_seq: m.req_u64("winning_head_seq")?,
        winning_chain_acc_hash: m.req_bytes32("winning_chain_acc_hash")?,
        losing_entry_id: env_id(m.req_bytes32("losing_entry_id")?),
        fenced_signer: m.req_bytes32("fenced_signer")?,
        successor_epoch: m.req_u64("successor_epoch")?,
        resolution_cbor: m.req_vec("resolution_cbor")?,
        archived_entry_ids: m.req_envelope_vec("archived_entry_ids")?,
        reintegration_entry_ids: m.req_envelope_vec("reintegration_entry_ids")?,
    };
    m.finish()?;
    if rec.journal_id != *expected_journal || rec.resolution_seq != expected_res_seq {
        return Err(JournalMaintenanceError::CorruptRecord(
            "fork resolution key does not match decoded body".to_owned(),
        ));
    }
    Ok(rec)
}

// ---------------------------------------------------------------------------
// 6. ArchivedForkEntry
// ---------------------------------------------------------------------------

pub(crate) fn encode_fork_archive_entry(
    entry: &ArchivedForkEntry,
) -> Result<Vec<u8>, JournalMaintenanceError> {
    cbor_map(vec![
        ("schema", Value::Text(SCHEMA_FORK_ARCHIVE.to_owned())),
        (
            "journal_id",
            Value::Bytes(entry.journal_id.content_id().digest().to_vec()),
        ),
        (
            "resolution_id",
            Value::Bytes(entry.resolution_id.as_bytes().to_vec()),
        ),
        (
            "fork_proof_digest",
            Value::Bytes(entry.fork_proof_digest.to_vec()),
        ),
        ("seq", Value::UInt(entry.seq)),
        (
            "entry_id",
            Value::Bytes(entry.entry_id.content_id().digest().to_vec()),
        ),
        ("signer_key", Value::Bytes(entry.signer_key.to_vec())),
        ("envelope_bytes", Value::Bytes(entry.envelope_bytes.clone())),
    ])
}

pub(crate) fn decode_fork_archive_entry(
    bytes: &[u8],
    expected_journal: &JournalId,
    expected_res_id: &ForkResolutionId,
    expected_seq: u64,
    expected_entry_id: &EnvelopeId,
) -> Result<ArchivedForkEntry, JournalMaintenanceError> {
    let mut m = StoreCborMap::decode_closed(
        bytes,
        &[
            "schema",
            "journal_id",
            "resolution_id",
            "fork_proof_digest",
            "seq",
            "entry_id",
            "signer_key",
            "envelope_bytes",
        ],
    )?;
    check_schema(&m.req_text("schema")?, SCHEMA_FORK_ARCHIVE)?;
    let entry = ArchivedForkEntry {
        journal_id: env_id(m.req_bytes32("journal_id")?),
        resolution_id: ForkResolutionId::new(m.req_bytes32("resolution_id")?),
        fork_proof_digest: m.req_bytes32("fork_proof_digest")?,
        seq: m.req_u64("seq")?,
        entry_id: env_id(m.req_bytes32("entry_id")?),
        signer_key: m.req_bytes32("signer_key")?,
        envelope_bytes: m.req_vec("envelope_bytes")?,
    };
    m.finish()?;
    if entry.journal_id != *expected_journal
        || entry.resolution_id != *expected_res_id
        || entry.seq != expected_seq
        || entry.entry_id != *expected_entry_id
    {
        return Err(JournalMaintenanceError::CorruptRecord(
            "fork archive key does not match decoded body".to_owned(),
        ));
    }
    Ok(entry)
}

pub(crate) fn load_fences_from_table(
    table: &impl ReadableTable<&'static [u8], &'static [u8]>,
    journal_id: &JournalId,
) -> Result<Vec<(PersistedWriterKeyFence, WriterKeyFence)>, JournalMaintenanceError> {
    let prefix = TupleEncoder::new()
        .bytes(journal_id.content_id().digest())
        .build();
    let mut out = Vec::new();
    for row in table
        .range((Bound::Included(prefix.as_slice()), Bound::Unbounded))
        .map_err(storage_err)?
    {
        let (k, v) = row.map_err(storage_err)?;
        let key_bytes = k.value();
        if !key_bytes.starts_with(&prefix) {
            break;
        }
        let decoded = decode_tuple(key_bytes)
            .map_err(|err| JournalMaintenanceError::CorruptRecord(err.to_string()))?;
        let Some(TupleValue::Bytes(signer_bytes)) = decoded.get(1) else {
            return Err(JournalMaintenanceError::CorruptRecord(
                "malformed writer fence table key".to_owned(),
            ));
        };
        let signer: [u8; 32] = signer_bytes.as_slice().try_into().map_err(|_err| {
            JournalMaintenanceError::CorruptRecord("writer fence signer key must be 32B".to_owned())
        })?;
        let rec = decode_writer_fence(v.value(), journal_id, &signer)?;
        let fence = WriterKeyFence::decode_canonical(&rec.fence_cbor)?;
        if fence.journal_id != *journal_id
            || fence.fenced_writer_key != rec.fenced_signer
            || fence.fenced_after_seq != rec.fenced_after_seq
            || rec.common_ancestor_seq > rec.fenced_after_seq
            || rec.committed_surviving_ids.is_empty()
        {
            return Err(JournalMaintenanceError::CorruptRecord(
                "writer fence metadata disagrees with fence_cbor".to_owned(),
            ));
        }
        out.push((rec, fence));
    }
    Ok(out)
}

pub(crate) fn load_resolutions_from_table(
    table: &impl ReadableTable<&'static [u8], &'static [u8]>,
    journal_id: &JournalId,
) -> Result<Vec<(PersistedForkResolution, JournalForkResolution)>, JournalMaintenanceError> {
    let prefix = TupleEncoder::new()
        .bytes(journal_id.content_id().digest())
        .build();
    let mut out = Vec::new();
    for row in table
        .range((Bound::Included(prefix.as_slice()), Bound::Unbounded))
        .map_err(storage_err)?
    {
        let (k, v) = row.map_err(storage_err)?;
        let key_bytes = k.value();
        if !key_bytes.starts_with(&prefix) {
            break;
        }
        let decoded = decode_tuple(key_bytes)
            .map_err(|err| JournalMaintenanceError::CorruptRecord(err.to_string()))?;
        let Some(TupleValue::Int(res_seq_i64)) = decoded.get(1) else {
            return Err(JournalMaintenanceError::CorruptRecord(
                "malformed fork resolution table key".to_owned(),
            ));
        };
        let res_seq = u64::try_from(*res_seq_i64).map_err(|_err| {
            JournalMaintenanceError::CorruptRecord("negative resolution seq key".to_owned())
        })?;
        let rec = decode_fork_resolution(v.value(), journal_id, res_seq)?;
        let resolution = JournalForkResolution::decode_canonical(&rec.resolution_cbor)?;
        let p = &resolution.payload;
        let epoch_ok = p
            .replacement_writer_set
            .as_ref()
            .is_none_or(|ws| ws.epoch == rec.successor_epoch);
        if p.journal_id != *journal_id
            || resolution.resolution_id()? != rec.resolution_id
            || p.fork_proof_digest != rec.fork_proof_digest
            || p.surviving_branch != rec.surviving_branch
            || p.surviving_head_id != rec.winning_head_id
            || p.surviving_head_seq != rec.winning_head_seq
            || p.surviving_head_chain_acc_hash != rec.winning_chain_acc_hash
            || p.writer_fence.fenced_writer_key != rec.fenced_signer
            || p.archived_branch_receipt.archived_entry_ids != rec.archived_entry_ids
            || rec.archived_entry_ids.first() != Some(&rec.losing_entry_id)
            || !epoch_ok
        {
            return Err(JournalMaintenanceError::CorruptRecord(
                "fork resolution metadata disagrees with resolution_cbor".to_owned(),
            ));
        }
        out.push((rec, resolution));
    }
    Ok(out)
}

pub(crate) fn load_archived_entries_from_table(
    table: &impl ReadableTable<&'static [u8], &'static [u8]>,
    journal_id: &JournalId,
) -> Result<Vec<ArchivedForkEntry>, JournalMaintenanceError> {
    let prefix = TupleEncoder::new()
        .bytes(journal_id.content_id().digest())
        .build();
    let mut out = Vec::new();
    for row in table
        .range((Bound::Included(prefix.as_slice()), Bound::Unbounded))
        .map_err(storage_err)?
    {
        let (k, v) = row.map_err(storage_err)?;
        let key_bytes = k.value();
        if !key_bytes.starts_with(&prefix) {
            break;
        }
        let decoded = decode_tuple(key_bytes)
            .map_err(|err| JournalMaintenanceError::CorruptRecord(err.to_string()))?;
        let (
            Some(TupleValue::Bytes(res_bytes)),
            Some(TupleValue::Int(seq_i64)),
            Some(TupleValue::Bytes(eid_bytes)),
        ) = (decoded.get(1), decoded.get(2), decoded.get(3))
        else {
            return Err(JournalMaintenanceError::CorruptRecord(
                "malformed fork archive table key".to_owned(),
            ));
        };
        let res_arr: [u8; DIGEST_BYTES] = res_bytes.as_slice().try_into().map_err(|_err| {
            JournalMaintenanceError::CorruptRecord("archive resolution_id must be 32B".to_owned())
        })?;
        let eid_arr: [u8; DIGEST_BYTES] = eid_bytes.as_slice().try_into().map_err(|_err| {
            JournalMaintenanceError::CorruptRecord("archive entry_id must be 32B".to_owned())
        })?;
        let seq = u64::try_from(*seq_i64).map_err(|_err| {
            JournalMaintenanceError::CorruptRecord("negative archive seq key".to_owned())
        })?;
        let entry = decode_fork_archive_entry(
            v.value(),
            journal_id,
            &ForkResolutionId::new(res_arr),
            seq,
            &env_id(eid_arr),
        )?;
        out.push(entry);
    }
    Ok(out)
}
