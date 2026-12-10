//! Backup, replay and isolated restore (reconciliation step 10,
//! REC-07b; plan: `planning/plans/fleet-reconciliation-9159.md`).
//!
//! A backup is a set of separately delivered channels: the
//! [`BackupManifest`], the encrypted journal bytes and the item
//! checkpoints. The journal keys arrive through their own recovery
//! channel and are never part of the manifest. [`restore_isolated`]
//! rebuilds the protected local state into memory only: it holds no
//! provider handle and has no write path, so a restored backup can
//! never overwrite a provider (FI19, P11).
//!
//! Every check fails closed (FI18-20, P10/P11):
//! - the manifest must match the reference it was asked for, name a
//!   supported schema and bind the journal bytes, its head, the key
//!   IDs, every item base and the scope watermark;
//! - a missing channel or key, tampered bytes, an interior
//!   corruption, a torn tail, a conflicting event ID, a broken chain
//!   or a checkpoint without its durable `item_checkpointed` event
//!   makes the restore incomplete; nothing is silently dropped or
//!   reset;
//! - an anchored restore needs an independent anchor that
//!   acknowledged the backup's journal. An anchor that acknowledged a
//!   newer head than the backup holds is a rollback: the old backup
//!   cannot be reported as complete. An explicitly unanchored local
//!   restore reports only [`RestoreStatus::LimitedConsistency`]: its
//!   tail rollback is unproven.
//!
//! [`RestoreStatus::Tested`] proves local recovery only, never
//! provider convergence. Any repair needs a fresh, reviewed plan
//! built on fresh provider observations: [`assess_fresh`] reads the
//! provider and never writes, and an absent item is reported as
//! unverified absence, never as a deletion. A terminal run is never
//! reopened: [`begin_replay_run`] appends a new run linked to it
//! (T22), and the old run's events stay as they were.

use std::collections::{BTreeMap, BTreeSet};

use sha2::{Digest, Sha256};

use crate::model::{
    MappingVersion, NativeBinding, NativeId, Observation, PolicyVersion, Revision, ScopeEpoch,
    ScopeId,
};
use crate::reconcile::apply::ItemReadPort;
use crate::reconcile::contract::{
    EncryptedArtifactRef, EventKind, EventMeta, EventRecord, JournalPort, PortError, ReadbackProof,
    RestorePort, ScopeWatermark, VerifiedItemBase,
};
use crate::reconcile::journal::{
    AnchorPort, AnchorStatus, JournalEnvelope, JournalError, Keyring, TailHead, is_opaque_ref,
    replay,
};

/// The plan step that owns this module.
pub const OWNING_STEP: u32 = 10;

/// The backup manifest schema this build restores.
pub const MANIFEST_SCHEMA: u32 = 1;

/// The artifact ID prefix of a manifest reference.
pub const MANIFEST_ARTIFACT_PREFIX: &str = "backup-manifest-";

fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut out = String::with_capacity(64);
    for b in digest {
        out.push_str(&format!("{b:02x}"));
    }
    out
}

/// Length-prefixed field encoding: no value can forge a boundary.
fn field(out: &mut String, name: &str, value: &str) {
    out.push_str(&format!("{name}:{}:{value}\n", value.len()));
}

fn binding_str(binding: &NativeBinding) -> String {
    format!(
        "{}:{}@{}",
        binding.native_id.as_str().len(),
        binding.native_id.as_str(),
        binding.revision.as_str()
    )
}

/// The digest of one item base, as a manifest binds it.
pub fn base_digest(base: &VerifiedItemBase) -> String {
    let mut s = String::from("fleet-recon-base/1\n");
    field(&mut s, "item", base.logical_id.as_str());
    field(&mut s, "source", &binding_str(&base.source));
    field(&mut s, "target", &binding_str(&base.target));
    field(&mut s, "epoch", &base.scope_epoch.0.to_string());
    field(&mut s, "mapping", &base.mapping_version.0.to_string());
    field(&mut s, "policy", &base.policy_version.0.to_string());
    field(&mut s, "payload", &base.payload_ref.artifact_id);
    field(&mut s, "payload_sha", &base.payload_ref.ciphertext_sha256);
    field(&mut s, "prefix", &base.event_prefix_len.to_string());
    field(
        &mut s,
        "source_readback",
        &binding_str(&base.source_readback.binding),
    );
    field(
        &mut s,
        "source_catalog",
        &base.source_readback.field_catalog_digest,
    );
    field(
        &mut s,
        "target_readback",
        &binding_str(&base.target_readback.binding),
    );
    field(
        &mut s,
        "target_catalog",
        &base.target_readback.field_catalog_digest,
    );
    sha256_hex(s.as_bytes())
}

