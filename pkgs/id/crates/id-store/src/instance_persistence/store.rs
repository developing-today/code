//! ACID `redb` persistence store for game and utility instances, policy audit
//! history, epoch-fenced auto-saves, and deterministic replay tapes.

use std::collections::BTreeMap;
use std::fmt;
use std::ops::Bound;
use std::path::Path;

use id_core::game_persistence::{
    AutoSaveCheckpoint, GamePersistenceError, InstancePersistencePolicy, PolicyTransitionRecord,
    ReplayFrame, ReplayHeader, ReplaySeekPlan, ReplaySegmentSummary, ReplayVerificationReport,
    compute_replay_segment_root, plan_replay_seek_by_seq, plan_replay_seek_by_tick,
    validate_autosave_payload, validate_identifier, verify_replay_tape,
};
use p2panda_core::{Hash, SigningKey};
use redb::{Database, ReadableDatabase, ReadableTable, TableDefinition};
use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::session_checkpoint::{MacScope, SegmentCheckpoint, SessionCheckpoint, SessionHeader};
use crate::session_replay::CheckpointEvent;

/// Default filename for the game/utility instance persistence `redb` store.
pub const DEFAULT_GAME_PERSISTENCE_FILE_NAME: &str = ".game-persistence.redb";

/// On-disk schema version persisted in `gp_meta_v1`.
pub const GAME_PERSISTENCE_SCHEMA_VERSION: u64 = 1;

const GP_META: TableDefinition<'static, &'static str, &'static [u8]> =
    TableDefinition::new("gp_meta_v1");
const GP_INSTANCES: TableDefinition<'static, &'static str, &'static [u8]> =
    TableDefinition::new("gp_instances_v1");
const GP_POLICY_HISTORY: TableDefinition<'static, &'static [u8], &'static [u8]> =
    TableDefinition::new("gp_policy_history_v1");
const GP_AUTOSAVES: TableDefinition<'static, &'static [u8], &'static [u8]> =
    TableDefinition::new("gp_autosaves_v1");
const GP_REPLAY_HEADERS: TableDefinition<'static, &'static str, &'static [u8]> =
    TableDefinition::new("gp_replay_headers_v1");
const GP_REPLAY_FRAMES: TableDefinition<'static, &'static [u8], &'static [u8]> =
    TableDefinition::new("gp_replay_frames_v1");
const GP_REPLAY_SEGMENTS: TableDefinition<'static, &'static [u8], &'static [u8]> =
    TableDefinition::new("gp_replay_segments_v1");
const GP_BLOBS: TableDefinition<'static, &'static [u8], &'static [u8]> =
    TableDefinition::new("gp_blobs_v1");

const META_SCHEMA_KEY: &str = "schema_version";

/// Persisted metadata for one registered game or utility instance.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct InstanceRecord {
    /// Unique instance identifier.
    pub instance_id: String,
    /// Packaged game or utility app slug.
    pub app_id: String,
    /// World identifier hosting this instance.
    pub world_id: String,
    /// Active persistence lifecycle policy.
    pub policy: InstancePersistencePolicy,
    /// Current highest `WriteEpoch` fencing token accepted for this instance.
    pub write_lease_epoch: u64,
    /// Latest committed auto-save sequence number (`0` before first auto-save).
    pub latest_autosave_seq: u64,
    /// Latest policy transition sequence number (`0` before first transition).
    pub policy_transition_seq: u64,
    /// Caller-supplied monotonic creation timestamp in milliseconds.
    pub created_at_mono_ms: u64,
    /// Caller-supplied monotonic last-update timestamp in milliseconds.
    pub updated_at_mono_ms: u64,
}

/// Outcome of one atomic [`GamePersistenceStore::put_autosave`] transaction.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AutoSaveWriteOutcome {
    /// Newly committed checkpoint metadata.
    pub checkpoint: AutoSaveCheckpoint,
    /// Total number of retained checkpoints for this instance after rolling pruning.
    pub retained_count: usize,
    /// Superseded non-milestone checkpoints pruned from the active set (empty
    /// for `PinnedPermanent` with `preserve_all_checkpoints = true`).
    pub pruned_checkpoints: Vec<AutoSaveCheckpoint>,
}

/// Serializable full snapshot of a [`GamePersistenceStore`] used for
/// cross-restart hydration and diagnostics.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct GamePersistenceSnapshot {
    /// Registered instances.
    pub instances: Vec<InstanceRecord>,
    /// Audited policy transitions keyed by `instance_id`.
    pub policy_history: BTreeMap<String, Vec<PolicyTransitionRecord>>,
    /// Retained auto-save checkpoints keyed by `instance_id`.
    pub autosaves: BTreeMap<String, Vec<AutoSaveCheckpoint>>,
    /// Replay headers keyed by `instance_id`.
    pub replay_headers: BTreeMap<String, ReplayHeader>,
    /// Replay frames keyed by `instance_id`.
    pub replay_frames: BTreeMap<String, Vec<ReplayFrame>>,
    /// Replay sealed segments keyed by `instance_id`.
    pub replay_segments: BTreeMap<String, Vec<ReplaySegmentSummary>>,
    /// Content-addressed blobs keyed by 64-char lowercase hex BLAKE3 digest.
    pub blobs_hex: BTreeMap<String, Vec<u8>>,
}

