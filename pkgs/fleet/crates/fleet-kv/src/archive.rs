//! The survival archive (#13316 acceptance 3, design §1 and §7).
//!
//! A checkpoint uploads one full-identity partition's dirty set (every key
//! with a pending sweep intent, at its newest pending version) to the
//! central archive tables, replacing that partition's earlier checkpoint in
//! one transaction. Inline payloads up to the effective threshold are
//! archived as bytes. A value over it, or a working file, is archived as a
//! reference to a published blob (#13318, design §1) when the host has the
//! upload door and the namespace has a blob placement: the checkpoint
//! uploads the bytes first, and the archive row takes its content id from
//! the published `kv_blobs` row, so a reference to bytes central never
//! published fails the whole checkpoint. While the checkpoint holds it, the
//! reference is a GC root (design §10). Without the door or a placement the
//! value is recorded as `unprotected` and reported as
//! `protection_unavailable_needs_phase3`.
//!
//! The 15-minute interval is an online successful-checkpoint target, not a
//! recovery point: with no network, or with the disk destroyed before the
//! next checkpoint, unarchived writes are lost without bound, and
//! [`Checkpoint::protection_gap`] says so plainly.
//!
//! Restore adopts the archived rows into a store as new local writes, so
//! they sweep through the ordinary CAS path. A key the store already has
//! history for keeps its local rows (the returning-host case): its own
//! intents merge through CAS, and the archived row is reported as kept.

use std::collections::BTreeMap;

use rusqlite::{OptionalExtension, params};

use crate::blob::{self, KvBlobRefV1, Partition};
use crate::blob_read::ArchiveBlobReader;
use crate::central::{
    self, Address, CentralError, DEFAULT_BLOB_THRESHOLD, Pipeline, Statement, Value,
};
use crate::sweep::{BlobPlane, SweepError, host_incarnation, upload_value};
use crate::sync::{Lookup, lookup};
use crate::{Identity, KvError, LocalStore, signed, sql, unsigned};

/// The online successful-checkpoint target (design §1): 15 minutes.
pub const CHECKPOINT_TARGET_MS: i64 = 15 * 60 * 1000;

/// What a key over the archive threshold is reported as when the archive
/// could not upload it (no upload door, or no blob placement).
pub const PROTECTION_UNAVAILABLE: &str = "protection_unavailable_needs_phase3";

/// What restore reports for an archived blob reference when it runs
/// with no read door: the bytes are published and rooted, and reading
/// them back needs the door to mint a capability from the archive
/// reference (#18773). A restore that runs with a door but is refused
/// reports the refusal's own code instead (see [`Restored::blob_refused`]).
pub const BLOB_RESTORE_PENDING: &str = "archive_blob_restore_needs_read_door";

/// Version 8 records each partition's last successful checkpoint.
pub(crate) fn migrate_to_v8(tx: &rusqlite::Transaction<'_>) -> Result<(), KvError> {
    tx.execute_batch(
        "CREATE TABLE IF NOT EXISTS kv_archive_local (
             owner_user_id TEXT NOT NULL,
             context_id TEXT NOT NULL,
             partition_id TEXT NOT NULL,
             checkpoint_at_ms INTEGER NOT NULL,
             archived INTEGER NOT NULL,
             unprotected INTEGER NOT NULL,
             PRIMARY KEY (owner_user_id, context_id, partition_id)
         ) WITHOUT ROWID;",
    )
    .map_err(sql)
}

#[derive(Debug)]
pub enum ArchiveError {
    Local(KvError),
    Central(CentralError),
    /// The store already has rows for every archived key: nothing adopted.
    Malformed(&'static str),
}

impl ArchiveError {
    pub fn code(&self) -> &'static str {
        match self {
            Self::Local(error) => error.code(),
            Self::Central(error) => error.code(),
            Self::Malformed(code) => code,
        }
    }

    pub fn is_unavailable(&self) -> bool {
        matches!(self, Self::Central(CentralError::Unavailable(_)))
    }
}

impl std::fmt::Display for ArchiveError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Local(error) => write!(f, "{error}"),
            Self::Central(error) => write!(f, "{error}"),
            Self::Malformed(code) => write!(f, "{code}"),
        }
    }
}

impl std::error::Error for ArchiveError {}

impl From<KvError> for ArchiveError {
    fn from(error: KvError) -> Self {
        Self::Local(error)
    }
}

impl From<CentralError> for ArchiveError {
    fn from(error: CentralError) -> Self {
        Self::Central(error)
    }
}

impl From<SweepError> for ArchiveError {
    fn from(error: SweepError) -> Self {
        match error {
            SweepError::Local(error) => Self::Local(error),
            SweepError::Central(error) => Self::Central(error),
        }
    }
}

/// One key of a dirty set, as the archive holds it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ArchivedKey {
    pub namespace: String,
    pub key: String,
    pub version: u64,
    pub state: ArchivedState,
    /// The scope the key's blob was uploaded under (the archive row's
    /// `blob_scope_id`): set only for [`ArchivedState::Blob`] rows the
    /// archive read back. A checkpoint's own keys carry `None`; the
    /// values were computed for their insert, not read back.
    pub blob_scope_id: Option<String>,
    /// The registry of that scope (the row's `blob_registry_id`).
    pub blob_registry_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ArchivedState {
    Live(Vec<u8>),
    Tombstone,
    /// Over the effective threshold, or a working file: uploaded to the
    /// blob door and archived as this published reference.
    Blob(KvBlobRefV1),
    /// Over the effective threshold, or a working file, with no upload door
    /// or blob placement: no bytes were uploaded.
    Unprotected,
}

impl ArchivedState {
    fn as_str(&self) -> &'static str {
        match self {
            Self::Live(_) => "live",
            Self::Tombstone => "tombstone",
            Self::Blob(_) => "blob",
            Self::Unprotected => "unprotected",
        }
    }
}