// ---------------------------------------------------------------
// Manifest and channels
// ---------------------------------------------------------------

/// What one backup binds. It holds digests and key IDs only: no
/// key material and no values.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BackupManifest {
    pub schema_version: u32,
    pub scope_id: ScopeId,
    pub scope_epoch: ScopeEpoch,
    pub mapping_version: MappingVersion,
    pub policy_version: PolicyVersion,
    pub journal_id: String,
    /// SHA-256 of the encrypted journal bytes.
    pub journal_sha256: String,
    /// The journal head at backup time.
    pub journal_head: TailHead,
    /// Every journal key ID the backup needs to decrypt.
    pub journal_key_ids: BTreeSet<u32>,
    /// Logical ID to [`base_digest`] of every committed item base.
    pub bases: BTreeMap<String, String>,
    /// The scope watermark at backup time, if one was committed.
    pub watermark: Option<ScopeWatermark>,
}

impl BackupManifest {
    /// The canonical manifest bytes the digest covers.
    pub fn canonical_bytes(&self) -> Vec<u8> {
        let mut s = String::from("fleet-recon-backup/1\n");
        field(&mut s, "schema", &self.schema_version.to_string());
        field(&mut s, "scope", self.scope_id.as_str());
        field(&mut s, "epoch", &self.scope_epoch.0.to_string());
        field(&mut s, "mapping", &self.mapping_version.0.to_string());
        field(&mut s, "policy", &self.policy_version.0.to_string());
        field(&mut s, "journal", &self.journal_id);
        field(&mut s, "journal_sha", &self.journal_sha256);
        field(&mut s, "head_journal", &self.journal_head.journal_id);
        field(&mut s, "head_seq", &self.journal_head.sequence.to_string());
        field(&mut s, "head_digest", &self.journal_head.digest);
        for id in &self.journal_key_ids {
            field(&mut s, "key_id", &id.to_string());
        }
        for (item, digest) in &self.bases {
            field(&mut s, "base_item", item);
            field(&mut s, "base_digest", digest);
        }
        match &self.watermark {
            None => field(&mut s, "watermark", "none"),
            Some(w) => {
                field(&mut s, "watermark_scope", w.scope_id.as_str());
                field(&mut s, "watermark_epoch", &w.scope_epoch.0.to_string());
                field(
                    &mut s,
                    "watermark_prefix",
                    &w.complete_event_prefix_len.to_string(),
                );
            }
        }
        s.into_bytes()
    }

    pub fn digest(&self) -> String {
        sha256_hex(&self.canonical_bytes())
    }

    /// The reference a restore is asked for.
    pub fn reference(&self) -> EncryptedArtifactRef {
        let digest = self.digest();
        EncryptedArtifactRef::new(
            format!("{MANIFEST_ARTIFACT_PREFIX}{}", &digest[..16]),
            digest,
        )
    }
}

/// The separately delivered backup channels. A `None` channel was
/// not delivered.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BackupChannels {
    pub manifest: Option<BackupManifest>,
    pub journal: Option<Vec<u8>>,
    pub checkpoints: Option<Vec<VerifiedItemBase>>,
}

/// One backup channel, for error reports.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Channel {
    Manifest,
    Journal,
    Checkpoints,
    Keys,
}

/// Whether a restore must prove tail rollback through an anchor.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RestoreMode {
    /// Full anchored restore: requires the independent anchor.
    Anchored,
    /// Explicitly unanchored local replay: can report only limited
    /// consistency, with tail rollback unproven.
    UnanchoredLocal,
}