/// Errors returned by [`GamePersistenceStore`].
#[derive(Debug, Error)]
pub enum GamePersistenceStoreError {
    /// Underlying `redb` database error.
    #[error("game persistence storage error: {0}")]
    Storage(String),
    /// JSON serialization or deserialization failure.
    #[error("game persistence codec error: {0}")]
    Codec(#[from] serde_json::Error),
    /// Core persistence contract violation (stale epoch, stale seq, policy rule, replay error).
    #[error("game persistence contract error: {0}")]
    Contract(#[from] GamePersistenceError),
    /// On-disk schema version does not match [`GAME_PERSISTENCE_SCHEMA_VERSION`].
    #[error("unsupported game persistence schema version {0}")]
    UnsupportedSchema(u64),
    /// Instance already exists when creating a new registration.
    #[error("instance `{0}` already exists")]
    InstanceAlreadyExists(String),
    /// Target instance does not exist.
    #[error("instance `{0}` not found")]
    InstanceNotFound(String),
    /// Replay tape has not been initialized for this instance.
    #[error("replay header not found for instance `{0}`")]
    ReplayNotInitialized(String),
    /// Replay tape already initialized with a different header.
    #[error("replay header already initialized for instance `{0}`")]
    ReplayAlreadyInitialized(String),
    /// No unsealed frames exist to seal into a new replay segment.
    #[error("no unsealed replay frames for instance `{0}`")]
    NoUnsealedFrames(String),
    /// Stored payload bytes in `gp_blobs_v1` failed BLAKE3 integrity verification.
    #[error("corrupt blob payload for digest {expected} (computed {actual})")]
    CorruptBlob {
        /// Expected 64-char lowercase hex BLAKE3 digest.
        expected: String,
        /// Recomputed 64-char lowercase hex BLAKE3 digest.
        actual: String,
    },
}

fn storage_err(err: impl fmt::Display) -> GamePersistenceStoreError {
    GamePersistenceStoreError::Storage(err.to_string())
}

/// Composite key encoding `<instance_id_utf8>\0<seq_be_u64>` so prefix scans
/// over `instance_id` are unambiguous and ordered by ascending `seq`.
fn composite_key(instance_id: &str, seq: u64) -> Vec<u8> {
    let mut key = Vec::with_capacity(instance_id.len() + 1 + 8);
    key.extend_from_slice(instance_id.as_bytes());
    key.push(0);
    key.extend_from_slice(&seq.to_be_bytes());
    key
}

fn composite_prefix(instance_id: &str) -> Vec<u8> {
    let mut prefix = Vec::with_capacity(instance_id.len() + 1);
    prefix.extend_from_slice(instance_id.as_bytes());
    prefix.push(0);
    prefix
}

fn scan_prefix_json<T, R>(
    table: &R,
    start_key: &[u8],
    prefix: &[u8],
) -> Result<Vec<T>, GamePersistenceStoreError>
where
    T: for<'de> Deserialize<'de>,
    R: ReadableTable<&'static [u8], &'static [u8]>,
{
    let mut out = Vec::new();
    for entry in table
        .range((Bound::Included(start_key), Bound::Unbounded))
        .map_err(storage_err)?
    {
        let (k, v) = entry.map_err(storage_err)?;
        if !k.value().starts_with(prefix) {
            break;
        }
        out.push(serde_json::from_slice(v.value())?);
    }
    Ok(out)
}

fn has_prefix_entry<R: ReadableTable<&'static [u8], &'static [u8]>>(
    table: &R,
    prefix: &[u8],
) -> Result<bool, GamePersistenceStoreError> {
    let mut iter = table
        .range((Bound::Included(prefix), Bound::Unbounded))
        .map_err(storage_err)?;
    let Some(entry) = iter.next() else {
        return Ok(false);
    };
    let (k, _) = entry.map_err(storage_err)?;
    Ok(k.value().starts_with(prefix))
}

fn put_blob_in_txn(
    txn: &redb::WriteTransaction,
    digest: &[u8; 32],
    bytes: &[u8],
) -> Result<(), GamePersistenceStoreError> {
    let mut blobs = txn.open_table(GP_BLOBS).map_err(storage_err)?;
    if blobs.get(digest.as_slice()).map_err(storage_err)?.is_none() {
        blobs
            .insert(digest.as_slice(), bytes)
            .map_err(storage_err)?;
    }
    Ok(())
}

fn read_header_in_txn(
    txn: &redb::WriteTransaction,
    instance_id: &str,
) -> Result<ReplayHeader, GamePersistenceStoreError> {
    let headers = txn.open_table(GP_REPLAY_HEADERS).map_err(storage_err)?;
    let raw = headers
        .get(instance_id)
        .map_err(storage_err)?
        .map(|g| g.value().to_vec())
        .ok_or_else(|| GamePersistenceStoreError::ReplayNotInitialized(instance_id.to_owned()))?;
    Ok(serde_json::from_slice(&raw)?)
}

fn insert_composite_json<T: Serialize>(
    table: &mut redb::Table<'_, &'static [u8], &'static [u8]>,
    instance_id: &str,
    seq: u64,
    val: &T,
) -> Result<(), GamePersistenceStoreError> {
    let key = composite_key(instance_id, seq);
    let bytes = serde_json::to_vec(val)?;
    table
        .insert(key.as_slice(), bytes.as_slice())
        .map_err(storage_err)?;
    Ok(())
}

/// ACID `redb` store for game and utility instance persistence, auto-save
/// checkpoints, audited policy transitions, and deterministic replay tapes.
pub struct GamePersistenceStore {
    db: Database,
}

impl fmt::Debug for GamePersistenceStore {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("GamePersistenceStore")
            .field("db", &"<redb::Database>")
            .finish()
    }
}

impl GamePersistenceStore {
    /// Open or create a persistent [`GamePersistenceStore`] at `path`,
    /// initializing all 8 tables and verifying schema version compatibility.
    pub fn open(path: impl AsRef<Path>) -> Result<Self, GamePersistenceStoreError> {
        let path = path.as_ref();
        if let Some(parent) = path.parent()
            && !parent.as_os_str().is_empty()
        {
            std::fs::create_dir_all(parent).map_err(storage_err)?;
        }
        let db = Database::create(path).map_err(storage_err)?;
        Self::init_db(db)
    }

    /// Construct an isolated in-memory [`GamePersistenceStore`] (zero files on
    /// disk; used for `--ephemeral` web servers and fast unit tests).
    pub fn in_memory() -> Result<Self, GamePersistenceStoreError> {
        let db = Database::builder()
            .create_with_backend(redb::backends::InMemoryBackend::new())
            .map_err(storage_err)?;
        Self::init_db(db)
    }

