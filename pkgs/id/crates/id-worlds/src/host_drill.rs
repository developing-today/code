//! One-shot hosted-world restore drills (#13744, packet Q2 slice 1 of the
//! hosted-worlds v2 outline on #6284).
//!
//! A drill proves a snapshot is a backup rather than a hope: export the
//! named world's latest signed snapshot ([`crate::world_export`]), restore
//! it into a fresh scratch world that is never adopted into the host file,
//! replay the scratch to the same journal head, and compare. The oracle is
//! the replay-equality check P6 built for hosted/local parity (#10698):
//! the restored journal must be byte-identical and the replay reports must
//! agree on sequence, entry count, replayed inputs, module and program
//! state.
//!
//! The harness lives here, over a data root with no host running, so a
//! drill never needs the serving host and never mutates the source world.
//! `id host drill` is the operator surface. Every attempt appends one
//! typed [`DrillRecord`] to [`DRILL_RECORD_FILE_NAME`] beside the data
//! root, readable locally first. [`drill_status`] is the missing-success
//! alarm over that record (slice 2): a world with no passing drill inside
//! the allowed age is stale, and `id host drill-status` fails on it.
//! Scheduling the drill itself and cross-host adoption stay follow-ups on
//! #13744 (a drill restores into scratch outside every data root, so the
//! import collision question does not arise here).
//!
//! The same append-only file also carries deletion tombstones (#18856,
//! world-archive contract §3): when a world is deleted everywhere, a
//! [`DrillRecordKind::Tombstone`] line is appended — never a rewrite —
//! recording the world's identity and journal head at deletion, so a
//! later restore can refuse to resurrect it. This module provides the
//! record, its append/read path, the §3.4 head comparison and the
//! delete operation itself ([`delete_world`], §3.1–§3.3 plus the §3.5
//! deleted report in [`drill_status`]); the restore refusal is the
//! remaining follow-on slice of #18856.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use ed25519_dalek::SigningKey;
use serde::{Deserialize, Serialize};

use crate::host::{HostFile, open_in_root};
use crate::host_snapshots::{list_sets, remove_sets, world_snapshot_dir};
use crate::world::WorldLimits;
use crate::world_export::{ExportManifest, export_world_to_file, import_world_from_file};
use crate::world_limits::RuntimeLimits;
use crate::world_session::WorldService;
use crate::world_storage::JOURNAL_FILE;
use crate::world_store::{OpenReport, open_world};

/// File at the data-root top level holding one [`DrillRecord`] per drill
/// attempt as JSON, one object per line, oldest first. Append-only: a drill
/// never rewrites history, and a missing recent success is the alarm's
/// input (#13744).
pub const DRILL_RECORD_FILE_NAME: &str = ".drills.jsonl";

/// The typed result of one drill attempt.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DrillOutcome {
    /// The scratch restore replayed to the same head as the source.
    Pass,
    /// Any stage failed, or the scratch diverged from the source.
    Fail,
}

/// The replay state a drill compares: the [`crate::world_store::OpenReport`]
/// fields that must agree for a restore to count as the same world.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReplayFingerprint {
    /// Last committed sequence after the replay.
    pub sequence: u64,
    /// Journal entries replayed, the `Created` header included.
    pub journal_entries: u64,
    /// Inputs replayed into the restored program.
    pub replayed_inputs: u64,
    /// Active module, if any.
    pub module_hash: Option<String>,
    /// Why the program could not be restored, if it could not.
    pub program_error: Option<String>,
}

impl ReplayFingerprint {
    /// The fingerprint of a completed replay.
    #[must_use]
    pub fn of(report: &OpenReport) -> Self {
        Self {
            sequence: report.sequence,
            journal_entries: u64::try_from(report.journal_entries).unwrap_or(u64::MAX),
            replayed_inputs: u64::try_from(report.replayed_inputs).unwrap_or(u64::MAX),
            module_hash: report.module_hash.clone(),
            program_error: report.program_error.clone(),
        }
    }

    /// The field names on which `self` and `other` disagree, sorted.
    #[must_use]
    pub fn diff(&self, other: &Self) -> Vec<String> {
        let mut out = Vec::new();
        if self.sequence != other.sequence {
            out.push("sequence".to_owned());
        }
        if self.journal_entries != other.journal_entries {
            out.push("journal_entries".to_owned());
        }
        if self.replayed_inputs != other.replayed_inputs {
            out.push("replayed_inputs".to_owned());
        }
        if self.module_hash != other.module_hash {
            out.push("module_hash".to_owned());
        }
        if self.program_error != other.program_error {
            out.push("program_error".to_owned());
        }
        out.sort();
        out
    }
}

/// What one line of [`DRILL_RECORD_FILE_NAME`] records. Lines written
/// before this field existed carry no `kind` and parse as
/// [`DrillRecordKind::Drill`]: the file stays readable by construction,
/// in both directions.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DrillRecordKind {
    /// A drill attempt (the original line shape).
    #[default]
    Drill,
    /// A deletion tombstone (#18856 contract §3.3/§3.5): the world was
    /// deleted everywhere and this line is the retained record a later
    /// restore is refused against.
    Tombstone,
}

/// The payload of a [`DrillRecordKind::Tombstone`] line: the binding
/// data of #18856 contract §3.3, taken from the world's
/// [`ExportManifest`] at deletion — the world identity (its journal
/// `Created` header's ID), the journal head at deletion, and the
/// digest of the exact journal bytes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeletionTombstone {
    /// Journal entries covered at deletion: the head the tombstone
    /// binds. §3.4's test compares an export's head against this.
    pub journal_head: u64,
    /// Lowercase hex of the blake3 hash of the exact journal bytes at
    /// deletion ([`ExportManifest::journal_digest`]).
    pub journal_digest: String,
}

/// A world's deletion tombstone, read back from the drill record
/// file: the retained answer to "was this world deleted, and at what
/// journal head" (#18856 contract §3.3).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorldTombstone {
    /// The deleted world's identity (its journal `Created` header ID).
    pub world: String,
    /// Unix seconds (UTC) when the tombstone was recorded.
    pub at_secs: u64,
    /// Journal head at deletion.
    pub journal_head: u64,
    /// Digest of the exact journal bytes at deletion.
    pub journal_digest: String,
}

impl WorldTombstone {
    /// The tombstone a deletion records from the world's export
    /// manifest: identity, head and journal digest bind from the
    /// manifest's fields, so the record cannot drift from the export
    /// it was taken from.
    #[must_use]
    pub fn from_manifest(manifest: &ExportManifest, at_secs: u64) -> Self {
        Self {
            world: manifest.world.clone(),
            at_secs,
            journal_head: manifest.entries,
            journal_digest: manifest.journal_digest.clone(),
        }
    }

    /// The §3.4 refusal test: an export whose head is at or below the
    /// tombstone's head is an export of the deleted world at or
    /// before its deletion — restoring it would undo the deletion.
    /// An export whose head is beyond the tombstone's provably
    /// continued past the deletion point and is not this tombstone's
    /// to refuse.
    #[must_use]
    pub fn covers_export_head(&self, export_head: u64) -> bool {
        self.journal_head >= export_head
    }
}