/// Why a restore is incomplete. Every variant fails closed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RestoreError {
    ChannelMissing(Channel),
    /// The delivered manifest is not the one asked for.
    ManifestMismatch,
    UnsupportedSchema(u32),
    /// A journal key the backup needs is not in the recovery keys.
    KeyUnavailable(u32),
    /// The channel's bytes do not match the manifest.
    ArtifactTampered(Channel),
    /// The journal failed verification (corrupt, torn, reordered,
    /// conflicting event ID, broken chain, unsupported schema).
    Journal(JournalError),
    /// An anchored restore was asked for without an anchor, or the
    /// anchor never acknowledged this journal.
    AnchorRequired,
    /// The anchor could not be read.
    AnchorUnavailable,
    /// The anchor acknowledged more than the backup holds: the backup
    /// is an older prefix and cannot be reported complete.
    RollbackDetected {
        anchored: u64,
        present: u64,
    },
    /// The anchor's digest differs from the journal at its sequence.
    AnchorMismatch {
        sequence: u64,
    },
    /// The replayed head differs from the manifest's head.
    HeadMismatch,
    /// A manifest base was not delivered.
    CheckpointMissing(String),
    /// A delivered base was not bound by the manifest, or differs
    /// from its digest, or names another scope epoch or version.
    CheckpointMismatch(String),
    /// A base without a durable `item_checkpointed` event behind it,
    /// or resting on events after that checkpoint.
    CheckpointUnreferenced(String),
    /// The watermark names another scope or epoch, or rests on no
    /// durable completion.
    WatermarkMismatch,
}

impl std::fmt::Display for RestoreError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "restore incomplete: {self:?}")
    }
}

impl std::error::Error for RestoreError {}

impl From<RestoreError> for PortError {
    fn from(e: RestoreError) -> PortError {
        PortError(e.to_string())
    }
}

// ---------------------------------------------------------------
// Restored state
// ---------------------------------------------------------------

/// What a restore may claim.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RestoreStatus {
    /// Every manifest check passed, anchor included: `restore_tested`.
    /// Proves local recovery only, not provider convergence.
    Tested,
    /// Intact local evidence replayed without an anchor: tail
    /// rollback is unproven. Never reported as a complete restore.
    LimitedConsistency,
}

/// How far one item's latest operation got, from the journal.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum OperationStage {
    /// A durable intent with no receipt: the outcome is unknown and
    /// must be reconciled by lookup, never resent.
    Intended,
    /// Accepted, not yet verified by readback.
    Accepted,
    Verified,
    Checkpointed,
}

/// One item's latest operation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OperationState {
    pub run_id: String,
    pub stage: OperationStage,
}

/// One run's state, from the journal. `Open` means the run ended
/// without `run_completed` (it crashed or stopped partial).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RunState {
    Open,
    Completed,
}

/// The state an isolated restore rebuilt. It has no provider handle
/// and no write path.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RestoredState {
    pub status: RestoreStatus,
    pub anchor: AnchorStatus,
    pub manifest_digest: String,
    pub scope_id: ScopeId,
    pub scope_epoch: ScopeEpoch,
    pub mapping_version: MappingVersion,
    pub policy_version: PolicyVersion,
    pub bases: BTreeMap<String, VerifiedItemBase>,
    pub watermark: Option<ScopeWatermark>,
    pub operations: BTreeMap<String, OperationState>,
    pub runs: BTreeMap<String, RunState>,
    /// Checkpoint event IDs to redeliver; the sink dedups by ID, so
    /// redelivery never replays a provider effect.
    pub outbox: BTreeSet<String>,
    /// The verified journal events, in order.
    pub events: Vec<EventRecord>,
}

impl RestoredState {
    /// Whether this restore may be reported as `restore_tested`.
    pub fn is_complete(&self) -> bool {
        self.status == RestoreStatus::Tested
    }

    /// Items whose latest operation has no verified readback: each
    /// is an unknown outcome to reconcile by lookup.
    pub fn unresolved(&self) -> BTreeSet<String> {
        self.operations
            .iter()
            .filter(|(_, op)| op.stage < OperationStage::Verified)
            .map(|(item, _)| item.clone())
            .collect()
    }

    pub fn prefix_len(&self) -> u64 {
        self.events.len() as u64
    }
}

fn map_journal(e: JournalError) -> RestoreError {
    match e {
        JournalError::KeyUnavailable(id) => RestoreError::KeyUnavailable(id),
        JournalError::RollbackDetected { anchored, present } => {
            RestoreError::RollbackDetected { anchored, present }
        }
        JournalError::AnchorMismatch { sequence } => RestoreError::AnchorMismatch { sequence },
        JournalError::Anchor(_) => RestoreError::AnchorUnavailable,
        other => RestoreError::Journal(other),
    }
}