    fn init_db(db: Database) -> Result<Self, GamePersistenceStoreError> {
        let txn = db.begin_write().map_err(storage_err)?;
        {
            let mut meta = txn.open_table(GP_META).map_err(storage_err)?;
            let existing = meta
                .get(META_SCHEMA_KEY)
                .map_err(storage_err)?
                .map(|g| g.value().to_vec());
            match existing {
                None => {
                    meta.insert(
                        META_SCHEMA_KEY,
                        GAME_PERSISTENCE_SCHEMA_VERSION.to_be_bytes().as_slice(),
                    )
                    .map_err(storage_err)?;
                }
                Some(bytes) => {
                    let arr = <[u8; 8]>::try_from(bytes.as_slice())
                        .map_err(|_err| GamePersistenceStoreError::UnsupportedSchema(0))?;
                    let version = u64::from_be_bytes(arr);
                    if version != GAME_PERSISTENCE_SCHEMA_VERSION {
                        return Err(GamePersistenceStoreError::UnsupportedSchema(version));
                    }
                }
            }
            let _ = txn.open_table(GP_INSTANCES).map_err(storage_err)?;
            let _ = txn.open_table(GP_POLICY_HISTORY).map_err(storage_err)?;
            let _ = txn.open_table(GP_AUTOSAVES).map_err(storage_err)?;
            let _ = txn.open_table(GP_REPLAY_HEADERS).map_err(storage_err)?;
            let _ = txn.open_table(GP_REPLAY_FRAMES).map_err(storage_err)?;
            let _ = txn.open_table(GP_REPLAY_SEGMENTS).map_err(storage_err)?;
            let _ = txn.open_table(GP_BLOBS).map_err(storage_err)?;
        }
        txn.commit().map_err(storage_err)?;
        Ok(Self { db })
    }

    /// Register a new game or utility instance with an initial validated
    /// [`InstancePersistencePolicy`] and initial `write_lease_epoch >= 1`.
    pub fn create_instance(
        &self,
        instance_id: impl Into<String>,
        app_id: impl Into<String>,
        world_id: impl Into<String>,
        policy: InstancePersistencePolicy,
        write_lease_epoch: u64,
        now_mono_ms: u64,
    ) -> Result<InstanceRecord, GamePersistenceStoreError> {
        let instance_id = instance_id.into();
        let app_id = app_id.into();
        let world_id = world_id.into();
        validate_identifier("instance_id", &instance_id)?;
        validate_identifier("app_id", &app_id)?;
        validate_identifier("world_id", &world_id)?;
        policy.validate()?;
        if write_lease_epoch == 0 {
            return Err(GamePersistenceError::StaleWriteEpoch {
                presented: 0,
                active: 1,
            }
            .into());
        }

        let record = InstanceRecord {
            instance_id: instance_id.clone(),
            app_id,
            world_id,
            policy,
            write_lease_epoch,
            latest_autosave_seq: 0,
            policy_transition_seq: 0,
            created_at_mono_ms: now_mono_ms,
            updated_at_mono_ms: now_mono_ms,
        };
        let encoded = serde_json::to_vec(&record)?;

        let txn = self.db.begin_write().map_err(storage_err)?;
        {
            let mut instances = txn.open_table(GP_INSTANCES).map_err(storage_err)?;
            if instances
                .get(instance_id.as_str())
                .map_err(storage_err)?
                .is_some()
            {
                return Err(GamePersistenceStoreError::InstanceAlreadyExists(
                    instance_id,
                ));
            }
            instances
                .insert(instance_id.as_str(), encoded.as_slice())
                .map_err(storage_err)?;
        }
        txn.commit().map_err(storage_err)?;
        Ok(record)
    }

    /// Remove a newly created instance inside a single ACID write transaction
    /// **only** if it has never been modified (zero policy transitions, zero
    /// auto-saves, zero replay headers/frames/segments, and matching
    /// `created_at_mono_ms == updated_at_mono_ms`).
    ///
    /// Returns `Ok(true)` if the instance row was removed, or `Ok(false)` if
    /// the instance does not exist or has already received subsequent writes.
    /// Leaves every other instance and table row completely untouched.
    pub fn delete_fresh_instance(
        &self,
        instance_id: &str,
    ) -> Result<bool, GamePersistenceStoreError> {
        let prefix = composite_prefix(instance_id);
        let txn = self.db.begin_write().map_err(storage_err)?;
        let removed = {
            let mut instances = txn.open_table(GP_INSTANCES).map_err(storage_err)?;
            let Some(raw) = instances
                .get(instance_id)
                .map_err(storage_err)?
                .map(|g| g.value().to_vec())
            else {
                return Ok(false);
            };
            let inst: InstanceRecord = serde_json::from_slice(&raw)?;
            if inst.latest_autosave_seq != 0
                || inst.policy_transition_seq != 0
                || inst.updated_at_mono_ms != inst.created_at_mono_ms
            {
                return Ok(false);
            }
            let history = txn.open_table(GP_POLICY_HISTORY).map_err(storage_err)?;
            let autosaves = txn.open_table(GP_AUTOSAVES).map_err(storage_err)?;
            let headers = txn.open_table(GP_REPLAY_HEADERS).map_err(storage_err)?;
            let frames = txn.open_table(GP_REPLAY_FRAMES).map_err(storage_err)?;
            let segments = txn.open_table(GP_REPLAY_SEGMENTS).map_err(storage_err)?;
            if has_prefix_entry(&history, &prefix)?
                || has_prefix_entry(&autosaves, &prefix)?
                || headers.get(instance_id).map_err(storage_err)?.is_some()
                || has_prefix_entry(&frames, &prefix)?
                || has_prefix_entry(&segments, &prefix)?
            {
                return Ok(false);
            }
            instances
                .remove(instance_id)
                .map_err(storage_err)?
                .is_some()
        };
        txn.commit().map_err(storage_err)?;
        Ok(removed)
    }

    /// Fetch one registered instance record by `instance_id`.
    pub fn get_instance(
        &self,
        instance_id: &str,
    ) -> Result<Option<InstanceRecord>, GamePersistenceStoreError> {
        let read = self.db.begin_read().map_err(storage_err)?;
        let instances = read.open_table(GP_INSTANCES).map_err(storage_err)?;
        let Some(guard) = instances.get(instance_id).map_err(storage_err)? else {
            return Ok(None);
        };
        Ok(Some(serde_json::from_slice(guard.value())?))
    }