/// One line of [`DRILL_RECORD_FILE_NAME`]: a drill attempt, or — with
/// `kind` set to [`DrillRecordKind::Tombstone`] — a deletion
/// tombstone, whose drill fields carry no meaning and whose payload
/// is in `tombstone`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DrillRecord {
    /// What this line records; absent in lines written before
    /// tombstones existed, which are drills.
    #[serde(default)]
    pub kind: DrillRecordKind,
    /// The deletion payload, present exactly on tombstone lines.
    #[serde(default)]
    pub tombstone: Option<DeletionTombstone>,
    /// Unix seconds (UTC) when the drill finished.
    pub at_secs: u64,
    /// The drilled world.
    pub world: String,
    /// Whether the scratch restore matched the source.
    pub outcome: DrillOutcome,
    /// The drill stage that decided the outcome: `compare` for a
    /// completed round trip, otherwise the stage that failed
    /// (`open-source`, `export`, `restore` or `reopen`).
    pub stage: String,
    /// The source world's replay state, when it replayed.
    pub source: Option<ReplayFingerprint>,
    /// The scratch world's replay state, when it replayed.
    pub restored: Option<ReplayFingerprint>,
    /// Whether the scratch journal bytes equal the source journal bytes.
    pub journal_identical: bool,
    /// Fingerprint fields that disagreed, sorted; empty on a pass.
    pub mismatches: Vec<String>,
    /// Journal entries in the signed export, when one was taken.
    pub export_entries: Option<u64>,
    /// Why the drill failed, when it did.
    pub error: Option<String>,
}

/// A completed drill: its record and where it was appended.
#[derive(Clone, Debug)]
pub struct DrillReport {
    /// The appended record.
    pub record: DrillRecord,
    /// The record file the record was appended to.
    pub record_path: PathBuf,
}

impl DrillReport {
    /// Whether the scratch restore matched the source.
    #[must_use]
    pub fn pass(&self) -> bool {
        self.record.outcome == DrillOutcome::Pass
    }
}

/// Unix seconds (UTC) now.
#[must_use]
pub fn now_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// The record file for the data root `root`.
#[must_use]
pub fn drill_record_path(root: &Path) -> PathBuf {
    root.join(DRILL_RECORD_FILE_NAME)
}

/// Every drill record for the data root `root`, oldest first. A missing
/// record file is no records, not an error, so the alarm check
/// (`read_drill_records` empty) never fails on a fresh root.
///
/// # Errors
///
/// Fails when the record file exists but cannot be read or parsed.
pub fn read_drill_records(root: &Path) -> Result<Vec<DrillRecord>> {
    let path = drill_record_path(root);
    let bytes = match std::fs::read(&path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => {
            return Err(error).with_context(|| format!("reading {}", path.display()));
        }
    };
    let text =
        String::from_utf8(bytes).with_context(|| format!("{} is not UTF-8", path.display()))?;
    let mut records = Vec::new();
    for (index, line) in text.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let record: DrillRecord = serde_json::from_str(line).with_context(|| {
            format!(
                "parsing {} line {}",
                path.display(),
                index.saturating_add(1)
            )
        })?;
        records.push(record);
    }
    Ok(records)
}

impl DrillRecord {
    /// The tombstone line for `tombstone` (#18856 contract §3.5): a
    /// record of kind [`DrillRecordKind::Tombstone`] whose drill
    /// fields are inert — freshness and status never judge it, because
    /// [`drill_freshness`] filters on kind.
    #[must_use]
    pub fn deletion_tombstone(tombstone: &WorldTombstone) -> Self {
        Self {
            kind: DrillRecordKind::Tombstone,
            tombstone: Some(DeletionTombstone {
                journal_head: tombstone.journal_head,
                journal_digest: tombstone.journal_digest.clone(),
            }),
            at_secs: tombstone.at_secs,
            world: tombstone.world.clone(),
            outcome: DrillOutcome::Fail,
            stage: "delete".to_owned(),
            source: None,
            restored: None,
            journal_identical: false,
            mismatches: Vec::new(),
            export_entries: None,
            error: None,
        }
    }
}

/// Append a deletion tombstone for `tombstone` to the data root's
/// drill record file (#18856 contract §3.3/§3.5): the record is
/// appended, never rewritten into history, and is retained after the
/// world is gone. Uses the same durability path as drill records.
///
/// # Errors
///
/// Fails on any filesystem error; the tombstone is lost then, and a
/// deletion that cannot record its tombstone must not be reported as
/// complete.
pub fn append_world_tombstone(root: &Path, tombstone: &WorldTombstone) -> Result<PathBuf> {
    append_drill_record(root, &DrillRecord::deletion_tombstone(tombstone))
}

/// The §3.4 restore-refusal test for the data root `root`: the
/// tombstone that refuses an export of `world` covering
/// `export_head`, if one stands. An export whose head is at or below
/// the tombstone's head is an export of the deleted world at or
/// before its deletion, and restoring it would undo the deletion; an
/// export from beyond the tombstone's head provably continued past
/// the deletion point and is not this tombstone's to refuse
/// ([`WorldTombstone::covers_export_head`]).
///
/// # Errors
///
/// Fails when the record file exists but cannot be read or parsed.
pub fn tombstone_refusal(
    root: &Path,
    world: &str,
    export_head: u64,
) -> Result<Option<WorldTombstone>> {
    let records = read_drill_records(root)?;
    Ok(
        tombstone_for(&records, world)
            .filter(|tombstone| tombstone.covers_export_head(export_head)),
    )
}

/// Every deletion tombstone in the data root's drill record, oldest
/// first.
///
/// # Errors
///
/// Fails when the record file exists but cannot be read or parsed.
pub fn read_world_tombstones(root: &Path) -> Result<Vec<WorldTombstone>> {
    Ok(read_drill_records(root)?
        .into_iter()
        .filter_map(|record| tombstone_of(&record))
        .collect())
}

/// The tombstone one record line carries, if it is a tombstone line.
fn tombstone_of(record: &DrillRecord) -> Option<WorldTombstone> {
    if record.kind != DrillRecordKind::Tombstone {
        return None;
    }
    let payload = record.tombstone.as_ref()?;
    Some(WorldTombstone {
        world: record.world.clone(),
        at_secs: record.at_secs,
        journal_head: payload.journal_head,
        journal_digest: payload.journal_digest.clone(),
    })
}

/// The newest tombstone for `world` in `records`, if the world was
/// deleted: judged by timestamp, not file order, like freshness.
#[must_use]
pub fn tombstone_for(records: &[DrillRecord], world: &str) -> Option<WorldTombstone> {
    records
        .iter()
        .filter(|record| record.world == world)
        .filter_map(tombstone_of)
        .max_by_key(|tombstone| tombstone.at_secs)
}

/// How long a world may go without a passing drill before the
/// missing-success alarm fires, unless the operator says otherwise: one
/// week. A drill that passed exactly this long ago still counts.
pub const DEFAULT_DRILL_MAX_AGE_SECS: u64 = 7 * 24 * 60 * 60;

/// One world's standing against the missing-success alarm (#13744).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DrillFreshness {
    /// The world.
    pub world: String,
    /// When its newest passing drill finished, if it ever passed.
    pub last_pass_at_secs: Option<u64>,
    /// When its newest drill attempt of any outcome finished.
    pub last_attempt_at_secs: Option<u64>,
    /// The outcome of that newest attempt.
    pub last_attempt_outcome: Option<DrillOutcome>,
    /// The allowed age of the newest pass, in seconds.
    pub max_age_secs: u64,
    /// Whether a pass falls inside `max_age_secs` of the check time.
    /// False is the alarm: never passed, or the last pass is too old.
    pub fresh: bool,
    /// The world was deleted everywhere and a tombstone records it
    /// (#18856 contract §3.5): it is reported as deleted, never as
    /// stale, whatever its drill history says.
    #[serde(default)]
    pub deleted: bool,
    /// When the deletion tombstone was recorded, for a deleted world.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tombstone_at_secs: Option<u64>,
}