/// Restore `requested` from `channels` into memory, in isolation.
/// `keys` is the separate recovery key channel; `anchor` is the
/// independent tail anchor (required in [`RestoreMode::Anchored`]).
pub fn restore_isolated(
    requested: &EncryptedArtifactRef,
    channels: &BackupChannels,
    keys: Option<&Keyring>,
    anchor: Option<&dyn AnchorPort>,
    mode: RestoreMode,
) -> Result<RestoredState, RestoreError> {
    // 1. The manifest is the one asked for, in a supported schema.
    let manifest = channels
        .manifest
        .as_ref()
        .ok_or(RestoreError::ChannelMissing(Channel::Manifest))?;
    let digest = manifest.digest();
    if requested.ciphertext_sha256 != digest
        || requested.artifact_id != manifest.reference().artifact_id
    {
        return Err(RestoreError::ManifestMismatch);
    }
    if manifest.schema_version != MANIFEST_SCHEMA {
        return Err(RestoreError::UnsupportedSchema(manifest.schema_version));
    }

    // 2. Keys come from their own channel; the manifest names them.
    let keys = match keys {
        Some(k) => k,
        None => {
            return Err(match manifest.journal_key_ids.iter().next() {
                Some(id) => RestoreError::KeyUnavailable(*id),
                None => RestoreError::ChannelMissing(Channel::Keys),
            });
        }
    };

    // 3. The journal bytes are exactly the backed-up ones.
    let journal = channels
        .journal
        .as_ref()
        .ok_or(RestoreError::ChannelMissing(Channel::Journal))?;
    if sha256_hex(journal) != manifest.journal_sha256 {
        return Err(RestoreError::ArtifactTampered(Channel::Journal));
    }

    // 4. Replay: authentication, schema, chain, IDs and the anchor.
    let anchor = match mode {
        RestoreMode::Anchored => Some(anchor.ok_or(RestoreError::AnchorRequired)?),
        RestoreMode::UnanchoredLocal => None,
    };
    let report = replay(&manifest.journal_id, journal, keys, anchor).map_err(map_journal)?;
    let status = match (&report.anchor, mode) {
        (AnchorStatus::Anchored { .. }, RestoreMode::Anchored) => RestoreStatus::Tested,
        (_, RestoreMode::Anchored) => return Err(RestoreError::AnchorRequired),
        (_, RestoreMode::UnanchoredLocal) => RestoreStatus::LimitedConsistency,
    };
    let events: &[JournalEnvelope] = &report.events;
    let head = events.last().map(|e| TailHead {
        journal_id: e.journal_id.clone(),
        sequence: e.sequence,
        digest: e.event_digest.clone(),
    });
    if head.as_ref() != Some(&manifest.journal_head) {
        return Err(RestoreError::HeadMismatch);
    }

    // 5. Checkpoints: exactly the manifest's bases, each resting on
    //    its durable checkpoint event.
    let delivered = channels
        .checkpoints
        .as_ref()
        .ok_or(RestoreError::ChannelMissing(Channel::Checkpoints))?;
    let mut bases = BTreeMap::new();
    for base in delivered {
        let item = base.logical_id.as_str().to_string();
        let bound = manifest.bases.get(&item);
        if bound != Some(&base_digest(base))
            || base.scope_epoch != manifest.scope_epoch
            || base.mapping_version != manifest.mapping_version
            || base.policy_version != manifest.policy_version
            || bases.contains_key(&item)
        {
            return Err(RestoreError::CheckpointMismatch(item));
        }
        let checkpoint_at = events.iter().position(|e| {
            e.record.kind == EventKind::ItemCheckpointed
                && e.record.item.as_ref() == Some(&base.logical_id)
        });
        match checkpoint_at {
            Some(at) if base.event_prefix_len <= at as u64 => {}
            _ => return Err(RestoreError::CheckpointUnreferenced(item)),
        }
        bases.insert(item, base.clone());
    }
    if let Some(missing) = manifest.bases.keys().find(|k| !bases.contains_key(*k)) {
        return Err(RestoreError::CheckpointMissing(missing.clone()));
    }

    // 6. The watermark rests on a durable run completion.
    if let Some(w) = &manifest.watermark {
        let completed_within = events
            .iter()
            .take(w.complete_event_prefix_len as usize)
            .any(|e| e.record.kind == EventKind::RunCompleted);
        if w.scope_id != manifest.scope_id
            || w.scope_epoch != manifest.scope_epoch
            || w.complete_event_prefix_len > report.prefix_len()
            || !completed_within
        {
            return Err(RestoreError::WatermarkMismatch);
        }
    }

    // 7. Rebuild runs, operations and the outbox from the events.
    let mut runs = BTreeMap::new();
    let mut operations: BTreeMap<String, OperationState> = BTreeMap::new();
    let mut outbox = BTreeSet::new();
    for e in events {
        let r = &e.record;
        match r.kind {
            EventKind::RunCreated => {
                runs.entry(r.run_id.clone()).or_insert(RunState::Open);
            }
            EventKind::RunCompleted => {
                runs.insert(r.run_id.clone(), RunState::Completed);
            }
            _ => {}
        }
        let stage = match r.kind {
            EventKind::WriteIntent => OperationStage::Intended,
            EventKind::WriteAccepted => OperationStage::Accepted,
            EventKind::ReadbackVerified => OperationStage::Verified,
            EventKind::ItemCheckpointed => {
                outbox.insert(r.event_id.clone());
                OperationStage::Checkpointed
            }
            _ => continue,
        };
        let Some(item) = r.item.as_ref().map(|i| i.as_str().to_string()) else {
            continue;
        };
        let op = operations.entry(item).or_insert(OperationState {
            run_id: r.run_id.clone(),
            stage,
        });
        // A new intent starts a new operation; receipts only advance.
        if stage == OperationStage::Intended || stage > op.stage {
            op.stage = stage;
            op.run_id = r.run_id.clone();
        }
    }

    Ok(RestoredState {
        status,
        anchor: report.anchor.clone(),
        manifest_digest: digest,
        scope_id: manifest.scope_id.clone(),
        scope_epoch: manifest.scope_epoch,
        mapping_version: manifest.mapping_version,
        policy_version: manifest.policy_version,
        bases,
        watermark: manifest.watermark.clone(),
        operations,
        runs,
        outbox,
        events: report.events.into_iter().map(|e| e.record).collect(),
    })
}

