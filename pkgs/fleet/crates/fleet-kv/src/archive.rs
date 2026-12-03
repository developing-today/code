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

use crate::blob::{KvBlobRefV1, Partition};
use crate::central::{self, CentralError, DEFAULT_BLOB_THRESHOLD, Pipeline, Statement, Value};
use crate::sweep::{BlobPlane, SweepError, host_incarnation, upload_value};
use crate::sync::{Lookup, lookup};
use crate::{Identity, KvError, LocalStore, signed, sql, unsigned};

/// The online successful-checkpoint target (design §1): 15 minutes.
pub const CHECKPOINT_TARGET_MS: i64 = 15 * 60 * 1000;

/// What a key over the archive threshold is reported as when the archive
/// could not upload it (no upload door, or no blob placement).
pub const PROTECTION_UNAVAILABLE: &str = "protection_unavailable_needs_phase3";

/// What restore reports for an archived blob reference it did not read:
/// the bytes are published and rooted, and reading them back needs the
/// read door to mint a capability from the archive row (#18773) — with
/// no reader, or a reader the environment does not configure, the key
/// stays pending.
pub const BLOB_RESTORE_PENDING: &str = "archive_blob_restore_needs_read_door";

/// What restore reports for an archived blob reference the door or the
/// bytes refused: the capability was not minted for this row's owner,
/// or the streamed bytes failed the reference's length/digest check.
/// The value is not adopted.
pub const BLOB_RESTORE_REFUSED: &str = "archive_blob_restore_refused";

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
}

