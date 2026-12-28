//! The Atlas staging tier: the versioned per-unit schema, one
//! provisioning tool, and the unit registry (developing-today/code#5669,
//! design `doc/2026-11-04T21-27-34Z_design_atlas_scaler_revision`
//! section 4.1).
//!
//! The design's staging tier is "many small DBs, free writes": one
//! database per unit of work that produces data (a queue task, a
//! session, an epic, a notes batch), each carrying the *same* versioned
//! schema — `atlas_stage` v1: `items`, `chunks_raw`, `notes`, `kv`,
//! `_schema_version` — applied by one tool. A registry (internal core
//! tier) maps unit id → staging DB, owner, sensitivity level, state
//! (open / closing / merged) and schema version.
//!
//! Scope of this module (the slice the design's foundation needs, and
//! no more):
//! * [`provision_staging_db`] creates one staging DB and applies the
//!   v1 DDL from the versioned artifact [`STAGE_V1_DDL`];
//! * [`Registry`] records units and looks them up;
//! * [`Registry::provision`] is the one tool that does both.
//! * [`stage_artifact`] is the item writer for code/config
//!   embedding entries (#1518): one `items` row plus its
//!   `chunks_raw`, carrying the confirmed definition's metadata
//!   (repo, path, commit SHA, kind, language, unit).
//! * [`stage_classified_artifact`] is the classified item writer
//!   (#12628): the producer's declared source-native classification
//!   segments are composed through the boundary splitter
//!   ([`crate::boundary::split_by_boundaries`]) into boundary-safe
//!   chunks, and one #12408 classification record per chunk — exact
//!   source offsets and effective sensitivity — is persisted in the
//!   item's `meta` for promotion to enforce
//!   ([`chunk_classifications`]).
//! * [`Registry::promote`] is the merge-on-close transition, gated on
//!   the embedding-model contract (#7648, M6 of the #6060 decision
//!   record): a unit is promoted only when its database's recorded
//!   `atlas_manifest` `embedding_model` equals the mandated model.
//!   A successful promotion writes the unit's [`MergeManifest`],
//!   branches its staging DB as the unit's archive
//!   ([`branch_staging_db_as_archive`]), and takes the unit out of
//!   every active state; the manifest and the archive are the
//!   durable record (#5669 criterion 4).
//!
//! Deliberately out of scope here (later slices of #5669): the
//! aggregator/embedder and merge-on-close promotion, the physical core
//! sensitivity stores, the session-close extraction hook, and the
//! end-to-end demo. Provisioning targets a local libSQL/SQLite file
//! today; hosted Turso creation (`turso db create`) is the deployment
//! surface the aggregator slice names, not this foundation.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use rusqlite::{Connection, OptionalExtension, params};

use crate::boundary::{ClassificationSegment, split_by_boundaries};
use crate::classification::{ClassificationProvenance, ClassificationRecord};
use crate::error::{Error, Result};
use crate::filters::Sensitivity;
use crate::metadata::{
    ItemMetadataV1Input, canonical_sensitivity_for_tier, compatibility_extras,
    write_item_metadata_v1,
};
use crate::shards::{EMBEDDING_MODEL_ID, Tier};

/// The staging schema version this build knows how to provision and
/// read. Bump only together with a new `atlas_stage_vN.sql` artifact;
/// an applied version is never edited in place (a staging DB is
/// promoted by being read, never by being migrated).
pub const STAGE_SCHEMA_VERSION: i64 = 1;

/// The v1 staging DDL, as the single versioned artifact
/// (`pkgs/atlas-search/schema/atlas_stage_v1.sql`) — the same file one
/// tool applies to every unit.
pub const STAGE_V1_DDL: &str = include_str!("../../../schema/atlas_stage_v1.sql");

/// The registry's own v1 DDL artifact
/// (`pkgs/atlas-search/schema/stage_registry_v1.sql`).
pub const REGISTRY_V1_DDL: &str = include_str!("../../../schema/stage_registry_v1.sql");

/// The exact v1 staging table set, in one place so the schema-version
/// invariant (and tests) can name it.
pub const STAGE_V1_TABLES: [&str; 5] = ["_schema_version", "items", "chunks_raw", "notes", "kv"];

/// A staging unit's lifecycle state (design 4.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnitState {
    /// Writes are free and unmediated.
    Open,
    /// Closing: the aggregator may pick it up.
    Closing,
    /// Merged: promoted, archived by a branch, dropped from active use.
    Merged,
}

impl UnitState {
    pub fn name(self) -> &'static str {
        match self {
            UnitState::Open => "open",
            UnitState::Closing => "closing",
            UnitState::Merged => "merged",
        }
    }

    pub fn parse(s: &str) -> Option<UnitState> {
        match s {
            "open" => Some(UnitState::Open),
            "closing" => Some(UnitState::Closing),
            "merged" => Some(UnitState::Merged),
            _ => None,
        }
    }
}

impl std::fmt::Display for UnitState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.name())
    }
}

/// One row of the registry: unit id → staging DB, owner, sensitivity
/// level, state, schema version (design 4.1), plus the corpus's
/// recorded embedding-model identity (#8623 slice 2).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StagingUnit {
    pub unit_id: String,
    /// The staging database's location as the provisioning tool
    /// recorded it (a local file path today).
    pub db_uri: String,
    pub owner: String,
    /// Physical sensitivity level (design 4.2: public / internal /
    /// secret; the default is internal).
    pub sensitivity: Tier,
    pub state: UnitState,
    pub schema_version: i64,
    pub created_at: String,
    pub updated_at: String,
    /// The embedding model + pipeline identity this corpus's vectors
    /// are recorded as produced with
    /// ([`crate::shards::EMBEDDING_MODEL_ID`]). Recorded at provision
    /// time; ingestion refuses a corpus whose recorded identity is not
    /// the mandated one, and the re-embed job updates it when it
    /// rebuilds the corpus under a new model.
    pub embedding_model: String,
}

/// The failure code the stale-census check reports (#18768,
/// design #9097 section 5): the runbook name a failed check points
/// at, so an operator (or the drain sweep's report) can name the
/// remedy from the failure alone.
pub const CENSUS_STALE_CODE: &str = "runbook/census-stale";

/// How old the newest census row may be, in seconds, before a leg
/// that advanced after it makes the census stale: 7 days (#18768).
pub const CENSUS_STALE_AFTER_SECS: i64 = 7 * 86_400;

/// One shard's census counts (#18768): sessions and messages are
/// `items` rows of those kinds in the shard's staging DB; chunks
/// are its `chunks_raw` rows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ShardCounts {
    pub sessions: i64,
    pub messages: i64,
    pub chunks: i64,
}

/// What wrote a census row (#18768).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CensusKind {
    /// Written by [`Registry::promote`] in the watermark transaction.
    Promote,
    /// Written by a manual recount ([`Registry::record_manual_census`]).
    Manual,
}

impl CensusKind {
    pub fn name(self) -> &'static str {
        match self {
            CensusKind::Promote => "promote",
            CensusKind::Manual => "manual",
        }
    }

    pub fn parse(s: &str) -> Option<CensusKind> {
        match s {
            "promote" => Some(CensusKind::Promote),
            "manual" => Some(CensusKind::Manual),
            _ => None,
        }
    }
}

/// One census row (#18768): a measurement of the served corpus at
/// a moment in time. `per_shard` maps each merged unit (shard) id
/// to its counts; `sessions` / `messages` / `chunks` are the corpus
/// totals across those shards.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CensusRow {
    pub id: i64,
    pub corpus_watermark: i64,
    pub measured_at: String,
    pub kind: CensusKind,
    pub sessions: i64,
    pub messages: i64,
    pub chunks: i64,
    pub per_shard: std::collections::BTreeMap<String, ShardCounts>,
}

impl CensusRow {
    /// The row's corpus totals as a [`ShardCounts`].
    pub fn totals(&self) -> ShardCounts {
        ShardCounts {
            sessions: self.sessions,
            messages: self.messages,
            chunks: self.chunks,
        }
    }
}

/// One leg's last source-cursor advance, as the stale-census check
/// consumes it (#18768): the leg's name and the ISO-8601 UTC time
/// its cursor last advanced.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LegAdvance {
    pub leg: String,
    pub advanced_at: String,
}

/// A publish pair for the stale-census check's repeated-counts leg
/// (#18768): the previous publish's counts and when it happened,
/// and the counts the new publish is about to report.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RepeatedPublish {
    pub previous: ShardCounts,
    pub previous_published_at: String,
    pub current: ShardCounts,
    pub published_at: String,
}

/// Immutable audit record written as part of a successful promotion.
///
/// `generation` is the manifest generation identity (#22811): the
/// first promotion of a unit id writes generation 1, and when a
/// unit id is re-registered as a replacement unit and promoted
/// again, the new record replaces the old one at generation + 1 —
/// so the durable record for a unit id always describes its latest
/// promoted staged set, and successive promotions of one id are
/// distinguishable. A manifest built standalone by
/// `build_merge_manifest` (not yet written by a promotion) carries
/// generation 1, the generation a first promotion of that staged
/// set would record.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MergeManifest {
    pub unit_id: String,
    pub rows_in: i64,
    pub rows_promoted: i64,
    pub content_hash: String,
    pub embedding_model: String,
    pub promoted_at: String,
    pub generation: i64,
}

// ------------------------------------------------------- provisioning --

/// Create one staging DB at `path` and apply the v1 DDL. The
/// destination must be a new or empty database: applying v1 over an
/// existing staging set is an error, not a silent no-op, so a
/// re-provision can never half-clobber a unit's data. On success the
/// database reports `_schema_version = 1` and exactly
/// [`STAGE_V1_TABLES`].
pub fn provision_staging_db(path: &Path) -> Result<()> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent)
            .map_err(|e| Error::backend(format!("staging: creating {}: {e}", parent.display())))?;
    }
    let conn = open(path)?;
    let existing = user_tables(&conn)?;
    if !existing.is_empty() {
        return Err(Error::fatal(format!(
            "staging: {} is not empty (tables: {}); refusing to re-provision",
            path.display(),
            existing.into_iter().collect::<Vec<_>>().join(", ")
        )));
    }
    conn.execute_batch(STAGE_V1_DDL).map_err(|e| {
        Error::backend(format!(
            "staging: applying v1 DDL to {}: {e}",
            path.display()
        ))
    })?;
    check_stage_schema(&conn)?;
    Ok(())
}

/// The `_schema_version` a staging database reports.
pub fn schema_version(conn: &Connection) -> Result<i64> {
    conn.query_row("SELECT version FROM _schema_version", [], |r| r.get(0))
        .map_err(|e| Error::backend(format!("staging: reading _schema_version: {e}")))
}

/// The set of user tables in a database (internal SQLite tables
/// excluded), used both for the empty check and the table-set
/// invariant.
pub fn user_tables(conn: &Connection) -> Result<BTreeSet<String>> {
    let mut stmt = conn
        .prepare("SELECT name FROM sqlite_master WHERE type = 'table' AND name NOT LIKE 'sqlite_%'")
        .map_err(|e| Error::backend(format!("staging: listing tables: {e}")))?;
    let rows = stmt
        .query_map([], |r| r.get::<_, String>(0))
        .map_err(|e| Error::backend(format!("staging: listing tables: {e}")))?;
    let mut out = BTreeSet::new();
    for row in rows {
        out.insert(row.map_err(|e| Error::backend(format!("staging: listing tables: {e}")))?);
    }
    Ok(out)
}

/// Assert a database is exactly a v1 staging DB: `_schema_version = 1`
/// and the exact [`STAGE_V1_TABLES`] table set. This is the invariant
/// the schema oracle checks. One deliberate consequence: a promoted
/// unit's DB no longer satisfies it — promotion stamps a sixth
/// table (`atlas_manifest`) into the unit DB, which is what closes
/// it to further `stage_artifact` writes (see
/// [`crate::aggregate`]'s step 4; #13284).
pub fn check_stage_schema(conn: &Connection) -> Result<()> {
    let version = schema_version(conn)?;
    if version != STAGE_SCHEMA_VERSION {
        return Err(Error::fatal(format!(
            "staging: schema version {version} (want {STAGE_SCHEMA_VERSION})"
        )));
    }
    let want: BTreeSet<&str> = STAGE_V1_TABLES.into_iter().collect();
    let got = user_tables(conn)?;
    let got_refs: BTreeSet<&str> = got.iter().map(String::as_str).collect();
    if got_refs != want {
        return Err(Error::fatal(format!(
            "staging: table set {:?} (want {:?})",
            got, STAGE_V1_TABLES
        )));
    }
    Ok(())
}

// ------------------------------------------------------------- items --

/// The #1518 whole-file ceiling: a small config at or below this
/// size stages as one whole-file unit. Above it, the artifact is
/// split into declaration-sized chunks (see [`chunk_artifact_text`]).
pub const WHOLE_FILE_MAX_BYTES: usize = 32 * 1024;

/// The hard ceiling for one `chunks_raw` chunk: a single
/// declaration larger than this is split further at line
/// boundaries (never mid-line), so no chunk is unbounded.
pub const MAX_CHUNK_BYTES: usize = 64 * 1024;

/// One repository artifact to stage as a code/config embedding
/// entry (#1518, definition in
/// `doc/2026-11-14T19-00-00Z_design_code-config-embeddings.md`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArtifactEntry {
    /// The entry kind: `prose` | `code` | `config`.
    pub kind: String,
    /// The repository the bytes came from (e.g. `developing-today/code`).
    pub repo: String,
    /// The artifact's path inside the repo.
    pub path: String,
    /// The commit SHA the bytes were read at. Together with repo
    /// and path this is the entry's source-of-truth pointer: the
    /// repo at that revision is the truth; the embedding is a cache.
    pub commit_sha: String,
    /// The artifact language (`yaml`, `toml`, `rust`, ...).
    pub language: String,
    /// The existing basic sensitivity classification; recorded on
    /// the row, as for every staged item.
    pub sensitivity: Tier,
    /// The artifact's full text.
    pub text: String,
}

/// One staged item, read back from a staging DB ([`list_staged_items`]),
/// with its full text and chunk count.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StagedItem {
    pub id: i64,
    pub unit_id: String,
    pub kind: String,
    pub source: Option<String>,
    pub text: String,
    pub sensitivity: String,
    pub created_at: String,
    pub meta: Option<String>,
    pub chunk_count: i64,
}

fn artifact_source(entry: &ArtifactEntry) -> String {
    format!("{}:{}@{}", entry.repo, entry.path, entry.commit_sha)
}

fn is_top_level_declaration(line: &str) -> bool {
    let t = line.trim_end_matches(['\n', '\r']);
    !t.is_empty() && !t.starts_with([' ', '\t', '#']) && (t.contains(':') || t.ends_with('{'))
}

/// Split artifact text into `chunks_raw` chunks under the #1518
/// unit rules: at or below [`WHOLE_FILE_MAX_BYTES`] the whole text
/// is one chunk; above it, chunks break before top-level
/// declaration lines (a non-indented, non-comment line carrying a
/// `:` or opening a block), and any chunk still over
/// [`MAX_CHUNK_BYTES`] is split further at line boundaries and, for a
/// single overlong line, at UTF-8 character boundaries. The
/// chunks always partition the input exactly: concatenating them
/// reproduces `text` byte for byte.
pub fn chunk_artifact_text(text: &str) -> Vec<String> {
    if text.len() <= WHOLE_FILE_MAX_BYTES {
        return vec![text.to_string()];
    }
    let mut starts: Vec<usize> = vec![0];
    let mut offset = 0usize;
    for line in text.split_inclusive('\n') {
        if offset > 0 && is_top_level_declaration(line) {
            starts.push(offset);
        }
        offset += line.len();
    }
    starts.push(text.len());
    let mut chunks = Vec::new();
    for w in starts.windows(2) {
        let piece = &text[w[0]..w[1]];
        if piece.len() <= MAX_CHUNK_BYTES {
            chunks.push(piece.to_string());
            continue;
        }
        // One declaration over the hard ceiling: split at line
        // boundaries, then split any individual overlong line at
        // UTF-8 character boundaries.
        let mut start = 0usize;
        let mut acc = 0usize;
        for line in piece.split_inclusive('\n') {
            if line.len() > MAX_CHUNK_BYTES {
                if acc > 0 {
                    chunks.push(piece[start..start + acc].to_string());
                    start += acc;
                }
                let mut line_start = 0usize;
                while line.len() - line_start > MAX_CHUNK_BYTES {
                    let remaining = &line[line_start..];
                    let end = line_start
                        + remaining
                            .char_indices()
                            .map(|(idx, _)| idx)
                            .chain(std::iter::once(remaining.len()))
                            .take_while(|idx| *idx <= MAX_CHUNK_BYTES)
                            .last()
                            .expect("a UTF-8 boundary exists within the byte limit");
                    chunks.push(line[line_start..end].to_string());
                    line_start = end;
                }
                acc = line.len() - line_start;
                if acc > 0 {
                    chunks.push(line[line_start..].to_string());
                    start += line.len();
                    acc = 0;
                }
                continue;
            }
            if acc > 0 && acc + line.len() > MAX_CHUNK_BYTES {
                chunks.push(piece[start..start + acc].to_string());
                start += acc;
                acc = 0;
            }
            acc += line.len();
        }
        if acc > 0 {
            chunks.push(piece[start..start + acc].to_string());
        }
    }
    chunks
}

pub(crate) fn sha256_hex(text: &str) -> String {
    use sha2::{Digest, Sha256};
    let digest = Sha256::digest(text.as_bytes());
    digest.iter().map(|b| format!("{b:02x}")).collect()
}