    /// List all registered instance records in canonical `instance_id` order.
    pub fn list_instances(&self) -> Result<Vec<InstanceRecord>, GamePersistenceStoreError> {
        let read = self.db.begin_read().map_err(storage_err)?;
        let instances = read.open_table(GP_INSTANCES).map_err(storage_err)?;
        let mut out = Vec::new();
        for entry in instances.iter().map_err(storage_err)? {
            let (_, val) = entry.map_err(storage_err)?;
            out.push(serde_json::from_slice(val.value())?);
        }
        Ok(out)
    }

    /// Atomically transition an instance's [`InstancePersistencePolicy`] and
    /// append an immutable [`PolicyTransitionRecord`] to `gp_policy_history_v1`.
    ///
    /// Demotions fail closed unless `allow_demotion == true` AND `reason` is
    /// non-empty and valid.
    pub fn transition_policy(
        &self,
        instance_id: &str,
        next_policy: InstancePersistencePolicy,
        reason: impl Into<String>,
        actor: [u8; 32],
        allow_demotion: bool,
        now_mono_ms: u64,
    ) -> Result<(InstanceRecord, PolicyTransitionRecord), GamePersistenceStoreError> {
        let txn = self.db.begin_write().map_err(storage_err)?;
        let (updated, transition) = {
            let mut instances = txn.open_table(GP_INSTANCES).map_err(storage_err)?;
            let raw = instances
                .get(instance_id)
                .map_err(storage_err)?
                .map(|g| g.value().to_vec())
                .ok_or_else(|| {
                    GamePersistenceStoreError::InstanceNotFound(instance_id.to_owned())
                })?;
            let mut inst: InstanceRecord = serde_json::from_slice(&raw)?;
            let next_seq = inst.policy_transition_seq.saturating_add(1);
            let transition = PolicyTransitionRecord::new(
                instance_id,
                next_seq,
                inst.policy.clone(),
                next_policy.clone(),
                reason,
                actor,
                allow_demotion,
                now_mono_ms,
            )?;
            inst.policy = next_policy;
            inst.policy_transition_seq = next_seq;
            inst.updated_at_mono_ms = inst.updated_at_mono_ms.max(now_mono_ms);

            let inst_bytes = serde_json::to_vec(&inst)?;
            let trans_bytes = serde_json::to_vec(&transition)?;
            instances
                .insert(instance_id, inst_bytes.as_slice())
                .map_err(storage_err)?;
            let mut history = txn.open_table(GP_POLICY_HISTORY).map_err(storage_err)?;
            let key = composite_key(instance_id, next_seq);
            history
                .insert(key.as_slice(), trans_bytes.as_slice())
                .map_err(storage_err)?;
            (inst, transition)
        };
        txn.commit().map_err(storage_err)?;
        Ok((updated, transition))
    }

    fn read_prefix_json<T: for<'de> Deserialize<'de>>(
        &self,
        def: TableDefinition<'static, &'static [u8], &'static [u8]>,
        instance_id: &str,
    ) -> Result<Vec<T>, GamePersistenceStoreError> {
        let read = self.db.begin_read().map_err(storage_err)?;
        let table = read.open_table(def).map_err(storage_err)?;
        let prefix = composite_prefix(instance_id);
        scan_prefix_json(&table, &prefix, &prefix)
    }

    /// List all audited [`PolicyTransitionRecord`]s for `instance_id` in
    /// ascending transition sequence order.
    pub fn policy_history(
        &self,
        instance_id: &str,
    ) -> Result<Vec<PolicyTransitionRecord>, GamePersistenceStoreError> {
        self.read_prefix_json(GP_POLICY_HISTORY, instance_id)
    }

