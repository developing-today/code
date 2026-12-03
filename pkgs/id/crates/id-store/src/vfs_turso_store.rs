//! The serving-database store of the VFS location projector
//! (#18489, second slice): the H3 §3.1 tables behind the
//! projector's [`ScopeStore`] seam, held in the Atlas serving
//! Turso database (H2 §3) and reached through the tenant DB
//! adapter ([`crate::turso`]).
//!
//! Design of record: `doc/2026-11-25T01-18-12Z_design_atlas_vfs_h3_harvester_seam_14179/note.md`
//! (H3, #14179) §1 and §3.1, with the table shapes of
//! `doc/2026-11-25T01-16-52Z_design_atlas_vfs_h2_tables_manifest_14178/note.md`
//! (H2, #14178) §3. The first slice ([`crate::vfs_projector`]) is
//! the storage-independent core and its [`MemoryStore`] the
//! reference for this store's compare-and-swap; this slice gives
//! the projection its durable home. Statements travel as pipeline
//! protocol JSON through [`crate::turso::Connection`], so the
//! shipped build keeps its no-SQLite rule: no SQL library is
//! linked, exactly as the tenant adapter's own doc records.
//!
//! - **Tables.** `vfs_locations` and its four indexes and
//!   `vfs_scope_cursor` are H2 §3's DDL; `vfs_tombstone_only` and
//!   `vfs_unsealed` are H3 §3.1's; `vfs_reference_outbox` holds the
//!   §5.3 signals under their outbox key (plus a sequence column
//!   keeping the queue's order). Three bookkeeping tables
//!   complete the persisted [`ScopeState`]: `vfs_folded_records`
//!   (every folded record's id by fold position, so a reloaded
//!   projector still recognizes a replay), `vfs_presentations`
//!   (the presentation of each location, which the rows alone
//!   cannot rebuild because a row is a join), and two extra cursor
//!   columns (`manifest_epoch`, and nullable head columns for a
//!   scope whose first folded record is a tombstone).
//! - **One transaction (§1).** [`TursoStore::commit`] rewrites the
//!   scope's rows, tombstone-only rows, unsealed records, folded
//!   ids, presentations and outbox and swaps the cursor inside
//!   one database transaction, after checking the committed
//!   cursor still equals the caller's expectation. A mismatch is
//!   [`StoreError::Conflict`] and nothing is written; any failure
//!   is [`StoreError::Unavailable`] and the transaction rolls
//!   back, so a crash before, during or after a commit leaves
//!   either the old state or the new one, whole.
//! - **Load.** [`ScopeStore::load`] reads the same tables back
//!   into a [`ScopeState`] equal to the one committed: the index
//!   is rebuilt with [`LocationIndex::from_entries`], taking its
//!   fold position from the greatest folded record's key. A store
//!   whose tables cannot be read back (a torn or foreign
//!   database) loads as `None`; the commit path re-reads the
//!   cursor itself inside its transaction, so a bad load can
//!   stall a run with contention but can never overwrite
//!   committed state.
//!
//! One store serves one scope, as one projector does; the tables
//! are keyed by `(namespace, tenant_scope)` throughout, so
//! several scopes may share one database without touching each
//! other's rows. The connection sits behind a [`RefCell`]
//! because the seam's load takes `&self` while the pipeline
//! client is stateful (a session baton); a store is therefore
//! one projector's, not a shared handle.

use std::cell::RefCell;
use std::collections::BTreeMap;

use id_core::hash_profile::HashProfile;
use id_core::id_shape::ContentId;
use id_core::location_ref::TypedLocator;
use id_core::signed_envelope::EnvelopeId;
use id_core::vfs_location::{self, ArchiveMember};

use crate::location_index::{
    AccessClass, LocationEntry, LocationIndex, LocationState, ScopeCursor,
};
use crate::turso::{Connection, PipelineTransport, SqlValue, Statement};
use crate::vfs_manifest::{EpochKey, ManifestRecord, PreviousManifest, RecordKind};
use crate::vfs_projector::{ReferenceSignal, ScopeState, ScopeStore, SignalKind, StoreError};
use crate::vfs_rows::{Presentation, PresentationTable};