/// Stage one code/config artifact into a v1 staging DB as one
/// `items` row plus its `chunks_raw` rows, per the #1518
/// definition: `source` carries the source-of-truth pointer
/// (`repo:path@commit_sha`) and `meta` the required metadata set
/// (repo, path, commit_sha, kind, language, unit, embedded_at).
/// Returns the new item's id. The DB must already be a v1 staging
/// DB ([`check_stage_schema`]); vectors are produced later, at
/// promotion, as for every staged item.
pub fn stage_artifact(
    conn: &Connection,
    unit_id: &str,
    entry: &ArtifactEntry,
    now: &str,
) -> Result<i64> {
    check_stage_schema(conn)?;
    let chunks = chunk_artifact_text(&entry.text);
    let unit = if entry.text.len() <= WHOLE_FILE_MAX_BYTES {
        "whole-file"
    } else {
        "declaration"
    };
    let source = artifact_source(entry);
    let legacy_metadata = serde_json::json!({
        "repo": entry.repo,
        "path": entry.path,
        "commit_sha": entry.commit_sha,
        "kind": entry.kind,
        "language": entry.language,
        "unit": unit,
        "embedded_at": now,
        "chunks": chunks.len(),
    });
    let meta = write_item_metadata_v1(
        ItemMetadataV1Input {
            unit_id,
            source: &source,
            text: &entry.text,
            kind: &entry.kind,
            sensitivity: canonical_sensitivity_for_tier(entry.sensitivity),
            chunking_strategy: unit,
            chunk_count: chunks.len(),
            producer: "stage_artifact",
            staged_at: now,
        },
        &legacy_metadata,
    )?;
    conn.execute(
        "INSERT INTO items (unit_id, kind, source, text, sensitivity, created_at, meta) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        params![
            unit_id,
            entry.kind,
            source,
            entry.text,
            entry.sensitivity.name(),
            now,
            meta,
        ],
    )
    .map_err(|e| Error::backend(format!("staging: inserting item for {}: {e}", entry.path)))?;
    let item_id = conn.last_insert_rowid();
    for (idx, chunk) in chunks.iter().enumerate() {
        conn.execute(
            "INSERT INTO chunks_raw (item_id, idx, text, content_hash, created_at) \
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![item_id, idx as i64, chunk, sha256_hex(chunk), now],
        )
        .map_err(|e| {
            Error::backend(format!(
                "staging: inserting chunk {idx} for {}: {e}",
                entry.path
            ))
        })?;
    }
    Ok(item_id)
}

/// Stage one accepted sweep item by its content address. The content
/// address is the idempotency key shared with `sweep::CandidateFacts`:
/// a retry returns `false` without adding rows, while the first write
/// inserts the item, chunks, and key atomically. This only writes to a
/// staging DB; it does not promote or delete anything.
pub fn stage_sweep_item(
    conn: &Connection,
    unit_id: &str,
    source_class: &str,
    source_ref: &str,
    content_address: &str,
    text: &str,
    sensitivity: Tier,
    now: &str,
) -> Result<bool> {
    stage_sweep_item_with_owner(
        conn,
        unit_id,
        source_class,
        source_ref,
        content_address,
        text,
        sensitivity,
        now,
        None,
    )
}

// Only the ID leg supplies a stamp, from an admitted event. A source
// string received through the generic sweep API never asserts ownership.
#[allow(clippy::too_many_arguments)]
pub(crate) fn stage_sweep_item_with_owner(
    conn: &Connection,
    unit_id: &str,
    source_class: &str,
    source_ref: &str,
    content_address: &str,
    text: &str,
    sensitivity: Tier,
    now: &str,
    owner: Option<&str>,
) -> Result<bool> {
    check_stage_schema(conn)?;
    if sensitivity == Tier::Secret {
        return Err(Error::fatal(
            "staging: secret-tier sweep items must be held until a local embedder route exists",
        ));
    }
    let key = format!("sweep-content:{content_address}");
    conn.execute_batch("BEGIN IMMEDIATE")
        .map_err(|e| Error::backend(format!("staging: beginning sweep item transaction: {e}")))?;
    let result = (|| {
        let existing_text: Option<String> = conn
            .query_row(
                "SELECT i.text FROM kv k JOIN items i ON i.id = CAST(k.value AS INTEGER) WHERE k.key = ?1",
                [&key],
                |r| r.get(0),
            )
            .optional()
            .map_err(|e| Error::backend(format!("staging: checking content address: {e}")))?;
        if let Some(existing_text) = existing_text {
            if existing_text != text {
                return Err(Error::fatal(format!(
                    "staging: content address {content_address:?} already names different text"
                )));
            }
            return Ok(false);
        }
        let chunks = chunk_artifact_text(text);
        // The caller's tier is an explicit sensitivity decision for the
        // whole sweep item (the adapters delegate classification to the
        // caller), so each chunk carries a classification record at that
        // tier. Without records, promotion fails closed to
        // `secret-bearing` and the item is invisible below the
        // full-trust ceiling (#21438).
        let classification = caller_tier_classification(
            source_ref,
            &chunks,
            sensitivity,
            now,
            SWEEP_CLASSIFICATION_METHOD,
        );
        let mut legacy_metadata = serde_json::json!({
            "source_class": source_class,
            "source_ref": source_ref,
            "content_address": content_address,
            "chunks": chunks.len(),
            "classification": classification,
        });
        // Stage v1 has a fixed table set. Keep the generic dimension
        // in the same item transaction until the publisher knows the
        // session ID for this event's message.
        if let Some(author) = owner {
            legacy_metadata["generic_labels"] = serde_json::json!({
                (crate::launchpad::OWNER_DIMENSION): [author]
            });
        }
        let meta = write_item_metadata_v1(
            ItemMetadataV1Input {
                unit_id,
                source: source_ref,
                text,
                kind: "prose",
                sensitivity: canonical_sensitivity_for_tier(sensitivity),
                chunking_strategy: "boundary-safe",
                chunk_count: chunks.len(),
                producer: "stage_sweep_item",
                staged_at: now,
            },
            &legacy_metadata,
        )?;
        conn.execute(
            "INSERT INTO items (unit_id, kind, source, text, sensitivity, created_at, meta) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                unit_id,
                source_class,
                source_ref,
                text,
                sensitivity.name(),
                now,
                meta
            ],
        )
        .map_err(|e| Error::backend(format!("staging: inserting sweep item {source_ref}: {e}")))?;
        let item_id = conn.last_insert_rowid();
        for (idx, chunk) in chunks.iter().enumerate() {
            conn.execute(
                "INSERT INTO chunks_raw (item_id, idx, text, content_hash, created_at) \
                 VALUES (?1, ?2, ?3, ?4, ?5)",
                params![item_id, idx as i64, chunk, sha256_hex(chunk), now],
            )
            .map_err(|e| Error::backend(format!("staging: inserting sweep chunk {idx}: {e}")))?;
        }
        conn.execute(
            "INSERT INTO kv (key, value, updated_at) VALUES (?1, ?2, ?3)",
            params![key, item_id.to_string(), now],
        )
        .map_err(|e| Error::backend(format!("staging: recording sweep content address: {e}")))?;
        Ok(true)
    })();
    match result {
        Ok(inserted) => match conn.execute_batch("COMMIT") {
            Ok(()) => Ok(inserted),
            Err(e) => {
                let _ = conn.execute_batch("ROLLBACK");
                Err(Error::backend(format!(
                    "staging: committing sweep item: {e}"
                )))
            }
        },
        Err(err) => {
            let _ = conn.execute_batch("ROLLBACK");
            Err(err)
        }
    }
}

/// [`stage_artifact`] against a staging DB file: the form the
/// `atlas-stage ingest` tool calls, so the CLI needs no DB handle
/// of its own.
pub fn stage_artifact_in_db(
    db: &Path,
    unit_id: &str,
    entry: &ArtifactEntry,
    now: &str,
) -> Result<i64> {
    let conn = open(db)?;
    stage_artifact(&conn, unit_id, entry, now)
}

/// One chunk's persisted classification, read back from a staged
/// item's per-embed records ([`stage_classified_artifact`]): the
/// chunk's exact byte range in the item's text, its effective
/// sensitivity, and whether the boundary/decision behind it was
/// uncertain (and therefore handled at `secret-bearing`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChunkClassification {
    pub start: usize,
    pub end: usize,
    pub sensitivity: Sensitivity,
    pub uncertain: bool,
    pub embed_id: String,
}

/// The provenance actor recorded on classification records written
/// by [`stage_classified_artifact`].
pub const CLASSIFICATION_ACTOR: &str = "atlas-stage";

/// The decision method recorded on those records: the records are
/// the staging-time composition of the producer's declared segments
/// through the boundary splitter (#12403).
pub const CLASSIFICATION_METHOD: &str = "boundary-split";

/// The decision method recorded on classification records written by
/// [`stage_sweep_item`]: every chunk takes the tier the sweep caller
/// assigned to the whole item.
pub const SWEEP_CLASSIFICATION_METHOD: &str = "sweep-caller-tier";

/// The chunk sensitivity for an item staged at `tier`, in the same
/// vocabulary promotion writes for classified chunks.
fn tier_chunk_sensitivity(tier: Tier) -> Sensitivity {
    match tier {
        Tier::Public => Sensitivity::Public,
        Tier::Internal => Sensitivity::Internal,
        Tier::Secret => Sensitivity::Sensitive,
    }
}

/// Classification records for a producer whose tier is an explicit
/// decision for the whole item (#21438): one certain #12408 record
/// per chunk at that tier, ranges covering `chunks` end to end, with
/// `method` in the provenance. `chunks` must partition the item text
/// in order, as [`chunk_artifact_text`] does.
pub(crate) fn caller_tier_classification(
    source: &str,
    chunks: &[String],
    tier: Tier,
    now: &str,
    method: &str,
) -> Vec<serde_json::Value> {
    let sensitivity = tier_chunk_sensitivity(tier);
    let mut start = 0usize;
    chunks
        .iter()
        .enumerate()
        .map(|(idx, chunk)| {
            let end = start + chunk.len();
            let record =
                record_json_with_method(source, idx, start, end, sensitivity, false, now, method);
            start = end;
            record
        })
        .collect()
}

/// Build the #12408 classification record for one staged chunk, as
/// JSON. The chunk's exact byte range and uncertainty ride as record
/// extras (`start` / `end` / `uncertain`), which
/// [`ClassificationRecord`] preserves verbatim, so the persisted
/// record carries offsets and effective sensitivity together.
fn classification_record_json(
    source: &str,
    idx: usize,
    start: usize,
    end: usize,
    sensitivity: Sensitivity,
    uncertain: bool,
    now: &str,
) -> serde_json::Value {
    record_json_with_method(
        source,
        idx,
        start,
        end,
        sensitivity,
        uncertain,
        now,
        CLASSIFICATION_METHOD,
    )
}

#[allow(clippy::too_many_arguments)]
fn record_json_with_method(
    source: &str,
    idx: usize,
    start: usize,
    end: usize,
    sensitivity: Sensitivity,
    uncertain: bool,
    now: &str,
    method: &str,
) -> serde_json::Value {
    let mut extras = serde_json::Map::new();
    extras.insert("start".into(), serde_json::json!(start));
    extras.insert("end".into(), serde_json::json!(end));
    extras.insert("uncertain".into(), serde_json::json!(uncertain));
    ClassificationRecord {
        schema_version: 1,
        embed_id: format!("{source}#chunk-{idx}"),
        sensitivity,
        disposition: None,
        provenance: ClassificationProvenance {
            actor: CLASSIFICATION_ACTOR.to_string(),
            decided_at: now.to_string(),
            method: method.to_string(),
            method_version: "1".to_string(),
            config_version: "1".to_string(),
            evidence_refs: vec![source.to_string()],
            previous_decision_id: None,
            extras: serde_json::Map::new(),
        },
        extras,
    }
    .to_json()
}

/// Read one persisted classification record back, failing closed: a
/// record that does not parse, or whose uncertainty flag is absent,
/// is `secret-bearing` and uncertain (the #12408 convention: an
/// unrecognized sensitivity already resolves to `secret-bearing`
/// inside [`ClassificationRecord::parse`]).
fn chunk_classification_from_json(value: &serde_json::Value) -> ChunkClassification {
    let Ok(record) = ClassificationRecord::parse(value.clone()) else {
        return ChunkClassification {
            start: 0,
            end: 0,
            sensitivity: Sensitivity::Sensitive,
            uncertain: true,
            embed_id: String::new(),
        };
    };
    ChunkClassification {
        start: record
            .extras
            .get("start")
            .and_then(serde_json::Value::as_u64)
            .unwrap_or(0) as usize,
        end: record
            .extras
            .get("end")
            .and_then(serde_json::Value::as_u64)
            .unwrap_or(0) as usize,
        sensitivity: record.sensitivity,
        uncertain: record
            .extras
            .get("uncertain")
            .and_then(serde_json::Value::as_bool)
            .unwrap_or(true),
        embed_id: record.embed_id,
    }
}

/// The persisted per-chunk classifications of one staged item, in
/// chunk order: `None` for an item staged without classification
/// (the legacy [`stage_artifact`] path — promotion fails closed to
/// `secret-bearing` for those), `Some` for an item staged by
/// [`stage_classified_artifact`] or [`stage_sweep_item`]. Malformed records fail closed per
/// record (see [`chunk_classification_from_json`]).
pub fn chunk_classifications(
    conn: &Connection,
    item_id: i64,
) -> Result<Option<Vec<ChunkClassification>>> {
    let meta: Option<String> = conn
        .query_row(
            "SELECT meta FROM items WHERE id = ?1",
            params![item_id],
            |r| r.get(0),
        )
        .optional()
        .map_err(|e| Error::backend(format!("staging: reading item {item_id} meta: {e}")))?
        .flatten();
    let Some(meta) = meta else {
        return Ok(None);
    };
    let Some(extras) = compatibility_extras(meta.as_bytes()) else {
        return Err(Error::fatal(format!(
            "staging: item {item_id} metadata cannot be safely projected"
        )));
    };
    let Some(records) = extras.get("classification").and_then(|v| v.as_array()) else {
        return Ok(None);
    };
    Ok(Some(
        records.iter().map(chunk_classification_from_json).collect(),
    ))
}

/// Split one boundary chunk's byte range further at line
/// boundaries so no piece exceeds [`MAX_CHUNK_BYTES`]. Pieces stay
/// inside the chunk's range, so they inherit its classification and
/// can never cross a boundary; a single line over the ceiling stays
/// whole (no boundary exists inside it), as in
/// [`chunk_artifact_text`].
fn split_range_at_lines(text: &str, start: usize, end: usize) -> Vec<(usize, usize)> {
    let piece = &text[start..end];
    let mut out = Vec::new();
    let mut piece_start = 0usize;
    let mut acc = 0usize;
    for line in piece.split_inclusive('\n') {
        if acc > 0 && acc + line.len() > MAX_CHUNK_BYTES {
            out.push((start + piece_start, start + piece_start + acc));
            piece_start += acc;
            acc = 0;
        }
        acc += line.len();
    }
    if acc > 0 {
        out.push((start + piece_start, start + piece_start + acc));
    }
    out
}

/// Stage one code/config artifact whose producer declared
/// source-native classification segments (#12403 wiring, #12628):
/// like [`stage_artifact`], but the `chunks_raw` chunks are the
/// boundary-safe chunks of [`split_by_boundaries`] over the declared
/// `segments` — no chunk crosses a declared boundary, and gaps,
/// overlaps and uncertain declarations fail closed to
/// `secret-bearing` chunks — and the item's `meta` carries one #12408
/// classification record per chunk (see
/// [`classification_record_json`]) with the chunk's exact source
/// offsets and effective sensitivity. The item row's own
/// `sensitivity` keeps the [`ArtifactEntry`] semantics (the entry's
/// declared tier); the per-chunk records are the effective
/// classification promotion enforces. Segment *declaration* stays
/// with the producer (the classifier / boundary detector); staging
/// composes declarations into chunks and records.
pub fn stage_classified_artifact(
    conn: &Connection,
    unit_id: &str,
    entry: &ArtifactEntry,
    segments: &[ClassificationSegment],
    now: &str,
) -> Result<i64> {
    check_stage_schema(conn)?;
    // Final chunk ranges: boundary chunks, sub-split at line
    // boundaries only where one chunk exceeds the chunk ceiling.
    let mut ranges: Vec<(usize, usize, Sensitivity, bool)> = Vec::new();
    for chunk in split_by_boundaries(&entry.text, segments) {
        if chunk.end - chunk.start <= MAX_CHUNK_BYTES {
            ranges.push((chunk.start, chunk.end, chunk.sensitivity, chunk.uncertain));
        } else {
            for (s, e) in split_range_at_lines(&entry.text, chunk.start, chunk.end) {
                ranges.push((s, e, chunk.sensitivity, chunk.uncertain));
            }
        }
    }
    let source = artifact_source(entry);
    let records: Vec<serde_json::Value> = ranges
        .iter()
        .enumerate()
        .map(|(idx, &(start, end, sensitivity, uncertain))| {
            classification_record_json(&source, idx, start, end, sensitivity, uncertain, now)
        })
        .collect();
    let legacy_metadata = serde_json::json!({
        "repo": entry.repo,
        "path": entry.path,
        "commit_sha": entry.commit_sha,
        "kind": entry.kind,
        "language": entry.language,
        "unit": "boundary",
        "embedded_at": now,
        "chunks": ranges.len(),
        "classification": records,
    });
    let meta = write_item_metadata_v1(
        ItemMetadataV1Input {
            unit_id,
            source: &source,
            text: &entry.text,
            kind: &entry.kind,
            sensitivity: canonical_sensitivity_for_tier(entry.sensitivity),
            chunking_strategy: "classification-boundary",
            chunk_count: ranges.len(),
            producer: "stage_classified_artifact",
            staged_at: now,
        },
        &legacy_metadata,
    )?;
    conn.execute(
        "INSERT INTO items (unit_id, kind, source, text, sensitivity, created_at, meta) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        params![
            unit_id,
            entry.kind,
            source,
            entry.text,
            entry.sensitivity.name(),
            now,
            meta,
        ],
    )
    .map_err(|e| Error::backend(format!("staging: inserting item for {}: {e}", entry.path)))?;
    let item_id = conn.last_insert_rowid();
    for (idx, &(start, end, _, _)) in ranges.iter().enumerate() {
        let chunk = &entry.text[start..end];
        conn.execute(
            "INSERT INTO chunks_raw (item_id, idx, text, content_hash, created_at) \
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![item_id, idx as i64, chunk, sha256_hex(chunk), now],
        )
        .map_err(|e| {
            Error::backend(format!(
                "staging: inserting chunk {idx} for {}: {e}",
                entry.path
            ))
        })?;
    }
    Ok(item_id)
}