// ---------------------------------------------------------------
// Fresh observations
// ---------------------------------------------------------------

/// How one restored base compares to a fresh provider read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FreshAssessment {
    /// The provider still holds the restored revision.
    Converged,
    /// The provider moved on: the restored base is stale. Any repair
    /// needs a fresh reviewed plan; the backup never overwrites it.
    NewerRevision {
        restored: Revision,
        observed: Revision,
    },
    /// The provider answered that the item is absent. Not a
    /// deletion: needs independent authority before any action.
    AbsentUnverified,
    /// The provider could not be read: unknown, never absence.
    Unavailable,
}

/// Compare every restored base's target binding with a fresh read.
/// Reads only; there is no write path here.
pub fn assess_fresh(
    restored: &RestoredState,
    target: &dyn ItemReadPort,
) -> BTreeMap<String, FreshAssessment> {
    restored
        .bases
        .iter()
        .map(|(item, base)| {
            let restored_binding = &base.target;
            let verdict = match target.read_item(&restored_binding.native_id) {
                Ok(Observation::Known(p)) if p.binding.native_id == restored_binding.native_id => {
                    if p.binding.revision == restored_binding.revision {
                        FreshAssessment::Converged
                    } else {
                        FreshAssessment::NewerRevision {
                            restored: restored_binding.revision.clone(),
                            observed: p.binding.revision,
                        }
                    }
                }
                Ok(Observation::Absent) => FreshAssessment::AbsentUnverified,
                _ => FreshAssessment::Unavailable,
            };
            (item.clone(), verdict)
        })
        .collect()
}

// ---------------------------------------------------------------
// Replay runs
// ---------------------------------------------------------------

/// Why a replay run cannot start.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReplayError {
    /// The restore did not reach `restore_tested`.
    RestoreIncomplete,
    UnknownRun,
    /// The new run ID is reused or not an opaque reference.
    InvalidRunId,
    JournalFailed,
}