/// Judge `world` against the missing-success alarm at `now_secs`.
///
/// Only passes in `records` count toward freshness; a newer failure does
/// not hide an older pass that is still inside the window, and it is
/// reported as the last attempt so the operator still sees it. Records
/// are judged by their timestamps, not their order in the file. Attempts
/// after `now_secs` are ignored until the report clock reaches them;
/// deletion tombstones remain authoritative.
#[must_use]
pub fn drill_freshness(
    records: &[DrillRecord],
    world: &str,
    now_secs: u64,
    max_age_secs: u64,
) -> DrillFreshness {
    // A remote receipt with a future clock cannot prove freshness yet,
    // nor can it defer a legitimate retry. Deletion records below use
    // the separate tombstone rule and remain authoritative.
    let mine = records.iter().filter(|record| {
        record.world == world && record.kind == DrillRecordKind::Drill && record.at_secs <= now_secs
    });
    let last_pass_at_secs = mine
        .clone()
        .filter(|record| record.outcome == DrillOutcome::Pass)
        .map(|record| record.at_secs)
        .max();
    let last_attempt = mine.max_by_key(|record| record.at_secs);
    let fresh = last_pass_at_secs.is_some_and(|at| now_secs.saturating_sub(at) <= max_age_secs);
    let tombstone = tombstone_for(records, world);
    DrillFreshness {
        world: world.to_owned(),
        last_pass_at_secs,
        last_attempt_at_secs: last_attempt.map(|record| record.at_secs),
        last_attempt_outcome: last_attempt.map(|record| record.outcome),
        max_age_secs,
        fresh,
        deleted: tombstone.is_some(),
        tombstone_at_secs: tombstone.map(|tombstone| tombstone.at_secs),
    }
}

/// The missing-success alarm for the data root `root`.
///
/// One [`DrillFreshness`] per world, sorted by name. With `world`, only that
/// world; without, every world the host file records, whatever its
/// lifecycle state, since an archived world's backup matters as much as
/// a live one's — plus every world a deletion tombstone names, which the
/// host file no longer records: a tombstoned world is reported as
/// deleted (#18856 contract §3.5), never as stale and never as missing.
/// Reads only the host file and [`DRILL_RECORD_FILE_NAME`].
///
/// # Errors
///
/// Fails when the host file or the drill record cannot be read, and for a
/// `world` the host file does not record and no tombstone names.
pub fn drill_status(
    root: &Path,
    world: Option<&str>,
    now_secs: u64,
    max_age_secs: u64,
) -> Result<Vec<DrillFreshness>> {
    let file = HostFile::read_or_rebuild(root)
        .with_context(|| format!("reading data root {}", root.display()))?;
    let records = read_drill_records(root)?;
    let worlds: Vec<String> = match world {
        Some(name) => {
            if file.worlds.contains_key(name) || tombstone_for(&records, name).is_some() {
                vec![name.to_owned()]
            } else {
                bail!("no world {name:?} in data root {}", root.display());
            }
        }
        None => {
            let mut names: std::collections::BTreeSet<String> =
                file.worlds.keys().cloned().collect();
            for record in &records {
                if record.kind == DrillRecordKind::Tombstone {
                    names.insert(record.world.clone());
                }
            }
            names.into_iter().collect()
        }
    };
    Ok(worlds
        .iter()
        .map(|name| drill_freshness(&records, name, now_secs, max_age_secs))
        .collect())
}

/// Append `record` to the data root's drill record file.
///
/// # Errors
///
/// Fails on any filesystem error; the record is lost then.
fn append_drill_record(root: &Path, record: &DrillRecord) -> Result<PathBuf> {
    append_drill_record_with_parent_sync(root, record, |dir| std::fs::File::open(dir)?.sync_all())
}

/// [`append_drill_record`] with the parent-directory sync step supplied
/// by the caller, so a test can inject the post-create sync failure that
/// must be reported instead of acknowledged as durable. Appends to an
/// existing file are durable once the file data is synced, but a freshly
/// created drill record file is a new directory entry in the data root:
/// without a parent sync after creation, a crash can lose the whole file
/// even though the append reported success — and [`read_drill_records`]
/// treats the missing file as an empty record set, so the drill would
/// disappear (and a missing recent success is the alarm's input). The
/// creation path therefore syncs the parent and propagates a failure.
fn append_drill_record_with_parent_sync(
    root: &Path,
    record: &DrillRecord,
    sync_parent: impl FnOnce(&Path) -> std::io::Result<()>,
) -> Result<PathBuf> {
    let path = drill_record_path(root);
    let mut line = serde_json::to_string(record).context("serializing drill record")?;
    line.push('\n');
    let created = !path.exists();
    let file = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)
        .with_context(|| format!("opening {}", path.display()))?;
    use std::io::Write as _;
    (&file)
        .write_all(line.as_bytes())
        .with_context(|| format!("appending to {}", path.display()))?;
    file.sync_all()
        .with_context(|| format!("fsync {}", path.display()))?;
    if created {
        sync_parent(root).with_context(|| {
            format!(
                "fsync {} (after create; the new file at {} is not durable)",
                root.display(),
                path.display()
            )
        })?;
    }
    Ok(path)
}

/// Run a one-shot restore drill for `world` in the data root `root`:
/// replay the source, export it signed by `signing_key`, restore the
/// export into a fresh scratch world outside every data root, replay the
/// scratch, and compare. The source world is never mutated and the scratch
/// is never adopted: only [`DRILL_RECORD_FILE_NAME`] changes.
///
/// A completed round trip returns its [`DrillReport`] with a typed
/// outcome; the scratch diverging from the source is
/// [`DrillOutcome::Fail`], not an error. A stage that cannot complete is
/// recorded as a failure and returned as an error.
///
/// # Errors
///
/// Fails for a world the host file does not record, and for any export,
/// restore or reopen failure (each recorded as a failed attempt first).
pub async fn run_restore_drill(
    root: &Path,
    world: &str,
    signing_key: &SigningKey,
    at_secs: u64,
) -> Result<DrillReport> {
    let file = HostFile::read_or_rebuild(root)
        .with_context(|| format!("reading data root {}", root.display()))?;
    if !file.worlds.contains_key(world) {
        bail!("no world {world:?} in data root {}", root.display());
    }
    match round_trip(root, world, signing_key).await {
        Ok(trip) => {
            let outcome = if trip.journal_identical && trip.mismatches.is_empty() {
                DrillOutcome::Pass
            } else {
                DrillOutcome::Fail
            };
            let record = DrillRecord {
                kind: DrillRecordKind::Drill,
                tombstone: None,
                at_secs,
                world: world.to_owned(),
                outcome,
                stage: "compare".to_owned(),
                source: Some(trip.source),
                restored: Some(trip.restored),
                journal_identical: trip.journal_identical,
                mismatches: trip.mismatches,
                export_entries: Some(trip.export_entries),
                error: None,
            };
            let record_path = append_drill_record(root, &record)?;
            Ok(DrillReport {
                record,
                record_path,
            })
        }
        Err(stage) => {
            let record = DrillRecord {
                kind: DrillRecordKind::Drill,
                tombstone: None,
                at_secs,
                world: world.to_owned(),
                outcome: DrillOutcome::Fail,
                stage: stage.stage.to_owned(),
                source: None,
                restored: None,
                journal_identical: false,
                mismatches: Vec::new(),
                export_entries: None,
                error: Some(format!("{:#}", stage.error)),
            };
            append_drill_record(root, &record)?;
            Err(stage.error).with_context(|| {
                format!(
                    "restore drill for world {world:?} failed at stage {}",
                    stage.stage
                )
            })
        }
    }
}

/// What [`delete_world`] did: the tombstone it recorded and how much
/// state it removed (#18856, world-archive contract §3).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorldDeletion {
    /// The deleted world's name (its directory and host-file key).
    pub world: String,
    /// The deletion tombstone now standing in the drill record.
    pub tombstone: WorldTombstone,
    /// Snapshot sets removed from the host's snapshot root (§3.2).
    pub snapshot_sets_removed: usize,
    /// The live state directory existed and was removed (§3.1).
    pub live_state_removed: bool,
}