/// [`stage_classified_artifact`] against a staging DB file: the
/// form the `atlas-stage ingest --segments` tool calls.
pub fn stage_classified_artifact_in_db(
    db: &Path,
    unit_id: &str,
    entry: &ArtifactEntry,
    segments: &[ClassificationSegment],
    now: &str,
) -> Result<i64> {
    let conn = open(db)?;
    stage_classified_artifact(&conn, unit_id, entry, segments, now)
}

/// Read back the items staged in a v1 staging DB, optionally only
/// one unit's, each with its chunk count.
pub fn list_staged_items(conn: &Connection, unit_id: Option<&str>) -> Result<Vec<StagedItem>> {
    check_stage_schema(conn)?;
    let mut stmt = conn
        .prepare(
            "SELECT i.id, i.unit_id, i.kind, i.source, i.text, i.sensitivity, i.created_at, i.meta, \
             (SELECT COUNT(*) FROM chunks_raw c WHERE c.item_id = i.id) \
             FROM items i WHERE (?1 IS NULL OR i.unit_id = ?1) ORDER BY i.id",
        )
        .map_err(|e| Error::backend(format!("staging: listing items: {e}")))?;
    let rows = stmt
        .query_map(params![unit_id], |r| {
            Ok(StagedItem {
                id: r.get(0)?,
                unit_id: r.get(1)?,
                kind: r.get(2)?,
                source: r.get(3)?,
                text: r.get(4)?,
                sensitivity: r.get(5)?,
                created_at: r.get(6)?,
                meta: r.get(7)?,
                chunk_count: r.get(8)?,
            })
        })
        .map_err(|e| Error::backend(format!("staging: listing items: {e}")))?;
    let mut out = Vec::new();
    for row in rows {
        out.push(row.map_err(|e| Error::backend(format!("staging: listing items: {e}")))?);
    }
    Ok(out)
}

/// [`list_staged_items`] against a staging DB file.
pub fn list_staged_items_in_db(db: &Path, unit_id: Option<&str>) -> Result<Vec<StagedItem>> {
    let conn = open(db)?;
    list_staged_items(&conn, unit_id)
}

// ---------------------------------------------------------- registry --

/// The staging-unit registry (design 4.1: unit id → staging DB, owner,
/// sensitivity level, state, schema version). Backed by a libSQL/SQLite
/// file so the foundation works offline; the internal-core-tier
/// placement is the deployment choice, not this API's.
pub struct Registry {
    conn: Connection,
}

impl Registry {
    /// Open (creating if needed) a registry at `path` and ensure its
    /// v1 table exists.
    pub fn open(path: &Path) -> Result<Registry> {
        if let Some(parent) = path.parent()
            && !parent.as_os_str().is_empty()
        {
            std::fs::create_dir_all(parent).map_err(|e| {
                Error::backend(format!("registry: creating {}: {e}", parent.display()))
            })?;
        }
        let conn = open(path)?;
        ensure_registry(&conn)?;
        Ok(Registry { conn })
    }

    /// The registry's connection, for sibling modules that keep their
    /// own tables in the registry DB (the ingest gate's records).
    pub(crate) fn conn(&self) -> &Connection {
        &self.conn
    }

    /// An in-memory registry (tests, ephemeral tools).
    pub fn in_memory() -> Result<Registry> {
        let conn = Connection::open_in_memory()
            .map_err(|e| Error::backend(format!("registry: opening memory db: {e}")))?;
        ensure_registry(&conn)?;
        Ok(Registry { conn })
    }

    /// The one provisioning tool: create the unit's staging DB, apply
    /// the v1 schema, and register the unit as `open`. The unit's
    /// recorded embedding-model identity is the mandated model
    /// (#8623 slice 2): every corpus starts unified, and a model
    /// change afterwards is an explicit re-embed, never silent drift.
    pub fn provision(
        &self,
        staging_db: &Path,
        unit_id: &str,
        owner: &str,
        sensitivity: Tier,
        now: &str,
    ) -> Result<StagingUnit> {
        provision_staging_db(staging_db)?;
        // Persist an absolute path: a relative one is only meaningful
        // in the provisioning process's working directory, so a
        // registry read from any other directory would resolve the
        // unit's db_uri to a different (or nonexistent) database
        // (Codex P2, PR #7365).
        let db_path = absolute_path(staging_db);
        let unit = StagingUnit {
            unit_id: unit_id.to_string(),
            db_uri: db_path.to_string_lossy().into_owned(),
            owner: owner.to_string(),
            sensitivity,
            state: UnitState::Open,
            schema_version: STAGE_SCHEMA_VERSION,
            created_at: now.to_string(),
            updated_at: now.to_string(),
            embedding_model: EMBEDDING_MODEL_ID.to_string(),
        };
        // If registration fails, remove the just-provisioned database:
        // leaving it behind would strand an unregistered staging DB
        // that a retry can neither re-provision (the non-empty check
        // refuses) nor recover through the CLI (Codex P2, PR #7365).
        // Cleanup is best-effort; the registration error is the one
        // the caller needs.
        if let Err(e) = self.register(&unit) {
            remove_staging_db(&db_path);
            return Err(e);
        }
        Ok(unit)
    }

    /// Insert (or replace) a unit record. Re-registering a unit id
    /// overwrites it — the registry is a mapping, not an append log.
    /// The record carries the unit's embedding-model identity (#8623
    /// slice 2); callers that re-register an existing corpus must pass
    /// the recorded identity back unchanged unless the corpus was
    /// just rebuilt under a new model by the re-embed job.
    pub fn register(&self, unit: &StagingUnit) -> Result<()> {
        self.conn
            .execute(
                "INSERT INTO staging_units \
                 (unit_id, db_uri, owner, sensitivity, state, schema_version, created_at, updated_at, embedding_model) \
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9) \
                 ON CONFLICT(unit_id) DO UPDATE SET \
                   db_uri = excluded.db_uri, owner = excluded.owner, \
                   sensitivity = excluded.sensitivity, state = excluded.state, \
                   schema_version = excluded.schema_version, updated_at = excluded.updated_at, \
                   embedding_model = excluded.embedding_model",
                params![
                    unit.unit_id,
                    unit.db_uri,
                    unit.owner,
                    unit.sensitivity.name(),
                    unit.state.name(),
                    unit.schema_version,
                    unit.created_at,
                    unit.updated_at,
                    unit.embedding_model,
                ],
            )
            .map_err(|e| Error::backend(format!("registry: registering {}: {e}", unit.unit_id)))?;
        Ok(())
    }

    /// The ingestion-time embedding-identity check (#8623 slice 2):
    /// refuse a corpus whose recorded model is not the mandated one.
    /// Ingestion paths call this for an already-registered corpus
    /// before staging into it, so a corpus recorded under a retired
    /// model fails loudly instead of mixing incomparable vectors into
    /// one corpus. A corpus recorded under the mandated model passes.
    pub fn assert_corpus_model(&self, unit_id: &str) -> Result<()> {
        let unit = self.lookup(unit_id)?.ok_or_else(|| {
            Error::fatal(format!("registry: no staging unit {unit_id:?} to check"))
        })?;
        if unit.embedding_model == EMBEDDING_MODEL_ID {
            return Ok(());
        }
        Err(Error::fatal(format!(
            "registry: refusing ingestion into corpus {unit_id}: its recorded embedding_model `{}` is not the mandated `{EMBEDDING_MODEL_ID}`; vectors from different embedding models are not comparable — rebuild the corpus with the re-embed job first",
            unit.embedding_model
        )))
    }

    /// Record a corpus's embedding-model identity after an explicit
    /// rebuild under a new model (#8623 slice 2): the re-embed job's
    /// close-out. Refuses an unknown unit. This is the only path that
    /// changes a live corpus's identity — ingestion never does.
    pub fn record_embedding_model(&self, unit_id: &str, model: &str, now: &str) -> Result<()> {
        let changed = self
            .conn
            .execute(
                "UPDATE staging_units SET embedding_model = ?2, updated_at = ?3 WHERE unit_id = ?1",
                params![unit_id, model, now],
            )
            .map_err(|e| {
                Error::backend(format!(
                    "registry: recording embedding model for {unit_id}: {e}"
                ))
            })?;
        if changed == 0 {
            return Err(Error::fatal(format!(
                "registry: no staging unit {unit_id:?} to record an embedding model for"
            )));
        }
        Ok(())
    }

    /// Look a unit up by id.
    pub fn lookup(&self, unit_id: &str) -> Result<Option<StagingUnit>> {
        self.conn
            .query_row(
                "SELECT unit_id, db_uri, owner, sensitivity, state, schema_version, created_at, updated_at, embedding_model \
                 FROM staging_units WHERE unit_id = ?1",
                params![unit_id],
                row_to_unit,
            )
            .optional()
            .map_err(|e| Error::backend(format!("registry: looking up {unit_id}: {e}")))
    }