    /// Atomically persist an epoch-fenced, sequence-fenced auto-save checkpoint
    /// and its BLAKE3 content-addressed payload bytes.
    ///
    /// Fails closed with ZERO state mutation if `payload` is empty or exceeds
    /// [`id_core::game_persistence::MAX_AUTOSAVE_PAYLOAD_BYTES`], if
    /// `write_lease_epoch < instance.write_lease_epoch` (`StaleWriteEpoch`), if
    /// `expected_seq <= instance.latest_autosave_seq` (`StaleCheckpointSeq`),
    /// or if `tick` / `now_mono_ms` regresses below the prior checkpoint.
    pub fn put_autosave(
        &self,
        instance_id: &str,
        tick: u64,
        schema_version: u32,
        write_lease_epoch: u64,
        payload: &[u8],
        milestone: bool,
        now_mono_ms: u64,
        expected_seq: Option<u64>,
    ) -> Result<AutoSaveWriteOutcome, GamePersistenceStoreError> {
        validate_autosave_payload(payload)?;
        let state_blake3 = *blake3::hash(payload).as_bytes();
        let txn = self.db.begin_write().map_err(storage_err)?;
        let outcome = {
            let mut instances = txn.open_table(GP_INSTANCES).map_err(storage_err)?;
            let raw_inst = instances
                .get(instance_id)
                .map_err(storage_err)?
                .map(|g| g.value().to_vec())
                .ok_or_else(|| {
                    GamePersistenceStoreError::InstanceNotFound(instance_id.to_owned())
                })?;
            let mut inst: InstanceRecord = serde_json::from_slice(&raw_inst)?;
            if write_lease_epoch < inst.write_lease_epoch {
                return Err(GamePersistenceError::StaleWriteEpoch {
                    presented: write_lease_epoch,
                    active: inst.write_lease_epoch,
                }
                .into());
            }

            let mut autosaves = txn.open_table(GP_AUTOSAVES).map_err(storage_err)?;
            let prefix = composite_prefix(instance_id);
            let mut existing: Vec<AutoSaveCheckpoint> =
                scan_prefix_json(&autosaves, &prefix, &prefix)?;

            let prior = existing.last();
            let latest_seq = inst.latest_autosave_seq.max(prior.map_or(0, |p| p.seq));
            let next_seq = match expected_seq {
                Some(seq) => {
                    if seq <= latest_seq {
                        return Err(GamePersistenceError::StaleCheckpointSeq {
                            presented: seq,
                            latest: latest_seq,
                        }
                        .into());
                    }
                    seq
                }
                None => latest_seq.saturating_add(1),
            };

            let checkpoint = AutoSaveCheckpoint {
                instance_id: instance_id.to_owned(),
                app_id: inst.app_id.clone(),
                seq: next_seq,
                tick,
                schema_version,
                state_blake3,
                prev_checkpoint_blake3: prior.map(AutoSaveCheckpoint::checkpoint_digest),
                write_lease_epoch,
                saved_at_mono_ms: now_mono_ms,
                payload_blob_id: state_blake3,
                milestone,
            };
            checkpoint.validate_next(prior)?;

            // Write payload blob and checkpoint record.
            put_blob_in_txn(&txn, &state_blake3, payload)?;
            insert_composite_json(&mut autosaves, instance_id, checkpoint.seq, &checkpoint)?;
            existing.push(checkpoint.clone());

            // Apply rolling pruning ONLY for AutoSaved (never PinnedPermanent with preserve_all_checkpoints).
            let mut pruned = Vec::new();
            if let InstancePersistencePolicy::AutoSaved {
                keep_latest_checkpoints,
                ..
            } = &inst.policy
            {
                let keep = (*keep_latest_checkpoints as usize).max(1);
                let non_milestone_indices: Vec<usize> = existing
                    .iter()
                    .enumerate()
                    .filter_map(|(i, cp)| (!cp.milestone).then_some(i))
                    .collect();
                if non_milestone_indices.len() > keep {
                    let drop_count = non_milestone_indices.len() - keep;
                    for &drop_idx in &non_milestone_indices[..drop_count] {
                        let old = existing[drop_idx].clone();
                        let old_key = composite_key(instance_id, old.seq);
                        let _ = autosaves.remove(old_key.as_slice()).map_err(storage_err)?;
                        pruned.push(old);
                    }
                }
            }

            inst.latest_autosave_seq = checkpoint.seq;
            inst.write_lease_epoch = write_lease_epoch;
            inst.updated_at_mono_ms = inst.updated_at_mono_ms.max(now_mono_ms);
            let updated_inst_bytes = serde_json::to_vec(&inst)?;
            instances
                .insert(instance_id, updated_inst_bytes.as_slice())
                .map_err(storage_err)?;

            let retained_count = existing.len().saturating_sub(pruned.len());
            AutoSaveWriteOutcome {
                checkpoint,
                retained_count,
                pruned_checkpoints: pruned,
            }
        };
        txn.commit().map_err(storage_err)?;
        Ok(outcome)
    }

    /// Return the latest retained [`AutoSaveCheckpoint`] and its BLAKE3-verified
    /// payload bytes for `instance_id`, if any.
    pub fn latest_autosave(
        &self,
        instance_id: &str,
    ) -> Result<Option<(AutoSaveCheckpoint, Vec<u8>)>, GamePersistenceStoreError> {
        let all = self.list_autosaves(instance_id)?;
        let Some(latest) = all.into_iter().last() else {
            return Ok(None);
        };
        let payload = self
            .get_blob_verified(&latest.payload_blob_id)?
            .ok_or_else(|| GamePersistenceStoreError::CorruptBlob {
                expected: hex::encode(latest.payload_blob_id),
                actual: "missing".into(),
            })?;
        Ok(Some((latest, payload)))
    }

    /// List all retained [`AutoSaveCheckpoint`]s for `instance_id` in ascending
    /// sequence order.
    pub fn list_autosaves(
        &self,
        instance_id: &str,
    ) -> Result<Vec<AutoSaveCheckpoint>, GamePersistenceStoreError> {
        self.read_prefix_json(GP_AUTOSAVES, instance_id)
    }

    /// Initialize an immutable [`ReplayHeader`] for `instance_id` alongside its
    /// optional initial state payload bytes (if supplied, verified against
    /// `header.initial_state_blake3` and persisted in `gp_blobs_v1`).
    pub fn init_replay(
        &self,
        header: &ReplayHeader,
        initial_state_bytes: Option<&[u8]>,
    ) -> Result<(), GamePersistenceStoreError> {
        header.validate()?;
        if let Some(bytes) = initial_state_bytes {
            let actual = *blake3::hash(bytes).as_bytes();
            if actual != header.initial_state_blake3 {
                return Err(GamePersistenceStoreError::CorruptBlob {
                    expected: hex::encode(header.initial_state_blake3),
                    actual: hex::encode(actual),
                });
            }
        }
        let header_bytes = serde_json::to_vec(header)?;
        let txn = self.db.begin_write().map_err(storage_err)?;
        {
            let mut headers = txn.open_table(GP_REPLAY_HEADERS).map_err(storage_err)?;
            if let Some(existing) = headers
                .get(header.instance_id.as_str())
                .map_err(storage_err)?
            {
                let prev: ReplayHeader = serde_json::from_slice(existing.value())?;
                if prev == *header {
                    return Ok(());
                }
                return Err(GamePersistenceStoreError::ReplayAlreadyInitialized(
                    header.instance_id.clone(),
                ));
            }
            headers
                .insert(header.instance_id.as_str(), header_bytes.as_slice())
                .map_err(storage_err)?;
            if let Some(bytes) = initial_state_bytes {
                put_blob_in_txn(&txn, &header.initial_state_blake3, bytes)?;
            }
        }
        txn.commit().map_err(storage_err)?;
        Ok(())
    }

    /// Retrieve the [`ReplayHeader`] for `instance_id`, if initialized.
    pub fn get_replay_header(
        &self,
        instance_id: &str,
    ) -> Result<Option<ReplayHeader>, GamePersistenceStoreError> {
        let read = self.db.begin_read().map_err(storage_err)?;
        let headers = read.open_table(GP_REPLAY_HEADERS).map_err(storage_err)?;
        let Some(guard) = headers.get(instance_id).map_err(storage_err)? else {
            return Ok(None);
        };
        Ok(Some(serde_json::from_slice(guard.value())?))
    }