/// Delete a world everywhere the host holds it (#18856, world-archive
/// contract §3.1–§3.3): the contract's one operation that reaches
/// further than pruning.
///
/// The tombstone is bound and recorded **first**: a fresh signed
/// export of the live journal supplies the manifest
/// [`WorldTombstone::from_manifest`] binds (identity, head, journal
/// digest), and [`append_world_tombstone`] must succeed before
/// anything is removed — a deletion that cannot record its tombstone
/// does not proceed, and once the tombstone stands, a later restore
/// can be refused against it (§3.4, a separate slice). Then §3.2's
/// archives go (every snapshot set under the host's snapshot root;
/// exports an owner copied elsewhere are outside the host's reach,
/// and the tombstone is the contract's answer for those copies), then
/// §3.1's live state (the world's directory) and its host-file
/// record. The drill record itself is only ever appended to (§3.5).
///
/// Acts on the data root directly, with no host running; the caller
/// stops the host first, as for a drill. A failure part-way leaves
/// the tombstone standing and the world partially deleted, and is
/// reported as an error, never as a completed deletion.
///
/// # Errors
///
/// Fails for a world the host file does not record, when the world
/// cannot be opened or exported, when the tombstone cannot be
/// appended, and on any filesystem failure while removing state.
pub async fn delete_world(
    root: &Path,
    world: &str,
    signing_key: &SigningKey,
    at_secs: u64,
) -> Result<WorldDeletion> {
    let mut file = HostFile::read_or_rebuild(root)
        .with_context(|| format!("reading data root {}", root.display()))?;
    if !file.worlds.contains_key(world) {
        bail!("no world {world:?} in data root {}", root.display());
    }
    // Bind the tombstone to the live journal exactly as an export
    // binds it: open the world, export it signed, shut it down. The
    // export file itself is scratch; only its manifest is kept.
    let scratch = tempfile::TempDir::new().context("creating scratch for the deletion export")?;
    let export_path = scratch.path().join("deletion.idexport");
    let (service, _report) = open_in_root(root, world)
        .await
        .with_context(|| format!("opening world {world:?} for deletion"))?;
    let manifest = export_world_to_file(&service, signing_key, &export_path)
        .await
        .with_context(|| format!("exporting world {world:?} for its deletion tombstone"))?;
    service
        .world()
        .shutdown()
        .await
        .context("shutting the world down for deletion")?;
    if manifest.world != world {
        bail!(
            "the export of {world:?} names world {:?}; refusing to delete",
            manifest.world
        );
    }
    let tombstone = WorldTombstone::from_manifest(&manifest, at_secs);
    append_world_tombstone(root, &tombstone)?;
    // §3.2: every snapshot set the host holds for the world.
    let snapshot_root = file.snapshot_root(root);
    let sets = list_sets(&snapshot_root, world)?;
    let snapshot_sets_removed = sets.len();
    remove_sets(&sets)?;
    let _ = std::fs::remove_dir(world_snapshot_dir(&snapshot_root, world)?);
    // §3.1: the live state, then the host file's record of it.
    let live_dir = root.join(world);
    let live_state_removed = live_dir.is_dir();
    if live_state_removed {
        std::fs::remove_dir_all(&live_dir)
            .with_context(|| format!("removing live state {}", live_dir.display()))?;
    }
    file.worlds.remove(world);
    file.save(root)?;
    Ok(WorldDeletion {
        world: world.to_owned(),
        tombstone,
        snapshot_sets_removed,
        live_state_removed,
    })
}

/// A completed export→restore→reopen round trip, before the verdict.
struct RoundTrip {
    source: ReplayFingerprint,
    restored: ReplayFingerprint,
    journal_identical: bool,
    mismatches: Vec<String>,
    export_entries: u64,
}

/// A drill stage that could not complete.
#[derive(Debug)]
struct StageError {
    stage: &'static str,
    error: anyhow::Error,
}