    /// Everything the aggregator's poll reads: units in a given state.
    pub fn units_in_state(&self, state: UnitState) -> Result<Vec<StagingUnit>> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT unit_id, db_uri, owner, sensitivity, state, schema_version, created_at, updated_at, embedding_model \
                 FROM staging_units WHERE state = ?1 ORDER BY unit_id",
            )
            .map_err(|e| Error::backend(format!("registry: listing {}: {e}", state.name())))?;
        let rows = stmt
            .query_map(params![state.name()], row_to_unit)
            .map_err(|e| Error::backend(format!("registry: listing {}: {e}", state.name())))?;
        let mut out = Vec::new();
        for row in rows {
            out.push(
                row.map_err(|e| {
                    Error::backend(format!("registry: listing {}: {e}", state.name()))
                })?,
            );
        }
        Ok(out)
    }

    /// Move a unit to a new lifecycle state.
    pub fn set_state(&self, unit_id: &str, state: UnitState, now: &str) -> Result<()> {
        let changed = self
            .conn
            .execute(
                "UPDATE staging_units SET state = ?2, updated_at = ?3 WHERE unit_id = ?1",
                params![unit_id, state.name(), now],
            )
            .map_err(|e| Error::backend(format!("registry: setting {unit_id} → {state}: {e}")))?;
        if changed == 0 {
            return Err(Error::fatal(format!(
                "registry: no staging unit {unit_id:?} to move to {state}"
            )));
        }
        Ok(())
    }

    /// The corpus watermark (#18630, design #9092 section 5.1):
    /// how many chunk-landing promotions this registry has
    /// recorded. Monotonic — it never decreases and is never
    /// rewritten, only incremented by [`Registry::promote`].
    pub fn corpus_watermark(&self) -> Result<i64> {
        corpus_watermark_value(&self.conn)
    }

    /// The newest census row (#18768), if the corpus has ever been
    /// measured — by a promotion or by a manual recount.
    pub fn latest_census(&self) -> Result<Option<CensusRow>> {
        let rows = self.census_rows()?;
        Ok(rows.into_iter().next_back())
    }

    /// Every census row (#18768), oldest first.
    pub fn census_rows(&self) -> Result<Vec<CensusRow>> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT id, corpus_watermark, measured_at, kind, sessions, messages, chunks, per_shard \
                 FROM corpus_census ORDER BY id",
            )
            .map_err(|e| Error::backend(format!("registry: listing census rows: {e}")))?;
        let rows = stmt
            .query_map([], row_to_census)
            .map_err(|e| Error::backend(format!("registry: listing census rows: {e}")))?;
        let mut out = Vec::new();
        for row in rows {
            out.push(
                row.map_err(|e| Error::backend(format!("registry: listing census rows: {e}")))?,
            );
        }
        Ok(out)
    }

    /// A manual recount (#18768, runbook step 11): measure the
    /// served corpus now — every merged unit's sessions, messages
    /// and chunks — and write the measurement as a `kind = 'manual'`
    /// census row at the current watermark. This is the reset the
    /// stale-census check names: after it, the newest census row is
    /// this measurement, so cursor advances from before it no longer
    /// make the census stale.
    pub fn record_manual_census(&self, now: &str) -> Result<CensusRow> {
        let per_shard = self.measure_corpus_counts(None)?;
        let totals = census_totals(&per_shard);
        let watermark = self.corpus_watermark()?;
        self.conn
            .execute(
                "INSERT INTO corpus_census (corpus_watermark, measured_at, kind, sessions, messages, chunks, per_shard) \
                 VALUES (?1, ?2, 'manual', ?3, ?4, ?5, ?6)",
                params![
                    watermark,
                    now,
                    totals.sessions,
                    totals.messages,
                    totals.chunks,
                    census_per_shard_json(&per_shard)
                ],
            )
            .map_err(|e| Error::backend(format!("registry: writing manual census row: {e}")))?;
        self.latest_census()?.ok_or_else(|| {
            Error::backend("registry: manual census row missing after insert".to_string())
        })
    }

    /// The stale-census check (#18768, design #9097 section 5; the
    /// drain sweep's report step runs this). Fails with an error
    /// carrying [`CENSUS_STALE_CODE`] when:
    ///
    /// * any leg's source cursor advanced after the newest census
    ///   row was measured and that row is older than 7 days at
    ///   `now` (or no census row exists at all while a leg has
    ///   advanced — an unmeasured corpus cannot be fresh); or
    /// * `publish` names a publish whose counts repeat the previous
    ///   publish's counts and no census row newer than that previous
    ///   publish exists — a repeated number with no re-measurement
    ///   behind it is a frozen count, not a steady state.
    ///
    /// `leg_advances` is the caller's record of when each leg's
    /// source cursor last advanced (leg name, ISO-8601 UTC time);
    /// legs that have never advanced are simply absent.
    pub fn check_census_freshness(
        &self,
        now: &str,
        leg_advances: &[LegAdvance],
        publish: Option<&RepeatedPublish>,
    ) -> Result<()> {
        let now_epoch = parse_iso8601_utc(now).ok_or_else(|| {
            Error::fatal(format!(
                "registry: census check: unparseable timestamp {now:?} (want ISO-8601 UTC)"
            ))
        })?;
        let rows = self.census_rows()?;
        let latest = rows.last();
        if let Some(advance) = leg_advances
            .iter()
            .max_by(|a, b| a.advanced_at.cmp(&b.advanced_at))
        {
            let advance_epoch = parse_iso8601_utc(&advance.advanced_at).ok_or_else(|| {
                Error::fatal(format!(
                    "registry: census check: unparseable cursor-advance timestamp {:?} for leg {}",
                    advance.advanced_at, advance.leg
                ))
            })?;
            match latest {
                None => {
                    return Err(Error::fatal(format!(
                        "{CENSUS_STALE_CODE}: leg {} advanced at {} but no census row exists — the corpus has never been measured; run the recount runbook (its step 11 writes a kind=manual census row)",
                        advance.leg, advance.advanced_at
                    )));
                }
                Some(row) => {
                    let measured_epoch = parse_iso8601_utc(&row.measured_at).ok_or_else(|| {
                        Error::fatal(format!(
                            "registry: census check: unparseable census measured_at {:?}",
                            row.measured_at
                        ))
                    })?;
                    if advance_epoch > measured_epoch
                        && now_epoch - measured_epoch > CENSUS_STALE_AFTER_SECS
                    {
                        return Err(Error::fatal(format!(
                            "{CENSUS_STALE_CODE}: leg {} advanced at {} after the newest census row (measured {}, watermark {}) and that row is older than 7 days at {now}; run the recount runbook (its step 11 writes a kind=manual census row)",
                            advance.leg, advance.advanced_at, row.measured_at, row.corpus_watermark
                        )));
                    }
                }
            }
        }
        if let Some(publish) = publish
            && publish.current == publish.previous
        {
            let newer = rows
                .iter()
                .any(|row| row.measured_at > publish.previous_published_at);
            if !newer {
                return Err(Error::fatal(format!(
                    "{CENSUS_STALE_CODE}: the publish at {} repeats the previous publish's counts ({} sessions / {} messages / {} chunks, previous publish {}) with no newer census row; a repeated number with no re-measurement behind it is a frozen count — run the recount runbook",
                    publish.published_at,
                    publish.current.sessions,
                    publish.current.messages,
                    publish.current.chunks,
                    publish.previous_published_at
                )));
            }
        }
        Ok(())
    }

    /// Measure the served corpus: per merged unit (shard), the
    /// sessions / messages / chunks its staging DB holds. `extra`,
    /// when given, is a unit whose promotion is in flight — counted
    /// as served even though its registry row has not moved to
    /// `merged` yet, so a promotion's census row describes the
    /// corpus *after* that promotion.
    fn measure_corpus_counts(
        &self,
        extra: Option<&StagingUnit>,
    ) -> Result<std::collections::BTreeMap<String, ShardCounts>> {
        let mut units = self.units_in_state(UnitState::Merged)?;
        if let Some(extra) = extra
            && !units.iter().any(|u| u.unit_id == extra.unit_id)
        {
            units.push(extra.clone());
        }
        let mut out = std::collections::BTreeMap::new();
        for unit in &units {
            out.insert(unit.unit_id.clone(), count_shard(&unit.db_uri)?);
        }
        Ok(out)
    }

    /// Return the durable promotion record for a unit, if it has been promoted.
    pub fn merge_manifest(&self, unit_id: &str) -> Result<Option<MergeManifest>> {
        self.conn.query_row(
            "SELECT unit_id, rows_in, rows_promoted, content_hash, embedding_model, promoted_at, generation \
             FROM merge_manifests WHERE unit_id = ?1",
            params![unit_id],
            |r| Ok(MergeManifest {
                unit_id: r.get(0)?, rows_in: r.get(1)?, rows_promoted: r.get(2)?,
                content_hash: r.get(3)?, embedding_model: r.get(4)?, promoted_at: r.get(5)?,
                generation: r.get(6)?,
            }),
        ).optional().map_err(|e| Error::backend(format!("registry: reading merge manifest for {unit_id}: {e}")))
    }

    /// Promote a unit into a tier: the merge-on-close transition to
    /// [`UnitState::Merged`], gated on the embedding-model contract
    /// (#7648, contract point M6 of the #6060 decision record — one
    /// embedding model for every Atlas tier).
    ///
    /// Before the unit's state moves, the model recorded in its
    /// database's `atlas_manifest` `embedding_model` key (stamped by
    /// the embed pipeline when the unit's vectors were written, the
    /// M1/M2 key) must equal the mandated model
    /// ([`EMBEDDING_MODEL_ID`]). A unit recording a different model is
    /// refused with an error naming the unit and both model ids, and
    /// a unit recording no model at all is refused as unknown
    /// provenance — the same refusal shard discovery applies
    /// (#7646), so a source whose embedding step ran a non-mandated
    /// model cannot be promoted silently (#6019 ingestion inherits
    /// this gate by promoting through here). The registry's own
    /// per-corpus identity record is checked first (#8623 slice 2):
    /// a stale registry record refuses even when the staging DB was
    /// freshly stamped. On refusal the unit's state does not change.
    ///
    /// A promotion that is accepted performs the design's close-out
    /// (#5669 criterion 4, design 4.1):
    ///
    /// 1. the per-unit promotion lock is taken
    ///    ([`acquire_promotion_lock`]), excluding every other promoter
    ///    of this unit — in this process or any other — for the rest
    ///    of the close-out, and the unit's state is re-read under it:
    ///    a promoter that waited on the lock sees the winner's
    ///    `merged` state and is refused as already merged, so exactly
    ///    one promotion of a unit ever lands (#22811);
    /// 2. the unit's staging DB is branched by copying a consistent
    ///    snapshot beside it as the unit's archive
    ///    ([`branch_staging_db_as_archive`]) — a failing archive is a
    ///    failed promotion, so a `merged` unit always has its archive;
    /// 3. the [`MergeManifest`] is built from the archive itself, in
    ///    one read transaction over that one snapshot — the manifest
    ///    therefore describes exactly the staged set the archive
    ///    holds, never a mix of snapshots and never a set the archive
    ///    cannot reproduce (#22811);
    /// 4. the manifest is written and the unit's registry row moves
    ///    to `merged` in one transaction — the unit is no longer
    ///    returned by any active-state query
    ///    ([`Registry::units_in_state`]), while its manifest and
    ///    archive remain the durable record. A unit id re-registered
    ///    as a replacement unit after an earlier promotion promotes
    ///    again: the write replaces the previous manifest row at the
    ///    next manifest generation ([`MergeManifest::generation`]);
    /// 5. the corpus watermark (#18630, design #9092 section 5.1)
    ///    increments by one in that same transaction — this promotion
    ///    lands new chunks in the served corpus, and the watermark is
    ///    the serving path's monotonic record of that fact;
    /// 6. a census row (#18768, design #9097 section 5) is written in
    ///    that same transaction, measuring the served corpus the
    ///    promotion leaves behind (per-shard sessions / messages /
    ///    chunks plus totals), so a published corpus number always
    ///    carries the time it was measured.
    ///
    /// The archive is written before the registry transition commits;
    /// if that commit fails the unit stays active and the promotion
    /// can be retried (the archive copy is simply refreshed).
    pub fn promote(&self, unit_id: &str, now: &str) -> Result<()> {
        let unit = self.lookup(unit_id)?.ok_or_else(|| {
            Error::fatal(format!("registry: no staging unit {unit_id:?} to promote"))
        })?;
        if unit.state == UnitState::Merged {
            return Err(Error::fatal(format!(
                "registry: unit {unit_id:?} is already merged"
            )));
        }
        if unit.embedding_model != EMBEDDING_MODEL_ID {
            return Err(Error::fatal(format!(
                "registry: refusing to promote unit {unit_id}: its recorded embedding_model `{}`, not the mandated `{EMBEDDING_MODEL_ID}`; vectors from different embedding models are not comparable — rebuild the corpus with the re-embed job first",
                unit.embedding_model
            )));
        }
        assert_unit_embedding_model(&unit)?;
        // #22811: the close-out below mutates three stores (the
        // archive file, the manifest row, the unit's state) that a
        // second promoter of the same unit — another thread, or
        // another process over the same registry and staging DBs —
        // would interleave with: it could publish its archive over
        // this one's and then fail its own state transition, leaving
        // an archive that differs from the retained manifest. Take
        // the per-unit promotion lock first, and re-read the unit
        // under it, so the state the rest of this method acts on is
        // the state that is still true when the lock is held.
        let _promotion_lock = acquire_promotion_lock(&unit)?;
        let unit = self.lookup(unit_id)?.ok_or_else(|| {
            Error::fatal(format!("registry: no staging unit {unit_id:?} to promote"))
        })?;
        if unit.state == UnitState::Merged {
            return Err(Error::fatal(format!(
                "registry: unit {unit_id:?} is already merged"
            )));
        }
        // Branch the archive first, then build the manifest from the
        // archive itself (#22811): `VACUUM INTO` copies one
        // consistent snapshot, and a manifest read back from that
        // snapshot in a single read transaction describes exactly
        // what the archive holds — the recorded content hash always
        // recomputes from the archive's own rows. (Before this, the
        // manifest was hashed from the live staging DB in separate
        // implicit transactions and the archive was copied from a
        // different snapshot again, so neither pairing was
        // guaranteed to agree.)
        let archive_path = staging_archive_path(&unit.db_uri);
        let archive_preexisting = archive_path.exists();
        let archive = branch_staging_db_as_archive(&unit)?;
        let archived_unit = StagingUnit {
            db_uri: archive.to_string_lossy().into_owned(),
            ..unit.clone()
        };
        let staged = match build_merge_manifest(&archived_unit, now) {
            Ok(manifest) => manifest,
            Err(e) => {
                // A refused promotion leaves no archive behind when
                // this call branched a fresh one (the empty-unit
                // refusal is the standing case); a pre-existing
                // archive is the previous generation's record and
                // stays, as a retry would simply refresh it.
                if !archive_preexisting {
                    remove_staging_db(&archive);
                }
                return Err(e);
            }
        };
        // E10 (#18768, design #9097 section 5): measure the corpus
        // this promotion leaves behind — every already-merged unit
        // plus this one — before the transaction opens, so the
        // census row the transaction writes describes the corpus
        // after the promotion, not before it.
        let census_per_shard = self.measure_corpus_counts(Some(&unit))?;
        let census_sums = census_totals(&census_per_shard);
        let tx = self.conn.unchecked_transaction().map_err(|e| {
            Error::backend(format!("registry: beginning promotion for {unit_id}: {e}"))
        })?;
        // #22811: an upsert, not a plain INSERT. A unit id that was
        // already promoted and has since been re-registered as a
        // replacement unit promotes again; its manifest row is
        // replaced and the generation increments, so the durable
        // record always describes the latest promoted staged set.
        // (The plain INSERT failed such a re-promotion on the
        // primary key and left `merge_manifest` returning the old
        // unit's record.)
        tx.execute(
            "INSERT INTO merge_manifests (unit_id, rows_in, rows_promoted, content_hash, embedding_model, promoted_at, generation) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, 1) \
             ON CONFLICT(unit_id) DO UPDATE SET \
               rows_in = excluded.rows_in, rows_promoted = excluded.rows_promoted, \
               content_hash = excluded.content_hash, embedding_model = excluded.embedding_model, \
               promoted_at = excluded.promoted_at, generation = merge_manifests.generation + 1",
            params![staged.unit_id, staged.rows_in, staged.rows_promoted, staged.content_hash, staged.embedding_model, staged.promoted_at],
        ).map_err(|e| Error::backend(format!("registry: writing merge manifest for {unit_id}: {e}")))?;
        // A4 (#18630, design #9092 section 5.1): the corpus
        // watermark increments exactly once, in this same
        // transaction, because this promotion lands the unit's
        // chunks in the served corpus. `build_merge_manifest` has
        // already refused an empty unit, so every promotion that
        // reaches this point lands new chunks; a refused promotion
        // never reaches the transaction and never increments.
        tx.execute(
            "INSERT INTO corpus_watermark (id, value) VALUES (1, 1) \
             ON CONFLICT(id) DO UPDATE SET value = value + 1",
            [],
        )
        .map_err(|e| {
            Error::backend(format!(
                "registry: incrementing corpus watermark for {unit_id}: {e}"
            ))
        })?;
        // E10 (#18768, design #9097 section 5): the census row for
        // this promotion, in the same transaction as the watermark
        // bump above — a published corpus number is always a census
        // row, so it always carries the time it was measured. The
        // watermark value recorded is the post-increment value read
        // back inside this transaction.
        let new_watermark: i64 = tx
            .query_row("SELECT value FROM corpus_watermark WHERE id = 1", [], |r| {
                r.get(0)
            })
            .map_err(|e| {
                Error::backend(format!(
                    "registry: reading incremented corpus watermark for {unit_id}: {e}"
                ))
            })?;
        tx.execute(
            "INSERT INTO corpus_census (corpus_watermark, measured_at, kind, sessions, messages, chunks, per_shard) \
             VALUES (?1, ?2, 'promote', ?3, ?4, ?5, ?6)",
            params![
                new_watermark,
                now,
                census_sums.sessions,
                census_sums.messages,
                census_sums.chunks,
                census_per_shard_json(&census_per_shard)
            ],
        )
        .map_err(|e| {
            Error::backend(format!(
                "registry: writing census row for {unit_id}: {e}"
            ))
        })?;
        let changed = tx.execute(
            "UPDATE staging_units SET state = 'merged', updated_at = ?2 WHERE unit_id = ?1 AND state != 'merged'",
            params![unit_id, now],
        ).map_err(|e| Error::backend(format!("registry: closing promoted unit {unit_id}: {e}")))?;
        if changed == 0 {
            return Err(Error::fatal(format!(
                "registry: unit {unit_id:?} is already merged"
            )));
        }
        tx.commit().map_err(|e| {
            Error::backend(format!("registry: committing promotion for {unit_id}: {e}"))
        })
    }
}

/// The archive path a promotion branches a unit's staging DB to: the
/// staging DB file name with `.archive` appended, in the same
/// directory (`unit.db` → `unit.db.archive`), so the archive sits
/// beside the DB it preserves and moves with it.
pub fn staging_archive_path(db_uri: &str) -> PathBuf {
    let db = Path::new(db_uri);
    let mut name = db
        .file_name()
        .map(|n| n.to_os_string())
        .unwrap_or_else(|| "staging.db".into());
    name.push(".archive");
    db.with_file_name(name)
}

/// The promotion lock file for a unit's staging DB: the DB path
/// with `.promote.lock` appended, beside the DB and its archive.
fn promotion_lock_path(db_uri: &str) -> PathBuf {
    let mut path = PathBuf::from(db_uri);
    let mut name = path
        .file_name()
        .map(|n| n.to_os_string())
        .unwrap_or_else(|| "staging.db".into());
    name.push(".promote.lock");
    path.set_file_name(name);
    path
}

/// The held promotion lock for one unit (#22811). Dropping the
/// guard releases the lock; the lock file itself is never deleted
/// (deleting a lock file other processes may hold open would split
/// the exclusion), so it persists as an empty sibling of the
/// staging DB.
struct PromotionLock {
    _file: std::fs::File,
}

/// Take the cross-process promotion lock for a unit: an OS file
/// lock (`flock` / `LockFile`) on the unit's `.promote.lock` file,
/// held for the whole of [`Registry::promote`]'s close-out so two
/// promoters of the same unit — threads in one process, or separate
/// processes over the same registry — can never interleave their
/// archive branch, manifest write and state transition. The lock
/// is released by the OS if the holder dies, so a crashed promoter
/// never wedges the unit; a live holder is waited on for a bounded
/// 30 s (a promotion is a seconds-long operation) before the caller
/// is refused, naming the unit.
fn acquire_promotion_lock(unit: &StagingUnit) -> Result<PromotionLock> {
    use std::fs::TryLockError;
    let path = promotion_lock_path(&unit.db_uri);
    let file = std::fs::OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(false)
        .open(&path)
        .map_err(|e| {
            Error::backend(format!(
                "registry: opening promotion lock {} for unit {}: {e}",
                path.display(),
                unit.unit_id
            ))
        })?;
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
    loop {
        match file.try_lock() {
            Ok(()) => return Ok(PromotionLock { _file: file }),
            Err(TryLockError::WouldBlock) => {
                if std::time::Instant::now() >= deadline {
                    return Err(Error::fatal(format!(
                        "registry: refusing to promote unit {}: another promotion of this unit has held the promotion lock {} for over 30s",
                        unit.unit_id,
                        path.display()
                    )));
                }
                std::thread::sleep(std::time::Duration::from_millis(25));
            }
            Err(TryLockError::Error(e)) => {
                return Err(Error::backend(format!(
                    "registry: taking promotion lock {} for unit {}: {e}",
                    path.display(),
                    unit.unit_id
                )));
            }
        }
    }
}

/// Branch a unit's staging DB as its archive (#5669 criterion 4,
/// design 4.1: a merged unit is "promoted, archived by a branch,
/// dropped from active use"): copy the unit's staged set — schema
/// version, items, chunks, notes, kv — into a fresh database at
/// [`staging_archive_path`] with `VACUUM INTO`, which reads a
/// consistent snapshot and writes a complete standalone database.
/// The staging DB itself stays untouched (retained); the archive is
/// the durable, verifiable record next to it. Any previous archive
/// at the path is replaced only once the new snapshot has been
/// written (the copy goes to a temporary sibling first), so a failed
/// re-archive never leaves a half-written archive behind.
///
/// Called by [`Registry::promote`]; public so the archive of a
/// promoted unit can be recomputed or inspected by later slices.
pub fn branch_staging_db_as_archive(unit: &StagingUnit) -> Result<PathBuf> {
    let archive = staging_archive_path(&unit.db_uri);
    let name = archive
        .file_name()
        .map(|n| n.to_os_string())
        .ok_or_else(|| {
            Error::fatal(format!(
                "staging: archive path {} has no file name",
                archive.display()
            ))
        })?;
    let mut tmp_name = name;
    tmp_name.push(".tmp");
    let tmp = archive.with_file_name(tmp_name);
    // Clear any stale temporary from an earlier run (VACUUM INTO needs
    // a bare path). The previous archive stays in place until the
    // rename below replaces it, as the doc above promises.
    remove_staging_db(&tmp);
    let conn = open(Path::new(&unit.db_uri))?;
    let target = sql_string_literal(&tmp.to_string_lossy());
    conn.execute_batch(&format!("VACUUM INTO {target}"))
        .map_err(|e| {
            Error::backend(format!(
                "staging: branching {} as archive for unit {}: {e}",
                unit.db_uri, unit.unit_id
            ))
        })?;
    // A sidecar left by an earlier reader of the old archive must not
    // be replayed against the new snapshot: drop only the sidecars here,
    // the old archive itself is replaced atomically by the rename.
    for suffix in ["-wal", "-shm", "-journal"] {
        let mut sidecar = archive.as_os_str().to_owned();
        sidecar.push(suffix);
        let _ = std::fs::remove_file(PathBuf::from(sidecar));
    }
    std::fs::rename(&tmp, &archive).map_err(|e| {
        Error::backend(format!(
            "staging: moving archive snapshot into place at {}: {e}",
            archive.display()
        ))
    })?;
    Ok(archive)
}

/// Quote a value as a single-quoted SQL string literal, doubling
/// embedded quotes per SQLite's literal syntax (`VACUUM INTO` takes
/// its target as a string expression).
fn sql_string_literal(value: &str) -> String {
    format!("'{}'", value.replace('\'', "''"))
}

/// Hash the complete staged set in a stable, typed encoding. The table
/// and column order is explicit and rows are ordered by rowid; SQLite
/// storage classes are tagged so NULL, integers, text and blobs cannot
/// collide. Each table's row count contributes to the manifest counts.
///
/// All four tables are read inside ONE read transaction (#22811):
/// the manifest describes a single committed snapshot of the staged
/// set, never a tear across separate implicit transactions (items
/// from before a concurrent commit, kv from after it). Which
/// database the snapshot is taken of is the caller's choice —
/// [`Registry::promote`] passes the unit's freshly branched archive,
/// so the manifest and the archive are the same snapshot by
/// construction.
fn build_merge_manifest(unit: &StagingUnit, now: &str) -> Result<MergeManifest> {
    use rusqlite::types::ValueRef;
    use sha2::{Digest, Sha256};
    let mut conn = open(Path::new(&unit.db_uri))?;
    let tx = conn.transaction().map_err(|e| {
        Error::backend(format!(
            "staging: beginning manifest snapshot read of {}: {e}",
            unit.db_uri
        ))
    })?;
    let tables = [
        (
            "items",
            "SELECT id, unit_id, kind, source, text, sensitivity, created_at, meta FROM items WHERE unit_id = ?1 ORDER BY rowid",
        ),
        (
            "chunks_raw",
            "SELECT c.id, c.item_id, c.idx, c.text, c.content_hash, c.created_at FROM chunks_raw c JOIN items i ON i.id = c.item_id WHERE i.unit_id = ?1 ORDER BY c.rowid",
        ),
        (
            "notes",
            "SELECT id, unit_id, body, created_at, meta FROM notes WHERE unit_id = ?1 ORDER BY rowid",
        ),
        ("kv", "SELECT key, value, updated_at FROM kv ORDER BY rowid"),
    ];
    let mut hasher = Sha256::new();
    let mut rows_in = 0i64;
    for (table, query) in tables {
        hasher.update((table.len() as u64).to_le_bytes());
        hasher.update(table.as_bytes());
        let mut stmt = tx
            .prepare(query)
            .map_err(|e| Error::backend(format!("staging: preparing {table} for manifest: {e}")))?;
        let columns = stmt.column_count();
        let mut rows = if query.contains("?1") {
            stmt.query(params![unit.unit_id])
        } else {
            stmt.query([])
        }
        .map_err(|e| Error::backend(format!("staging: reading {table} for manifest: {e}")))?;
        while let Some(row) = rows
            .next()
            .map_err(|e| Error::backend(format!("staging: reading {table} for manifest: {e}")))?
        {
            rows_in += 1;
            hasher.update([0xff]);
            for col in 0..columns {
                match row.get_ref(col).map_err(|e| {
                    Error::backend(format!("staging: reading {table} manifest value: {e}"))
                })? {
                    ValueRef::Null => hasher.update([0]),
                    ValueRef::Integer(v) => {
                        hasher.update([1]);
                        hasher.update(v.to_le_bytes());
                    }
                    ValueRef::Real(v) => {
                        hasher.update([2]);
                        hasher.update(v.to_bits().to_le_bytes());
                    }
                    ValueRef::Text(v) => {
                        hasher.update([3]);
                        hasher.update((v.len() as u64).to_le_bytes());
                        hasher.update(v);
                    }
                    ValueRef::Blob(v) => {
                        hasher.update([4]);
                        hasher.update((v.len() as u64).to_le_bytes());
                        hasher.update(v);
                    }
                }
            }
        }
    }
    tx.commit().map_err(|e| {
        Error::backend(format!(
            "staging: closing manifest snapshot read of {}: {e}",
            unit.db_uri
        ))
    })?;
    if rows_in == 0 {
        return Err(Error::fatal(format!(
            "staging: refusing to promote empty unit {}",
            unit.unit_id
        )));
    }
    let content_hash = hasher
        .finalize()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    Ok(MergeManifest {
        unit_id: unit.unit_id.clone(),
        rows_in,
        rows_promoted: rows_in,
        content_hash,
        embedding_model: EMBEDDING_MODEL_ID.to_string(),
        promoted_at: now.to_string(),
        // A standalone build describes the staged set's first
        // promotion; `Registry::promote` assigns the durable
        // generation when it writes the row (see the upsert there).
        generation: 1,
    })
}