    /// Append one deterministic [`ReplayFrame`] (and optional keyframe payload
    /// bytes) to `instance_id`'s replay tape atomically.
    ///
    /// Enforces contiguous `0..N` sequence numbering, monotonic tick and
    /// monotonic timestamp progression, and keyframe BLAKE3 digest parity.
    pub fn append_replay_frame(
        &self,
        instance_id: &str,
        frame: ReplayFrame,
        keyframe_payload: Option<&[u8]>,
    ) -> Result<ReplayFrame, GamePersistenceStoreError> {
        validate_identifier("actor_id", &frame.actor_id)?;
        if let Some(bytes) = keyframe_payload {
            let digest = *blake3::hash(bytes).as_bytes();
            if digest != frame.post_state_blake3 || frame.keyframe_blob_id != Some(digest) {
                return Err(
                    GamePersistenceError::ReplayKeyframeDigestMismatch { seq: frame.seq }.into(),
                );
            }
        } else if let Some(kf_id) = frame.keyframe_blob_id {
            // Require exact digest parity with post_state_blake3 AND verified stored blob.
            if kf_id != frame.post_state_blake3 || self.get_blob_verified(&kf_id)?.is_none() {
                return Err(
                    GamePersistenceError::ReplayKeyframeDigestMismatch { seq: frame.seq }.into(),
                );
            }
        }

        let txn = self.db.begin_write().map_err(storage_err)?;
        {
            let header = read_header_in_txn(&txn, instance_id)?;
            let mut frames = txn.open_table(GP_REPLAY_FRAMES).map_err(storage_err)?;
            let prefix = composite_prefix(instance_id);
            let existing_frames: Vec<ReplayFrame> = scan_prefix_json(&frames, &prefix, &prefix)?;
            let count = existing_frames.len() as u64;
            let last_frame = existing_frames.last().cloned();

            if frame.seq < count {
                return Err(GamePersistenceError::ReplayDuplicateOrFork {
                    kind: "frame",
                    seq: frame.seq,
                }
                .into());
            }
            if frame.seq > count {
                return Err(GamePersistenceError::ReplaySequenceGap {
                    expected: count,
                    found: frame.seq,
                }
                .into());
            }
            let min_ts = last_frame
                .as_ref()
                .map_or(header.started_at_mono_ms, |f| f.recorded_at_mono_ms);
            if frame.recorded_at_mono_ms < min_ts {
                return Err(GamePersistenceError::ReplayNonMonotonic {
                    seq: frame.seq,
                    field: "recorded_at_mono_ms",
                }
                .into());
            }
            if let Some(prev) = &last_frame
                && frame.tick < prev.tick
            {
                return Err(GamePersistenceError::ReplayNonMonotonic {
                    seq: frame.seq,
                    field: "tick",
                }
                .into());
            }

            if let Some(bytes) = keyframe_payload {
                put_blob_in_txn(&txn, &frame.post_state_blake3, bytes)?;
            }
            insert_composite_json(&mut frames, instance_id, frame.seq, &frame)?;
        }
        txn.commit().map_err(storage_err)?;
        Ok(frame)
    }

    /// Seal all unsealed frames of `instance_id` into the next contiguous
    /// [`ReplaySegmentSummary`] with a deterministic BLAKE3 segment root.
    pub fn seal_replay_segment(
        &self,
        instance_id: &str,
        audit_blob_bytes: Option<&[u8]>,
    ) -> Result<ReplaySegmentSummary, GamePersistenceStoreError> {
        let txn = self.db.begin_write().map_err(storage_err)?;
        let summary = {
            let header = read_header_in_txn(&txn, instance_id)?;

            let prefix = composite_prefix(instance_id);
            let mut segments = txn.open_table(GP_REPLAY_SEGMENTS).map_err(storage_err)?;
            let existing_segs: Vec<ReplaySegmentSummary> =
                scan_prefix_json(&segments, &prefix, &prefix)?;

            let next_seg_seq = existing_segs.len() as u64;
            let prev_root = existing_segs.last().map(|s| s.segment_root);
            let start_frame_seq = existing_segs
                .last()
                .map_or(0, |s| s.last_frame_seq.saturating_add(1));

            let frames_table = txn.open_table(GP_REPLAY_FRAMES).map_err(storage_err)?;
            let start_key = composite_key(instance_id, start_frame_seq);
            let unsealed: Vec<ReplayFrame> = scan_prefix_json(&frames_table, &start_key, &prefix)?;
            let (Some(first_f), Some(last_f)) = (unsealed.first(), unsealed.last()) else {
                return Err(GamePersistenceStoreError::NoUnsealedFrames(
                    instance_id.to_owned(),
                ));
            };

            let audit_blob_id = if let Some(bytes) = audit_blob_bytes {
                let digest = *blake3::hash(bytes).as_bytes();
                put_blob_in_txn(&txn, &digest, bytes)?;
                Some(digest)
            } else {
                None
            };

            let segment_root =
                compute_replay_segment_root(&header, next_seg_seq, prev_root, &unsealed);
            let summary = ReplaySegmentSummary {
                segment_seq: next_seg_seq,
                first_frame_seq: first_f.seq,
                last_frame_seq: last_f.seq,
                frame_count: unsealed.len() as u64,
                start_mono_ms: first_f.recorded_at_mono_ms,
                end_mono_ms: last_f.recorded_at_mono_ms,
                prev_segment_root: prev_root,
                segment_root,
                audit_blob_id,
            };
            insert_composite_json(&mut segments, instance_id, next_seg_seq, &summary)?;
            summary
        };
        txn.commit().map_err(storage_err)?;
        Ok(summary)
    }

    /// List all replay frames for `instance_id` in ascending `seq` order.
    pub fn list_replay_frames(
        &self,
        instance_id: &str,
    ) -> Result<Vec<ReplayFrame>, GamePersistenceStoreError> {
        self.read_prefix_json(GP_REPLAY_FRAMES, instance_id)
    }