/// A new run that replays a terminal one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReplayRun {
    pub run_id: String,
    pub replay_of: String,
    /// The appended `run_created` event; its ID carries the link.
    pub event_id: String,
    /// The terminal run's items with no checkpoint: the replay must
    /// reconcile them by their same operation keys.
    pub pending_items: BTreeSet<String>,
}

/// The event ID linking `run_id` to the run it replays.
pub fn replay_event_id(run_id: &str, replay_of: &str) -> String {
    format!("rp-{run_id}.of.{replay_of}")
}

/// Start a new run that replays the terminal run `replay_of`. The old
/// run and its events are never touched: one `run_created` event is
/// appended for the new run.
pub fn begin_replay_run(
    journal: &dyn JournalPort,
    restored: &RestoredState,
    replay_of: &str,
    run_id: &str,
) -> Result<ReplayRun, ReplayError> {
    if !restored.is_complete() {
        return Err(ReplayError::RestoreIncomplete);
    }
    // Every run in a restored backup is terminal: the safe restore
    // procedure stops the executor before restoring, so an open run
    // can never continue. It is replayed, never reopened.
    if !restored.runs.contains_key(replay_of) {
        return Err(ReplayError::UnknownRun);
    }
    let event_id = replay_event_id(run_id, replay_of);
    if !is_opaque_ref(run_id)
        || !is_opaque_ref(&event_id)
        || restored.runs.contains_key(run_id)
        || restored.events.iter().any(|e| e.run_id == run_id)
    {
        return Err(ReplayError::InvalidRunId);
    }
    let event = EventRecord {
        event_id: event_id.clone(),
        run_id: run_id.to_string(),
        kind: EventKind::RunCreated,
        item: None,
        meta: EventMeta::default(),
    };
    journal
        .append(&event)
        .map_err(|_| ReplayError::JournalFailed)?;
    let pending_items = restored
        .operations
        .iter()
        .filter(|(_, op)| op.run_id == replay_of && op.stage < OperationStage::Checkpointed)
        .map(|(item, _)| item.clone())
        .collect();
    Ok(ReplayRun {
        run_id: run_id.to_string(),
        replay_of: replay_of.to_string(),
        event_id,
        pending_items,
    })
}

// ---------------------------------------------------------------
// The step-1 restore port
// ---------------------------------------------------------------

/// An isolated restore over in-memory channels: the step-1
/// [`RestorePort`]. It has no provider handle by construction.
pub struct IsolatedRestore<'a> {
    pub channels: &'a BackupChannels,
    pub keys: Option<&'a Keyring>,
    pub anchor: Option<&'a dyn AnchorPort>,
    pub mode: RestoreMode,
}

impl IsolatedRestore<'_> {
    pub fn restore(&self, manifest: &EncryptedArtifactRef) -> Result<RestoredState, RestoreError> {
        restore_isolated(manifest, self.channels, self.keys, self.anchor, self.mode)
    }
}

impl RestorePort for IsolatedRestore<'_> {
    /// Verify the whole backup. The proof binds the journal head
    /// (as a binding of journal ID and head digest) and the manifest
    /// digest. Only a complete (`Tested`) restore verifies.
    fn verify_backup_manifest(
        &self,
        manifest: &EncryptedArtifactRef,
    ) -> Result<ReadbackProof, PortError> {
        let restored = self.restore(manifest)?;
        if !restored.is_complete() {
            return Err(PortError(
                "restore incomplete: tail rollback unproven".to_string(),
            ));
        }
        let head = self
            .channels
            .manifest
            .as_ref()
            .map(|m| m.journal_head.clone())
            .ok_or(RestoreError::ChannelMissing(Channel::Manifest))?;
        Ok(ReadbackProof {
            binding: NativeBinding::new(NativeId::new(head.journal_id), Revision::new(head.digest)),
            field_catalog_digest: restored.manifest_digest,
        })
    }

    /// Restore and return the restored scope watermark. A backup
    /// without one, or an incomplete restore, fails.
    fn restore_isolated(
        &self,
        manifest: &EncryptedArtifactRef,
    ) -> Result<ScopeWatermark, PortError> {
        let restored = self.restore(manifest)?;
        if !restored.is_complete() {
            return Err(PortError(
                "restore incomplete: tail rollback unproven".to_string(),
            ));
        }
        restored
            .watermark
            .ok_or_else(|| PortError("backup holds no scope watermark".to_string()))
    }
}