/// What one checkpoint uploaded.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Checkpoint {
    /// Every key of the dirty set, archived or recorded as unprotected.
    pub keys: Vec<ArchivedKey>,
    pub at_ms: i64,
}

impl Checkpoint {
    pub fn archived(&self) -> usize {
        self.keys
            .iter()
            .filter(|key| key.state != ArchivedState::Unprotected)
            .count()
    }

    /// Keys whose bytes the archive does not hold.
    pub fn unprotected(&self) -> impl Iterator<Item = &ArchivedKey> {
        self.keys
            .iter()
            .filter(|key| key.state == ArchivedState::Unprotected)
    }

    /// Keys archived as published blob references.
    pub fn blobs(&self) -> impl Iterator<Item = &ArchivedKey> {
        self.keys
            .iter()
            .filter(|key| matches!(key.state, ArchivedState::Blob(_)))
    }

    /// The plain statement of what this checkpoint does not protect.
    pub fn protection_gap(&self) -> String {
        format!(
            "archive is a {} min online target, not a recovery point: writes made after this \
             checkpoint, or while the primary is unreachable, are lost if this disk is",
            CHECKPOINT_TARGET_MS / 60_000
        )
    }
}

pub(crate) const ARCHIVE_CLEAR: &str = "DELETE FROM kv_archive
              WHERE owner_user_id = ?1 AND context_id = ?2 AND partition_id = ?3";

pub(crate) const ARCHIVE_INSERT: &str = "INSERT INTO kv_archive (
                      owner_user_id, context_id, partition_id, namespace, key, version,
                      state, value, host_incarnation, outbox_id, archived_at_ms)
                  VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)";

/// One archived blob reference. The content id comes from the published
/// `kv_blobs` row of the same partition, content and length: with none, it
/// is NULL, the row's CHECK fails, and the whole checkpoint rolls back.
pub(crate) const ARCHIVE_BLOB_INSERT: &str = "INSERT INTO kv_archive (
                      owner_user_id, context_id, partition_id, namespace, key, version,
                      state, value, host_incarnation, outbox_id, archived_at_ms,
                      blob_scope_id, blob_registry_id, blob_jurisdiction, blob_tier,
                      blob_content_id, blob_bytes_len, blob_locator)
                  VALUES (?1, ?2, ?3, ?4, ?5, ?6, 'blob', X'', ?7, ?8, ?9, ?10, ?11, ?12, ?13,
                      (SELECT blob.content_id FROM kv_blobs AS blob
                          WHERE blob.jurisdiction = ?12 AND blob.tier = ?13
                              AND blob.content_id = ?14 AND blob.bytes_len = ?15),
                      ?15, ?16)";

pub(crate) const CHECKPOINT_UPSERT: &str = "INSERT INTO kv_archive_checkpoints (
                  owner_user_id, context_id, partition_id, host_incarnation,
                  checkpoint_at_ms, archived, unprotected)
              VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
              ON CONFLICT (owner_user_id, context_id, partition_id) DO UPDATE SET
                  host_incarnation = excluded.host_incarnation,
                  checkpoint_at_ms = excluded.checkpoint_at_ms,
                  archived = excluded.archived,
                  unprotected = excluded.unprotected";

pub(crate) const CHECKPOINT_READ: &str = "SELECT checkpoint_at_ms FROM kv_archive_checkpoints
                  WHERE owner_user_id = ?1 AND context_id = ?2 AND partition_id = ?3";

pub(crate) const ARCHIVE_READ: &str = "SELECT namespace, key, version, state, value,
                      blob_jurisdiction, blob_tier, blob_content_id, blob_bytes_len, blob_locator,
                      blob_scope_id, blob_registry_id
                  FROM kv_archive
                  WHERE owner_user_id = ?1 AND context_id = ?2 AND partition_id = ?3
                  ORDER BY namespace, key";

/// The one archived blob reference under a scope, for the read door's
/// archive capability mint (#18773): the door runs this under the
/// caller's scope check and derives the reference from the row, so a
/// caller who merely holds a digest gets nothing. `state = 'blob'`
/// rows are the only ones with reference columns (the table's CHECK).
pub(crate) const ARCHIVE_BLOB_REFERENCE: &str =
    "SELECT blob_jurisdiction, blob_tier, blob_content_id, blob_bytes_len, blob_locator
                  FROM kv_archive
                  WHERE blob_scope_id = ?1 AND blob_registry_id = ?2
                    AND namespace = ?3 AND key = ?4 AND state = 'blob'";

struct Dirty {
    namespace: String,
    key: String,
    version: u64,
    outbox_id: i64,
    state: String,
    value: Vec<u8>,
    working: Option<crate::working::WorkingRef>,
}

/// The newest pending intent of each key of `identity`'s partition.
fn dirty_set(store: &LocalStore, identity: &Identity<'_>) -> Result<Vec<Dirty>, KvError> {
    let mut statement = store
        .connection
        .prepare(
            "SELECT outbox.namespace, outbox.key, outbox.version, outbox.id,
                    version.state, version.value, version.working_id, version.working_len
             FROM kv_outbox AS outbox
             JOIN kv_versions_local AS version
               ON version.owner_user_id = outbox.owner_user_id
              AND version.context_id = outbox.context_id
              AND version.partition_id = outbox.partition_id
              AND version.namespace = outbox.namespace
              AND version.key = outbox.key
              AND version.version = outbox.version
             WHERE outbox.owner_user_id = ?1 AND outbox.context_id = ?2
               AND outbox.partition_id = ?3 AND outbox.status = 'pending'
             ORDER BY outbox.id",
        )
        .map_err(sql)?;
    let rows = statement
        .query_map(
            params![
                identity.owner_user_id,
                identity.context_id,
                identity.partition_id
            ],
            |row| {
                Ok(Dirty {
                    namespace: row.get(0)?,
                    key: row.get(1)?,
                    version: unsigned(row.get(2)?),
                    outbox_id: row.get(3)?,
                    state: row.get(4)?,
                    value: row.get(5)?,
                    working: crate::working_ref(row.get(6)?, row.get(7)?),
                })
            },
        )
        .map_err(sql)?;
    // Later intents replace earlier ones: the archive holds each key once,
    // at its newest pending version.
    let mut newest: BTreeMap<(String, String), Dirty> = BTreeMap::new();
    for row in rows {
        let row = row.map_err(sql)?;
        newest.insert((row.namespace.clone(), row.key.clone()), row);
    }
    Ok(newest.into_values().collect())
}