/// An archived blob reference with the row's own addressing: the scope
/// and registry the value was uploaded under (#18773). The read door
/// mints a capability for the reference only from this row, for its
/// owner — never from the digest alone.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ArchivedBlob {
    pub reference: KvBlobRefV1,
    pub scope_id: String,
    pub registry_id: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ArchivedState {
    Live(Vec<u8>),
    Tombstone,
    /// Over the effective threshold, or a working file: uploaded to the
    /// blob door and archived as this published reference.
    Blob(ArchivedBlob),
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

/// One archived blob reference, looked up by the row that holds it: the
/// read door mints an archive capability only when a row matches the
/// owner, the scope and registry the value was uploaded under, and the
/// namespace and key — holding the digest alone names no row.
pub(crate) const ARCHIVE_BLOB_READ: &str = "SELECT blob_content_id, blob_bytes_len,
                      blob_jurisdiction, blob_tier, blob_locator
                  FROM kv_archive
                  WHERE owner_user_id = ?1 AND blob_scope_id = ?2 AND blob_registry_id = ?3
                      AND namespace = ?4 AND key = ?5 AND state = 'blob'";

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
                    Some(placement) => ArchivedState::Blob(ArchivedBlob {
                        reference: upload_value(
                            store,
                            identity,
                            plane,
                            definition,
                            placement,
                            &dirty.namespace,
                            dirty.value,
                            dirty.working.as_ref(),
                        )?,
                        scope_id: definition
                            .scope_for(identity.owner_user_id, identity.context_id),
                        registry_id: definition.registry_id.clone(),
                    }),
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
            (ArchivedState::Blob(blob), Some(_)) => {
                args.extend([
                    Value::Text(incarnation.clone()),
                    Value::Integer(dirty.outbox_id),
                    Value::Integer(now_ms),
                    Value::Text(blob.scope_id.clone()),
                    Value::Text(blob.registry_id.clone()),
                    Value::Text(blob.reference.partition.jurisdiction.clone()),
                    Value::Text(blob.reference.partition.tier.clone()),
                    Value::Text(blob.reference.digest.clone()),
                    Value::Integer(signed(blob.reference.bytes_len)),
                    Value::Text(blob.reference.locator.clone()),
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
    let mut results = results.into_iter();
    let Some(at_ms) = results
        .next()
        .and_then(|rows| rows.rows.into_iter().next())
        .and_then(|row| row.first().and_then(Value::as_i64))
    else {
        return Ok(None);
    };
    let mut keys = Vec::new();
    for mut row in results.next().map(|rows| rows.rows).unwrap_or_default() {
        if row.len() < 12 {
            return Err(CentralError::Store(
                "archive row has too few columns".into(),
            ));
        }
        let value = std::mem::replace(&mut row[4], Value::Null);
        let state = match row[3].as_str() {
            Some("live") => ArchivedState::Live(value.into_bytes().unwrap_or_default()),
            Some("tombstone") => ArchivedState::Tombstone,
            Some("blob") => ArchivedState::Blob(ArchivedBlob {
                reference: KvBlobRefV1 {
                    digest: central::string(&row[7]),
                    bytes_len: central::unsigned(&row[8]),
                    partition: Partition::new(
                        &central::string(&row[5]),
                        &central::string(&row[6]),
                    ),
                    locator: central::string(&row[9]),
                },
                scope_id: central::string(&row[10]),
                registry_id: central::string(&row[11]),
            }),
            _ => ArchivedState::Unprotected,
        };
        keys.push(ArchivedKey {
            namespace: central::string(&row[0]),
            key: central::string(&row[1]),
            version: central::unsigned(&row[2]),
            state,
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
    /// The archive holds a published, rooted blob reference for these; this
    /// restore did not read it back (`archive_blob_restore_needs_read_door`).
    pub blob_pending: Vec<(String, String)>,
    /// The door refused a capability for these, or the bytes it streamed
    /// failed verification against the reference; nothing was adopted
    /// (`archive_blob_restore_refused`).
    pub blob_refused: Vec<(String, String)>,
    /// When the restored checkpoint was taken.
    pub checkpoint_at_ms: i64,
}

/// Restores `identity`'s archived checkpoint into `store`, without a
/// blob reader: archived blob references are reported pending. Refuses
/// with `archive_not_found` when the partition has none.
pub fn restore(
    store: &LocalStore,
    identity: &Identity<'_>,
    primary: &dyn Pipeline,
) -> Result<Restored, ArchiveError> {
    restore_with_blobs(store, identity, primary, None)
}

/// Restores `identity`'s archived checkpoint into `store`. With a blob
/// reader (#18773), each archived blob reference is read back through
/// the door — a capability minted from the archive row, for its owner —
/// and the streamed bytes are verified against the reference before
/// they are adopted as a new local write through
/// [`LocalStore::set_reader`], so a large value becomes a working file,
/// not an inline row. A refusal (no capability for this owner, or bytes
/// that fail verification) adopts nothing and is reported per key.
pub fn restore_with_blobs(
    store: &LocalStore,
    identity: &Identity<'_>,
    primary: &dyn Pipeline,
    blobs: Option<&dyn crate::blob_read::ArchiveBlobReader>,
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
            ArchivedState::Blob(blob) => {
                let Some(reader) = blobs else {
                    restored.blob_pending.push(pair);
                    continue;
                };
                match read_archived_blob(store, identity, &archived, &blob, reader)? {
                    BlobAdoption::Adopted => {}
                    BlobAdoption::Pending => {
                        restored.blob_pending.push(pair);
                        continue;
                    }
                    BlobAdoption::Refused => {
                        restored.blob_refused.push(pair);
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

enum BlobAdoption {
    Adopted,
    /// The reader is not configured in this environment: the key stays
    /// pending, exactly as a restore with no reader reports it.
    Pending,
    /// The door refused, or the bytes failed verification.
    Refused,
}

/// Reads one archived blob reference back through the door and adopts
/// it. Verification completes before anything is written: the bytes are
/// checked against the reference's length and digest by
/// [`crate::blob::verify_copy`], and only then adopted.
fn read_archived_blob(
    store: &LocalStore,
    identity: &Identity<'_>,
    archived: &ArchivedKey,
    blob: &ArchivedBlob,
    reader: &dyn crate::blob_read::ArchiveBlobReader,
) -> Result<BlobAdoption, ArchiveError> {
    let mut stream = match reader.open_archive(
        identity.owner_user_id,
        &blob.scope_id,
        &blob.registry_id,
        &archived.namespace,
        &archived.key,
        &blob.reference,
    ) {
        Ok(stream) => stream,
        Err(CentralError::NotConfigured(_)) => return Ok(BlobAdoption::Pending),
        Err(_) => return Ok(BlobAdoption::Refused),
    };
    let mut bytes = Vec::new();
    if crate::blob::verify_copy(&blob.reference, &mut *stream, &mut bytes).is_err() {
        return Ok(BlobAdoption::Refused);
    }
    store.set_reader(
        identity,
        &archived.namespace,
        &archived.key,
        &mut std::io::Cursor::new(bytes),
    )?;
    Ok(BlobAdoption::Adopted)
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
        let ArchivedState::Blob(blob) = &big.state else {
            panic!("expected a blob reference, got {:?}", big.state);
        };
        assert_eq!(blob.reference.digest, digest);
        assert_eq!(blob.reference.bytes_len, 9);
        assert_eq!(blob.reference.partition, eu());
        assert_eq!(blob.scope_id, "fleet-placed");
        assert_eq!(blob.registry_id, central::REGISTRY_ID);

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

    /// The archive read door, as restore meets it: serves the bytes it
    /// was given, or refuses, or is not configured. It checks that
    /// restore names the row — owner, scope and registry — and the
    /// reference the row holds.
    struct ArchiveDoor {
        bytes: Vec<u8>,
        mode: ArchiveDoorMode,
    }

    enum ArchiveDoorMode {
        Serve,
        Refuse,
        Unconfigured,
    }

    impl crate::blob_read::ArchiveBlobReader for ArchiveDoor {
        fn open_archive(
            &self,
            owner_user_id: &str,
            scope_id: &str,
            registry_id: &str,
            namespace: &str,
            key: &str,
            reference: &KvBlobRefV1,
        ) -> central::Result<Box<dyn std::io::Read>> {
            assert_eq!(owner_user_id, "user-1");
            assert_eq!(scope_id, "fleet-placed");
            assert_eq!(registry_id, central::REGISTRY_ID);
            assert_eq!((namespace, key), ("placed", "big"));
            assert_eq!(
                reference.digest,
                blake3::hash(b"too large").to_hex().to_string()
            );
            match self.mode {
                ArchiveDoorMode::Serve => {
                    Ok(Box::new(std::io::Cursor::new(self.bytes.clone())))
                }
                ArchiveDoorMode::Refuse => Err(CentralError::Store("door refused".into())),
                ArchiveDoorMode::Unconfigured => {
                    Err(CentralError::NotConfigured("no door".into()))
                }
            }
        }
    }

    fn placed_checkpoint() -> (SqlitePrimary, LocalStore) {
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
        (primary, store)
    }

    #[test]
    fn central_archive_restore_reads_blob_back_through_the_door() {
        let (primary, _lost) = placed_checkpoint();
        let fresh = LocalStore::in_memory().unwrap();
        let door = ArchiveDoor {
            bytes: b"too large".to_vec(),
            mode: ArchiveDoorMode::Serve,
        };
        let restored = restore_with_blobs(&fresh, &me(), &primary, Some(&door)).unwrap();
        assert!(restored.blob_pending.is_empty());
        assert!(restored.blob_refused.is_empty());
        assert_eq!(restored.adopted.len(), 2);
        assert_eq!(
            fresh.get(&me(), "placed", "big").unwrap(),
            Some(b"too large".to_vec())
        );
        assert_eq!(
            fresh.get(&me(), "placed", "tiny").unwrap(),
            Some(b"ok".to_vec())
        );
    }

    #[test]
    fn central_archive_restore_refuses_bad_bytes_and_a_refusing_door() {
        let (primary, _lost) = placed_checkpoint();
        // Bytes that fail the reference's digest: refused, not adopted.
        let fresh = LocalStore::in_memory().unwrap();
        let liar = ArchiveDoor {
            bytes: b"too large!".to_vec(),
            mode: ArchiveDoorMode::Serve,
        };
        let restored = restore_with_blobs(&fresh, &me(), &primary, Some(&liar)).unwrap();
        assert_eq!(
            restored.blob_refused,
            [("placed".to_string(), "big".to_string())]
        );
        assert_eq!(fresh.get(&me(), "placed", "big").unwrap(), None);
        // A door that refuses the capability: refused, not adopted.
        let fresh = LocalStore::in_memory().unwrap();
        let refusing = ArchiveDoor {
            bytes: Vec::new(),
            mode: ArchiveDoorMode::Refuse,
        };
        let restored = restore_with_blobs(&fresh, &me(), &primary, Some(&refusing)).unwrap();
        assert_eq!(
            restored.blob_refused,
            [("placed".to_string(), "big".to_string())]
        );
        assert_eq!(fresh.get(&me(), "placed", "big").unwrap(), None);
        // A door the environment does not configure: the key stays
        // pending, exactly as with no reader at all.
        let fresh = LocalStore::in_memory().unwrap();
        let unconfigured = ArchiveDoor {
            bytes: Vec::new(),
            mode: ArchiveDoorMode::Unconfigured,
        };
        let restored =
            restore_with_blobs(&fresh, &me(), &primary, Some(&unconfigured)).unwrap();
        assert_eq!(
            restored.blob_pending,
            [("placed".to_string(), "big".to_string())]
        );
        assert!(restored.blob_refused.is_empty());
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
}