    /// List all sealed replay segments for `instance_id` in ascending
    /// `segment_seq` order.
    pub fn list_replay_segments(
        &self,
        instance_id: &str,
    ) -> Result<Vec<ReplaySegmentSummary>, GamePersistenceStoreError> {
        self.read_prefix_json(GP_REPLAY_SEGMENTS, instance_id)
    }

    /// Verify the complete replay tape (header, contiguous frames, keyframe
    /// BLAKE3 blobs, and sealed segment roots) for `instance_id`.
    pub fn verify_replay(
        &self,
        instance_id: &str,
    ) -> Result<ReplayVerificationReport, GamePersistenceStoreError> {
        let header = self.get_replay_header(instance_id)?.ok_or_else(|| {
            GamePersistenceStoreError::ReplayNotInitialized(instance_id.to_owned())
        })?;
        let frames = self.list_replay_frames(instance_id)?;
        let segments = self.list_replay_segments(instance_id)?;
        let report = verify_replay_tape(&header, &frames, &segments, |digest| {
            self.get_blob_verified(&digest).ok().flatten()
        })?;
        Ok(report)
    }

    /// Plan a deterministic seek to `target_seq` on `instance_id`'s replay tape.
    pub fn seek_replay_by_seq(
        &self,
        instance_id: &str,
        target_seq: u64,
    ) -> Result<ReplaySeekPlan, GamePersistenceStoreError> {
        let frames = self.list_replay_frames(instance_id)?;
        Ok(plan_replay_seek_by_seq(&frames, target_seq)?)
    }

    /// Plan a deterministic seek to `target_tick` on `instance_id`'s replay tape.
    pub fn seek_replay_by_tick(
        &self,
        instance_id: &str,
        target_tick: u64,
    ) -> Result<ReplaySeekPlan, GamePersistenceStoreError> {
        let frames = self.list_replay_frames(instance_id)?;
        Ok(plan_replay_seek_by_tick(&frames, target_tick)?)
    }

    /// Export the sealed replay segments of `instance_id` as a chain of
    /// [`CheckpointEvent`]s directly verifiable by [`crate::session_replay::replay_session`].
    pub fn export_session_checkpoint_events(
        &self,
        instance_id: &str,
        owner_key: &SigningKey,
    ) -> Result<Vec<CheckpointEvent>, GamePersistenceStoreError> {
        let header = self.get_replay_header(instance_id)?.ok_or_else(|| {
            GamePersistenceStoreError::ReplayNotInitialized(instance_id.to_owned())
        })?;
        let segments = self.list_replay_segments(instance_id)?;
        let header_digest = header.header_digest();
        let owner_vk = owner_key.verifying_key();

        let purpose = format!("replay:{}:{}", header.app_id, header.instance_id);
        let session_header = SessionHeader {
            session_id: Hash::from_bytes(header_digest),
            purpose,
            participants: vec![owner_vk],
            started_ms: header.started_at_mono_ms,
            nonce: Hash::digest(header.initial_seed.to_le_bytes()),
            mac_key_commitment: Hash::from_bytes(header.initial_state_blake3),
            mac_scope: MacScope::Shared,
        };

        let mut events = Vec::with_capacity(segments.len());
        let mut prev_event_id: Option<Hash> = None;
        for seg in &segments {
            let mut id_hasher = blake3::Hasher::new();
            id_hasher.update(b"developing-today/id/replay-checkpoint-event/v1\0");
            id_hasher.update(&header_digest);
            id_hasher.update(&seg.segment_seq.to_le_bytes());
            id_hasher.update(&seg.segment_root);
            let event_id = Hash::from_bytes(*id_hasher.finalize().as_bytes());

            let checkpoint = SessionCheckpoint {
                header: session_header.clone(),
                segment: SegmentCheckpoint {
                    segment_seq: seg.segment_seq,
                    prev_checkpoint: prev_event_id,
                    root: Hash::from_bytes(seg.segment_root),
                    event_count: seg.frame_count,
                    start_ms: seg.start_mono_ms,
                    end_ms: seg.end_mono_ms,
                    audit_blob: seg.audit_blob_id.map(Hash::from_bytes),
                },
            };
            events.push(CheckpointEvent {
                event_id,
                author: owner_vk,
                checkpoint,
            });
            prev_event_id = Some(event_id);
        }
        Ok(events)
    }

    /// Retrieve raw payload bytes from `gp_blobs_v1`, re-verifying the exact
    /// BLAKE3-256 digest on every read and failing closed with
    /// [`GamePersistenceStoreError::CorruptBlob`] if tampered.
    pub fn get_blob_verified(
        &self,
        digest: &[u8; 32],
    ) -> Result<Option<Vec<u8>>, GamePersistenceStoreError> {
        let read = self.db.begin_read().map_err(storage_err)?;
        let blobs = read.open_table(GP_BLOBS).map_err(storage_err)?;
        let Some(guard) = blobs.get(digest.as_slice()).map_err(storage_err)? else {
            return Ok(None);
        };
        let bytes = guard.value().to_vec();
        let actual = *blake3::hash(&bytes).as_bytes();
        if actual != *digest {
            return Err(GamePersistenceStoreError::CorruptBlob {
                expected: hex::encode(digest),
                actual: hex::encode(actual),
            });
        }
        Ok(Some(bytes))
    }

    /// Store raw content-addressed bytes in `gp_blobs_v1` and return their
    /// 32-byte BLAKE3-256 digest.
    pub fn put_blob(&self, bytes: &[u8]) -> Result<[u8; 32], GamePersistenceStoreError> {
        let digest = *blake3::hash(bytes).as_bytes();
        let txn = self.db.begin_write().map_err(storage_err)?;
        put_blob_in_txn(&txn, &digest, bytes)?;
        txn.commit().map_err(storage_err)?;
        Ok(digest)
    }