/// `namespace`'s pulled definition, if this host has one.
fn definition(store: &LocalStore, namespace: &str) -> Result<Option<central::Namespace>, KvError> {
    Ok(match lookup(store, namespace)? {
        Lookup::Known(definition) => Some(definition),
        Lookup::NeverPulled | Lookup::Unknown => None,
    })
}

/// Uploads `identity`'s dirty set as its partition's new checkpoint, with
/// no blob door: values over the threshold and working files are recorded
/// as unprotected. See [`checkpoint_with_blobs`].
pub fn checkpoint(
    store: &LocalStore,
    identity: &Identity<'_>,
    primary: &dyn Pipeline,
    now_ms: i64,
) -> Result<Checkpoint, ArchiveError> {
    checkpoint_with_blobs(store, identity, primary, None, now_ms)
}

/// Uploads `identity`'s dirty set as its partition's new checkpoint.
/// An empty dirty set still checkpoints: it clears the partition's archive,
/// because everything in it has swept. With `blobs`, a value over its
/// namespace's threshold, or a working file, is uploaded to the door in the
/// namespace's blob placement and archived as the published reference; the
/// checkpoint fails if the door's reference is not published.
pub fn checkpoint_with_blobs(
    store: &LocalStore,
    identity: &Identity<'_>,
    primary: &dyn Pipeline,
    blobs: Option<&BlobPlane<'_>>,
    now_ms: i64,
) -> Result<Checkpoint, ArchiveError> {
    let incarnation = host_incarnation(store)?;
    let mut keys = Vec::new();
    let partition = [
        Value::Text(identity.owner_user_id.to_string()),
        Value::Text(identity.context_id.to_string()),
        Value::Text(identity.partition_id.to_string()),
    ];
    let mut statements = vec![Statement {
        sql: ARCHIVE_CLEAR.into(),
        args: partition.to_vec(),
    }];
    for dirty in dirty_set(store, identity)? {
        let definition = definition(store, &dirty.namespace)?;
        let threshold = definition
            .as_ref()
            .map_or(DEFAULT_BLOB_THRESHOLD, |definition| {
                definition.blob_threshold
            });
        let state = if dirty.state == "tombstone" {
            ArchivedState::Tombstone
        } else if dirty.working.is_some() || dirty.value.len() as u64 > threshold {
            match (blobs, &definition) {
                (Some(plane), Some(definition)) => match definition.placement.as_ref() {
                    Some(placement) => ArchivedState::Blob(upload_value(
                        store,
                        identity,
                        plane,
                        definition,
                        placement,
                        &dirty.namespace,
                        dirty.value,
                        dirty.working.as_ref(),
                    )?),
                    None => ArchivedState::Unprotected,
                },
                _ => ArchivedState::Unprotected,
            }
        } else {
            ArchivedState::Live(dirty.value)
        };
        let mut args = partition.to_vec();
        args.extend([
            Value::Text(dirty.namespace.clone()),
            Value::Text(dirty.key.clone()),
            Value::Integer(signed(dirty.version)),
        ]);
        let sql = match (&state, &definition) {
            (ArchivedState::Blob(reference), Some(definition)) => {
                args.extend([
                    Value::Text(incarnation.clone()),
                    Value::Integer(dirty.outbox_id),
                    Value::Integer(now_ms),
                    Value::Text(definition.scope_for(identity.owner_user_id, identity.context_id)),
                    Value::Text(definition.registry_id.clone()),
                    Value::Text(reference.partition.jurisdiction.clone()),
                    Value::Text(reference.partition.tier.clone()),
                    Value::Text(reference.digest.clone()),
                    Value::Integer(signed(reference.bytes_len)),
                    Value::Text(reference.locator.clone()),
                ]);
                ARCHIVE_BLOB_INSERT
            }
            _ => {
                let bytes = match &state {
                    ArchivedState::Live(value) => value.clone(),
                    _ => Vec::new(),
                };
                args.extend([
                    Value::Text(state.as_str().into()),
                    Value::Blob(bytes),
                    Value::Text(incarnation.clone()),
                    Value::Integer(dirty.outbox_id),
                    Value::Integer(now_ms),
                ]);
                ARCHIVE_INSERT
            }
        };
        statements.push(Statement {
            sql: sql.into(),
            args,
        });
        keys.push(ArchivedKey {
            namespace: dirty.namespace,
            key: dirty.key,
            version: dirty.version,
            state,
            blob_scope_id: None,
            blob_registry_id: None,
        });
    }
    let checkpoint = Checkpoint {
        keys,
        at_ms: now_ms,
    };
    let archived = checkpoint.archived() as i64;
    let unprotected = checkpoint.unprotected().count() as i64;
    let mut args = partition.to_vec();
    args.extend([
        Value::Text(incarnation),
        Value::Integer(now_ms),
        Value::Integer(archived),
        Value::Integer(unprotected),
    ]);
    statements.push(Statement {
        sql: CHECKPOINT_UPSERT.into(),
        args,
    });
    // Either the whole checkpoint lands or none of it does; the local
    // record moves only after the primary acknowledged it.
    primary.transaction(&statements)?;
    store
        .connection
        .execute(
            "INSERT INTO kv_archive_local (
                 owner_user_id, context_id, partition_id, checkpoint_at_ms, archived, unprotected)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)
             ON CONFLICT (owner_user_id, context_id, partition_id) DO UPDATE SET
                 checkpoint_at_ms = excluded.checkpoint_at_ms,
                 archived = excluded.archived,
                 unprotected = excluded.unprotected",
            params![
                identity.owner_user_id,
                identity.context_id,
                identity.partition_id,
                now_ms,
                archived,
                unprotected
            ],
        )
        .map_err(sql)?;
    Ok(checkpoint)
}