/// The schema statements, executed on open. H2 §3 and H3 §3.1
/// DDL first, then the bookkeeping tables named in the module
/// doc.
const SCHEMA: &[&str] = &[
    "CREATE TABLE IF NOT EXISTS vfs_locations (
       namespace            TEXT    NOT NULL,
       tenant_scope         TEXT    NOT NULL,
       content_id           TEXT    NOT NULL,
       locator              TEXT    NOT NULL,
       locator_type         TEXT    NOT NULL,
       display_path         TEXT,
       filename             TEXT,
       host                 TEXT    NOT NULL,
       produced_by          TEXT,
       archive_member       TEXT,
       observed_at          INTEGER NOT NULL,
       access_class         TEXT    NOT NULL
         CHECK (access_class IN ('public', 'scope', 'stored_unverified')),
       state                TEXT    NOT NULL
         CHECK (state IN ('fresh', 'stale', 'deleted', 'unverified')),
       occurrence_ref       TEXT,
       source_version_ref   TEXT,
       signer               TEXT    NOT NULL,
       metadata_artifact_id TEXT,
       sidecar_ref          TEXT    NOT NULL,
       asserted_generation  INTEGER NOT NULL,
       tombstone_ref        TEXT,
       PRIMARY KEY (namespace, tenant_scope, content_id, locator)
     ) WITHOUT ROWID",
    "CREATE INDEX IF NOT EXISTS vfs_by_content
       ON vfs_locations (namespace, tenant_scope, content_id)",
    "CREATE INDEX IF NOT EXISTS vfs_by_filename
       ON vfs_locations (namespace, tenant_scope, filename)",
    "CREATE INDEX IF NOT EXISTS vfs_by_path
       ON vfs_locations (namespace, tenant_scope, display_path)",
    "CREATE INDEX IF NOT EXISTS vfs_by_host
       ON vfs_locations (namespace, tenant_scope, host)",
    "CREATE TABLE IF NOT EXISTS vfs_scope_cursor (
       namespace               TEXT    NOT NULL,
       tenant_scope            TEXT    NOT NULL,
       head_generation         INTEGER,
       head_snapshot_id        TEXT,
       last_tombstone_basis    INTEGER,
       last_tombstone_sequence INTEGER,
       manifest_id             TEXT,
       manifest_epoch          TEXT,
       PRIMARY KEY (namespace, tenant_scope)
     ) WITHOUT ROWID",
    "CREATE TABLE IF NOT EXISTS vfs_tombstone_only (
       namespace     TEXT    NOT NULL,
       tenant_scope  TEXT    NOT NULL,
       content_id    TEXT    NOT NULL,
       locator       TEXT    NOT NULL,
       state         TEXT    NOT NULL CHECK (state IN ('stale', 'deleted')),
       observed_at   INTEGER NOT NULL,
       signer        TEXT    NOT NULL,
       tombstone_ref TEXT    NOT NULL,
       PRIMARY KEY (namespace, tenant_scope, content_id, locator)
     ) WITHOUT ROWID",
    "CREATE TABLE IF NOT EXISTS vfs_unsealed (
       namespace    TEXT    NOT NULL,
       tenant_scope TEXT    NOT NULL,
       order_key    TEXT    NOT NULL,
       kind         TEXT    NOT NULL CHECK (kind IN ('snapshot', 'tombstone')),
       record_id    TEXT    NOT NULL,
       record_key   TEXT    NOT NULL,
       PRIMARY KEY (namespace, tenant_scope, order_key)
     ) WITHOUT ROWID",
    "CREATE TABLE IF NOT EXISTS vfs_reference_outbox (
       namespace    TEXT    NOT NULL,
       tenant_scope TEXT    NOT NULL,
       epoch        TEXT    NOT NULL,
       locator      TEXT    NOT NULL,
       content_id   TEXT    NOT NULL,
       kind         TEXT    NOT NULL CHECK (kind IN ('assert', 'release')),
       cause        TEXT    NOT NULL,
       seq          INTEGER NOT NULL,
       PRIMARY KEY (namespace, tenant_scope, epoch, locator, content_id)
     ) WITHOUT ROWID",
    "CREATE TABLE IF NOT EXISTS vfs_folded_records (
       namespace    TEXT    NOT NULL,
       tenant_scope TEXT    NOT NULL,
       order_key    TEXT    NOT NULL,
       record_id    TEXT    NOT NULL,
       PRIMARY KEY (namespace, tenant_scope, order_key)
     ) WITHOUT ROWID",
    "CREATE TABLE IF NOT EXISTS vfs_presentations (
       namespace            TEXT    NOT NULL,
       tenant_scope         TEXT    NOT NULL,
       content_id           TEXT    NOT NULL,
       locator              TEXT    NOT NULL,
       snapshot_id          TEXT    NOT NULL,
       display_path         TEXT,
       filename             TEXT,
       host                 TEXT    NOT NULL,
       produced_by          TEXT,
       archive_member       TEXT,
       metadata_artifact_id TEXT,
       PRIMARY KEY (namespace, tenant_scope, content_id, locator)
     ) WITHOUT ROWID",
];