/// The staging unit's recorded `embedding_model`, if its database
/// carries an `atlas_manifest` with that key.
fn recorded_embedding_model(db_uri: &str) -> Result<Option<String>> {
    let conn = open(Path::new(db_uri))?;
    let has_manifest: bool = conn
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'atlas_manifest')",
            [],
            |r| r.get(0),
        )
        .map_err(|e| Error::backend(format!("staging: reading {db_uri} manifest: {e}")))?;
    if !has_manifest {
        return Ok(None);
    }
    conn.query_row(
        "SELECT value FROM atlas_manifest WHERE \"key\" = 'embedding_model'",
        [],
        |r| r.get::<_, String>(0),
    )
    .optional()
    .map_err(|e| Error::backend(format!("staging: reading {db_uri} embedding_model: {e}")))
}

/// The M6 gate behind [`Registry::promote`]: the unit's recorded
/// embedding model must be the mandated one.
fn assert_unit_embedding_model(unit: &StagingUnit) -> Result<()> {
    match recorded_embedding_model(&unit.db_uri)? {
        Some(got) if got == EMBEDDING_MODEL_ID => Ok(()),
        Some(got) => Err(Error::fatal(format!(
            "staging: refusing to promote unit {}: its atlas_manifest records embedding_model `{got}`, not the mandated `{EMBEDDING_MODEL_ID}`; vectors from different embedding models are not comparable",
            unit.unit_id
        ))),
        None => Err(Error::fatal(format!(
            "staging: refusing to promote unit {}: its database records no `embedding_model` in atlas_manifest, so its embedding provenance is unknown; the mandated model is `{EMBEDDING_MODEL_ID}`",
            unit.unit_id
        ))),
    }
}

fn row_to_unit(row: &rusqlite::Row<'_>) -> rusqlite::Result<StagingUnit> {
    let state_s: String = row.get(4)?;
    let sens_s: String = row.get(3)?;
    let state = UnitState::parse(&state_s).ok_or_else(|| {
        rusqlite::Error::FromSqlConversionFailure(
            4,
            rusqlite::types::Type::Text,
            format!("unknown staging state {state_s:?}").into(),
        )
    })?;
    let sensitivity = Tier::parse(&sens_s).ok_or_else(|| {
        rusqlite::Error::FromSqlConversionFailure(
            3,
            rusqlite::types::Type::Text,
            format!("unknown sensitivity tier {sens_s:?}").into(),
        )
    })?;
    Ok(StagingUnit {
        unit_id: row.get(0)?,
        db_uri: row.get(1)?,
        owner: row.get(2)?,
        sensitivity,
        state,
        schema_version: row.get(5)?,
        created_at: row.get(6)?,
        updated_at: row.get(7)?,
        embedding_model: row.get(8)?,
    })
}

/// Resolve `path` to an absolute path. The file exists by the time
/// provisioning persists it, so canonicalize is the primary route;
/// fall back to anchoring a relative path at the current directory.
fn absolute_path(path: &Path) -> std::path::PathBuf {
    if let Ok(p) = std::fs::canonicalize(path) {
        return p;
    }
    if path.is_absolute() {
        return path.to_path_buf();
    }
    match std::env::current_dir() {
        Ok(cwd) => cwd.join(path),
        Err(_) => path.to_path_buf(),
    }
}

/// Best-effort removal of a staging database file and its SQLite
/// sidecars (-wal / -shm / -journal). Errors are ignored on purpose:
/// this runs while returning a registration error, and that error —
/// not a cleanup failure — is what the caller must see.
fn remove_staging_db(path: &Path) {
    let _ = std::fs::remove_file(path);
    for suffix in ["-wal", "-shm", "-journal"] {
        let mut sidecar = path.as_os_str().to_owned();
        sidecar.push(suffix);
        let _ = std::fs::remove_file(std::path::PathBuf::from(sidecar));
    }
}

fn ensure_registry(conn: &Connection) -> Result<()> {
    conn.execute_batch(REGISTRY_V1_DDL)
        .map_err(|e| Error::backend(format!("registry: applying v1 DDL: {e}")))?;
    // Slice-2 migration (#8623): pre-slice-2 registry databases were
    // created by a DDL without the per-corpus `embedding_model`
    // column. Fresh databases already have it (see the v1 DDL); this
    // migrates the old ones in place, defaulting every existing
    // corpus to the mandated model — the one model the pre-slice-2
    // gate ever allowed through promotion, so the default rewrites
    // no history.
    let has_column: bool = conn
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM pragma_table_info('staging_units') WHERE name = 'embedding_model')",
            [],
            |r| r.get(0),
        )
        .map_err(|e| Error::backend(format!("registry: reading staging_units columns: {e}")))?;
    if !has_column {
        conn.execute_batch(&format!(
            "ALTER TABLE staging_units ADD COLUMN embedding_model TEXT NOT NULL DEFAULT '{EMBEDDING_MODEL_ID}'"
        ))
        .map_err(|e| Error::backend(format!("registry: adding embedding_model column: {e}")))?;
    }
    // A4 migration (#18630, design #9092 section 5.1): the corpus
    // watermark counter. One row (id = 1) holding a monotonic
    // integer; fresh databases and pre-A4 databases alike gain the
    // table here, and the row itself is created by the first
    // increment in `promote` — a registry that has never promoted
    // reads 0 (see `corpus_watermark_value`).
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS corpus_watermark (
           id INTEGER PRIMARY KEY CHECK (id = 1),
           value INTEGER NOT NULL
         )",
    )
    .map_err(|e| Error::backend(format!("registry: creating corpus_watermark table: {e}")))?;
    // E10 migration (#18768, design #9097 section 5): the corpus
    // census. One row per measurement of the served corpus — written
    // by `promote` in the same transaction as the watermark bump
    // (kind = 'promote'), or by a manual recount through
    // `Registry::record_manual_census` (kind = 'manual'). A published
    // corpus number is always one of these rows, so it always
    // carries the time it was measured. `per_shard` is a JSON object
    // mapping each merged unit (shard) id to its
    // {sessions, messages, chunks} counts; the three INTEGER columns
    // are the corpus totals.
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS corpus_census (
           id INTEGER PRIMARY KEY AUTOINCREMENT,
           corpus_watermark INTEGER NOT NULL,
           measured_at TEXT NOT NULL,
           kind TEXT NOT NULL CHECK (kind IN ('promote', 'manual')),
           sessions INTEGER NOT NULL,
           messages INTEGER NOT NULL,
           chunks INTEGER NOT NULL,
           per_shard TEXT NOT NULL
         )",
    )
    .map_err(|e| Error::backend(format!("registry: creating corpus_census table: {e}")))?;
    // #22811 migration: the manifest generation identity.
    // Pre-#22811 registry databases were created by a DDL without
    // the `generation` column on merge_manifests; fresh databases
    // already have it (see the v1 DDL). Existing rows default to
    // generation 1 — each is, by construction, the first (and until
    // now only possible) promotion of its unit id.
    let has_generation: bool = conn
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM pragma_table_info('merge_manifests') WHERE name = 'generation')",
            [],
            |r| r.get(0),
        )
        .map_err(|e| Error::backend(format!("registry: reading merge_manifests columns: {e}")))?;
    if !has_generation {
        conn.execute_batch(
            "ALTER TABLE merge_manifests ADD COLUMN generation INTEGER NOT NULL DEFAULT 1",
        )
        .map_err(|e| Error::backend(format!("registry: adding generation column: {e}")))?;
    }
    Ok(())
}

/// Open a staging registry database as a bare connection for
/// read-side consumers (the serving path's watermark reads,
/// #18630): applies the registry DDL/migrations so the counter
/// table exists, exactly as [`Registry::open`] does, but hands
/// back the connection the shard fan-out attaches.
pub fn open_stage_registry(path: &Path) -> Result<Connection> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent)
            .map_err(|e| Error::backend(format!("registry: creating {}: {e}", parent.display())))?;
    }
    let conn = open(path)?;
    ensure_registry(&conn)?;
    Ok(conn)
}

/// The corpus watermark recorded in a registry database (#18630,
/// design #9092 section 5.1): a monotonic integer the promote gate
/// increments exactly once per successful promotion (see
/// [`Registry::promote`]). The serving path reads it through here
/// at shard-set refresh and returns it as
/// `versions.corpus_watermark`.
///
/// Tolerant by design: a database whose counter table or row does
/// not exist yet (a registry written before A4, or one that has
/// never promoted) reads 0 — no promotion has ever landed, so 0 is
/// the true value, not a fallback.
pub fn corpus_watermark_value(conn: &Connection) -> Result<i64> {
    let has_table: bool = conn
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'corpus_watermark')",
            [],
            |r| r.get(0),
        )
        .map_err(|e| Error::backend(format!("registry: reading corpus watermark: {e}")))?;
    if !has_table {
        return Ok(0);
    }
    let value: Option<i64> = conn
        .query_row("SELECT value FROM corpus_watermark WHERE id = 1", [], |r| {
            r.get(0)
        })
        .optional()
        .map_err(|e| Error::backend(format!("registry: reading corpus watermark: {e}")))?;
    Ok(value.unwrap_or(0))
}

/// Count one shard (a merged unit's staging DB) for a census row
/// (#18768): items of kind `session` and `message`, and every
/// `chunks_raw` row. The staging DB is per-unit, so whole-database
/// counts are that unit's counts.
fn count_shard(db_uri: &str) -> Result<ShardCounts> {
    let conn = open(Path::new(db_uri))?;
    let count = |sql: &str| -> Result<i64> {
        conn.query_row(sql, [], |r| r.get(0))
            .map_err(|e| Error::backend(format!("census: counting {db_uri}: {e}")))
    };
    Ok(ShardCounts {
        sessions: count("SELECT COUNT(*) FROM items WHERE kind = 'session'")?,
        messages: count("SELECT COUNT(*) FROM items WHERE kind = 'message'")?,
        chunks: count("SELECT COUNT(*) FROM chunks_raw")?,
    })
}

/// Sum per-shard census counts into corpus totals (#18768).
fn census_totals(per_shard: &std::collections::BTreeMap<String, ShardCounts>) -> ShardCounts {
    per_shard
        .values()
        .fold(ShardCounts::default(), |acc, c| ShardCounts {
            sessions: acc.sessions + c.sessions,
            messages: acc.messages + c.messages,
            chunks: acc.chunks + c.chunks,
        })
}

/// Encode per-shard census counts as the JSON object the
/// `corpus_census.per_shard` column stores (#18768).
fn census_per_shard_json(per_shard: &std::collections::BTreeMap<String, ShardCounts>) -> String {
    let map: serde_json::Map<String, serde_json::Value> = per_shard
        .iter()
        .map(|(unit, c)| {
            (
                unit.clone(),
                serde_json::json!({
                    "sessions": c.sessions,
                    "messages": c.messages,
                    "chunks": c.chunks,
                }),
            )
        })
        .collect();
    serde_json::Value::Object(map).to_string()
}

fn row_to_census(row: &rusqlite::Row<'_>) -> rusqlite::Result<CensusRow> {
    let kind_s: String = row.get(3)?;
    let kind = CensusKind::parse(&kind_s).ok_or_else(|| {
        rusqlite::Error::FromSqlConversionFailure(
            3,
            rusqlite::types::Type::Text,
            format!("unknown census kind {kind_s:?}").into(),
        )
    })?;
    let per_shard_s: String = row.get(7)?;
    let parsed: serde_json::Value = serde_json::from_str(&per_shard_s).map_err(|e| {
        rusqlite::Error::FromSqlConversionFailure(
            7,
            rusqlite::types::Type::Text,
            format!("unparseable census per_shard JSON: {e}").into(),
        )
    })?;
    let mut per_shard = std::collections::BTreeMap::new();
    if let Some(object) = parsed.as_object() {
        for (unit, counts) in object {
            let get = |key: &str| {
                counts
                    .get(key)
                    .and_then(serde_json::Value::as_i64)
                    .unwrap_or(0)
            };
            per_shard.insert(
                unit.clone(),
                ShardCounts {
                    sessions: get("sessions"),
                    messages: get("messages"),
                    chunks: get("chunks"),
                },
            );
        }
    }
    Ok(CensusRow {
        id: row.get(0)?,
        corpus_watermark: row.get(1)?,
        measured_at: row.get(2)?,
        kind,
        sessions: row.get(4)?,
        messages: row.get(5)?,
        chunks: row.get(6)?,
        per_shard,
    })
}

/// Parse an ISO-8601 UTC timestamp (`YYYY-MM-DDTHH:MM:SS`, optional
/// fractional seconds, `Z` or `+00:00` suffix) into epoch seconds.
/// Returns `None` for anything else — census timestamps are written
/// by this module's callers in that shape, and a shape this parser
/// cannot read must fail the check loudly rather than compare as
/// strings. Days-from-civil is Howard Hinnant's algorithm, the same
/// one `classify.rs` uses.
fn parse_iso8601_utc(s: &str) -> Option<i64> {
    let s = s
        .strip_suffix('Z')
        .or_else(|| s.strip_suffix("+00:00"))
        .unwrap_or(s);
    let (date, time) = s.split_once('T')?;
    let mut d = date.split('-');
    let year: i64 = d.next()?.parse().ok()?;
    let month: i64 = d.next()?.parse().ok()?;
    let day: i64 = d.next()?.parse().ok()?;
    if d.next().is_some() || !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }
    let (time, _fraction) = match time.split_once('.') {
        Some((t, f)) if f.chars().all(|c| c.is_ascii_digit()) && !f.is_empty() => (t, f),
        _ => (time, ""),
    };
    let mut t = time.split(':');
    let hour: i64 = t.next()?.parse().ok()?;
    let minute: i64 = t.next()?.parse().ok()?;
    let second: i64 = t.next()?.parse().ok()?;
    if t.next().is_some() || hour > 23 || minute > 59 || second > 60 {
        return None;
    }
    let y = if month <= 2 { year - 1 } else { year };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = (month + 9) % 12;
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    Some(days * 86_400 + hour * 3_600 + minute * 60 + second)
}