/// When this host last checkpointed `identity`'s partition.
pub fn last_checkpoint_ms(
    store: &LocalStore,
    identity: &Identity<'_>,
) -> Result<Option<i64>, KvError> {
    store
        .connection
        .query_row(
            "SELECT checkpoint_at_ms FROM kv_archive_local
             WHERE owner_user_id = ?1 AND context_id = ?2 AND partition_id = ?3",
            params![
                identity.owner_user_id,
                identity.context_id,
                identity.partition_id
            ],
            |row| row.get(0),
        )
        .optional()
        .map_err(sql)
}

/// Whether a checkpoint is due: the partition has unswept writes and its
/// last successful checkpoint is older than the target (or never was).
pub fn due(store: &LocalStore, identity: &Identity<'_>, now_ms: i64) -> Result<bool, KvError> {
    let pending: i64 = store
        .connection
        .query_row(
            "SELECT COUNT(*) FROM kv_outbox
             WHERE owner_user_id = ?1 AND context_id = ?2 AND partition_id = ?3
               AND status = 'pending'",
            params![
                identity.owner_user_id,
                identity.context_id,
                identity.partition_id
            ],
            |row| row.get(0),
        )
        .map_err(sql)?;
    if pending == 0 {
        return Ok(false);
    }
    Ok(match last_checkpoint_ms(store, identity)? {
        None => true,
        Some(at) => now_ms.saturating_sub(at) >= CHECKPOINT_TARGET_MS,
    })
}

/// The archived checkpoint of `identity`'s partition, if any.
pub fn fetch(
    primary: &dyn Pipeline,
    identity: &Identity<'_>,
) -> Result<Option<Checkpoint>, CentralError> {
    let partition = vec![
        Value::Text(identity.owner_user_id.to_string()),
        Value::Text(identity.context_id.to_string()),
        Value::Text(identity.partition_id.to_string()),
    ];
    let results = primary.transaction(&[
        Statement {
            sql: CHECKPOINT_READ.into(),
            args: partition.clone(),
        },
        Statement {
            sql: ARCHIVE_READ.into(),
            args: partition,
        },
    ])?;
    if results.len() != 2 {
        return Err(CentralError::Store(
            "archive read answered the wrong number of result sets".into(),
        ));
    }
    let mut results = results.into_iter();
    let Some(at_ms) = results
        .next()
        .and_then(|rows| rows.rows.into_iter().next())
        .and_then(|row| row.first().and_then(Value::as_i64))
    else {
        return Ok(None);
    };
    let mut keys = Vec::new();
    let mut seen_keys = std::collections::HashSet::new();
    for mut row in results.next().map(|rows| rows.rows).unwrap_or_default() {
        if row.len() < 10 {
            return Err(CentralError::Store(
                "archive row has too few columns".into(),
            ));
        }
        let namespace = central::string(&row[0]);
        let key = central::string(&row[1]);
        crate::validate_namespace(&namespace).map_err(|_| {
            CentralError::Store(format!("archive row has malformed namespace '{namespace}'"))
        })?;
        crate::validate_key(&key)
            .map_err(|_| CentralError::Store(format!("archive row has malformed key '{key}'")))?;
        if !seen_keys.insert((namespace.clone(), key.clone())) {
            return Err(CentralError::Store(format!(
                "archive returned duplicate key '{namespace}/{key}'"
            )));
        }
        let value = std::mem::replace(&mut row[4], Value::Null);
        let state = match row[3].as_str() {
            Some("live") => ArchivedState::Live(value.into_bytes().unwrap_or_default()),
            Some("tombstone") => ArchivedState::Tombstone,
            Some("blob") => {
                let jurisdiction = central::string(&row[5]);
                let tier = central::string(&row[6]);
                let digest = central::string(&row[7]);
                let locator = central::string(&row[9]);
                if jurisdiction.is_empty()
                    || tier.is_empty()
                    || digest.is_empty()
                    || locator.is_empty()
                {
                    return Err(CentralError::Store(format!(
                        "archive blob row '{namespace}/{key}' is missing required reference metadata"
                    )));
                }
                ArchivedState::Blob(KvBlobRefV1 {
                    digest,
                    bytes_len: central::unsigned(&row[8]),
                    partition: Partition::new(&jurisdiction, &tier),
                    locator,
                })
            }
            Some("unprotected") => ArchivedState::Unprotected,
            other => {
                return Err(CentralError::Store(format!(
                    "archive row '{namespace}/{key}' has unknown state {other:?}"
                )));
            }
        };
        let (blob_scope_id, blob_registry_id) =
            if matches!(state, ArchivedState::Blob(_)) && row.len() >= 12 {
                (
                    row[10]
                        .as_str()
                        .filter(|s| !s.is_empty())
                        .map(str::to_string),
                    row[11]
                        .as_str()
                        .filter(|s| !s.is_empty())
                        .map(str::to_string),
                )
            } else {
                (None, None)
            };
        keys.push(ArchivedKey {
            namespace,
            key,
            version: central::unsigned(&row[2]),
            state,
            blob_scope_id,
            blob_registry_id,
        });
    }
    Ok(Some(Checkpoint { keys, at_ms }))
}