/// Tag an error with the drill stage that raised it.
fn stage_error<E>(stage: &'static str, error: E) -> StageError
where
    anyhow::Error: From<E>,
{
    StageError {
        stage,
        error: anyhow::Error::from(error),
    }
}

/// Replay the source, export it, restore the export into a fresh scratch
/// directory outside every data root, replay the scratch, and compare.
/// The source directory is only read; the scratch is dropped with the
/// temporary directory it lives in and is never adopted.
async fn round_trip(
    root: &Path,
    world: &str,
    signing_key: &SigningKey,
) -> Result<RoundTrip, StageError> {
    let scratch = tempfile::TempDir::new().map_err(|error| stage_error("scratch", error))?;
    let export_path = scratch.path().join("drill.idexport");
    let scratch_dir = scratch.path().join("scratch");

    let (service, source_report) = open_in_root(root, world)
        .await
        .map_err(|error| stage_error("open-source", error))?;
    let source = ReplayFingerprint::of(&source_report);
    export_world_to_file(&service, signing_key, &export_path)
        .await
        .map_err(|error| stage_error("export", error))?;
    service
        .world()
        .shutdown()
        .await
        .map_err(|error| stage_error("export", error))?;

    let pinned = *signing_key.verifying_key().as_bytes();
    let manifest = import_world_from_file(&export_path, &scratch_dir, pinned)
        .await
        .map_err(|error| stage_error("restore", error))?;
    if manifest.world != world {
        return Err(stage_error(
            "restore",
            anyhow::anyhow!(
                "the export restores world {:?}, not the drilled world {:?}",
                manifest.world,
                world
            ),
        ));
    }
    let (restored_service, restored_report) = open_world(
        &scratch_dir,
        &manifest.world,
        WorldLimits::default(),
        RuntimeLimits::default(),
        |handle| WorldService::new(handle, None),
    )
    .await
    .map_err(|error| stage_error("reopen", error))?;
    restored_service
        .world()
        .shutdown()
        .await
        .map_err(|error| stage_error("reopen", error))?;
    let restored = ReplayFingerprint::of(&restored_report);

    let source_journal = std::fs::read(root.join(world).join(JOURNAL_FILE))
        .map_err(|error| stage_error("reopen", error))?;
    let restored_journal = std::fs::read(scratch_dir.join(JOURNAL_FILE))
        .map_err(|error| stage_error("reopen", error))?;
    let journal_identical = source_journal == restored_journal;
    let mismatches = source.diff(&restored);
    Ok(RoundTrip {
        source,
        restored,
        journal_identical,
        mismatches,
        export_entries: manifest.entries,
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use crate::world_store::OpenReport;

    #[test]
    fn replay_fingerprints_name_every_divergence() {
        let base = OpenReport {
            sequence: 9,
            journal_entries: 4,
            module_hash: Some("ab".to_owned()),
            replayed_inputs: 2,
            program_error: None,
        };
        let same = ReplayFingerprint::of(&base);
        assert!(same.diff(&ReplayFingerprint::of(&base)).is_empty());

        let other = OpenReport {
            sequence: 10,
            journal_entries: 5,
            module_hash: None,
            replayed_inputs: 3,
            program_error: Some("no module".to_owned()),
        };
        assert_eq!(
            ReplayFingerprint::of(&base).diff(&ReplayFingerprint::of(&other)),
            vec![
                "journal_entries".to_owned(),
                "module_hash".to_owned(),
                "program_error".to_owned(),
                "replayed_inputs".to_owned(),
                "sequence".to_owned(),
            ]
        );
    }

    #[test]
    fn drill_records_append_and_read_back_oldest_first() {
        let root = tempfile::TempDir::new().unwrap();
        assert!(read_drill_records(root.path()).unwrap().is_empty());

        for (at_secs, outcome) in [(1, DrillOutcome::Pass), (2, DrillOutcome::Fail)] {
            let record = DrillRecord {
                kind: DrillRecordKind::Drill,
                tombstone: None,
                at_secs,
                world: "w".to_owned(),
                outcome,
                stage: "compare".to_owned(),
                source: None,
                restored: None,
                journal_identical: outcome == DrillOutcome::Pass,
                mismatches: Vec::new(),
                export_entries: Some(3),
                error: None,
            };
            append_drill_record(root.path(), &record).unwrap();
        }
        let records = read_drill_records(root.path()).unwrap();
        assert_eq!(records.len(), 2);
        assert_eq!(records[0].at_secs, 1);
        assert_eq!(records[0].outcome, DrillOutcome::Pass);
        assert_eq!(records[1].outcome, DrillOutcome::Fail);
    }

    fn drill_record(at_secs: u64) -> DrillRecord {
        DrillRecord {
            kind: DrillRecordKind::Drill,
            tombstone: None,
            at_secs,
            world: "w".to_owned(),
            outcome: DrillOutcome::Pass,
            stage: "compare".to_owned(),
            source: None,
            restored: None,
            journal_identical: true,
            mismatches: Vec::new(),
            export_entries: Some(3),
            error: None,
        }
    }

    // Oracle (#16708): creating .drills.jsonl is a new directory entry
    // in the data root and needs a parent-directory sync after the file
    // sync; appending to an existing file does not (the file-data sync
    // already covers it).
    #[test]
    fn drill_record_append_syncs_the_parent_only_when_it_creates_the_file() {
        let root = tempfile::TempDir::new().unwrap();
        let path = drill_record_path(root.path());

        let syncs = std::cell::Cell::new(0_u32);
        append_drill_record_with_parent_sync(root.path(), &drill_record(1), |synced_dir| {
            assert_eq!(synced_dir, root.path());
            assert!(path.exists(), "sync ran before the file was created");
            syncs.set(syncs.get() + 1);
            Ok(())
        })
        .unwrap();
        assert_eq!(syncs.get(), 1, "creation must sync the parent directory");

        append_drill_record_with_parent_sync(root.path(), &drill_record(2), |_| {
            syncs.set(syncs.get() + 1);
            Ok(())
        })
        .unwrap();
        assert_eq!(
            syncs.get(),
            1,
            "append to an existing file must not re-sync"
        );

        assert_eq!(read_drill_records(root.path()).unwrap().len(), 2);
    }

    // Oracle (#16708): a parent-directory sync failure on first creation
    // is returned to the caller as an error, not acknowledged as a
    // durable record.
    #[test]
    fn a_drill_record_parent_sync_failure_on_creation_is_not_acknowledged() {
        let root = tempfile::TempDir::new().unwrap();
        let error = append_drill_record_with_parent_sync(root.path(), &drill_record(1), |_| {
            Err(std::io::Error::other("injected directory sync failure"))
        })
        .unwrap_err();
        assert!(
            format!("{error:#}").contains("not durable"),
            "creation sync failure must propagate, got {error:#}"
        );
    }

    fn record_for(world: &str, at_secs: u64, outcome: DrillOutcome) -> DrillRecord {
        DrillRecord {
            world: world.to_owned(),
            outcome,
            ..drill_record(at_secs)
        }
    }

    // Oracle (#13744 slice 2): no record at all is the alarm, not a pass.
    #[test]
    fn a_world_that_never_drilled_is_stale() {
        let status = drill_freshness(&[], "w", 1_000, 100);
        assert!(!status.fresh);
        assert_eq!(status.last_pass_at_secs, None);
        assert_eq!(status.last_attempt_at_secs, None);
        assert_eq!(status.last_attempt_outcome, None);
    }

    // Oracle (#13744 slice 2): a pass counts until exactly max_age has
    // passed, and is stale one second later.
    #[test]
    fn a_pass_is_fresh_through_the_window_and_stale_after_it() {
        let records = [record_for("w", 900, DrillOutcome::Pass)];
        assert!(drill_freshness(&records, "w", 1_000, 100).fresh);
        assert!(!drill_freshness(&records, "w", 1_001, 100).fresh);
        // A report cannot count an attempt until its timestamp is reached.
        let before = drill_freshness(&records, "w", 899, 100);
        assert!(!before.fresh);
        assert_eq!(before.last_attempt_at_secs, None);
        assert_eq!(before.last_pass_at_secs, None);
        assert!(drill_freshness(&records, "w", 900, 100).fresh);
    }

    // Oracle (#13744 slice 2): only passes keep a world fresh; a newer
    // failure is reported as the last attempt without hiding the pass,
    // failures alone never satisfy the alarm, and other worlds' records
    // do not count. File order does not matter.
    #[test]
    fn only_this_worlds_passes_keep_it_fresh() {
        let records = [
            record_for("w", 990, DrillOutcome::Fail),
            record_for("w", 950, DrillOutcome::Pass),
            record_for("other", 999, DrillOutcome::Pass),
        ];
        let status = drill_freshness(&records, "w", 1_000, 100);
        assert!(status.fresh);
        assert_eq!(status.last_pass_at_secs, Some(950));
        assert_eq!(status.last_attempt_at_secs, Some(990));
        assert_eq!(status.last_attempt_outcome, Some(DrillOutcome::Fail));

        let failures_only = [record_for("w", 999, DrillOutcome::Fail)];
        let status = drill_freshness(&failures_only, "w", 1_000, 100);
        assert!(!status.fresh);
        assert_eq!(status.last_attempt_outcome, Some(DrillOutcome::Fail));

        assert!(!drill_freshness(&records, "third", 1_000, 100).fresh);
    }

    /// Every file under `dir` with its bytes, sorted by path, leaving out
    /// the empty journal lock any open creates beside the journal.
    fn tree(dir: &Path) -> Vec<(PathBuf, Vec<u8>)> {
        let mut out = Vec::new();
        let mut stack = vec![dir.to_path_buf()];
        while let Some(at) = stack.pop() {
            for entry in std::fs::read_dir(&at).unwrap() {
                let entry = entry.unwrap();
                if entry.file_type().unwrap().is_dir() {
                    stack.push(entry.path());
                } else if !entry.file_name().to_string_lossy().ends_with(".lock") {
                    out.push((entry.path(), std::fs::read(entry.path()).unwrap()));
                }
            }
        }
        out.sort();
        out
    }

    // A world whose journal does not replay fails the drill at its first
    // stage: the attempt is recorded as a failure naming the stage, the
    // caller gets an error, and the damaged world is left byte for byte as
    // it was, so a failed drill never makes a bad backup worse.
    #[tokio::test]
    async fn a_drill_of_a_damaged_world_is_recorded_as_failed_and_touches_nothing() {
        use crate::world::WorldScopes;

        let root = tempfile::TempDir::new().unwrap();
        let dir = root.path().join("w");
        let (service, _) = open_world(
            &dir,
            "w",
            WorldLimits::default(),
            RuntimeLimits::default(),
            |world| WorldService::new(world, None),
        )
        .await
        .unwrap();
        let (_, ann) = service
            .world()
            .issue("ann", WorldScopes::GUEST)
            .await
            .unwrap();
        service.world().chat(ann, "hello").await.unwrap();
        service.world().shutdown().await.unwrap();
        let journal = dir.join(JOURNAL_FILE);
        let mut bytes = b"not a journal entry\n".to_vec();
        bytes.extend(std::fs::read(&journal).unwrap());
        std::fs::write(&journal, &bytes).unwrap();
        let world_before = tree(&dir);

        let key = SigningKey::from_bytes(&[7; 32]);
        let error = run_restore_drill(root.path(), "w", &key, 1_700_000_002)
            .await
            .unwrap_err();
        assert!(
            format!("{error:#}").contains("failed at stage open-source"),
            "{error:#}"
        );

        let records = read_drill_records(root.path()).unwrap();
        assert_eq!(records.len(), 1, "{records:?}");
        let record = &records[0];
        assert_eq!(record.outcome, DrillOutcome::Fail);
        assert_eq!(record.stage, "open-source");
        assert_eq!(record.at_secs, 1_700_000_002);
        assert_eq!(record.source, None);
        assert_eq!(record.restored, None);
        assert_eq!(record.export_entries, None);
        assert!(!record.journal_identical);
        assert!(record.error.is_some());

        assert_eq!(tree(&dir), world_before);
    }
    // Oracle (#18856 contract §3.4): the refusal test stands exactly
    // on the tombstone whose head covers the export's head — at or
    // below it refused, beyond it not, and never for another world
    // or an empty record.
    #[test]
    fn tombstone_refusal_covers_at_or_below_the_tombstone_head_only() {
        let root = tempfile::TempDir::new().unwrap();
        assert_eq!(tombstone_refusal(root.path(), "w", 3).unwrap(), None);
        append_world_tombstone(root.path(), &tombstone("w", 1_700_000_000, 5)).unwrap();
        assert_eq!(
            tombstone_refusal(root.path(), "w", 5).unwrap(),
            Some(tombstone("w", 1_700_000_000, 5)),
            "an export at the deletion head is refused"
        );
        assert!(
            tombstone_refusal(root.path(), "w", 3).unwrap().is_some(),
            "an older export is refused: deletion is not undone by restoring an earlier state"
        );
        assert_eq!(
            tombstone_refusal(root.path(), "w", 6).unwrap(),
            None,
            "an export beyond the tombstone's head continued past the deletion point"
        );
        assert_eq!(tombstone_refusal(root.path(), "other", 3).unwrap(), None);
    }

    // Oracle (#20627 cross-host import semantics): a world ID the
    // target root already records is refused — reject is the only
    // collision outcome (no fork, no overwrite) — and the refusal
    // changes nothing: the resident world's journal is byte-identical
    // afterwards and the host file still records exactly one world.
    #[tokio::test]
    async fn import_into_root_refuses_a_world_id_collision() {
        use crate::host::import_into_root;
        use crate::world::WorldScopes;

        let root = tempfile::TempDir::new().unwrap();
        let dir = root.path().join("w");
        let (service, _) = open_world(
            &dir,
            "w",
            WorldLimits::default(),
            RuntimeLimits::default(),
            |world| WorldService::new(world, None),
        )
        .await
        .unwrap();
        let (_, ann) = service
            .world()
            .issue("ann", WorldScopes::GUEST)
            .await
            .unwrap();
        service.world().chat(ann, "hello").await.unwrap();

        let archive = tempfile::TempDir::new().unwrap();
        let export_path = archive.path().join("w.idexport");
        let key = SigningKey::from_bytes(&[7; 32]);
        export_world_to_file(&service, &key, &export_path)
            .await
            .unwrap();
        service.world().shutdown().await.unwrap();
        let pinned = *key.verifying_key().as_bytes();

        // First import into a fresh root lands, as migration expects.
        let target = tempfile::TempDir::new().unwrap();
        import_into_root(target.path(), &export_path, pinned, "operator")
            .await
            .unwrap();
        let journal_before = std::fs::read(target.path().join("w").join(JOURNAL_FILE)).unwrap();

        // The same export again — the migration collision — is refused.
        let error = import_into_root(target.path(), &export_path, pinned, "operator")
            .await
            .unwrap_err();
        assert!(
            format!("{error:#}").contains("already in this data root"),
            "{error:#}"
        );
        assert_eq!(
            std::fs::read(target.path().join("w").join(JOURNAL_FILE)).unwrap(),
            journal_before,
            "the resident world's journal is untouched by the refused import"
        );
        let file = HostFile::read_or_rebuild(target.path()).unwrap();
        assert_eq!(
            file.worlds.len(),
            1,
            "the host file still records one world"
        );
    }

    // Oracle (#20627 membership/ACL transport): member grants travel
    // INSIDE the signed export set — the imported world serves the
    // source world's grant with no separate artefact — while operator
    // lifecycle settings do not travel at all: the export manifest
    // carries no pin, and the target host adopts the world under a
    // fresh unpinned record of its own.
    #[tokio::test]
    async fn import_carries_membership_inside_the_set_and_no_operator_pin() {
        use crate::host::import_into_root;
        use crate::world::WorldScopes;

        let root = tempfile::TempDir::new().unwrap();
        let dir = root.path().join("w");
        let (service, _) = open_world(
            &dir,
            "w",
            WorldLimits::default(),
            RuntimeLimits::default(),
            |world| WorldService::new(world, None),
        )
        .await
        .unwrap();
        let (_, ann) = service
            .world()
            .issue("ann", WorldScopes::GUEST)
            .await
            .unwrap();
        service.world().chat(ann.clone(), "hello").await.unwrap();

        let archive = tempfile::TempDir::new().unwrap();
        let export_path = archive.path().join("w.idexport");
        let key = SigningKey::from_bytes(&[7; 32]);
        export_world_to_file(&service, &key, &export_path)
            .await
            .unwrap();
        service.world().shutdown().await.unwrap();
        let pinned = *key.verifying_key().as_bytes();

        let target = tempfile::TempDir::new().unwrap();
        let manifest = import_into_root(target.path(), &export_path, pinned, "operator")
            .await
            .unwrap();

        // No operator lifecycle settings ride the manifest.
        let manifest_json = serde_json::to_string(&manifest).unwrap();
        assert!(!manifest_json.contains("pinned"), "{manifest_json}");
        // The target record is the target operator's own: fresh and
        // unpinned, whatever the source host's record said.
        let file = HostFile::read_or_rebuild(target.path()).unwrap();
        assert!(!file.worlds["w"].pinned, "an import never inherits a pin");

        // Membership rode inside the set: the imported world, reopened
        // in the target root, serves ann's source-world grant.
        let (restored, _) = open_world(
            &target.path().join("w"),
            "w",
            WorldLimits::default(),
            RuntimeLimits::default(),
            |world| WorldService::new(world, None),
        )
        .await
        .unwrap();
        restored.world().chat(ann, "back again").await.unwrap();
        restored.world().shutdown().await.unwrap();
    }

    // Oracle (#18856 contract §3.4, end to end): an export of a world
    // imports into a fresh root, but the same export is refused
    // loudly — and restores nothing — in a root whose drill record
    // carries that world's deletion tombstone at its head.
    #[tokio::test]
    async fn import_into_root_refuses_a_tombstoned_export() {
        use crate::host::import_into_root;
        use crate::world::WorldScopes;

        let source = tempfile::TempDir::new().unwrap();
        let dir = source.path().join("w");
        let (service, _) = open_world(
            &dir,
            "w",
            WorldLimits::default(),
            RuntimeLimits::default(),
            |world| WorldService::new(world, None),
        )
        .await
        .unwrap();
        let (_, ann) = service
            .world()
            .issue("ann", WorldScopes::GUEST)
            .await
            .unwrap();
        service.world().chat(ann, "hello").await.unwrap();
        let key = SigningKey::from_bytes(&[7; 32]);
        let export_path = source.path().join("w.idexport");
        let manifest = export_world_to_file(&service, &key, &export_path)
            .await
            .unwrap();
        service.world().shutdown().await.unwrap();
        let pinned = *key.verifying_key().as_bytes();

        // Control: no tombstone, the export restores.
        let clean = tempfile::TempDir::new().unwrap();
        import_into_root(clean.path(), &export_path, pinned, "operator")
            .await
            .unwrap();
        assert!(clean.path().join("w").is_dir());

        // The same export, in a root that deleted the world at the
        // export's own head: refused, and nothing is restored.
        let deleted = tempfile::TempDir::new().unwrap();
        append_world_tombstone(
            deleted.path(),
            &WorldTombstone::from_manifest(&manifest, 1_700_000_000),
        )
        .unwrap();
        let error = import_into_root(deleted.path(), &export_path, pinned, "operator")
            .await
            .unwrap_err();
        assert!(
            format!("{error:#}").contains("was deleted from this data root"),
            "{error:#}"
        );
        assert!(!deleted.path().join("w").exists(), "nothing is restored");
        let file = HostFile::read_or_rebuild(deleted.path()).unwrap();
        assert!(!file.worlds.contains_key("w"), "the host file stays clean");
    }

    // Oracle (#18856 contract §3, proof obligation — slice (iv), the
    // fixture): the full cycle in one test. Archive a world (a signed
    // export the owner holds outside the data root), show the same
    // restore succeeding before deletion, delete the world everywhere
    // with `delete_world`, and show the restore of that very archive
    // now failing loudly against the tombstone the deletion recorded —
    // nothing restored, the host file clean, drill-status reporting
    // the world as deleted. Slices (ii) and (iii) are covered alone by
    // `delete_world_removes_everything_and_reports_deleted` and
    // `import_into_root_refuses_a_tombstoned_export` (the latter with a
    // hand-built tombstone); this fixture is the end-to-end proof the
    // contract's §3 proof obligation names.
    #[tokio::test]
    async fn archive_delete_restore_refused_full_cycle() {
        use crate::host::import_into_root;
        use crate::world::WorldScopes;

        // The world, live in its data root.
        let root = tempfile::TempDir::new().unwrap();
        let dir = root.path().join("w");
        let (service, _) = open_world(
            &dir,
            "w",
            WorldLimits::default(),
            RuntimeLimits::default(),
            |world| WorldService::new(world, None),
        )
        .await
        .unwrap();
        let (_, ann) = service
            .world()
            .issue("ann", WorldScopes::GUEST)
            .await
            .unwrap();
        service.world().chat(ann, "hello").await.unwrap();

        // Archive: a signed export, held outside the data root (the
        // owner's copy §3.2 puts beyond the host's reach).
        let archive = tempfile::TempDir::new().unwrap();
        let export_path = archive.path().join("w.idexport");
        let key = SigningKey::from_bytes(&[7; 32]);
        let manifest = export_world_to_file(&service, &key, &export_path)
            .await
            .unwrap();
        service.world().shutdown().await.unwrap();
        let pinned = *key.verifying_key().as_bytes();

        // Before deletion, the same restore succeeds.
        let clean = tempfile::TempDir::new().unwrap();
        import_into_root(clean.path(), &export_path, pinned, "operator")
            .await
            .unwrap();
        assert!(clean.path().join("w").is_dir(), "the archive restores");

        // Delete the world everywhere.
        let deletion = delete_world(root.path(), "w", &key, 1_700_000_100)
            .await
            .unwrap();
        assert!(deletion.live_state_removed);
        assert!(deletion.tombstone.covers_export_head(manifest.entries));
        assert!(!dir.exists(), "live state is gone");

        // After deletion, restoring that very archive fails loudly.
        let error = import_into_root(root.path(), &export_path, pinned, "operator")
            .await
            .unwrap_err();
        assert!(
            format!("{error:#}").contains("was deleted from this data root"),
            "{error:#}"
        );
        assert!(!dir.exists(), "nothing is restored");
        let file = HostFile::read_or_rebuild(root.path()).unwrap();
        assert!(!file.worlds.contains_key("w"), "the host file stays clean");

        // And the deletion is the standing report (§3.5).
        let named = drill_status(root.path(), Some("w"), 1_700_000_200, 3_600).unwrap();
        assert_eq!(named.len(), 1);
        assert!(named[0].deleted);
        assert_eq!(named[0].tombstone_at_secs, Some(1_700_000_100));
    }

    // Oracle (#18856 contract §3.1–§3.3, §3.5): deleting a world
    // removes its live state, its host-file record and its snapshot
    // sets; the tombstone recorded first binds the live journal's
    // head and digest; and drill-status afterwards reports the world
    // as deleted — by name and in the all-worlds listing — instead of
    // bailing or calling it stale.
    #[tokio::test]
    async fn delete_world_removes_everything_and_reports_deleted() {
        use crate::host_snapshots::set_file_name;
        use crate::world::WorldScopes;

        let root = tempfile::TempDir::new().unwrap();
        let dir = root.path().join("w");
        let (service, _) = open_world(
            &dir,
            "w",
            WorldLimits::default(),
            RuntimeLimits::default(),
            |world| WorldService::new(world, None),
        )
        .await
        .unwrap();
        let (_, ann) = service
            .world()
            .issue("ann", WorldScopes::GUEST)
            .await
            .unwrap();
        service.world().chat(ann, "hello").await.unwrap();
        service.world().shutdown().await.unwrap();
        // One host-held archive: a snapshot set file for the world.
        let sets_dir = root.path().join(".snapshots").join("w");
        std::fs::create_dir_all(&sets_dir).unwrap();
        let set_path = sets_dir.join(set_file_name(1_700_000_000, 2));
        std::fs::write(&set_path, b"signed set bytes").unwrap();

        let key = SigningKey::from_bytes(&[7; 32]);
        let deletion = delete_world(root.path(), "w", &key, 1_700_000_100)
            .await
            .unwrap();
        assert_eq!(deletion.world, "w");
        assert!(deletion.live_state_removed);
        assert_eq!(deletion.snapshot_sets_removed, 1);
        assert!(deletion.tombstone.journal_head >= 2);
        assert!(!deletion.tombstone.journal_digest.is_empty());
        assert!(
            deletion
                .tombstone
                .covers_export_head(deletion.tombstone.journal_head)
        );
        assert!(!dir.exists(), "live state is gone");
        assert!(!set_path.exists(), "the snapshot set is gone");
        let file = HostFile::read_or_rebuild(root.path()).unwrap();
        assert!(!file.worlds.contains_key("w"), "the host file forgets it");
        assert_eq!(
            read_world_tombstones(root.path()).unwrap(),
            vec![deletion.tombstone.clone()],
            "the tombstone stands in the drill record"
        );

        // §3.5: reported as deleted, by name and in the listing.
        let named = drill_status(root.path(), Some("w"), 1_700_000_200, 3_600).unwrap();
        assert_eq!(named.len(), 1);
        assert!(named[0].deleted);
        assert_eq!(named[0].tombstone_at_secs, Some(1_700_000_100));
        let all = drill_status(root.path(), None, 1_700_000_200, 3_600).unwrap();
        assert!(
            all.iter()
                .any(|status| status.world == "w" && status.deleted),
            "{all:?}"
        );

        // A second deletion is refused: the world is gone.
        assert!(
            delete_world(root.path(), "w", &key, 1_700_000_300)
                .await
                .is_err()
        );
    }

    fn tombstone(world: &str, at_secs: u64, journal_head: u64) -> WorldTombstone {
        WorldTombstone {
            world: world.to_owned(),
            at_secs,
            journal_head,
            journal_digest: "ab12".to_owned(),
        }
    }

    // Oracle (#18856 contract §3.3/§3.5): a tombstone appended to the
    // drill record reads back with its binding data intact, beside
    // the drill lines, oldest first.
    #[test]
    fn tombstones_append_and_read_back_beside_drills() {
        let root = tempfile::TempDir::new().unwrap();
        assert!(read_world_tombstones(root.path()).unwrap().is_empty());

        append_drill_record(root.path(), &drill_record(1)).unwrap();
        append_world_tombstone(root.path(), &tombstone("w", 2, 9)).unwrap();

        let records = read_drill_records(root.path()).unwrap();
        assert_eq!(records.len(), 2);
        assert_eq!(records[0].kind, DrillRecordKind::Drill);
        assert_eq!(records[1].kind, DrillRecordKind::Tombstone);

        let tombstones = read_world_tombstones(root.path()).unwrap();
        assert_eq!(tombstones, vec![tombstone("w", 2, 9)]);
        assert_eq!(tombstone_for(&records, "w"), Some(tombstone("w", 2, 9)));
        assert_eq!(tombstone_for(&records, "other"), None);
    }

    // Oracle (#18856 contract §3.5): drill lines written before the
    // kind field existed carry no `kind` and still parse — as drills,
    // never as tombstones.
    #[test]
    fn pre_tombstone_drill_lines_still_parse_as_drills() {
        let root = tempfile::TempDir::new().unwrap();
        let legacy = r#"{"at_secs":5,"world":"w","outcome":"pass","stage":"compare","source":null,"restored":null,"journal_identical":true,"mismatches":[],"export_entries":3,"error":null}"#;
        std::fs::write(drill_record_path(root.path()), format!("{legacy}\n")).unwrap();
        let records = read_drill_records(root.path()).unwrap();
        assert_eq!(records.len(), 1);
        assert_eq!(records[0].kind, DrillRecordKind::Drill);
        assert_eq!(records[0].tombstone, None);
        assert!(read_world_tombstones(root.path()).unwrap().is_empty());
    }

    // Oracle (#18856 contract §3.5): a tombstone is not a drill
    // attempt — the missing-success alarm judges drills only, so a
    // deleted world neither gains a pass nor a failure from its
    // tombstone line.
    #[test]
    fn a_tombstone_line_is_not_a_drill_attempt() {
        let records = [
            record_for("w", 900, DrillOutcome::Pass),
            DrillRecord::deletion_tombstone(&tombstone("w", 950, 9)),
        ];
        let status = drill_freshness(&records, "w", 1_000, 100);
        assert!(status.fresh);
        assert_eq!(status.last_attempt_at_secs, Some(900));
        assert_eq!(status.last_attempt_outcome, Some(DrillOutcome::Pass));
    }

    // Oracle (#18856 contract §3.4): the tombstone refuses exports at
    // or below its head — including an earlier state of the same
    // world — and does not refuse a head beyond it.
    #[test]
    fn tombstone_covers_exports_at_or_below_its_head() {
        let stone = tombstone("w", 2, 9);
        assert!(stone.covers_export_head(9));
        assert!(stone.covers_export_head(4));
        assert!(!stone.covers_export_head(10));
    }

    // Oracle (#18856 contract §3.3): the tombstone binds from the
    // export manifest's own fields — identity, entries and journal
    // digest — so it cannot drift from the export it was taken from.
    #[test]
    fn tombstone_binds_from_the_export_manifest() {
        let manifest = ExportManifest {
            format: "id-world-export/1".to_owned(),
            world: "w".to_owned(),
            source: "cd34".to_owned(),
            header_version: 1,
            entries: 9,
            journal_digest: "ab12".to_owned(),
            nonce: "00".to_owned(),
            set_kind: crate::world_export::ExportSetKind::Snapshot,
            base_ordinal: 0,
        };
        assert_eq!(
            WorldTombstone::from_manifest(&manifest, 2),
            tombstone("w", 2, 9)
        );
    }

    mod host_drill_proptests {
        use super::*;
        use proptest::prelude::*;

        fn arb_outcome() -> impl Strategy<Value = DrillOutcome> {
            prop_oneof![Just(DrillOutcome::Pass), Just(DrillOutcome::Fail)]
        }

        fn arb_fingerprint() -> impl Strategy<Value = ReplayFingerprint> {
            (
                any::<u64>(),
                any::<u64>(),
                any::<u64>(),
                proptest::option::of("[a-f0-9]{0,16}"),
                proptest::option::of("[a-z0-9 _-]{0,24}"),
            )
                .prop_map(
                    |(sequence, journal_entries, replayed_inputs, module_hash, program_error)| {
                        ReplayFingerprint {
                            sequence,
                            journal_entries,
                            replayed_inputs,
                            module_hash,
                            program_error,
                        }
                    },
                )
        }

        fn arb_drill_record(world_name: &'static str) -> impl Strategy<Value = DrillRecord> {
            (
                any::<u64>(),
                arb_outcome(),
                any::<bool>(),
                proptest::option::of(arb_fingerprint()),
                proptest::option::of(arb_fingerprint()),
                proptest::option::of(any::<u64>()),
            )
                .prop_map(
                    move |(
                        at_secs,
                        outcome,
                        journal_identical,
                        source,
                        restored,
                        export_entries,
                    )| {
                        DrillRecord {
                            kind: DrillRecordKind::Drill,
                            tombstone: None,
                            at_secs,
                            world: world_name.to_owned(),
                            outcome,
                            stage: "compare".to_owned(),
                            source,
                            restored,
                            journal_identical,
                            mismatches: Vec::new(),
                            export_entries,
                            error: None,
                        }
                    },
                )
        }

        proptest! {
            #[test]
            fn replay_fingerprint_diff_is_symmetric_sorted_and_reflexive(
                a in arb_fingerprint(),
                b in arb_fingerprint(),
            ) {
                prop_assert!(a.diff(&a).is_empty());
                let ab = a.diff(&b);
                let ba = b.diff(&a);
                prop_assert_eq!(&ab, &ba);
                let mut sorted = ab.clone();
                sorted.sort();
                prop_assert_eq!(ab, sorted);
                prop_assert_eq!(a == b, ba.is_empty());
            }

            #[test]
            fn drill_record_json_roundtrip_and_legacy_kind_default(
                record in arb_drill_record("world-alpha"),
            ) {
                let encoded = serde_json::to_string(&record).unwrap();
                let decoded: DrillRecord = serde_json::from_str(&encoded).unwrap();
                prop_assert_eq!(&decoded, &record);

                // Legacy JSON lines omitting `kind` and `tombstone` must default to Drill/None.
                let mut value: serde_json::Value = serde_json::from_str(&encoded).unwrap();
                if let Some(map) = value.as_object_mut() {
                    map.remove("kind");
                    map.remove("tombstone");
                }
                let legacy: DrillRecord = serde_json::from_value(value).unwrap();
                prop_assert_eq!(legacy.kind, DrillRecordKind::Drill);
                prop_assert_eq!(legacy.tombstone, None);
                prop_assert_eq!(legacy.at_secs, record.at_secs);
            }

            #[test]
            fn drill_freshness_is_order_independent_monotonic_and_ignores_future_drills(
                records in proptest::collection::vec(arb_drill_record("alpha"), 0..24),
                now_secs in any::<u64>(),
                max_age_lo in 0u64..=10_000,
                extra_age in 0u64..=10_000,
            ) {
                let max_age_hi = max_age_lo.saturating_add(extra_age);
                let mut reversed = records.clone();
                reversed.reverse();

                let fwd = drill_freshness(&records, "alpha", now_secs, max_age_lo);
                let rev = drill_freshness(&reversed, "alpha", now_secs, max_age_lo);
                prop_assert_eq!(fwd.last_pass_at_secs, rev.last_pass_at_secs);
                prop_assert_eq!(fwd.last_attempt_at_secs, rev.last_attempt_at_secs);
                prop_assert_eq!(fwd.fresh, rev.fresh);
                prop_assert_eq!(fwd.deleted, rev.deleted);

                if let Some(pass_at) = fwd.last_pass_at_secs {
                    prop_assert!(pass_at <= now_secs);
                }
                if let Some(attempt_at) = fwd.last_attempt_at_secs {
                    prop_assert!(attempt_at <= now_secs);
                }

                // Freshness is monotonic with respect to max_age_secs.
                let wider = drill_freshness(&records, "alpha", now_secs, max_age_hi);
                if fwd.fresh {
                    prop_assert!(wider.fresh);
                }
            }

            #[test]
            fn tombstone_is_authoritative_regardless_of_clock_and_covers_export_head(
                tomb_at in any::<u64>(),
                tomb_head in any::<u64>(),
                export_head in any::<u64>(),
                now_secs in any::<u64>(),
                max_age_secs in any::<u64>(),
            ) {
                let stone = WorldTombstone {
                    world: "alpha".to_owned(),
                    at_secs: tomb_at,
                    journal_head: tomb_head,
                    journal_digest: "deadbeef".to_owned(),
                };
                prop_assert_eq!(stone.covers_export_head(export_head), export_head <= tomb_head);

                let records = vec![DrillRecord::deletion_tombstone(&stone)];
                let freshness = drill_freshness(&records, "alpha", now_secs, max_age_secs);
                prop_assert!(freshness.deleted);
                prop_assert_eq!(freshness.tombstone_at_secs, Some(tomb_at));
                prop_assert!(!freshness.fresh);
                prop_assert_eq!(freshness.last_pass_at_secs, None);
            }
        }
    }
}