/// Every table a commit rewrites for its scope.
const SCOPE_TABLES: [&str; 7] = [
    "vfs_locations",
    "vfs_tombstone_only",
    "vfs_unsealed",
    "vfs_reference_outbox",
    "vfs_folded_records",
    "vfs_presentations",
    "vfs_scope_cursor",
];

fn text(value: &SqlValue) -> Result<String, StoreError> {
    match value {
        SqlValue::Text(text) => Ok(text.clone()),
        _ => Err(StoreError::Unavailable),
    }
}

fn opt_text(value: &SqlValue) -> Result<Option<String>, StoreError> {
    match value {
        SqlValue::Null => Ok(None),
        SqlValue::Text(text) => Ok(Some(text.clone())),
        _ => Err(StoreError::Unavailable),
    }
}

fn int(value: &SqlValue) -> Result<i64, StoreError> {
    match value {
        SqlValue::Integer(int) => Ok(*int),
        _ => Err(StoreError::Unavailable),
    }
}

fn opt_int(value: &SqlValue) -> Result<Option<i64>, StoreError> {
    match value {
        SqlValue::Null => Ok(None),
        SqlValue::Integer(int) => Ok(Some(*int)),
        _ => Err(StoreError::Unavailable),
    }
}

fn arg_text(value: &str) -> SqlValue {
    SqlValue::Text(value.to_owned())
}

fn arg_opt_text(value: &Option<String>) -> SqlValue {
    value.clone().map_or(SqlValue::Null, SqlValue::Text)
}

fn arg_int(value: u64) -> SqlValue {
    SqlValue::Integer(i64::try_from(value).unwrap_or(i64::MAX))
}

fn arg_opt_int(value: Option<u64>) -> SqlValue {
    value.map_or(SqlValue::Null, arg_int)
}

fn u64_of(value: i64) -> u64 {
    u64::try_from(value).unwrap_or_default()
}

fn opt_u64(value: Option<i64>) -> Option<u64> {
    value.map(u64_of)
}

/// Parses a content id in its text form (`content/<profile>.<hex
/// digest>`), as the id text forms spell it.
fn parse_content_id(text: &str) -> Option<ContentId> {
    let (profile, digest) = text.strip_prefix("content/")?.split_once('.')?;
    let digest: [u8; 32] = hex::decode(digest).ok()?.try_into().ok()?;
    Some(ContentId::new(HashProfile::from_token(profile)?, digest))
}

fn parse_envelope_id(text: &str) -> Option<EnvelopeId> {
    parse_content_id(text).map(EnvelopeId::from_content_id)
}

/// Reads an `archive_member` cell back: the canonical JSON
/// `{length, offset, path}` a row carries.
fn parse_archive_member(text: &str) -> Option<ArchiveMember> {
    let value: serde_json::Value = serde_json::from_str(text).ok()?;
    Some(ArchiveMember {
        path: value.get("path")?.as_str()?.to_owned(),
        offset: value.get("offset")?.as_u64()?,
        length: value.get("length")?.as_u64()?,
    })
}

/// The cursor the tables currently commit for one scope, read
/// through `conn`: the compare-and-swap's own read.
fn committed_cursor<T: PipelineTransport>(
    conn: &mut Connection<T>,
    namespace: &str,
    tenant_scope: &str,
) -> Result<Option<ScopeCursor>, StoreError> {
    let result = conn
        .execute(&Statement::with_args(
            "SELECT head_generation, head_snapshot_id, last_tombstone_basis,
                    last_tombstone_sequence
               FROM vfs_scope_cursor
              WHERE namespace = ?1 AND tenant_scope = ?2",
            vec![arg_text(namespace), arg_text(tenant_scope)],
        ))
        .map_err(|_| StoreError::Unavailable)?;
    let Some(row) = result.rows.first() else {
        return Ok(None);
    };
    let head_snapshot_id = match opt_text(&row[1])? {
        Some(text) => Some(parse_envelope_id(&text).ok_or(StoreError::Unavailable)?),
        None => None,
    };
    Ok(Some(ScopeCursor {
        head_generation: opt_u64(opt_int(&row[0])?),
        head_snapshot_id,
        last_tombstone_basis: opt_u64(opt_int(&row[2])?),
        last_tombstone_sequence: opt_u64(opt_int(&row[3])?),
    }))
}