/// What a restore did with each archived key.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Restored {
    /// Adopted as new local writes, queued to sweep.
    pub adopted: Vec<(String, String)>,
    /// The store already has history for these keys; its rows were kept.
    pub kept_local: Vec<(String, String)>,
    /// The archive holds no bytes for these (`protection_unavailable_needs_phase3`).
    pub unprotected: Vec<(String, String)>,
    /// The archive holds a published, rooted blob reference for these,
    /// and this restore ran with no read door
    /// (`archive_blob_restore_needs_read_door`).
    pub blob_pending: Vec<(String, String)>,
    /// The archive holds a blob reference for these and a read door
    /// was supplied, but the key was not adopted: the door refused
    /// the capability, or the streamed bytes failed verification
    /// against the reference. Each entry is (namespace, key, reason
    /// code) — the refusal's own code, not the generic pending code.
    pub blob_refused: Vec<(String, String, String)>,
    /// When the restored checkpoint was taken.
    pub checkpoint_at_ms: i64,
}

/// Restores `identity`'s archived checkpoint into `store`, with no
/// blob read door: archived blob references are reported as
/// [`Restored::blob_pending`]. See [`restore_with_blobs`].
pub fn restore(
    store: &LocalStore,
    identity: &Identity<'_>,
    primary: &dyn Pipeline,
) -> Result<Restored, ArchiveError> {
    restore_with_blobs(store, identity, primary, None)
}

/// Restores `identity`'s archived checkpoint into `store`. Refuses with
/// `archive_not_found` when the partition has none.
///
/// With `blobs`, a key archived as a blob reference is read back
/// through the door (#18773): the door is asked under the archive
/// row's own scope, the streamed bytes are verified against the
/// reference's length and digest, and only then adopted as a new
/// local write through [`LocalStore::set`], whose own staging makes
/// a large value a working file, not an inline row. A refusal or a
/// verification failure adopts nothing and is reported in
/// [`Restored::blob_refused`] with its reason.
pub fn restore_with_blobs(
    store: &LocalStore,
    identity: &Identity<'_>,
    primary: &dyn Pipeline,
    blobs: Option<&dyn ArchiveBlobReader>,
) -> Result<Restored, ArchiveError> {
    let Some(checkpoint) = fetch(primary, identity)? else {
        return Err(ArchiveError::Malformed("archive_not_found"));
    };
    let mut restored = Restored {
        checkpoint_at_ms: checkpoint.at_ms,
        ..Restored::default()
    };
    for archived in checkpoint.keys {
        let pair = (archived.namespace.clone(), archived.key.clone());
        if archived.state == ArchivedState::Unprotected {
            restored.unprotected.push(pair);
            continue;
        }
        if has_history(store, identity, &archived.namespace, &archived.key)? {
            restored.kept_local.push(pair);
            continue;
        }
        match archived.state {
            ArchivedState::Live(value) => {
                store.set(identity, &archived.namespace, &archived.key, &value)?;
            }
            ArchivedState::Tombstone => {
                store.delete(identity, &archived.namespace, &archived.key)?;
            }
            ArchivedState::Blob(reference) => {
                let Some(reader) = blobs else {
                    restored.blob_pending.push(pair);
                    continue;
                };
                let (Some(scope_id), Some(registry_id)) = (
                    archived.blob_scope_id.as_deref().filter(|s| !s.is_empty()),
                    archived
                        .blob_registry_id
                        .as_deref()
                        .filter(|s| !s.is_empty()),
                ) else {
                    restored.blob_refused.push((
                        pair.0,
                        pair.1,
                        "archive_blob_reference_unscoped".to_string(),
                    ));
                    continue;
                };
                // The door is asked under the archive row's own
                // scope, and it derives the reference from that row:
                // this address names the row, never a live head.
                let address = Address {
                    scope_id: scope_id.to_string(),
                    registry_id: registry_id.to_string(),
                    namespace: archived.namespace.clone(),
                    key: archived.key.clone(),
                };
                let read: Result<Vec<u8>, String> = (|| {
                    let mut stream = reader
                        .open_archive(&address, &reference)
                        .map_err(|error| error.code().to_string())?;
                    let mut bytes = Vec::new();
                    blob::verify_copy(&reference, &mut stream, &mut bytes)
                        .map_err(|error| error.code().to_string())?;
                    Ok(bytes)
                })();
                match read {
                    Ok(bytes) => {
                        store.set(identity, &archived.namespace, &archived.key, &bytes)?;
                    }
                    Err(code) => {
                        restored.blob_refused.push((pair.0, pair.1, code));
                        continue;
                    }
                }
            }
            ArchivedState::Unprotected => unreachable!("handled above"),
        }
        restored.adopted.push(pair);
    }
    Ok(restored)
}