    /// Export the complete state of this store as a deterministic
    /// [`GamePersistenceSnapshot`] (verifying every blob's BLAKE3 digest).
    pub fn export_snapshot(&self) -> Result<GamePersistenceSnapshot, GamePersistenceStoreError> {
        let instances = self.list_instances()?;
        let mut policy_history = BTreeMap::new();
        let mut autosaves = BTreeMap::new();
        let mut replay_headers = BTreeMap::new();
        let mut replay_frames = BTreeMap::new();
        let mut replay_segments = BTreeMap::new();

        for inst in &instances {
            let hist = self.policy_history(&inst.instance_id)?;
            if !hist.is_empty() {
                policy_history.insert(inst.instance_id.clone(), hist);
            }
            let cps = self.list_autosaves(&inst.instance_id)?;
            if !cps.is_empty() {
                autosaves.insert(inst.instance_id.clone(), cps);
            }
            if let Some(hdr) = self.get_replay_header(&inst.instance_id)? {
                replay_headers.insert(inst.instance_id.clone(), hdr);
            }
            let frames = self.list_replay_frames(&inst.instance_id)?;
            if !frames.is_empty() {
                replay_frames.insert(inst.instance_id.clone(), frames);
            }
            let segs = self.list_replay_segments(&inst.instance_id)?;
            if !segs.is_empty() {
                replay_segments.insert(inst.instance_id.clone(), segs);
            }
        }

        let read = self.db.begin_read().map_err(storage_err)?;
        let blobs_table = read.open_table(GP_BLOBS).map_err(storage_err)?;
        let mut blobs_hex = BTreeMap::new();
        for entry in blobs_table.iter().map_err(storage_err)? {
            let (k, v) = entry.map_err(storage_err)?;
            let digest = <[u8; 32]>::try_from(k.value())
                .map_err(|_err| storage_err("invalid blob key length"))?;
            let bytes = v.value().to_vec();
            let actual = *blake3::hash(&bytes).as_bytes();
            if actual != digest {
                return Err(GamePersistenceStoreError::CorruptBlob {
                    expected: hex::encode(digest),
                    actual: hex::encode(actual),
                });
            }
            blobs_hex.insert(hex::encode(digest), bytes);
        }

        Ok(GamePersistenceSnapshot {
            instances,
            policy_history,
            autosaves,
            replay_headers,
            replay_frames,
            replay_segments,
            blobs_hex,
        })
    }

    /// Replace this store's tables atomically from a verified
    /// [`GamePersistenceSnapshot`]. Rejects any corrupt blob digest fail-closed.
    pub fn import_snapshot(
        &self,
        snapshot: &GamePersistenceSnapshot,
    ) -> Result<(), GamePersistenceStoreError> {
        let mut decoded_blobs: Vec<([u8; 32], &[u8])> =
            Vec::with_capacity(snapshot.blobs_hex.len());
        for (hex_key, bytes) in &snapshot.blobs_hex {
            let key_vec = hex::decode(hex_key).map_err(storage_err)?;
            let digest = <[u8; 32]>::try_from(key_vec.as_slice())
                .map_err(|_err| storage_err("invalid hex digest length in snapshot"))?;
            let actual = *blake3::hash(bytes).as_bytes();
            if actual != digest {
                return Err(GamePersistenceStoreError::CorruptBlob {
                    expected: hex_key.clone(),
                    actual: hex::encode(actual),
                });
            }
            decoded_blobs.push((digest, bytes.as_slice()));
        }

        let txn = self.db.begin_write().map_err(storage_err)?;
        {
            // Atomically clear all existing rows before inserting snapshot data so stale rows
            // cannot survive a restore/import.
            let _ = txn.delete_table(GP_INSTANCES).map_err(storage_err)?;
            let _ = txn.delete_table(GP_POLICY_HISTORY).map_err(storage_err)?;
            let _ = txn.delete_table(GP_AUTOSAVES).map_err(storage_err)?;
            let _ = txn.delete_table(GP_REPLAY_HEADERS).map_err(storage_err)?;
            let _ = txn.delete_table(GP_REPLAY_FRAMES).map_err(storage_err)?;
            let _ = txn.delete_table(GP_REPLAY_SEGMENTS).map_err(storage_err)?;
            let _ = txn.delete_table(GP_BLOBS).map_err(storage_err)?;

            let mut instances = txn.open_table(GP_INSTANCES).map_err(storage_err)?;
            for inst in &snapshot.instances {
                let bytes = serde_json::to_vec(inst)?;
                instances
                    .insert(inst.instance_id.as_str(), bytes.as_slice())
                    .map_err(storage_err)?;
            }

            let mut history = txn.open_table(GP_POLICY_HISTORY).map_err(storage_err)?;
            for (inst_id, records) in &snapshot.policy_history {
                for rec in records {
                    insert_composite_json(&mut history, inst_id, rec.seq, rec)?;
                }
            }
            let mut autosaves = txn.open_table(GP_AUTOSAVES).map_err(storage_err)?;
            for (inst_id, cps) in &snapshot.autosaves {
                for cp in cps {
                    insert_composite_json(&mut autosaves, inst_id, cp.seq, cp)?;
                }
            }
            let mut headers = txn.open_table(GP_REPLAY_HEADERS).map_err(storage_err)?;
            for (inst_id, hdr) in &snapshot.replay_headers {
                let bytes = serde_json::to_vec(hdr)?;
                headers
                    .insert(inst_id.as_str(), bytes.as_slice())
                    .map_err(storage_err)?;
            }
            let mut frames = txn.open_table(GP_REPLAY_FRAMES).map_err(storage_err)?;
            for (inst_id, list) in &snapshot.replay_frames {
                for f in list {
                    insert_composite_json(&mut frames, inst_id, f.seq, f)?;
                }
            }
            let mut segments = txn.open_table(GP_REPLAY_SEGMENTS).map_err(storage_err)?;
            for (inst_id, list) in &snapshot.replay_segments {
                for seg in list {
                    insert_composite_json(&mut segments, inst_id, seg.segment_seq, seg)?;
                }
            }
            let mut blobs = txn.open_table(GP_BLOBS).map_err(storage_err)?;
            for (digest, bytes) in decoded_blobs {
                blobs
                    .insert(digest.as_slice(), bytes)
                    .map_err(storage_err)?;
            }
        }
        txn.commit().map_err(storage_err)?;
        Ok(())
    }
}