/// A [`ScopeStore`] over the serving database, bound to one
/// scope.
#[derive(Debug)]
pub struct TursoStore<T: PipelineTransport> {
    conn: RefCell<Connection<T>>,
    namespace: String,
    tenant_scope: String,
}

impl<T: PipelineTransport> TursoStore<T> {
    /// Opens the store on `transport`, creating the tables if
    /// needed.
    ///
    /// # Errors
    ///
    /// [`StoreError::Unavailable`] when the schema cannot be
    /// applied.
    pub fn open(transport: T, namespace: &str, tenant_scope: &str) -> Result<Self, StoreError> {
        let mut conn = Connection::new(transport);
        let schema: Vec<Statement> = SCHEMA.iter().map(|sql| Statement::new(*sql)).collect();
        conn.execute_batch(&schema)
            .map_err(|_| StoreError::Unavailable)?;
        Ok(Self {
            conn: RefCell::new(conn),
            namespace: namespace.to_owned(),
            tenant_scope: tenant_scope.to_owned(),
        })
    }

    /// The scope this store is bound to.
    #[must_use]
    pub fn scope(&self) -> (&str, &str) {
        (&self.namespace, &self.tenant_scope)
    }

    /// Runs one read statement for this scope and returns its
    /// rows.
    fn query(&self, sql: &str, args: Vec<SqlValue>) -> Result<Vec<Vec<SqlValue>>, StoreError> {
        let mut full = vec![arg_text(&self.namespace), arg_text(&self.tenant_scope)];
        full.extend(args);
        let result = self
            .conn
            .borrow_mut()
            .execute(&Statement::with_args(sql, full))
            .map_err(|_| StoreError::Unavailable)?;
        Ok(result.rows)
    }

    /// Loads the committed state, if any; `None` before the first
    /// commit and on any state that does not read back whole.
    fn load_state(&self) -> Option<ScopeState> {
        let cursor = committed_cursor(
            &mut self.conn.borrow_mut(),
            &self.namespace,
            &self.tenant_scope,
        )
        .ok()??;
        let folded = self.load_folded().ok()?;
        let last_order = folded
            .last_key_value()
            .map(|(order, _)| (order.generation, order.rank, order.sequence));
        let entries = self.load_entries().ok()?;
        let index = LocationIndex::from_entries(
            self.namespace.clone(),
            self.tenant_scope.clone(),
            cursor,
            last_order,
            entries,
        )
        .ok()?;
        let presentations = self.load_presentations().ok()?;
        let unsealed = self.load_unsealed().ok()?;
        let outbox = self.load_outbox().ok()?;
        let previous = self.load_previous().ok()?;
        Some(ScopeState::from_parts(
            index,
            presentations,
            folded,
            unsealed,
            outbox,
            previous,
        ))
    }