fn has_history(
    store: &LocalStore,
    identity: &Identity<'_>,
    namespace: &str,
    key: &str,
) -> Result<bool, KvError> {
    let found: Option<i64> = store
        .connection
        .query_row(
            "SELECT 1 FROM kv_versions_local
             WHERE owner_user_id = ?1 AND context_id = ?2 AND partition_id = ?3
               AND namespace = ?4 AND key = ?5
             LIMIT 1",
            params![
                identity.owner_user_id,
                identity.context_id,
                identity.partition_id,
                namespace,
                key
            ],
            |row| row.get(0),
        )
        .optional()
        .map_err(sql)?;
    Ok(found.is_some())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::central::{Address, Namespace, SqlitePrimary, define_namespace};
    use crate::sweep::Sweeper;
    use crate::sync::{pull_namespaces, sync};
    use std::time::Duration;

    fn primary() -> SqlitePrimary {
        let primary = SqlitePrimary::in_memory().unwrap();
        define_namespace(&primary, &Namespace::shared("status", "fleet-status")).unwrap();
        let mut small = Namespace::shared("small", "fleet-small");
        small.blob_threshold = 4;
        define_namespace(&primary, &small).unwrap();
        primary
    }

    fn me() -> Identity<'static> {
        Identity::new("user-1", "ctx-1", "session-1")
    }

    #[test]
    fn central_archive_checkpoints_the_dirty_set_inline_only() {
        let primary = primary();
        let store = LocalStore::in_memory().unwrap();
        pull_namespaces(&store, &primary).unwrap();
        store.set(&me(), "status", "a", b"one").unwrap();
        store.set(&me(), "status", "a", b"two").unwrap();
        store.set(&me(), "small", "big", b"too large").unwrap();
        store.set(&me(), "small", "tiny", b"ok").unwrap();
        store.delete(&me(), "status", "gone").unwrap();
        let checkpoint = checkpoint(&store, &me(), &primary, 1_000).unwrap();
        assert_eq!(checkpoint.archived(), 3);
        let unprotected: Vec<_> = checkpoint
            .unprotected()
            .map(|key| key.key.as_str())
            .collect();
        assert_eq!(unprotected, ["big"]);
        let fetched = fetch(&primary, &me()).unwrap().expect("archived");
        assert_eq!(fetched.at_ms, 1_000);
        let a = fetched.keys.iter().find(|key| key.key == "a").unwrap();
        assert_eq!(a.state, ArchivedState::Live(b"two".to_vec()));
        assert_eq!(a.version, 2);
        let big = fetched.keys.iter().find(|key| key.key == "big").unwrap();
        // No bytes over the threshold ever reach the archive.
        assert_eq!(big.state, ArchivedState::Unprotected);
        assert!(
            fetched
                .keys
                .iter()
                .any(|key| key.key == "gone" && key.state == ArchivedState::Tombstone)
        );
        assert!(checkpoint.protection_gap().contains("not a recovery point"));
    }

    #[test]
    fn central_archive_checkpoint_shrinks_after_sweep_and_is_due_on_target() {
        let primary = primary();
        let store = LocalStore::in_memory().unwrap();
        store.set(&me(), "status", "a", b"one").unwrap();
        assert!(due(&store, &me(), 0).unwrap());
        checkpoint(&store, &me(), &primary, 0).unwrap();
        assert!(!due(&store, &me(), CHECKPOINT_TARGET_MS - 1).unwrap());
        assert!(due(&store, &me(), CHECKPOINT_TARGET_MS).unwrap());
        sync(&store, &me(), &primary, "user-1", &mut |_: Duration| {}).unwrap();
        // Everything swept: nothing is due, and the next checkpoint clears
        // the partition's archive.
        assert!(!due(&store, &me(), 10 * CHECKPOINT_TARGET_MS).unwrap());
        let empty = checkpoint(&store, &me(), &primary, 5).unwrap();
        assert!(empty.keys.is_empty());
        assert!(fetch(&primary, &me()).unwrap().unwrap().keys.is_empty());
    }

    #[test]
    fn central_archive_restore_adopts_on_a_fresh_host_and_sweeps() {
        let primary = primary();
        let lost = LocalStore::in_memory().unwrap();
        pull_namespaces(&lost, &primary).unwrap();
        lost.set(&me(), "status", "a", b"kept").unwrap();
        lost.set(&me(), "small", "big", b"too large").unwrap();
        lost.delete(&me(), "status", "gone").unwrap();
        checkpoint(&lost, &me(), &primary, 7).unwrap();
        drop(lost);

        let fresh = LocalStore::in_memory().unwrap();
        let restored = restore(&fresh, &me(), &primary).unwrap();
        assert_eq!(restored.checkpoint_at_ms, 7);
        assert_eq!(restored.adopted.len(), 2);
        assert_eq!(
            restored.unprotected,
            [("small".to_string(), "big".to_string())]
        );
        let mut out = Vec::new();
        fresh.get_to(&me(), "status", "a", &mut out).unwrap();
        assert_eq!(out, b"kept");
        assert!(fresh.is_masked(&me(), "status", "gone").unwrap());
        // The adopted rows sweep through the ordinary CAS path.
        let mut sleep = |_: Duration| {};
        let resolve = |namespace: &str| central::resolve(&primary, central::REGISTRY_ID, namespace);
        let report = Sweeper {
            primary: &primary,
            writer: "user-1",
            resolve: &resolve,
            sleep: &mut sleep,
            blobs: None,
        }
        .sweep(&fresh, &me())
        .unwrap();
        assert_eq!(report.committed(), 2);
        let head = central::head(&primary, &Address::new("fleet-status", "status", "a"))
            .unwrap()
            .expect("swept");
        assert_eq!(head.value, b"kept");
    }

    #[test]
    fn central_archive_restore_keeps_local_rows_and_refuses_without_archive() {
        let primary = primary();
        let fresh = LocalStore::in_memory().unwrap();
        assert_eq!(
            restore(&fresh, &me(), &primary).unwrap_err().code(),
            "archive_not_found"
        );
        let lost = LocalStore::in_memory().unwrap();
        lost.set(&me(), "status", "a", b"archived").unwrap();
        checkpoint(&lost, &me(), &primary, 1).unwrap();
        let returning = LocalStore::in_memory().unwrap();
        returning.set(&me(), "status", "a", b"local").unwrap();
        let restored = restore(&returning, &me(), &primary).unwrap();
        assert_eq!(
            restored.kept_local,
            [("status".to_string(), "a".to_string())]
        );
        let mut out = Vec::new();
        returning.get_to(&me(), "status", "a", &mut out).unwrap();
        assert_eq!(out, b"local");
    }

    #[test]
    fn central_archive_failed_checkpoint_changes_nothing_locally() {
        struct Down;
        impl Pipeline for Down {
            fn transaction(&self, _: &[Statement]) -> central::Result<Vec<central::Rows>> {
                Err(CentralError::Unavailable("offline".into()))
            }
        }
        let store = LocalStore::in_memory().unwrap();
        store.set(&me(), "status", "a", b"one").unwrap();
        let error = checkpoint(&store, &me(), &Down, 0).unwrap_err();
        assert!(error.is_unavailable());
        assert_eq!(last_checkpoint_ms(&store, &me()).unwrap(), None);
        assert!(due(&store, &me(), 0).unwrap());
    }

    /// The upload door, as the hosted worker runs it: verify, then publish.
    struct Door<'a> {
        primary: &'a SqlitePrimary,
        /// Publish nothing: the reference names bytes central never saw.
        skip_publish: bool,
    }

    impl crate::sweep::BlobUploader for Door<'_> {
        fn upload(
            &self,
            upload: &crate::sweep::BlobUpload<'_>,
            bytes: &mut dyn std::io::Read,
        ) -> central::Result<KvBlobRefV1> {
            let mut body = Vec::new();
            bytes
                .read_to_end(&mut body)
                .map_err(|error| CentralError::Unavailable(error.to_string()))?;
            assert_eq!(blake3::hash(&body).to_hex().as_str(), upload.digest);
            let reference = KvBlobRefV1 {
                digest: upload.digest.to_string(),
                bytes_len: upload.bytes_len,
                partition: upload.partition.clone(),
                locator: format!("r2:kv/blobs/{}", upload.digest),
            };
            if !self.skip_publish {
                crate::blob_central::mark_published(self.primary, &reference)?;
            }
            Ok(reference)
        }
    }

    fn eu() -> Partition {
        Partition::new("eu", "standard")
    }

    /// `primary()` plus "placed": threshold 4, blobs in eu/standard.
    fn placed_primary() -> SqlitePrimary {
        let primary = primary();
        let mut placed = Namespace::shared("placed", "fleet-placed");
        placed.blob_threshold = 4;
        placed.placement = Some(eu());
        define_namespace(&primary, &placed).unwrap();
        primary
    }

    #[test]
    fn central_archive_checkpoints_over_threshold_values_as_rooted_blob_refs() {
        let primary = placed_primary();
        let door = Door {
            primary: &primary,
            skip_publish: false,
        };
        let plane = BlobPlane { uploader: &door };
        let store = LocalStore::in_memory().unwrap();
        pull_namespaces(&store, &primary).unwrap();
        store.set(&me(), "placed", "big", b"too large").unwrap();
        store.set(&me(), "placed", "tiny", b"ok").unwrap();
        // No placement: still unprotected, even with the door.
        store.set(&me(), "small", "big", b"too large").unwrap();
        let taken = checkpoint_with_blobs(&store, &me(), &primary, Some(&plane), 10).unwrap();
        assert_eq!(taken.archived(), 2);
        assert_eq!(taken.blobs().count(), 1);
        let unprotected: Vec<_> = taken
            .unprotected()
            .map(|key| key.namespace.as_str())
            .collect();
        assert_eq!(unprotected, ["small"]);
        let digest = blake3::hash(b"too large").to_hex().to_string();
        let fetched = fetch(&primary, &me()).unwrap().expect("archived");
        let big = fetched
            .keys
            .iter()
            .find(|key| key.namespace == "placed" && key.key == "big")
            .unwrap();
        let ArchivedState::Blob(reference) = &big.state else {
            panic!("expected a blob reference, got {:?}", big.state);
        };
        assert_eq!(reference.digest, digest);
        assert_eq!(reference.bytes_len, 9);
        assert_eq!(reference.partition, eu());

        // The archive reference is a GC root: nothing is marked or deleted.
        let roots = crate::blob_central::roots(&primary, &eu()).unwrap();
        assert!(roots.content_ids.contains(&digest));
        let pass = crate::blob_central::gc_pass(&primary, &eu(), 20, 0).unwrap();
        assert_eq!(pass.marked, 0);
        assert!(pass.deleted.is_empty());

        // Restore on a fresh host reports the reference, and adopts the rest.
        let fresh = LocalStore::in_memory().unwrap();
        let restored = restore(&fresh, &me(), &primary).unwrap();
        assert_eq!(
            restored.blob_pending,
            [("placed".to_string(), "big".to_string())]
        );
        assert_eq!(restored.adopted.len(), 1);

        // The next checkpoint no longer holds it: the root is released.
        store.set(&me(), "placed", "big", b"ok").unwrap();
        let replaced = checkpoint_with_blobs(&store, &me(), &primary, Some(&plane), 30).unwrap();
        assert_eq!(replaced.blobs().count(), 0);
        let roots = crate::blob_central::roots(&primary, &eu()).unwrap();
        assert!(!roots.content_ids.contains(&digest));
        let pass = crate::blob_central::gc_pass(&primary, &eu(), 40, 0).unwrap();
        assert_eq!(pass.deleted.len(), 1);
    }

    /// The read door for archive references, as the hosted worker
    /// runs it: it is asked under the archive row's own scope and
    /// serves the bytes it holds for the reference.
    struct ArchiveDoor {
        bytes: Vec<u8>,
    }

    impl ArchiveBlobReader for ArchiveDoor {
        fn open_archive(
            &self,
            address: &Address,
            _reference: &KvBlobRefV1,
        ) -> central::Result<Box<dyn std::io::Read>> {
            // The address is the archive row's, not a live head's:
            // the placed namespace's shared scope, its registry, and
            // the archived namespace and key.
            assert_eq!(address.scope_id, "fleet-placed");
            assert_eq!(address.registry_id, central::REGISTRY_ID);
            assert_eq!(address.namespace, "placed");
            assert_eq!(address.key, "big");
            Ok(Box::new(std::io::Cursor::new(self.bytes.clone())))
        }
    }

    #[test]
    fn central_archive_restore_reads_blob_references_back_through_the_door() {
        let primary = placed_primary();
        let door = Door {
            primary: &primary,
            skip_publish: false,
        };
        let plane = BlobPlane { uploader: &door };
        let store = LocalStore::in_memory().unwrap();
        pull_namespaces(&store, &primary).unwrap();
        store.set(&me(), "placed", "big", b"too large").unwrap();
        store.set(&me(), "placed", "tiny", b"ok").unwrap();
        checkpoint_with_blobs(&store, &me(), &primary, Some(&plane), 10).unwrap();

        // Byte for byte through the door: the reference is adopted.
        let fresh = LocalStore::in_memory().unwrap();
        let reader = ArchiveDoor {
            bytes: b"too large".to_vec(),
        };
        let restored = restore_with_blobs(&fresh, &me(), &primary, Some(&reader)).unwrap();
        assert!(restored.blob_pending.is_empty());
        assert!(restored.blob_refused.is_empty());
        assert_eq!(restored.adopted.len(), 2);
        let mut out = Vec::new();
        fresh.get_to(&me(), "placed", "big", &mut out).unwrap();
        assert_eq!(out, b"too large");

        // Bytes that fail verification against the reference are
        // refused, not adopted; the inline key still restores.
        let fresh = LocalStore::in_memory().unwrap();
        let liar = ArchiveDoor {
            bytes: b"too small".to_vec(),
        };
        let restored = restore_with_blobs(&fresh, &me(), &primary, Some(&liar)).unwrap();
        assert_eq!(restored.adopted.len(), 1);
        assert_eq!(
            restored.blob_refused,
            [(
                "placed".to_string(),
                "big".to_string(),
                "blob_digest_mismatch".to_string()
            )]
        );

        // A door that refuses the capability: refused with its code.
        struct Refusing;
        impl ArchiveBlobReader for Refusing {
            fn open_archive(
                &self,
                _address: &Address,
                _reference: &KvBlobRefV1,
            ) -> central::Result<Box<dyn std::io::Read>> {
                Err(CentralError::NotConfigured("no door".into()))
            }
        }
        let fresh = LocalStore::in_memory().unwrap();
        let restored = restore_with_blobs(&fresh, &me(), &primary, Some(&Refusing)).unwrap();
        assert_eq!(restored.adopted.len(), 1);
        assert_eq!(
            restored.blob_refused,
            [(
                "placed".to_string(),
                "big".to_string(),
                "central_not_configured".to_string()
            )]
        );
    }

    #[test]
    fn central_archive_checkpoint_fails_closed_on_an_unpublished_reference() {
        let primary = placed_primary();
        let door = Door {
            primary: &primary,
            skip_publish: true,
        };
        let plane = BlobPlane { uploader: &door };
        let store = LocalStore::in_memory().unwrap();
        pull_namespaces(&store, &primary).unwrap();
        store.set(&me(), "placed", "big", b"too large").unwrap();
        checkpoint_with_blobs(&store, &me(), &primary, Some(&plane), 1).unwrap_err();
        // Nothing landed, centrally or locally.
        assert_eq!(fetch(&primary, &me()).unwrap(), None);
        assert_eq!(last_checkpoint_ms(&store, &me()).unwrap(), None);
    }

    #[test]
    fn central_archive_partitions_are_isolated() {
        let primary = primary();
        let store = LocalStore::in_memory().unwrap();
        let other = Identity::new("user-1", "ctx-1", "session-2");
        store.set(&me(), "status", "mine", b"1").unwrap();
        store.set(&other, "status", "theirs", b"2").unwrap();
        checkpoint(&store, &me(), &primary, 1).unwrap();
        checkpoint(&store, &other, &primary, 2).unwrap();
        let mine = fetch(&primary, &me()).unwrap().unwrap();
        assert_eq!(mine.keys.len(), 1);
        assert_eq!(mine.keys[0].key, "mine");
        let theirs = fetch(&primary, &other).unwrap().unwrap();
        assert_eq!(theirs.keys[0].key, "theirs");
    }

    #[test]
    fn archive_fetch_rejects_truncated_results_unknown_state_and_null_blob_scope() {
        struct Canned {
            results: Vec<central::Rows>,
        }
        impl Pipeline for Canned {
            fn transaction(&self, _: &[Statement]) -> central::Result<Vec<central::Rows>> {
                Ok(self.results.clone())
            }
        }
        let id = Identity::new("user-1", "ctx-1", "part-1");

        // 1. Truncated result set (only 1 of 2 expected) must fail closed, not return empty archive.
        let truncated = Canned {
            results: vec![central::Rows {
                columns: Vec::new(),
                rows: vec![vec![Value::Integer(1_000)]],
            }],
        };
        let err = fetch(&truncated, &id).unwrap_err();
        assert_eq!(err.code(), "central_store");

        // 2. Unknown state string must fail closed instead of coercing to Unprotected.
        let unknown_state = Canned {
            results: vec![
                central::Rows {
                    columns: Vec::new(),
                    rows: vec![vec![Value::Integer(1_000)]],
                },
                central::Rows {
                    columns: Vec::new(),
                    rows: vec![vec![
                        Value::Text("status".into()),
                        Value::Text("k1".into()),
                        Value::Integer(1),
                        Value::Text("corrupted_state".into()),
                        Value::Blob(Vec::new()),
                        Value::Null,
                        Value::Null,
                        Value::Null,
                        Value::Null,
                        Value::Null,
                        Value::Null,
                        Value::Null,
                    ]],
                },
            ],
        };
        let err = fetch(&unknown_state, &id).unwrap_err();
        assert_eq!(err.code(), "central_store");

        // 3. Blob row with NULL blob_scope_id/blob_registry_id must decode as None (never Some("")).
        let unscoped_blob = Canned {
            results: vec![
                central::Rows {
                    columns: Vec::new(),
                    rows: vec![vec![Value::Integer(1_000)]],
                },
                central::Rows {
                    columns: Vec::new(),
                    rows: vec![vec![
                        Value::Text("status".into()),
                        Value::Text("b1".into()),
                        Value::Integer(1),
                        Value::Text("blob".into()),
                        Value::Blob(Vec::new()),
                        Value::Text("eu".into()),
                        Value::Text("standard".into()),
                        Value::Text("a".repeat(64)),
                        Value::Integer(12),
                        Value::Text("r2:kv/blobs/eu/standard/aaa".into()),
                        Value::Null,
                        Value::Null,
                    ]],
                },
            ],
        };
        let fetched = fetch(&unscoped_blob, &id).unwrap().unwrap();
        assert_eq!(fetched.keys.len(), 1);
        assert_eq!(fetched.keys[0].blob_scope_id, None);
        assert_eq!(fetched.keys[0].blob_registry_id, None);
    }
}
