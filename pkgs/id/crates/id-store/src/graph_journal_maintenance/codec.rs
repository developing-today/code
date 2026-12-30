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
#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod proptests {
    use super::*;
    use proptest::prelude::*;

    fn arb_bytes32() -> impl Strategy<Value = [u8; 32]> {
        prop::array::uniform32(any::<u8>())
    }

    fn arb_env_id() -> impl Strategy<Value = EnvelopeId> {
        arb_bytes32().prop_map(env_id)
    }

    fn arb_pin_reason() -> impl Strategy<Value = JournalPinReason> {
        prop_oneof![
            Just(JournalPinReason::ReplicaCursor),
            Just(JournalPinReason::RollbackWindow),
            Just(JournalPinReason::AuditHold),
            Just(JournalPinReason::GcBarrier),
            Just(JournalPinReason::OperatorHold),
        ]
    }

    fn arb_branch_selector() -> impl Strategy<Value = ForkBranchSelector> {
        prop_oneof![
            Just(ForkBranchSelector::BranchA),
            Just(ForkBranchSelector::BranchB),
        ]
    }

    fn arb_valid_pin_id() -> impl Strategy<Value = String> {
        "[A-Za-z0-9._:/-]{1,64}"
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(64))]

        #[test]
        fn handover_record_roundtrip_and_tamper_rejection(
            journal in arb_env_id(),
            other_journal in arb_env_id(),
            from_epoch in any::<u64>(),
            to_epoch in any::<u64>(),
            anchor_seq in any::<u64>(),
            anchor_entry_id in arb_env_id(),
            anchor_chain_acc_hash in arb_bytes32(),
            handover_cbor in prop::collection::vec(any::<u8>(), 0..=128),
        ) {
            let rec = PersistedHandoverRecord {
                journal_id: journal,
                from_epoch,
                to_epoch,
                anchor_seq,
                anchor_entry_id,
                anchor_chain_acc_hash,
                handover_cbor,
            };
            let encoded = encode_handover_record(&rec).unwrap();
            let encoded_again = encode_handover_record(&rec).unwrap();
            prop_assert_eq!(&encoded, &encoded_again);

            let decoded = decode_handover_record(&encoded, &journal, to_epoch).unwrap();
            prop_assert_eq!(decoded, rec);

            if other_journal != journal {
                let err = decode_handover_record(&encoded, &other_journal, to_epoch).unwrap_err();
                prop_assert!(matches!(err, JournalMaintenanceError::CorruptRecord(_)));
            }
            let wrong_epoch = to_epoch.wrapping_add(1);
            let err = decode_handover_record(&encoded, &journal, wrong_epoch).unwrap_err();
            prop_assert!(matches!(err, JournalMaintenanceError::CorruptRecord(_)));
        }

        #[test]
        fn prune_tombstone_roundtrip_and_tamper_rejection(
            journal in arb_env_id(),
            other_journal in arb_env_id(),
            pruned_through_seq in any::<u64>(),
            anchor_checkpoint_id in prop::option::of(arb_env_id()),
            anchor_entry_id in arb_env_id(),
            anchor_chain_acc_hash in arb_bytes32(),
            witness_epoch in any::<u64>(),
            tombstone_cbor in prop::collection::vec(any::<u8>(), 0..=128),
            entries_deleted in any::<u64>(),
            index_rows_deleted in any::<u64>(),
            pruned_blob_refs in prop::collection::vec(arb_env_id(), 0..=8),
        ) {
            let rec = PersistedPruneTombstone {
                journal_id: journal,
                pruned_through_seq,
                anchor_checkpoint_id,
                anchor_entry_id,
                anchor_chain_acc_hash,
                witness_epoch,
                tombstone_cbor,
                entries_deleted,
                index_rows_deleted,
                pruned_blob_refs,
            };
            let encoded = encode_prune_tombstone(&rec).unwrap();
            let decoded = decode_prune_tombstone(&encoded, &journal).unwrap();
            prop_assert_eq!(decoded, rec);

            if other_journal != journal {
                let err = decode_prune_tombstone(&encoded, &other_journal).unwrap_err();
                prop_assert!(matches!(err, JournalMaintenanceError::CorruptRecord(_)));
            }
        }

        #[test]
        fn retention_pin_roundtrip_validation_and_tamper_rejection(
            journal in arb_env_id(),
            other_journal in arb_env_id(),
            pin_id in arb_valid_pin_id(),
            retain_from_seq in 1_u64..=u64::MAX,
            reason in arb_pin_reason(),
            created_mono_ms in any::<u64>(),
            delta in prop::option::of(any::<u64>()),
        ) {
            let expires_at_mono_ms = delta.map(|d| created_mono_ms.saturating_add(d));
            let pin = JournalRetentionPin {
                journal_id: journal,
                pin_id: pin_id.clone(),
                retain_from_seq,
                reason,
                created_mono_ms,
                expires_at_mono_ms,
            };
            let encoded = encode_retention_pin(&pin).unwrap();
            let decoded = decode_retention_pin(&encoded, &journal, &pin_id).unwrap();
            prop_assert_eq!(decoded, pin);

            if other_journal != journal {
                let err = decode_retention_pin(&encoded, &other_journal, &pin_id).unwrap_err();
                prop_assert!(matches!(err, JournalMaintenanceError::CorruptRecord(_)));
            }
            let wrong_pin = format!("{pin_id}-other");
            let err = decode_retention_pin(&encoded, &journal, &wrong_pin).unwrap_err();
            prop_assert!(matches!(err, JournalMaintenanceError::CorruptRecord(_)));

            let mut invalid_seq = JournalRetentionPin {
                journal_id: journal,
                pin_id,
                retain_from_seq: 0,
                reason,
                created_mono_ms,
                expires_at_mono_ms,
            };
            let err = encode_retention_pin(&invalid_seq).unwrap_err();
            prop_assert!(matches!(err, JournalMaintenanceError::InvalidPin(_)));

            invalid_seq.retain_from_seq = 1;
            invalid_seq.pin_id = "   ".to_owned();
            let err = encode_retention_pin(&invalid_seq).unwrap_err();
            prop_assert!(matches!(err, JournalMaintenanceError::InvalidPin(_)));
        }

        #[test]
        fn writer_fence_roundtrip_and_tamper_rejection(
            journal in arb_env_id(),
            other_journal in arb_env_id(),
            fenced_signer in arb_bytes32(),
            res_bytes in arb_bytes32(),
            common_ancestor_seq in any::<u64>(),
            fenced_after_seq in any::<u64>(),
            fork_proof_digest in arb_bytes32(),
            committed_surviving_ids in prop::collection::vec(arb_env_id(), 0..=8),
            fence_cbor in prop::collection::vec(any::<u8>(), 0..=128),
        ) {
            let rec = PersistedWriterKeyFence {
                journal_id: journal,
                fenced_signer,
                resolution_id: ForkResolutionId::new(res_bytes),
                common_ancestor_seq,
                fenced_after_seq,
                fork_proof_digest,
                committed_surviving_ids,
                fence_cbor,
            };
            let encoded = encode_writer_fence(&rec).unwrap();
            let decoded = decode_writer_fence(&encoded, &journal, &fenced_signer).unwrap();
            prop_assert_eq!(decoded, rec);

            if other_journal != journal {
                let err = decode_writer_fence(&encoded, &other_journal, &fenced_signer).unwrap_err();
                prop_assert!(matches!(err, JournalMaintenanceError::CorruptRecord(_)));
            }
            let mut wrong_signer = fenced_signer;
            wrong_signer[0] ^= 0xff;
            let err = decode_writer_fence(&encoded, &journal, &wrong_signer).unwrap_err();
            prop_assert!(matches!(err, JournalMaintenanceError::CorruptRecord(_)));
        }

        #[test]
        fn fork_resolution_roundtrip_and_tamper_rejection(
            journal in arb_env_id(),
            other_journal in arb_env_id(),
            resolution_seq in any::<u64>(),
            res_bytes in arb_bytes32(),
            fork_proof_digest in arb_bytes32(),
            fork_seq in any::<u64>(),
            surviving_branch in arb_branch_selector(),
            winning_entry_id in arb_env_id(),
            winning_head_id in arb_env_id(),
            winning_head_seq in any::<u64>(),
            winning_chain_acc_hash in arb_bytes32(),
            losing_entry_id in arb_env_id(),
            fenced_signer in arb_bytes32(),
            successor_epoch in any::<u64>(),
            resolution_cbor in prop::collection::vec(any::<u8>(), 0..=96),
            archived_entry_ids in prop::collection::vec(arb_env_id(), 0..=4),
            reintegration_entry_ids in prop::collection::vec(arb_env_id(), 0..=4),
        ) {
            let rec = PersistedForkResolution {
                journal_id: journal,
                resolution_seq,
                resolution_id: ForkResolutionId::new(res_bytes),
                fork_proof_digest,
                fork_seq,
                surviving_branch,
                winning_entry_id,
                winning_head_id,
                winning_head_seq,
                winning_chain_acc_hash,
                losing_entry_id,
                fenced_signer,
                successor_epoch,
                resolution_cbor,
                archived_entry_ids,
                reintegration_entry_ids,
            };
            let encoded = encode_fork_resolution(&rec).unwrap();
            let decoded = decode_fork_resolution(&encoded, &journal, resolution_seq).unwrap();
            prop_assert_eq!(decoded, rec);

            if other_journal != journal {
                let err = decode_fork_resolution(&encoded, &other_journal, resolution_seq).unwrap_err();
                prop_assert!(matches!(err, JournalMaintenanceError::CorruptRecord(_)));
            }
            let wrong_seq = resolution_seq.wrapping_add(1);
            let err = decode_fork_resolution(&encoded, &journal, wrong_seq).unwrap_err();
            prop_assert!(matches!(err, JournalMaintenanceError::CorruptRecord(_)));
        }

        #[test]
        fn fork_archive_entry_roundtrip_and_tamper_rejection(
            journal in arb_env_id(),
            other_journal in arb_env_id(),
            res_bytes in arb_bytes32(),
            fork_proof_digest in arb_bytes32(),
            seq in any::<u64>(),
            entry_id in arb_env_id(),
            signer_key in arb_bytes32(),
            envelope_bytes in prop::collection::vec(any::<u8>(), 0..=128),
        ) {
            let resolution_id = ForkResolutionId::new(res_bytes);
            let entry = ArchivedForkEntry {
                journal_id: journal,
                resolution_id,
                fork_proof_digest,
                seq,
                entry_id,
                signer_key,
                envelope_bytes,
            };
            let encoded = encode_fork_archive_entry(&entry).unwrap();
            let decoded =
                decode_fork_archive_entry(&encoded, &journal, &resolution_id, seq, &entry_id)
                    .unwrap();
            prop_assert_eq!(decoded, entry);

            if other_journal != journal {
                let err = decode_fork_archive_entry(
                    &encoded,
                    &other_journal,
                    &resolution_id,
                    seq,
                    &entry_id,
                )
                .unwrap_err();
                prop_assert!(matches!(err, JournalMaintenanceError::CorruptRecord(_)));
            }
            let wrong_seq = seq.wrapping_add(1);
            let err = decode_fork_archive_entry(
                &encoded,
                &journal,
                &resolution_id,
                wrong_seq,
                &entry_id,
            )
            .unwrap_err();
            prop_assert!(matches!(err, JournalMaintenanceError::CorruptRecord(_)));
        }

        #[test]
        fn arbitrary_bytes_never_panic_on_any_decoder(
            bytes in prop::collection::vec(any::<u8>(), 0..=256),
            journal in arb_env_id(),
            res_bytes in arb_bytes32(),
            signer in arb_bytes32(),
            entry_id in arb_env_id(),
        ) {
            let res_id = ForkResolutionId::new(res_bytes);
            let _ = decode_handover_record(&bytes, &journal, 1);
            let _ = decode_prune_tombstone(&bytes, &journal);
            let _ = decode_retention_pin(&bytes, &journal, "pin-1");
            let _ = decode_writer_fence(&bytes, &journal, &signer);
            let _ = decode_fork_resolution(&bytes, &journal, 1);
            let _ = decode_fork_archive_entry(&bytes, &journal, &res_id, 1, &entry_id);
        }
    }
}