    fn load_entries(&self) -> Result<Vec<LocationEntry>, StoreError> {
        let mut entries = Vec::new();
        let rows = self.query(
            "SELECT content_id, locator, state, occurrence_ref, source_version_ref,
                    observed_at, access_class, signer, sidecar_ref, asserted_generation,
                    tombstone_ref
               FROM vfs_locations
              WHERE namespace = ?1 AND tenant_scope = ?2",
            Vec::new(),
        )?;
        for row in &rows {
            entries.push(LocationEntry {
                content_id: parse_content_id(&text(&row[0])?).ok_or(StoreError::Unavailable)?,
                locator: TypedLocator::parse_tagged(&text(&row[1])?)
                    .map_err(|_| StoreError::Unavailable)?,
                state: LocationState::from_token(&text(&row[2])?)
                    .map_err(|_| StoreError::Unavailable)?,
                occurrence_ref: opt_text(&row[3])?,
                source_version_ref: opt_text(&row[4])?,
                observed_at: u64_of(int(&row[5])?),
                access_class: Some(
                    AccessClass::from_token(&text(&row[6])?)
                        .map_err(|_| StoreError::Unavailable)?,
                ),
                signer: text(&row[7])?,
                asserted_by: Some(
                    parse_envelope_id(&text(&row[8])?).ok_or(StoreError::Unavailable)?,
                ),
                asserted_generation: Some(u64_of(int(&row[9])?)),
                tombstoned_by: match opt_text(&row[10])? {
                    Some(text) => Some(parse_envelope_id(&text).ok_or(StoreError::Unavailable)?),
                    None => None,
                },
            });
        }
        let rows = self.query(
            "SELECT content_id, locator, state, observed_at, signer, tombstone_ref
               FROM vfs_tombstone_only
              WHERE namespace = ?1 AND tenant_scope = ?2",
            Vec::new(),
        )?;
        for row in &rows {
            entries.push(LocationEntry {
                content_id: parse_content_id(&text(&row[0])?).ok_or(StoreError::Unavailable)?,
                locator: TypedLocator::parse_tagged(&text(&row[1])?)
                    .map_err(|_| StoreError::Unavailable)?,
                state: LocationState::from_token(&text(&row[2])?)
                    .map_err(|_| StoreError::Unavailable)?,
                occurrence_ref: None,
                source_version_ref: None,
                observed_at: u64_of(int(&row[3])?),
                access_class: None,
                signer: text(&row[4])?,
                asserted_by: None,
                asserted_generation: None,
                tombstoned_by: Some(
                    parse_envelope_id(&text(&row[5])?).ok_or(StoreError::Unavailable)?,
                ),
            });
        }
        Ok(entries)
    }

    fn load_presentations(&self) -> Result<PresentationTable, StoreError> {
        let mut table = PresentationTable::new();
        let rows = self.query(
            "SELECT content_id, locator, snapshot_id, display_path, filename, host,
                    produced_by, archive_member, metadata_artifact_id
               FROM vfs_presentations
              WHERE namespace = ?1 AND tenant_scope = ?2",
            Vec::new(),
        )?;
        for row in &rows {
            table.restore(
                text(&row[0])?,
                text(&row[1])?,
                Presentation {
                    snapshot_id: parse_envelope_id(&text(&row[2])?)
                        .ok_or(StoreError::Unavailable)?,
                    display_path: opt_text(&row[3])?,
                    filename: opt_text(&row[4])?,
                    host: text(&row[5])?,
                    produced_by: opt_text(&row[6])?,
                    archive_member: match opt_text(&row[7])? {
                        Some(text) => {
                            Some(parse_archive_member(&text).ok_or(StoreError::Unavailable)?)
                        }
                        None => None,
                    },
                    metadata_artifact_id: opt_text(&row[8])?,
                },
            );
        }
        Ok(table)
    }

    fn load_folded(&self) -> Result<BTreeMap<EpochKey, String>, StoreError> {
        let mut folded = BTreeMap::new();
        let rows = self.query(
            "SELECT order_key, record_id FROM vfs_folded_records
              WHERE namespace = ?1 AND tenant_scope = ?2",
            Vec::new(),
        )?;
        for row in &rows {
            let order = EpochKey::parse(&text(&row[0])?).map_err(|_| StoreError::Unavailable)?;
            folded.insert(order, text(&row[1])?);
        }
        Ok(folded)
    }

    fn load_unsealed(&self) -> Result<Vec<ManifestRecord>, StoreError> {
        let mut unsealed = Vec::new();
        let rows = self.query(
            "SELECT order_key, kind, record_id, record_key FROM vfs_unsealed
              WHERE namespace = ?1 AND tenant_scope = ?2 ORDER BY order_key",
            Vec::new(),
        )?;
        for row in &rows {
            unsealed.push(ManifestRecord {
                id: text(&row[2])?,
                key: text(&row[3])?,
                kind: match text(&row[1])?.as_str() {
                    "snapshot" => RecordKind::Snapshot,
                    "tombstone" => RecordKind::Tombstone,
                    _ => return Err(StoreError::Unavailable),
                },
                order: EpochKey::parse(&text(&row[0])?).map_err(|_| StoreError::Unavailable)?,
            });
        }
        Ok(unsealed)
    }