pub(crate) fn open(path: &Path) -> Result<Connection> {
    Connection::open(path)
        .map_err(|e| Error::backend(format!("staging: opening {}: {e}", path.display())))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Oracle: the filesystem after a failed provision. When the
    /// registry INSERT fails (here: the registry table is gone, the
    /// deterministic stand-in for a lock timeout), the newly
    /// provisioned staging DB must not be left behind — a retry of
    /// the same provision command must be possible once the
    /// transient failure clears (Codex P2, PR #7365).
    #[test]
    fn failed_registration_removes_the_new_staging_db() {
        let dir =
            std::env::temp_dir().join(format!("atlas-stage-unit-{}-regfail", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("temp dir");
        let conn = Connection::open_in_memory().expect("memory registry");
        ensure_registry(&conn).expect("registry ddl");
        conn.execute_batch("DROP TABLE staging_units")
            .expect("drop registry table so register() fails");
        let reg = Registry { conn };

        let db = dir.join("unit.db");
        let err = reg
            .provision(
                &db,
                "task-12742",
                "repo-worker-code",
                Tier::Internal,
                "2026-11-08T00:00:00Z",
            )
            .expect_err("provision must fail when registration fails");
        assert!(
            err.to_string().contains("registry: registering"),
            "unexpected error: {err}"
        );
        assert!(
            !db.exists(),
            "a failed registration must not strand the provisioned staging DB"
        );

        // And the retry path works once registration can succeed:
        // the same provision command against a healthy registry
        // succeeds instead of dying on the non-empty check.
        let reg2 = Registry::in_memory().expect("healthy registry");
        reg2.provision(
            &db,
            "task-12742",
            "repo-worker-code",
            Tier::Internal,
            "2026-11-08T00:00:00Z",
        )
        .expect("retry after cleanup must succeed");
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn stamp_embedding_model(db: &Path, model: &str) {
        let conn = Connection::open(db).expect("open unit db");
        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS atlas_manifest (\"key\" TEXT PRIMARY KEY, value TEXT NOT NULL)",
        )
        .expect("manifest ddl");
        conn.execute(
            "INSERT OR REPLACE INTO atlas_manifest VALUES ('embedding_model', ?1)",
            params![model],
        )
        .expect("stamp model");
    }

    fn provision_unit(dir: &Path, reg: &Registry, unit_id: &str) -> std::path::PathBuf {
        let db = dir.join(format!("{unit_id}.db"));
        reg.provision(
            &db,
            unit_id,
            "repo-worker-code",
            Tier::Internal,
            "2026-11-10T00:00:00Z",
        )
        .expect("provision unit");
        db
    }

    /// Oracle: the #18630 acceptance criterion 1 (design #9092
    /// section 5.1). The corpus watermark starts at 0; each
    /// successful promotion increments it exactly once (two
    /// promotions read 2, never 3); a refused promotion (here: a
    /// non-mandated embedding model) and a refused re-promotion of
    /// an already-merged unit increment nothing; the value is
    /// durable — a registry reopened from the same file reads the
    /// same watermark.
    #[test]
    fn promote_increments_the_corpus_watermark_exactly_once() {
        let dir =
            std::env::temp_dir().join(format!("atlas-stage-unit-{}-watermark", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("temp dir");
        let reg_path = dir.join("registry.db");
        let reg = Registry::open(&reg_path).expect("registry");
        assert_eq!(reg.corpus_watermark().expect("watermark read"), 0);

        let stage_and_promote = |reg: &Registry, unit_id: &str, payload: &str| {
            let db = provision_unit(&dir, reg, unit_id);
            stamp_embedding_model(&db, EMBEDDING_MODEL_ID);
            Connection::open(&db)
                .expect("open staged unit")
                .execute(
                    "INSERT INTO items (unit_id, kind, text, sensitivity, created_at) VALUES (?1, 'test', ?2, 'internal', 'now')",
                    params![unit_id, payload],
                )
                .expect("stage test item");
            reg.promote(unit_id, "2026-11-10T01:00:00Z")
        };

        stage_and_promote(&reg, "unit-one", "payload one").expect("first promote");
        assert_eq!(reg.corpus_watermark().expect("watermark read"), 1);
        stage_and_promote(&reg, "unit-two", "payload two").expect("second promote");
        assert_eq!(reg.corpus_watermark().expect("watermark read"), 2);

        // A refused promotion lands no chunks and increments nothing.
        let db = provision_unit(&dir, &reg, "unit-refused");
        stamp_embedding_model(&db, "some-other-model");
        Connection::open(&db)
            .expect("open staged unit")
            .execute(
                "INSERT INTO items (unit_id, kind, text, sensitivity, created_at) VALUES ('unit-refused', 'test', 'payload', 'internal', 'now')",
                [],
            )
            .expect("stage test item");
        assert!(reg.promote("unit-refused", "2026-11-10T02:00:00Z").is_err());
        assert_eq!(reg.corpus_watermark().expect("watermark read"), 2);

        // Re-promoting a merged unit is refused and increments nothing.
        assert!(reg.promote("unit-one", "2026-11-10T03:00:00Z").is_err());
        assert_eq!(reg.corpus_watermark().expect("watermark read"), 2);

        // Durable: a fresh Registry over the same file reads 2.
        let reopened = Registry::open(&reg_path).expect("reopen registry");
        assert_eq!(reopened.corpus_watermark().expect("watermark read"), 2);
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn stage_census_unit(dir: &Path, reg: &Registry, unit_id: &str, sessions: i64, messages: i64) {
        let db = provision_unit(dir, reg, unit_id);
        stamp_embedding_model(&db, EMBEDDING_MODEL_ID);
        let conn = Connection::open(&db).expect("open staged unit");
        let mut item_id = 0i64;
        for (kind, n) in [("session", sessions), ("message", messages)] {
            for i in 0..n {
                conn.execute(
                    "INSERT INTO items (unit_id, kind, text, sensitivity, created_at) VALUES (?1, ?2, ?3, 'internal', 'now')",
                    params![unit_id, kind, format!("{kind} {i}")],
                )
                .expect("stage census item");
                item_id = conn.last_insert_rowid();
                conn.execute(
                    "INSERT INTO chunks_raw (item_id, idx, text, content_hash, created_at) VALUES (?1, 0, 'chunk', 'hash', 'now')",
                    params![item_id],
                )
                .expect("stage census chunk");
            }
        }
        let _ = item_id;
    }

    /// Oracle: the #18768 acceptance criterion 1 (design #9097
    /// section 5). Each promotion writes a census row in the same
    /// transaction as the watermark bump: the row carries the
    /// post-increment watermark, the promotion's timestamp, and the
    /// per-shard sessions / messages / chunks of the corpus the
    /// promotion leaves behind (the second row counts both shards).
    /// A refused promotion writes no census row.
    #[test]
    fn promote_writes_a_census_row_with_the_watermark_bump() {
        let dir =
            std::env::temp_dir().join(format!("atlas-stage-unit-{}-census", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("temp dir");
        let reg = Registry::in_memory().expect("registry");

        stage_census_unit(&dir, &reg, "unit-one", 1, 2);
        reg.promote("unit-one", "2026-12-03T00:00:00Z")
            .expect("first promote");
        let rows = reg.census_rows().expect("census rows");
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].kind, CensusKind::Promote);
        assert_eq!(rows[0].corpus_watermark, 1);
        assert_eq!(rows[0].measured_at, "2026-12-03T00:00:00Z");
        assert_eq!(
            rows[0].totals(),
            ShardCounts {
                sessions: 1,
                messages: 2,
                chunks: 3
            }
        );
        assert_eq!(
            rows[0].per_shard["unit-one"],
            ShardCounts {
                sessions: 1,
                messages: 2,
                chunks: 3
            }
        );

        stage_census_unit(&dir, &reg, "unit-two", 2, 0);
        reg.promote("unit-two", "2026-12-03T01:00:00Z")
            .expect("second promote");
        let rows = reg.census_rows().expect("census rows");
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[1].corpus_watermark, 2);
        assert_eq!(
            rows[1].totals(),
            ShardCounts {
                sessions: 3,
                messages: 2,
                chunks: 5
            }
        );
        assert_eq!(rows[1].per_shard.len(), 2);

        // A refused promotion (non-mandated model) writes no row.
        let db = provision_unit(&dir, &reg, "unit-refused");
        stamp_embedding_model(&db, "some-other-model");
        Connection::open(&db)
            .expect("open staged unit")
            .execute(
                "INSERT INTO items (unit_id, kind, text, sensitivity, created_at) VALUES ('unit-refused', 'session', 'payload', 'internal', 'now')",
                [],
            )
            .expect("stage test item");
        assert!(reg.promote("unit-refused", "2026-12-03T02:00:00Z").is_err());
        assert_eq!(reg.census_rows().expect("census rows").len(), 2);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Oracle: the #18768 acceptance criterion 2, both legs. The
    /// stale-census check fails with `runbook/census-stale` when a
    /// leg's cursor advanced after the newest census row and that
    /// row is older than 7 days; it also fails when a publish
    /// repeats the previous publish's counts with no newer census
    /// row. Inside 7 days, and for a publish backed by a newer
    /// census, it passes.
    #[test]
    fn census_freshness_check_fails_on_stale_and_repeated_counts() {
        let dir = std::env::temp_dir().join(format!(
            "atlas-stage-unit-{}-census-stale",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("temp dir");
        let reg = Registry::in_memory().expect("registry");
        stage_census_unit(&dir, &reg, "unit-one", 1, 1);
        reg.promote("unit-one", "2026-12-01T00:00:00Z")
            .expect("promote");
        let advance = vec![LegAdvance {
            leg: "queue".to_string(),
            advanced_at: "2026-12-02T00:00:00Z".to_string(),
        }];

        // Cursor advanced after the census, but the row is < 7 days
        // old: fresh.
        reg.check_census_freshness("2026-12-07T00:00:00Z", &advance, None)
            .expect("census under 7 days old is fresh");
        // Same advance, row now older than 7 days: stale.
        let err = reg
            .check_census_freshness("2026-12-09T00:00:01Z", &advance, None)
            .expect_err("census older than 7 days with a later advance is stale");
        assert!(
            err.to_string().contains(CENSUS_STALE_CODE),
            "unexpected error: {err}"
        );
        // A cursor that advanced *before* the census never makes it
        // stale, however old the row is.
        let old_advance = vec![LegAdvance {
            leg: "queue".to_string(),
            advanced_at: "2026-11-30T00:00:00Z".to_string(),
        }];
        reg.check_census_freshness("2026-12-20T00:00:00Z", &old_advance, None)
            .expect("advance before the census is covered by it");

        // Repeated publish counts with no newer census: stale.
        let totals = reg
            .latest_census()
            .expect("census read")
            .expect("census row")
            .totals();
        let publish = RepeatedPublish {
            previous: totals,
            previous_published_at: "2026-12-02T00:00:00Z".to_string(),
            current: totals,
            published_at: "2026-12-03T00:00:00Z".to_string(),
        };
        let err = reg
            .check_census_freshness("2026-12-03T00:00:00Z", &[], Some(&publish))
            .expect_err("repeated counts with no newer census are stale");
        assert!(
            err.to_string().contains(CENSUS_STALE_CODE),
            "unexpected error: {err}"
        );
        // Changed counts are not a repeat: the leg passes.
        let changed = RepeatedPublish {
            current: ShardCounts {
                sessions: 9,
                ..totals
            },
            ..publish.clone()
        };
        reg.check_census_freshness("2026-12-03T00:00:00Z", &[], Some(&changed))
            .expect("changed counts are not a repeat");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Oracle: the #18768 acceptance criterion 3. A manual recount
    /// writes a `kind = 'manual'` census row that clears the
    /// stale-census check: a leg advance that made the promote-time
    /// census stale no longer fails once the recount — measured
    /// after that advance — is the newest row, and a repeated
    /// publish backed by the recount passes too.
    #[test]
    fn manual_census_row_clears_the_stale_check() {
        let dir = std::env::temp_dir().join(format!(
            "atlas-stage-unit-{}-census-manual",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("temp dir");
        let reg = Registry::in_memory().expect("registry");
        stage_census_unit(&dir, &reg, "unit-one", 1, 1);
        reg.promote("unit-one", "2026-12-01T00:00:00Z")
            .expect("promote");
        let advance = vec![LegAdvance {
            leg: "queue".to_string(),
            advanced_at: "2026-12-02T00:00:00Z".to_string(),
        }];
        assert!(
            reg.check_census_freshness("2026-12-09T00:00:01Z", &advance, None)
                .is_err()
        );

        let manual = reg
            .record_manual_census("2026-12-09T01:00:00Z")
            .expect("manual census");
        assert_eq!(manual.kind, CensusKind::Manual);
        assert_eq!(manual.corpus_watermark, 1);
        assert_eq!(
            manual.totals(),
            ShardCounts {
                sessions: 1,
                messages: 1,
                chunks: 2
            }
        );
        reg.check_census_freshness("2026-12-09T02:00:00Z", &advance, None)
            .expect("manual census clears the stale leg advance");

        // And a repeated publish whose previous publish predates
        // the manual recount is backed by a newer census: it passes.
        let publish = RepeatedPublish {
            previous: manual.totals(),
            previous_published_at: "2026-12-05T00:00:00Z".to_string(),
            current: manual.totals(),
            published_at: "2026-12-09T03:00:00Z".to_string(),
        };
        reg.check_census_freshness("2026-12-09T03:00:00Z", &[], Some(&publish))
            .expect("manual census backs the repeated publish");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Oracle: the #7648 acceptance, both directions. A unit whose
    /// manifest names the mandated model promotes (state becomes
    /// merged); a unit naming any other model is refused with an
    /// error naming the unit and both model ids, and stays
    /// unpromoted; a unit with no recorded model is refused as
    /// unknown provenance.
    #[test]
    fn promote_asserts_the_mandated_embedding_model() {
        let dir =
            std::env::temp_dir().join(format!("atlas-stage-unit-{}-promote", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("temp dir");
        let reg = Registry::in_memory().expect("registry");

        // Mandated model: promotion succeeds exactly as a state move.
        let db = provision_unit(&dir, &reg, "unit-good");
        stamp_embedding_model(&db, EMBEDDING_MODEL_ID);
        Connection::open(&db).expect("open staged unit")
            .execute("INSERT INTO items (unit_id, kind, text, sensitivity, created_at) VALUES ('unit-good', 'test', 'payload', 'internal', 'now')", [])
            .expect("stage test item");
        reg.promote("unit-good", "2026-11-10T01:00:00Z")
            .expect("mandated model must promote");
        assert_eq!(
            reg.lookup("unit-good")
                .expect("lookup")
                .expect("unit")
                .state,
            UnitState::Merged
        );
        let promoted = reg
            .merge_manifest("unit-good")
            .expect("manifest query")
            .expect("manifest persisted");
        assert_eq!(promoted.rows_in, 1);
        assert_eq!(promoted.rows_promoted, 1);
        assert_eq!(promoted.embedding_model, EMBEDDING_MODEL_ID);
        assert_eq!(promoted.promoted_at, "2026-11-10T01:00:00Z");
        // Independent oracle: the single items row's canonical encoding is
        // the table tag, row marker, and each typed SQLite value in SELECT order.
        use sha2::{Digest, Sha256};
        // The query includes id, NULL source, and NULL meta around the
        // inserted fields; encode those values independently as well.
        let mut expected = Sha256::new();
        expected.update(("items".len() as u64).to_le_bytes());
        expected.update(b"items");
        expected.update([0xff]);
        expected.update([1]);
        expected.update(1i64.to_le_bytes());
        expected.update([3]);
        expected.update((9u64).to_le_bytes());
        expected.update(b"unit-good");
        expected.update([3]);
        expected.update(4u64.to_le_bytes());
        expected.update(b"test");
        expected.update([0]);
        expected.update([3]);
        expected.update(7u64.to_le_bytes());
        expected.update(b"payload");
        expected.update([3]);
        expected.update(8u64.to_le_bytes());
        expected.update(b"internal");
        expected.update([3]);
        expected.update(3u64.to_le_bytes());
        expected.update(b"now");
        expected.update([0]);
        for table in ["chunks_raw", "notes", "kv"] {
            expected.update((table.len() as u64).to_le_bytes());
            expected.update(table.as_bytes());
        }
        let expected_hash: String = expected
            .finalize()
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        assert_eq!(promoted.content_hash, expected_hash);
        // Close-out, part 1: the unit is out of the active registry
        // (the aggregator's poll only reads open/closing), while its
        // manifest remains retrievable.
        for state in [UnitState::Open, UnitState::Closing] {
            let active = reg.units_in_state(state).expect("active state query");
            assert!(
                active.iter().all(|u| u.unit_id != "unit-good"),
                "a merged unit must not be returned as active ({state})"
            );
        }
        // Close-out, part 2: the staging DB was branched as the
        // unit's archive beside it; the original is retained.
        let archive = staging_archive_path(&db.to_string_lossy());
        assert!(archive.exists(), "promotion must branch the archive");
        assert!(db.exists(), "the staging DB is retained, not moved");
        let archive_bytes = std::fs::read(&archive).expect("archive bytes");
        assert!(reg.promote("unit-good", "2026-11-10T02:00:00Z").is_err());
        assert_eq!(
            reg.merge_manifest("unit-good").expect("manifest query"),
            Some(promoted)
        );
        // A refused repeat promotion changes nothing, archive included.
        assert_eq!(
            std::fs::read(&archive).expect("archive bytes after refusal"),
            archive_bytes,
            "a refused promotion must not touch the archive"
        );

        // Non-mandated model: refusal naming unit and both ids, and
        // the unit stays unpromoted.
        let db = provision_unit(&dir, &reg, "unit-bad");
        stamp_embedding_model(&db, "some-other-model-v9");
        let err = reg
            .promote("unit-bad", "2026-11-10T01:00:00Z")
            .expect_err("non-mandated model must be refused");
        let msg = err.to_string();
        assert!(msg.contains("unit-bad"), "{msg}");
        assert!(msg.contains("some-other-model-v9"), "{msg}");
        assert!(msg.contains(EMBEDDING_MODEL_ID), "{msg}");
        assert_eq!(
            reg.lookup("unit-bad").expect("lookup").expect("unit").state,
            UnitState::Open
        );
        assert!(
            reg.merge_manifest("unit-bad")
                .expect("manifest query")
                .is_none()
        );
        assert!(
            !staging_archive_path(&db.to_string_lossy()).exists(),
            "a refused promotion must not branch an archive"
        );

        // No recorded model: refused as unknown provenance, state
        // unchanged.
        let _db = provision_unit(&dir, &reg, "unit-unknown");
        let err = reg
            .promote("unit-unknown", "2026-11-10T01:00:00Z")
            .expect_err("unknown provenance must be refused");
        assert!(err.to_string().contains("unit-unknown"), "{err}");
        assert_eq!(
            reg.lookup("unit-unknown")
                .expect("lookup")
                .expect("unit")
                .state,
            UnitState::Open
        );
        assert!(
            reg.merge_manifest("unit-unknown")
                .expect("manifest query")
                .is_none()
        );
        assert!(
            !staging_archive_path(&_db.to_string_lossy()).exists(),
            "an unknown-provenance refusal must not branch an archive"
        );

        let empty_db = provision_unit(&dir, &reg, "unit-empty");
        stamp_embedding_model(&empty_db, EMBEDDING_MODEL_ID);
        assert!(reg.promote("unit-empty", "2026-11-10T01:00:00Z").is_err());
        assert_eq!(
            reg.lookup("unit-empty")
                .expect("lookup")
                .expect("unit")
                .state,
            UnitState::Open
        );
        assert!(
            reg.merge_manifest("unit-empty")
                .expect("manifest query")
                .is_none()
        );
        assert!(
            !staging_archive_path(&empty_db.to_string_lossy()).exists(),
            "an empty-unit refusal must not branch an archive"
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Oracle: the archive itself, read back as a database. After
    /// promotion the branched archive holds the same staged set the
    /// manifest counted, and the manifest's content hash recomputes
    /// from the archive's own rows — the round-trip verification the
    /// design's audit trail is defined against (#5669 criterion 4).
    #[test]
    fn promotion_archive_preserves_the_staged_set_and_verifies() {
        let dir = std::env::temp_dir().join(format!("atlas-stage-archive-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("temp dir");
        let reg = Registry::in_memory().expect("registry");
        let db = provision_unit(&dir, &reg, "unit-archived");
        let entry = artifact_entry("argo.internal:\n  type: A\n  content: 10.10.32.1\n");
        stage_artifact_in_db(&db, "unit-archived", &entry, "2026-11-17T00:00:00Z")
            .expect("stage artifact");
        stamp_embedding_model(&db, EMBEDDING_MODEL_ID);
        reg.promote("unit-archived", "2026-11-17T01:00:00Z")
            .expect("promote staged unit");
        let manifest = reg
            .merge_manifest("unit-archived")
            .expect("manifest query")
            .expect("manifest persisted");

        let archive = staging_archive_path(&db.to_string_lossy());
        assert!(archive.exists(), "the unit's archive must exist");
        let conn = open(&archive).expect("open archive");
        // The archive is a complete staging DB: schema version 1 and
        // the full staged set (the embed pipeline's atlas_manifest
        // table travels with it, as in any embedded staging DB).
        assert_eq!(
            schema_version(&conn).expect("archive schema version"),
            STAGE_SCHEMA_VERSION
        );
        let tables = user_tables(&conn).expect("archive tables");
        for table in STAGE_V1_TABLES {
            assert!(tables.contains(table), "archive is missing table {table}");
        }
        let items: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM items WHERE unit_id = ?1",
                params!["unit-archived"],
                |r| r.get(0),
            )
            .expect("archive item count");
        assert_eq!(items, 1);
        let chunks: i64 = conn
            .query_row("SELECT COUNT(*) FROM chunks_raw", [], |r| r.get(0))
            .expect("archive chunk count");
        assert_eq!(chunks, 1);
        // Independent hash oracle over the archive's own rows: the
        // manifest hash and counts recompute from the archive exactly.
        let archived = StagingUnit {
            unit_id: "unit-archived".to_string(),
            db_uri: archive.to_string_lossy().into_owned(),
            owner: "repo-worker-code".to_string(),
            sensitivity: Tier::Internal,
            state: UnitState::Merged,
            schema_version: STAGE_SCHEMA_VERSION,
            created_at: "2026-11-10T00:00:00Z".to_string(),
            updated_at: "2026-11-17T01:00:00Z".to_string(),
            embedding_model: EMBEDDING_MODEL_ID.to_string(),
        };
        let recomputed =
            build_merge_manifest(&archived, "2026-11-17T01:00:00Z").expect("recompute manifest");
        assert_eq!(recomputed.rows_in, manifest.rows_in);
        assert_eq!(recomputed.content_hash, manifest.content_hash);
        // The staging DB is retained beside its archive, untouched.
        assert!(db.exists(), "the staging DB stays in place");
        let _ = std::fs::remove_dir_all(&dir);
    }
    /// Oracle: the durable manifest record across a replacement
    /// (#22811 finding 1). A unit id promoted once, then
    /// re-registered as a replacement unit with a new staging DB
    /// and promoted again, must promote successfully: the manifest
    /// write replaces the previous row instead of failing on its
    /// primary key, `merge_manifest` returns the replacement's
    /// record (not the old unit's), and the generation identity
    /// distinguishes the two promotions.
    #[test]
    fn repromote_of_a_replaced_unit_id_records_a_new_generation() {
        let dir =
            std::env::temp_dir().join(format!("atlas-stage-unit-{}-repromote", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("temp dir");
        let reg = Registry::open(&dir.join("registry.db")).expect("registry");

        let stage_item = |db: &Path, unit_id: &str, text: &str| {
            Connection::open(db)
                .expect("open staged unit")
                .execute(
                    "INSERT INTO items (unit_id, kind, text, sensitivity, created_at) VALUES (?1, 'test', ?2, 'internal', 'now')",
                    params![unit_id, text],
                )
                .expect("stage test item");
        };

        let db1 = provision_unit(&dir, &reg, "unit-x");
        stamp_embedding_model(&db1, EMBEDDING_MODEL_ID);
        stage_item(&db1, "unit-x", "payload one");
        reg.promote("unit-x", "2026-12-11T00:00:00Z")
            .expect("first promote");
        let first = reg
            .merge_manifest("unit-x")
            .expect("manifest query")
            .expect("first manifest");
        assert_eq!(first.generation, 1);
        assert_eq!(first.rows_in, 1);
        assert_eq!(reg.corpus_watermark().expect("watermark read"), 1);

        // The replacement: same unit id, a new staging DB, new
        // content — registered over the merged record, which
        // returns the id to an active state.
        let db2 = dir.join("unit-x-replacement.db");
        reg.provision(
            &db2,
            "unit-x",
            "repo-worker-code",
            Tier::Internal,
            "2026-12-11T01:00:00Z",
        )
        .expect("provision replacement");
        stamp_embedding_model(&db2, EMBEDDING_MODEL_ID);
        stage_item(&db2, "unit-x", "payload two");
        stage_item(&db2, "unit-x", "payload three");
        reg.promote("unit-x", "2026-12-11T02:00:00Z")
            .expect("re-promotion of a replaced unit id must succeed");

        let second = reg
            .merge_manifest("unit-x")
            .expect("manifest query")
            .expect("second manifest");
        assert_eq!(
            second.generation, 2,
            "the replacement promotion is the next manifest generation"
        );
        assert_eq!(
            second.rows_in, 2,
            "the record describes the replacement's staged set, not the old unit's"
        );
        assert_ne!(second.content_hash, first.content_hash);
        assert_eq!(second.promoted_at, "2026-12-11T02:00:00Z");
        assert_eq!(reg.corpus_watermark().expect("watermark read"), 2);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Oracle: exactly one winner (#22811 finding 2). Two promoters
    /// of the same unit, racing from separate registries over the
    /// same registry file (the thread stand-in for two processes —
    /// the promotion lock is an OS file lock, so the exclusion it
    /// exercises is the same one), produce exactly one success and
    /// one "already merged" refusal; the watermark moves exactly
    /// once; and the retained manifest's hash recomputes from the
    /// archive the winner branched — the loser never published an
    /// archive over it.
    #[test]
    fn concurrent_promotion_of_one_unit_has_exactly_one_winner() {
        let dir =
            std::env::temp_dir().join(format!("atlas-stage-unit-{}-race", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("temp dir");
        let reg_path = dir.join("registry.db");
        let reg = Registry::open(&reg_path).expect("registry");
        let db = provision_unit(&dir, &reg, "unit-race");
        stamp_embedding_model(&db, EMBEDDING_MODEL_ID);
        Connection::open(&db)
            .expect("open staged unit")
            .execute(
                "INSERT INTO items (unit_id, kind, text, sensitivity, created_at) VALUES ('unit-race', 'test', 'payload', 'internal', 'now')",
                [],
            )
            .expect("stage test item");
        drop(reg);

        let reg_a = Registry::open(&reg_path).expect("registry a");
        let reg_b = Registry::open(&reg_path).expect("registry b");
        let barrier = std::sync::Barrier::new(2);
        let barrier_ref = &barrier;
        // Each registry moves into its promoter thread: a rusqlite
        // connection is Send but not Sync, so the two promoters
        // cannot share one by reference — which is exactly the
        // two-process shape this test stands in for.
        let results: Vec<std::result::Result<(), String>> = std::thread::scope(|scope| {
            let ha = scope.spawn(move || {
                barrier_ref.wait();
                reg_a
                    .promote("unit-race", "2026-12-11T00:00:00Z")
                    .map_err(|e| e.to_string())
            });
            let hb = scope.spawn(move || {
                barrier_ref.wait();
                reg_b
                    .promote("unit-race", "2026-12-11T00:00:00Z")
                    .map_err(|e| e.to_string())
            });
            vec![
                ha.join().expect("promoter a"),
                hb.join().expect("promoter b"),
            ]
        });
        let winners = results.iter().filter(|r| r.is_ok()).count();
        assert_eq!(winners, 1, "exactly one promoter may land: {results:?}");
        let errors: Vec<&String> = results.iter().filter_map(|r| r.as_ref().err()).collect();
        assert_eq!(
            errors.len(),
            1,
            "exactly one promoter is refused: {results:?}"
        );
        assert!(
            errors[0].contains("already merged"),
            "the loser is refused as already merged, not with a torn state: {}",
            errors[0]
        );

        let reg = Registry::open(&reg_path).expect("registry check");
        assert_eq!(reg.corpus_watermark().expect("watermark read"), 1);
        let manifest = reg
            .merge_manifest("unit-race")
            .expect("manifest query")
            .expect("manifest persisted");
        assert_eq!(manifest.generation, 1);
        let unit = reg.lookup("unit-race").expect("lookup").expect("unit");
        let archived = StagingUnit {
            db_uri: staging_archive_path(&db.to_string_lossy())
                .to_string_lossy()
                .into_owned(),
            ..unit
        };
        let recomputed =
            build_merge_manifest(&archived, "2026-12-11T00:00:00Z").expect("recompute manifest");
        assert_eq!(
            recomputed.content_hash, manifest.content_hash,
            "the retained manifest recomputes from the winner's archive"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Oracle: the durable record describes the archive, not the
    /// live staging DB (#22811 finding 4). After a promotion, a
    /// late write to the staging DB changes what a manifest built
    /// from the staging DB says — but the recorded manifest still
    /// recomputes exactly from the archive, because the promotion
    /// built it from the archive's snapshot in the first place.
    #[test]
    fn manifest_describes_the_archive_not_later_staging_writes() {
        let dir = std::env::temp_dir().join(format!(
            "atlas-stage-unit-{}-archive-manifest",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("temp dir");
        let reg = Registry::in_memory().expect("registry");
        let db = provision_unit(&dir, &reg, "unit-snap");
        stamp_embedding_model(&db, EMBEDDING_MODEL_ID);
        Connection::open(&db)
            .expect("open staged unit")
            .execute(
                "INSERT INTO items (unit_id, kind, text, sensitivity, created_at) VALUES ('unit-snap', 'test', 'original', 'internal', 'now')",
                [],
            )
            .expect("stage test item");
        reg.promote("unit-snap", "2026-12-11T00:00:00Z")
            .expect("promote");
        let recorded = reg
            .merge_manifest("unit-snap")
            .expect("manifest query")
            .expect("manifest persisted");

        // A late write lands in the retained staging DB after the
        // promotion; the durable record must not follow it.
        Connection::open(&db)
            .expect("open staged unit")
            .execute(
                "INSERT INTO items (unit_id, kind, text, sensitivity, created_at) VALUES ('unit-snap', 'test', 'late write', 'internal', 'now')",
                [],
            )
            .expect("late write");
        let unit = reg.lookup("unit-snap").expect("lookup").expect("unit");
        let from_staging =
            build_merge_manifest(&unit, "2026-12-11T01:00:00Z").expect("manifest from staging");
        assert_eq!(from_staging.rows_in, recorded.rows_in + 1);
        assert_ne!(from_staging.content_hash, recorded.content_hash);

        let archived = StagingUnit {
            db_uri: staging_archive_path(&db.to_string_lossy())
                .to_string_lossy()
                .into_owned(),
            ..unit
        };
        let from_archive =
            build_merge_manifest(&archived, "2026-12-11T01:00:00Z").expect("manifest from archive");
        assert_eq!(from_archive.rows_in, recorded.rows_in);
        assert_eq!(
            from_archive.content_hash, recorded.content_hash,
            "the recorded manifest is the archive's manifest"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Oracle: no torn manifests (#22811 finding 3). A writer flips
    /// the staged set between two committed states — an items row
    /// and a kv row changed in ONE transaction — while manifests
    /// are built from the same database here. Every built
    /// manifest's hash is one of the two committed states' hashes;
    /// a build that read its tables in separate implicit
    /// transactions could straddle a flip and hash a mix that is
    /// neither state.
    #[test]
    fn manifest_build_never_tears_across_tables_under_concurrent_writes() {
        let dir =
            std::env::temp_dir().join(format!("atlas-stage-unit-{}-tear", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("temp dir");
        let db = dir.join("unit-tear.db");
        provision_staging_db(&db).expect("provision staging db");
        Connection::open(&db)
            .expect("open staging db")
            .execute_batch(
                "INSERT INTO items (unit_id, kind, text, sensitivity, created_at) VALUES ('unit-tear', 'test', 'alpha', 'internal', 'now');
                 INSERT INTO kv (key, value, updated_at) VALUES ('flip', 'alpha', 'now');",
            )
            .expect("stage the alpha state");
        let unit = StagingUnit {
            unit_id: "unit-tear".to_string(),
            db_uri: db.to_string_lossy().into_owned(),
            owner: "repo-worker-code".to_string(),
            sensitivity: Tier::Internal,
            state: UnitState::Open,
            schema_version: STAGE_SCHEMA_VERSION,
            created_at: "2026-12-11T00:00:00Z".to_string(),
            updated_at: "2026-12-11T00:00:00Z".to_string(),
            embedding_model: EMBEDDING_MODEL_ID.to_string(),
        };
        let flip = |conn: &mut Connection, value: &str| {
            let tx = conn.transaction().expect("writer transaction");
            tx.execute(
                "UPDATE items SET text = ?1 WHERE unit_id = 'unit-tear'",
                params![value],
            )
            .expect("flip item");
            tx.execute(
                "UPDATE kv SET value = ?1 WHERE key = 'flip'",
                params![value],
            )
            .expect("flip kv");
            tx.commit().expect("flip commit");
        };
        let hash_alpha = build_merge_manifest(&unit, "2026-12-11T00:00:00Z")
            .expect("hash alpha state")
            .content_hash;
        let mut conn = Connection::open(&db).expect("open staging db");
        flip(&mut conn, "beta");
        let hash_beta = build_merge_manifest(&unit, "2026-12-11T00:00:00Z")
            .expect("hash beta state")
            .content_hash;
        assert_ne!(
            hash_alpha, hash_beta,
            "the two states must hash differently"
        );
        flip(&mut conn, "alpha");
        drop(conn);

        let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let writer = {
            let stop = stop.clone();
            let db = db.clone();
            std::thread::spawn(move || {
                let mut conn = Connection::open(&db).expect("writer connection");
                conn.busy_timeout(std::time::Duration::from_secs(10))
                    .expect("writer busy timeout");
                let mut value = "beta";
                while !stop.load(std::sync::atomic::Ordering::Relaxed) {
                    flip(&mut conn, value);
                    value = if value == "beta" { "alpha" } else { "beta" };
                }
            })
        };
        for i in 0..40 {
            // A build whose snapshot read lands exactly on the
            // writer's commit can be refused with SQLITE_BUSY (the
            // reader connections carry no busy timeout); that is a
            // scheduling artifact, not a torn read — retry it. A
            // torn hash, by contrast, is never retried away: the
            // assertion below sees every successful build.
            let mut built = None;
            for _ in 0..100 {
                match build_merge_manifest(&unit, "2026-12-11T00:00:00Z") {
                    Ok(manifest) => {
                        built = Some(manifest);
                        break;
                    }
                    Err(_) => std::thread::sleep(std::time::Duration::from_millis(10)),
                }
            }
            let built = built.expect("manifest build under concurrent writes");
            assert!(
                built.content_hash == hash_alpha || built.content_hash == hash_beta,
                "build {i} hashed a torn staged set (neither committed state): {}",
                built.content_hash
            );
        }
        stop.store(true, std::sync::atomic::Ordering::Relaxed);
        writer.join().expect("writer thread");
        let _ = std::fs::remove_dir_all(&dir);
    }

    // ---- #1518: code/config artifact item writer ----
    // Oracle: the staged rows themselves, read back from a real
    // provisioned staging DB -- the items row carries the
    // definition's metadata and source-of-truth pointer, the
    // chunks_raw rows partition the artifact text exactly, and
    // each chunk's content_hash is the SHA-256 of its text.

    fn artifact_entry(text: &str) -> ArtifactEntry {
        ArtifactEntry {
            kind: "config".to_string(),
            repo: "developing-today/code".to_string(),
            path: "infra/dns/dns_config.yaml".to_string(),
            commit_sha: "abc1234".to_string(),
            language: "yaml".to_string(),
            sensitivity: Tier::Internal,
            text: text.to_string(),
        }
    }

    fn provisioned_conn(dir: &std::path::Path) -> Connection {
        let db = dir.join("unit.db");
        provision_staging_db(&db).expect("provision staging db");
        open(&db).expect("open staging db")
    }

    /// Oracle: chunk sizes never exceed the hard ceiling and their
    /// concatenation exactly reconstructs a single very long UTF-8 line.
    #[test]
    fn chunks_split_overlong_utf8_lines_at_character_boundaries() {
        let text = "λ".repeat(MAX_CHUNK_BYTES + 7);
        let chunks = chunk_artifact_text(&text);
        assert!(chunks.iter().all(|chunk| chunk.len() <= MAX_CHUNK_BYTES));
        assert_eq!(chunks.concat(), text);
    }

    /// Oracle: stored item/chunk/key counts stay one on retry and
    /// conflict, and the design's secret-tier hold writes no rows.
    #[test]
    fn sweep_stage_is_idempotent_conflict_safe_and_never_stages_secret() {
        let dir = std::env::temp_dir().join(format!("atlas-stage-sweep-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("temp dir");
        let conn = provisioned_conn(&dir);
        let stage = |address: &str, text: &str, tier| {
            stage_sweep_item(
                &conn,
                "unit-sweep",
                "reports",
                "report.md",
                address,
                text,
                tier,
                "2026-11-21T00:00:00Z",
            )
        };
        assert!(stage("addr-1", "conclusion", Tier::Internal).expect("first stage"));
        assert!(!stage("addr-1", "conclusion", Tier::Internal).expect("retry"));
        assert!(
            stage("addr-1", "different", Tier::Internal)
                .expect_err("address collision must not hide changed content")
                .to_string()
                .contains("different text")
        );
        assert!(
            stage("addr-secret", "secret", Tier::Secret)
                .expect_err("secret content must be held before staging")
                .to_string()
                .contains("secret-tier")
        );
        let counts: (i64, i64, i64) = conn
            .query_row(
                "SELECT (SELECT COUNT(*) FROM items), (SELECT COUNT(*) FROM chunks_raw), (SELECT COUNT(*) FROM kv)",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .expect("row counts");
        assert_eq!(counts, (1, 1, 1));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Oracle (#21438): a staged sweep item carries one classification
    /// record per chunk at the caller's tier, covering the item's text
    /// end to end, so promotion does not fail it closed to
    /// `secret-bearing`.
    #[test]
    fn sweep_stage_records_the_caller_tier_for_every_chunk() {
        let dir = std::env::temp_dir().join(format!(
            "atlas-stage-sweep-classified-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("temp dir");
        let conn = provisioned_conn(&dir);
        // Over the whole-file ceiling, with a top-level `section_N:`
        // line every ~1 KiB, so the item stages as many chunks.
        let mut text = String::new();
        let mut i = 0;
        while text.len() <= WHOLE_FILE_MAX_BYTES + 4096 {
            text.push_str(&format!("section_{i}:\n"));
            for _ in 0..16 {
                text.push_str(&format!("  {}\n", "x".repeat(60)));
            }
            i += 1;
        }
        for (tier, expected) in [
            (Tier::Internal, Sensitivity::Internal),
            (Tier::Public, Sensitivity::Public),
        ] {
            let address = format!("addr-{}", tier.name());
            assert!(
                stage_sweep_item(
                    &conn,
                    "unit-sweep",
                    "reports",
                    &address,
                    &address,
                    &text,
                    tier,
                    "2026-12-09T00:00:00Z",
                )
                .expect("stage sweep item")
            );
            let item_id: i64 = conn
                .query_row("SELECT id FROM items WHERE source = ?1", [&address], |r| {
                    r.get(0)
                })
                .expect("staged item");
            let chunk_count: usize = conn
                .query_row(
                    "SELECT COUNT(*) FROM chunks_raw WHERE item_id = ?1",
                    [item_id],
                    |r| r.get::<_, i64>(0),
                )
                .expect("chunk count") as usize;
            let records = chunk_classifications(&conn, item_id)
                .expect("read classifications")
                .expect("sweep items are classified");
            assert!(chunk_count > 1, "fixture spans several chunks");
            assert_eq!(records.len(), chunk_count);
            assert_eq!(records[0].start, 0);
            assert_eq!(records.last().unwrap().end, text.len());
            for pair in records.windows(2) {
                assert_eq!(pair[0].end, pair[1].start);
            }
            for record in &records {
                assert_eq!(record.sensitivity, expected);
                assert!(!record.uncertain);
            }
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Oracle: an injected chunk failure leaves all three tables
    /// empty; a subsequent write on the same connection succeeds.
    #[test]
    fn sweep_stage_rolls_back_an_item_when_chunk_write_fails() {
        let dir =
            std::env::temp_dir().join(format!("atlas-stage-sweep-rollback-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("temp dir");
        let conn = provisioned_conn(&dir);
        conn.execute_batch(
            "CREATE TRIGGER fail_sweep_chunk BEFORE INSERT ON chunks_raw \
             BEGIN SELECT RAISE(ABORT, 'fixture chunk failure'); END;",
        )
        .expect("failure trigger");
        assert!(
            stage_sweep_item(
                &conn,
                "unit-sweep",
                "reports",
                "report.md",
                "addr-fail",
                "conclusion",
                Tier::Internal,
                "2026-11-21T00:00:00Z",
            )
            .is_err()
        );
        let counts: (i64, i64, i64) = conn
            .query_row(
                "SELECT (SELECT COUNT(*) FROM items), (SELECT COUNT(*) FROM chunks_raw), (SELECT COUNT(*) FROM kv)",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .expect("row counts after rollback");
        assert_eq!(counts, (0, 0, 0));
        conn.execute_batch("DROP TRIGGER fail_sweep_chunk")
            .expect("remove trigger");
        assert!(
            stage_sweep_item(
                &conn,
                "unit-sweep",
                "reports",
                "report.md",
                "addr-fail",
                "conclusion",
                Tier::Internal,
                "2026-11-21T00:00:00Z",
            )
            .expect("connection remains usable")
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn staged_small_config_is_one_whole_file_item() {
        let dir = std::env::temp_dir().join(format!("atlas-stage-writer-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("temp dir");
        let conn = provisioned_conn(&dir);
        let text = "argo.internal:\n  type: A\n  content: 10.10.32.1\n";
        let item_id = stage_artifact(
            &conn,
            "task-17164",
            &artifact_entry(text),
            "2026-11-16T00:00:00Z",
        )
        .expect("stage artifact");
        let items = list_staged_items(&conn, Some("task-17164")).expect("list items");
        assert_eq!(items.len(), 1);
        let item = &items[0];
        assert_eq!(item.id, item_id);
        assert_eq!(item.kind, "config");
        assert_eq!(
            item.source.as_deref(),
            Some("developing-today/code:infra/dns/dns_config.yaml@abc1234")
        );
        assert_eq!(item.chunk_count, 1);
        let meta: serde_json::Value =
            serde_json::from_str(item.meta.as_deref().expect("meta")).expect("meta json");
        assert_eq!(meta["schema_version"], 1);
        assert_eq!(meta["fields"]["kind"], "config");
        assert_eq!(meta["fields"]["source"], item.source.as_deref().unwrap());
        assert_eq!(meta["extras"]["repo"], "developing-today/code");
        assert_eq!(meta["extras"]["path"], "infra/dns/dns_config.yaml");
        assert_eq!(meta["extras"]["commit_sha"], "abc1234");
        assert_eq!(meta["extras"]["kind"], "config");
        assert_eq!(meta["extras"]["language"], "yaml");
        assert_eq!(meta["extras"]["unit"], "whole-file");
        // The single chunk is the whole text, hash-verified.
        let (chunk_text, chunk_hash): (String, String) = conn
            .query_row(
                "SELECT text, content_hash FROM chunks_raw WHERE item_id = ?1 AND idx = 0",
                params![item_id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .expect("chunk row");
        assert_eq!(chunk_text, text);
        assert_eq!(chunk_hash, sha256_hex(text));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn staged_large_config_chunks_partition_the_text_exactly() {
        let dir =
            std::env::temp_dir().join(format!("atlas-stage-writer-big-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("temp dir");
        let conn = provisioned_conn(&dir);
        // 200 top-level records of ~200 bytes each: ~40 KiB, over
        // the whole-file ceiling, under the per-chunk ceiling.
        let mut text = String::new();
        for i in 0..200 {
            text.push_str(&format!(
                "record_{i}:\n  type: A\n  content: 10.10.32.1\n  filler: {}\n",
                "x".repeat(150)
            ));
        }
        assert!(
            text.len() > WHOLE_FILE_MAX_BYTES,
            "fixture must exceed the whole-file ceiling"
        );
        let item_id = stage_artifact(
            &conn,
            "task-17164",
            &artifact_entry(&text),
            "2026-11-16T00:00:00Z",
        )
        .expect("stage artifact");
        let items = list_staged_items(&conn, Some("task-17164")).expect("list items");
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].chunk_count, 200, "one chunk per top-level record");
        let meta: serde_json::Value =
            serde_json::from_str(items[0].meta.as_deref().expect("meta")).expect("meta json");
        assert_eq!(meta["schema_version"], 1);
        assert_eq!(meta["extras"]["unit"], "declaration");
        // Lossless partition oracle: chunks in idx order rejoin to
        // the exact artifact bytes, and each chunk opens at a
        // top-level record line.
        let mut stmt = conn
            .prepare("SELECT text FROM chunks_raw WHERE item_id = ?1 ORDER BY idx")
            .expect("chunk query");
        let chunks: Vec<String> = stmt
            .query_map(params![item_id], |r| r.get(0))
            .expect("chunk rows")
            .collect::<std::result::Result<_, _>>()
            .expect("chunk values");
        assert_eq!(chunks.concat(), text);
        for (i, chunk) in chunks.iter().enumerate() {
            assert!(
                chunk.starts_with(&format!("record_{i}:")),
                "chunk {i} must open at its top-level record"
            );
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn staging_into_a_non_staging_db_is_refused() {
        let conn = Connection::open_in_memory().expect("memory db");
        let err = stage_artifact(
            &conn,
            "task-17164",
            &artifact_entry("a: b\n"),
            "2026-11-16T00:00:00Z",
        )
        .expect_err("a non-staging DB must refuse the write");
        assert!(
            err.to_string().contains("staging:"),
            "unexpected error: {err}"
        );
    }

    // ---- #12403: boundary-safe classified staging fixtures ----
    // Oracle: staging composes producer-declared segments through
    // the boundary splitter, so chunks_raw never crosses a declared
    // boundary and the per-chunk records carry exact offsets plus
    // effective sensitivity. Unchanged embeds keep byte-identical
    // chunks (same text, same content_hash, same record), so their
    // vectors and decisions stay valid; a boundary revision changes
    // only the chunks it overlaps.

    fn classified_entry(text: &str) -> ArtifactEntry {
        ArtifactEntry {
            kind: "prose".to_string(),
            repo: "developing-today/code".to_string(),
            path: "fixtures/boundary.md".to_string(),
            commit_sha: "abc1234".to_string(),
            language: "markdown".to_string(),
            sensitivity: Tier::Internal,
            text: text.to_string(),
        }
    }

    fn staged_chunks(conn: &Connection, item_id: i64) -> Vec<(String, String)> {
        let mut stmt = conn
            .prepare("SELECT text, content_hash FROM chunks_raw WHERE item_id = ?1 ORDER BY idx")
            .expect("chunk query");
        stmt.query_map(params![item_id], |r| Ok((r.get(0)?, r.get(1)?)))
            .expect("chunk rows")
            .collect::<std::result::Result<_, _>>()
            .expect("chunk values")
    }

    #[test]
    fn classified_transcript_turns_never_cross_message_boundaries() {
        let dir = std::env::temp_dir().join(format!(
            "atlas-stage-12403-transcript-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("temp dir");
        let conn = provisioned_conn(&dir);
        let trip = "Trip: book flights for the offsite next week.\n";
        let deploy = "Deploy: roll out the new queue worker tonight.\n";
        let text = format!("{trip}{deploy}");
        let segments = [
            ClassificationSegment::certain(0, trip.len(), Sensitivity::Internal),
            ClassificationSegment::certain(trip.len(), text.len(), Sensitivity::Public),
        ];
        let item_id = stage_classified_artifact(
            &conn,
            "unit-12403",
            &classified_entry(&text),
            &segments,
            "2026-11-24T00:00:00Z",
        )
        .expect("stage classified transcript");
        let chunks = staged_chunks(&conn, item_id);
        assert_eq!(chunks.len(), 2, "one chunk per turn: {chunks:?}");
        assert_eq!(chunks[0].0, trip);
        assert_eq!(chunks[1].0, deploy);
        assert!(!chunks[0].0.contains("Deploy"));
        assert!(!chunks[1].0.contains("Trip"));
        let records = chunk_classifications(&conn, item_id)
            .expect("read records")
            .expect("classified item carries records");
        assert_eq!(records.len(), 2);
        assert_eq!(records[0].sensitivity, Sensitivity::Internal);
        assert_eq!(records[1].sensitivity, Sensitivity::Public);
        assert_eq!((records[0].start, records[0].end), (0, trip.len()));
        assert_eq!((records[1].start, records[1].end), (trip.len(), text.len()));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn classified_embedded_secret_isolated_and_boundaries_hold() {
        let dir =
            std::env::temp_dir().join(format!("atlas-stage-12403-secret-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("temp dir");
        let conn = provisioned_conn(&dir);
        let before = "fn deploy() {\n    let region = \"eu-west-1\";\n";
        let secret = "    let token = \"AKIAIOSFODNN7EXAMPLE\";\n";
        let after = "    start_server(region);\n}\n";
        let text = format!("{before}{secret}{after}");
        let secret_start = before.len();
        let secret_end = secret_start + secret.len();
        let segments = [
            ClassificationSegment::certain(0, secret_start, Sensitivity::Public),
            ClassificationSegment::certain(secret_start, secret_end, Sensitivity::Sensitive),
            ClassificationSegment::certain(secret_end, text.len(), Sensitivity::Public),
        ];
        let item_id = stage_classified_artifact(
            &conn,
            "unit-12403",
            &classified_entry(&text),
            &segments,
            "2026-11-24T00:00:00Z",
        )
        .expect("stage classified secret");
        let chunks = staged_chunks(&conn, item_id);
        assert_eq!(chunks.len(), 3, "before/secret/after: {chunks:?}");
        assert_eq!(chunks[1].0, secret);
        assert!(!chunks[0].0.contains("AKIAIOSFODNN7EXAMPLE"));
        assert!(!chunks[2].0.contains("AKIAIOSFODNN7EXAMPLE"));
        assert_eq!(
            chunks.iter().map(|(t, _)| t.as_str()).collect::<String>(),
            text,
            "chunks partition the source exactly"
        );
        let records = chunk_classifications(&conn, item_id)
            .expect("read records")
            .expect("classified item carries records");
        assert_eq!(records[1].sensitivity, Sensitivity::Sensitive);
        assert!(!records[1].uncertain);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn classified_code_and_log_units_align_to_declared_units() {
        let dir =
            std::env::temp_dir().join(format!("atlas-stage-12403-units-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("temp dir");
        let conn = provisioned_conn(&dir);
        let code = "fn alpha() {}\nfn beta() {}\n";
        let segments = [
            ClassificationSegment::certain(0, 14, Sensitivity::Public),
            ClassificationSegment::certain(14, code.len(), Sensitivity::Internal),
        ];
        let item_id = stage_classified_artifact(
            &conn,
            "unit-12403",
            &classified_entry(code),
            &segments,
            "2026-11-24T00:00:00Z",
        )
        .expect("stage classified code");
        let chunks = staged_chunks(&conn, item_id);
        assert_eq!(chunks.len(), 2);
        assert_eq!(chunks[0].0, "fn alpha() {}\n");
        assert_eq!(chunks[1].0, "fn beta() {}\n");

        let logs = "2026-11-22T09:00:00Z INFO started\n2026-11-22T09:01:00Z ERROR boom\n";
        let first_len = "2026-11-22T09:00:00Z INFO started\n".len();
        let segments = [
            ClassificationSegment::certain(0, first_len, Sensitivity::Public),
            ClassificationSegment::certain(first_len, logs.len(), Sensitivity::Private),
        ];
        let item_id = stage_classified_artifact(
            &conn,
            "unit-12403",
            &classified_entry(logs),
            &segments,
            "2026-11-24T00:00:00Z",
        )
        .expect("stage classified logs");
        let chunks = staged_chunks(&conn, item_id);
        assert_eq!(chunks.len(), 2);
        assert_eq!(chunks[0].0, "2026-11-22T09:00:00Z INFO started\n");
        assert_eq!(chunks[1].0, "2026-11-22T09:01:00Z ERROR boom\n");
        let records = chunk_classifications(&conn, item_id)
            .expect("read records")
            .expect("classified item carries records");
        assert_eq!(records[1].sensitivity, Sensitivity::Private);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn classified_unchanged_embeds_retain_vectors_and_decisions() {
        // Retention rule (#12403 acceptance): re-staging identical
        // bytes with identical segments yields byte-identical chunks
        // with identical content hashes and records, so existing
        // vectors and decisions stay valid; revising one boundary
        // changes only the chunks it overlaps.
        let dir =
            std::env::temp_dir().join(format!("atlas-stage-12403-retain-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("temp dir");
        let conn = provisioned_conn(&dir);
        let text = "aaaaBBBBcccc";
        let segments = [
            ClassificationSegment::certain(0, 4, Sensitivity::Public),
            ClassificationSegment::certain(4, 8, Sensitivity::Internal),
            ClassificationSegment::certain(8, 12, Sensitivity::Public),
        ];
        let first = stage_classified_artifact(
            &conn,
            "unit-12403",
            &classified_entry(text),
            &segments,
            "2026-11-24T00:00:00Z",
        )
        .expect("stage first");
        let second = stage_classified_artifact(
            &conn,
            "unit-12403",
            &classified_entry(text),
            &segments,
            "2026-11-24T00:00:01Z",
        )
        .expect("stage second");
        let first_chunks = staged_chunks(&conn, first);
        let second_chunks = staged_chunks(&conn, second);
        assert_eq!(
            first_chunks, second_chunks,
            "unchanged embeds retain chunks/hashes"
        );
        let first_records = chunk_classifications(&conn, first)
            .expect("records")
            .expect("records present");
        let second_records = chunk_classifications(&conn, second)
            .expect("records")
            .expect("records present");
        assert_eq!(
            first_records
                .iter()
                .map(|r| (r.start, r.end, r.sensitivity, r.uncertain))
                .collect::<Vec<_>>(),
            second_records
                .iter()
                .map(|r| (r.start, r.end, r.sensitivity, r.uncertain))
                .collect::<Vec<_>>(),
            "unchanged embeds retain decisions"
        );

        // Revise the middle boundary: only the overlapped chunk
        // changes; neighbours keep exact bytes and hashes.
        let revised = [
            ClassificationSegment::certain(0, 4, Sensitivity::Public),
            ClassificationSegment::certain(4, 8, Sensitivity::Private),
            ClassificationSegment::certain(8, 12, Sensitivity::Public),
        ];
        let third = stage_classified_artifact(
            &conn,
            "unit-12403",
            &classified_entry(text),
            &revised,
            "2026-11-24T00:00:02Z",
        )
        .expect("stage revised");
        let third_chunks = staged_chunks(&conn, third);
        assert_eq!(third_chunks.len(), first_chunks.len());
        assert_eq!(third_chunks[0], first_chunks[0]);
        assert_eq!(third_chunks[2], first_chunks[2]);
        assert_eq!(third_chunks[0].0, "aaaa");
        assert_eq!(third_chunks[2].0, "cccc");
        let third_records = chunk_classifications(&conn, third)
            .expect("records")
            .expect("records present");
        assert_eq!(third_records[1].sensitivity, Sensitivity::Private);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