    fn load_outbox(&self) -> Result<Vec<ReferenceSignal>, StoreError> {
        let mut outbox = Vec::new();
        let rows = self.query(
            "SELECT epoch, locator, content_id, kind, cause FROM vfs_reference_outbox
              WHERE namespace = ?1 AND tenant_scope = ?2 ORDER BY seq",
            Vec::new(),
        )?;
        for row in &rows {
            outbox.push(ReferenceSignal {
                namespace: self.namespace.clone(),
                tenant_scope: self.tenant_scope.clone(),
                epoch: EpochKey::parse(&text(&row[0])?).map_err(|_| StoreError::Unavailable)?,
                locator: text(&row[1])?,
                content_id: text(&row[2])?,
                kind: match text(&row[3])?.as_str() {
                    "assert" => SignalKind::Assert,
                    "release" => SignalKind::Release,
                    _ => return Err(StoreError::Unavailable),
                },
                cause: text(&row[4])?,
            });
        }
        Ok(outbox)
    }

    fn load_previous(&self) -> Result<Option<PreviousManifest>, StoreError> {
        let rows = self.query(
            "SELECT manifest_id, manifest_epoch FROM vfs_scope_cursor
              WHERE namespace = ?1 AND tenant_scope = ?2",
            Vec::new(),
        )?;
        match rows.first() {
            Some(row) => match (opt_text(&row[0])?, opt_text(&row[1])?) {
                (Some(manifest_id), Some(epoch)) => Ok(Some(PreviousManifest {
                    epoch: EpochKey::parse(&epoch).map_err(|_| StoreError::Unavailable)?,
                    manifest_id,
                })),
                _ => Ok(None),
            },
            None => Ok(None),
        }
    }

    /// The statements that write `next` as the scope's whole
    /// committed state.
    fn write_statements(&self, next: &ScopeState) -> Vec<Statement> {
        let scope_args = || vec![arg_text(&self.namespace), arg_text(&self.tenant_scope)];
        let mut statements: Vec<Statement> = SCOPE_TABLES
            .iter()
            .map(|table| {
                Statement::with_args(
                    format!("DELETE FROM {table} WHERE namespace = ?1 AND tenant_scope = ?2"),
                    scope_args(),
                )
            })
            .collect();
        let cursor = next.cursor();
        statements.push(Statement::with_args(
            "INSERT INTO vfs_scope_cursor
               (namespace, tenant_scope, head_generation, head_snapshot_id,
                last_tombstone_basis, last_tombstone_sequence, manifest_id, manifest_epoch)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            vec![
                arg_text(&self.namespace),
                arg_text(&self.tenant_scope),
                arg_opt_int(cursor.head_generation),
                cursor.head_snapshot_id.map_or(SqlValue::Null, |id| {
                    SqlValue::Text(id.content_id().to_string())
                }),
                arg_opt_int(cursor.last_tombstone_basis),
                arg_opt_int(cursor.last_tombstone_sequence),
                arg_opt_text(&next.previous().map(|p| p.manifest_id.clone())),
                arg_opt_text(&next.previous().map(|p| p.epoch.to_text())),
            ],
        ));
        for row in next.rows() {
            statements.push(Statement::with_args(
                "INSERT INTO vfs_locations
                   (namespace, tenant_scope, content_id, locator, locator_type, display_path,
                    filename, host, produced_by, archive_member, observed_at, access_class,
                    state, occurrence_ref, source_version_ref, signer, metadata_artifact_id,
                    sidecar_ref, asserted_generation, tombstone_ref)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15,
                         ?16, ?17, ?18, ?19, ?20)",
                vec![
                    arg_text(&row.namespace),
                    arg_text(&row.tenant_scope),
                    arg_text(&row.content_id),
                    arg_text(&row.locator),
                    arg_text(&row.locator_type),
                    arg_opt_text(&row.display_path),
                    arg_opt_text(&row.filename),
                    arg_text(&row.host),
                    arg_opt_text(&row.produced_by),
                    arg_opt_text(&row.archive_member),
                    arg_int(row.observed_at),
                    arg_text(row.access_class.token()),
                    arg_text(row.state.token()),
                    arg_opt_text(&row.occurrence_ref),
                    arg_opt_text(&row.source_version_ref),
                    arg_text(&row.signer),
                    arg_opt_text(&row.metadata_artifact_id),
                    arg_text(&row.sidecar_ref),
                    arg_int(row.asserted_generation),
                    arg_opt_text(&row.tombstone_ref),
                ],
            ));
        }
        for entry in next.index().entries() {
            if entry.access_class.is_some() {
                continue;
            }
            let Some(tombstone_ref) = entry.tombstoned_by else {
                continue;
            };
            statements.push(Statement::with_args(
                "INSERT INTO vfs_tombstone_only
                   (namespace, tenant_scope, content_id, locator, state, observed_at, signer,
                    tombstone_ref)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                vec![
                    arg_text(&self.namespace),
                    arg_text(&self.tenant_scope),
                    arg_text(&entry.content_id.to_string()),
                    arg_text(&entry.locator.to_tagged_string()),
                    arg_text(entry.state.token()),
                    arg_int(entry.observed_at),
                    arg_text(&entry.signer),
                    arg_text(&tombstone_ref.content_id().to_string()),
                ],
            ));
        }
        for ((content_id, locator), presentation) in next.presentations().entries() {
            statements.push(Statement::with_args(
                "INSERT INTO vfs_presentations
                   (namespace, tenant_scope, content_id, locator, snapshot_id, display_path,
                    filename, host, produced_by, archive_member, metadata_artifact_id)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
                vec![
                    arg_text(&self.namespace),
                    arg_text(&self.tenant_scope),
                    arg_text(content_id),
                    arg_text(locator),
                    arg_text(&presentation.snapshot_id.content_id().to_string()),
                    arg_opt_text(&presentation.display_path),
                    arg_opt_text(&presentation.filename),
                    arg_text(&presentation.host),
                    arg_opt_text(&presentation.produced_by),
                    arg_opt_text(
                        &presentation
                            .archive_member
                            .as_ref()
                            .map(|member| vfs_location::canonical_json(&member.to_json())),
                    ),
                    arg_opt_text(&presentation.metadata_artifact_id),
                ],
            ));
        }
        for (order, record_id) in next.folded() {
            statements.push(Statement::with_args(
                "INSERT INTO vfs_folded_records (namespace, tenant_scope, order_key, record_id)
                 VALUES (?1, ?2, ?3, ?4)",
                vec![
                    arg_text(&self.namespace),
                    arg_text(&self.tenant_scope),
                    arg_text(&order.to_text()),
                    arg_text(record_id),
                ],
            ));
        }
        for record in next.unsealed() {
            statements.push(Statement::with_args(
                "INSERT INTO vfs_unsealed
                   (namespace, tenant_scope, order_key, kind, record_id, record_key)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                vec![
                    arg_text(&self.namespace),
                    arg_text(&self.tenant_scope),
                    arg_text(&record.order.to_text()),
                    arg_text(record.kind.token()),
                    arg_text(&record.id),
                    arg_text(&record.key),
                ],
            ));
        }
        for (seq, signal) in next.outbox().iter().enumerate() {
            statements.push(Statement::with_args(
                "INSERT INTO vfs_reference_outbox
                   (namespace, tenant_scope, epoch, locator, content_id, kind, cause, seq)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                vec![
                    arg_text(&signal.namespace),
                    arg_text(&signal.tenant_scope),
                    arg_text(&signal.epoch.to_text()),
                    arg_text(&signal.locator),
                    arg_text(&signal.content_id),
                    arg_text(signal.kind.token()),
                    arg_text(&signal.cause),
                    arg_int(u64::try_from(seq).unwrap_or(u64::MAX)),
                ],
            ));
        }
        statements
    }
}

impl<T: PipelineTransport> ScopeStore for TursoStore<T> {
    fn load(&self) -> Option<ScopeState> {
        self.load_state()
    }

    fn commit(
        &mut self,
        expected: Option<&ScopeCursor>,
        next: &ScopeState,
    ) -> Result<(), StoreError> {
        if next.index().namespace_id() != self.namespace
            || next.index().tenant_scope() != self.tenant_scope
        {
            return Err(StoreError::Unavailable);
        }
        let statements = self.write_statements(next);
        let mut conn = self.conn.borrow_mut();
        conn.begin().map_err(|_| StoreError::Unavailable)?;
        let outcome = (|| {
            let current = committed_cursor(&mut conn, &self.namespace, &self.tenant_scope)?;
            if current.as_ref() != expected {
                return Err(StoreError::Conflict);
            }
            conn.execute_batch(&statements)
                .map_err(|_| StoreError::Unavailable)?;
            Ok(())
        })();
        match outcome {
            Ok(()) => conn.commit().map_err(|_| StoreError::Unavailable),
            Err(error) => {
                let _ = conn.rollback();
                Err(error)
            }
        }
    }
}
