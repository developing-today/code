//! Host-local snapshot and restore for the `fleet kv` store (#13314,
//! acceptance 6).
//!
//! A snapshot is one self-contained SQLite file written with `VACUUM INTO`:
//! it holds every committed row, including rows that still live only in the
//! write-ahead log, so the live database file and its WAL never have to be
//! copied by hand. Before the copy is taken the store records a manifest
//! row (`kv_backup_manifest`) that travels inside the snapshot and pins every
//! working file a version refers to (`kv_backup_pins`: content id, length,
//! hash). The pinned files are copied, checked, into `DEST.files/`, and a
//! restore re-links them into the new store's working directory before the
//! database appears.
//!
//! The snapshot file appears atomically: it is written under a `.partial`
//! name, synced, then renamed. A restore never overwrites an existing store.

use std::fs::{self, File};
use std::io;
use std::path::{Path, PathBuf};

use rusqlite::{Connection, OpenFlags, OptionalExtension, Transaction, params};

use crate::working::{self, WorkingError, WorkingRef};
use crate::{KvError, LocalStore, SCHEMA_VERSION, signed, sql, unsigned, working_dir_for};

/// A working file pinned by a manifest row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PinnedFile {
    pub content_id: String,
    pub length: u64,
    pub hash: String,
}

impl PinnedFile {
    fn reference(&self) -> WorkingRef {
        WorkingRef {
            id: self.content_id.clone(),
            len: self.length,
        }
    }
}

/// What a snapshot or a restore recorded.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Manifest {
    /// Monotone id of the manifest row inside the store.
    pub id: u64,
    pub taken_at_ms: i64,
    pub schema_version: i64,
    /// Overlay rows (live heads and masking tombstones) at snapshot time.
    pub overlay_rows: u64,
    pub pinned_files: Vec<PinnedFile>,
}

#[derive(Debug)]
pub enum BackupError {
    /// The snapshot or restore target already exists; nothing was written.
    TargetExists(PathBuf),
    /// The file is not a fleet-kv snapshot (no manifest row).
    NotASnapshot(PathBuf),
    /// The manifest pins a working file that is not in `SNAPSHOT.files/`.
    Incomplete(String),
    /// The snapshot was written by a newer schema than this binary knows.
    UnknownSchemaVersion(i64),
    /// `PRAGMA integrity_check` did not report `ok`.
    Corrupt(String),
    Io(io::Error),
    Store(KvError),
}

impl BackupError {
    /// Stable typed refusal code.
    pub fn code(&self) -> &'static str {
        match self {
            Self::TargetExists(_) => "backup_target_exists",
            Self::NotASnapshot(_) => "not_a_snapshot",
            Self::Incomplete(_) => "snapshot_incomplete",
            Self::UnknownSchemaVersion(_) => "unknown_schema_version",
            Self::Corrupt(_) => "snapshot_corrupt",
            Self::Io(_) => "io_error",
            Self::Store(error) => error.code(),
        }
    }
}

impl std::fmt::Display for BackupError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::TargetExists(path) => {
                write!(f, "{} already exists; nothing was written", path.display())
            }
            Self::NotASnapshot(path) => {
                write!(f, "{} has no fleet-kv backup manifest", path.display())
            }
            Self::Incomplete(id) => write!(
                f,
                "the snapshot pins working file {id}, which is not in its .files directory"
            ),
            Self::UnknownSchemaVersion(version) => write!(
                f,
                "snapshot schema version {version} is newer than this binary ({SCHEMA_VERSION})"
            ),
            Self::Corrupt(detail) => write!(f, "snapshot failed its integrity check: {detail}"),
            Self::Io(error) => write!(f, "{error}"),
            Self::Store(error) => write!(f, "{error}"),
        }
    }
}

impl std::error::Error for BackupError {}

impl From<KvError> for BackupError {
    fn from(error: KvError) -> Self {
        Self::Store(error)
    }
}

impl From<io::Error> for BackupError {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

pub(crate) fn migrate_to_v3(tx: &Transaction<'_>) -> Result<(), KvError> {
    tx.execute_batch(
        "CREATE TABLE IF NOT EXISTS kv_backup_manifest (
             id INTEGER PRIMARY KEY AUTOINCREMENT,
             taken_at_ms INTEGER NOT NULL,
             schema_version INTEGER NOT NULL,
             overlay_rows INTEGER NOT NULL
         );
         CREATE TABLE IF NOT EXISTS kv_backup_pins (
             manifest_id INTEGER NOT NULL REFERENCES kv_backup_manifest(id),
             content_id TEXT NOT NULL,
             length INTEGER NOT NULL,
             hash TEXT NOT NULL,
             PRIMARY KEY(manifest_id, content_id)
         ) WITHOUT ROWID;",
    )
    .map_err(sql)
}

impl LocalStore {
    /// Write a consistent snapshot of the whole host store to `dest`.
    ///
    /// Copies every committed row (WAL included) into `dest` with `VACUUM
    /// INTO`, then completes the manifest row inside the copy so that it pins
    /// exactly the working files the copy refers to, and copies those files
    /// into `dest.files/` after checking each one's length and hash. The
    /// database file is published last: if it exists, the snapshot is whole.
    /// The same manifest is recorded in this store. Refuses to overwrite
    /// `dest` or `dest.files`.
    pub fn snapshot(&self, dest: &Path) -> Result<Manifest, BackupError> {
        let files = files_dir(dest);
        for path in [dest.to_path_buf(), files.clone()] {
            if path.exists() {
                return Err(BackupError::TargetExists(path));
            }
        }
        let manifest_id = self.start_manifest()?;
        let partial = partial_path(dest);
        remove_if_present(&partial)?;
        self.connection
            .execute(
                "VACUUM INTO ?1",
                params![partial.to_string_lossy().as_ref()],
            )
            .map_err(sql)?;
        // A snapshot is one database file in rollback-journal mode, so it
        // can be read (and inspected read-only) without a WAL or
        // shared-memory sidecar. The restored store switches back to WAL
        // when it is opened.
        let manifest = {
            let copy = Connection::open(&partial).map_err(sql)?;
            copy.pragma_update(None, "journal_mode", "DELETE")
                .map_err(sql)?;
            complete_manifest(&copy, manifest_id)?
        };
        if !manifest.pinned_files.is_empty() {
            let source = self.working_dir.as_deref().ok_or_else(|| {
                BackupError::Store(KvError::WorkingFileMissing(
                    manifest.pinned_files[0].content_id.clone(),
                ))
            })?;
            let files_partial = partial_path(&files);
            remove_dir_if_present(&files_partial)?;
            for pin in &manifest.pinned_files {
                working::copy_verified(source, &files_partial, &pin.reference())
                    .map_err(|error| BackupError::Store(error.into()))?;
            }
            fs::rename(&files_partial, &files)?;
        }
        publish(&partial, dest)?;
        self.mirror_manifest(&manifest)?;
        Ok(manifest)
    }

    /// The newest manifest row in this store, if a snapshot was ever taken.
    pub fn latest_manifest(&self) -> Result<Option<Manifest>, BackupError> {
        read_latest_manifest(&self.connection)
    }

    /// Record the manifest row that the snapshot copy will carry.
    fn start_manifest(&self) -> Result<i64, BackupError> {
        self.connection
            .execute(
                "INSERT INTO kv_backup_manifest(taken_at_ms, schema_version, overlay_rows)
                 VALUES (?1, ?2, 0)",
                params![now_ms(), SCHEMA_VERSION],
            )
            .map_err(sql)?;
        Ok(self.connection.last_insert_rowid())
    }

    /// Make this store's copy of the manifest match the one in the snapshot.
    fn mirror_manifest(&self, manifest: &Manifest) -> Result<(), BackupError> {
        let tx = self.connection.unchecked_transaction().map_err(sql)?;
        let id = signed(manifest.id);
        tx.execute(
            "UPDATE kv_backup_manifest SET overlay_rows=?2 WHERE id=?1",
            params![id, signed(manifest.overlay_rows)],
        )
        .map_err(sql)?;
        for pin in &manifest.pinned_files {
            tx.execute(
                "INSERT OR IGNORE INTO kv_backup_pins(manifest_id, content_id, length, hash)
                 VALUES (?1, ?2, ?3, ?4)",
                params![id, pin.content_id, signed(pin.length), pin.hash],
            )
            .map_err(sql)?;
        }
        tx.commit().map_err(sql)?;
        Ok(())
    }
}

/// Fill in the manifest row inside a snapshot copy from what the copy holds:
/// its overlay count, and a pin for every working file any version refers
/// to (history included, so `revert` works after a restore).
fn complete_manifest(copy: &Connection, id: i64) -> Result<Manifest, BackupError> {
    let tx = copy.unchecked_transaction().map_err(sql)?;
    tx.execute(
        "UPDATE kv_backup_manifest SET overlay_rows=(SELECT COUNT(*) FROM kv_local) WHERE id=?1",
        params![id],
    )
    .map_err(sql)?;
    tx.execute(
        "INSERT OR IGNORE INTO kv_backup_pins(manifest_id, content_id, length, hash)
         SELECT DISTINCT ?1, working_id, working_len, 'blake3-256:' || working_id
         FROM kv_versions_local WHERE working_id IS NOT NULL",
        params![id],
    )
    .map_err(sql)?;
    tx.commit().map_err(sql)?;
    read_manifest(copy, Some(id))?
        .ok_or_else(|| BackupError::Store(KvError::Sql(rusqlite::Error::QueryReturnedNoRows)))
}

/// Restore `snapshot` to `target`, the store path of a fresh host.
///
/// Checks that the file is a fleet-kv snapshot this binary understands and
/// that it passes `PRAGMA integrity_check`, then copies it into place
/// atomically. Refuses to overwrite an existing store (or its WAL).
pub fn restore(snapshot: &Path, target: &Path) -> Result<Manifest, BackupError> {
    for path in [
        target.to_path_buf(),
        sidecar(target, "-wal"),
        sidecar(target, "-shm"),
    ] {
        if path.exists() {
            return Err(BackupError::TargetExists(path));
        }
    }
    let manifest = inspect(snapshot)?;
    // Working files first, each checked against its pin; the database last,
    // so a store only appears once every byte it refers to is in place.
    let from = files_dir(snapshot);
    let to = working_dir_for(target);
    for pin in &manifest.pinned_files {
        working::copy_verified(&from, &to, &pin.reference()).map_err(|error| match error {
            WorkingError::Missing(id) => BackupError::Incomplete(id),
            WorkingError::Corrupt(id) => {
                BackupError::Corrupt(format!("working file {id} does not match its pin"))
            }
            WorkingError::Io(error) => BackupError::Io(error),
        })?;
    }
    let partial = partial_path(target);
    remove_if_present(&partial)?;
    fs::copy(snapshot, &partial)?;
    publish(&partial, target)?;
    Ok(manifest)
}

/// Validate a snapshot file without changing anything and return the
/// manifest it carries.
pub fn inspect(snapshot: &Path) -> Result<Manifest, BackupError> {
    let connection = Connection::open_with_flags(
        snapshot,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .map_err(|_| BackupError::NotASnapshot(snapshot.to_path_buf()))?;
    let version: i64 = connection
        .pragma_query_value(None, "user_version", |row| row.get(0))
        .map_err(|_| BackupError::NotASnapshot(snapshot.to_path_buf()))?;
    if version <= 0 {
        return Err(BackupError::NotASnapshot(snapshot.to_path_buf()));
    }
    if version > SCHEMA_VERSION {
        return Err(BackupError::UnknownSchemaVersion(version));
    }
    let integrity: String = connection
        .query_row("PRAGMA integrity_check", [], |row| row.get(0))
        .map_err(|error| BackupError::Corrupt(error.to_string()))?;
    if integrity != "ok" {
        return Err(BackupError::Corrupt(integrity));
    }
    let manifest = read_latest_manifest(&connection)
        .map_err(|_| BackupError::NotASnapshot(snapshot.to_path_buf()))?
        .ok_or_else(|| BackupError::NotASnapshot(snapshot.to_path_buf()))?;
    if manifest.schema_version > SCHEMA_VERSION {
        return Err(BackupError::UnknownSchemaVersion(manifest.schema_version));
    }
    if manifest.schema_version != version {
        return Err(BackupError::Corrupt(format!(
            "manifest schema version {} disagrees with database user_version {version}",
            manifest.schema_version
        )));
    }
    if manifest.id == 0 || manifest.taken_at_ms < 0 {
        return Err(BackupError::Corrupt(
            "manifest has invalid id or negative timestamp".to_string(),
        ));
    }
    let negative_pin_lengths: i64 = connection
        .query_row(
            "SELECT COUNT(*) FROM kv_backup_pins WHERE manifest_id=?1 AND length < 0",
            params![signed(manifest.id)],
            |row| row.get(0),
        )
        .map_err(|error| BackupError::Corrupt(error.to_string()))?;
    if negative_pin_lengths > 0 {
        return Err(BackupError::Corrupt(
            "manifest pin has negative length".to_string(),
        ));
    }
    for pin in &manifest.pinned_files {
        if pin.content_id.is_empty()
            || pin.content_id.contains('/')
            || pin.content_id.contains('\\')
            || pin.content_id.contains("..")
        {
            return Err(BackupError::Corrupt(format!(
                "manifest pin has invalid content_id {:?}",
                pin.content_id
            )));
        }
        let expected_hash = format!("blake3-256:{}", pin.content_id);
        if pin.hash != expected_hash {
            return Err(BackupError::Corrupt(format!(
                "manifest pin {} hash mismatch",
                pin.content_id
            )));
        }
    }
    let actual_overlay_rows: i64 = connection
        .query_row("SELECT COUNT(*) FROM kv_local", [], |row| row.get(0))
        .map_err(|error| BackupError::Corrupt(error.to_string()))?;
    if actual_overlay_rows < 0 || unsigned(actual_overlay_rows) != manifest.overlay_rows {
        return Err(BackupError::Corrupt(format!(
            "overlay row count {actual_overlay_rows} does not match manifest ({})",
            manifest.overlay_rows
        )));
    }
    let unpinned_working_files: i64 = connection
        .query_row(
            "SELECT COUNT(DISTINCT v.working_id) FROM kv_versions_local v              WHERE v.working_id IS NOT NULL                AND NOT EXISTS (                    SELECT 1 FROM kv_backup_pins p                    WHERE p.manifest_id=?1 AND p.content_id=v.working_id                )",
            params![signed(manifest.id)],
            |row| row.get(0),
        )
        .map_err(|error| BackupError::Corrupt(error.to_string()))?;
    if unpinned_working_files > 0 {
        return Err(BackupError::Corrupt(format!(
            "snapshot references {unpinned_working_files} unpinned working file(s)"
        )));
    }
    Ok(manifest)
}

fn read_latest_manifest(connection: &Connection) -> Result<Option<Manifest>, BackupError> {
    read_manifest(connection, None)
}

/// Read manifest `id`, or the newest one when `id` is `None`.
fn read_manifest(
    connection: &Connection,
    id: Option<i64>,
) -> Result<Option<Manifest>, BackupError> {
    let row = connection
        .query_row(
            "SELECT id, taken_at_ms, schema_version, overlay_rows
             FROM kv_backup_manifest WHERE ?1 IS NULL OR id=?1 ORDER BY id DESC LIMIT 1",
            params![id],
            |row| {
                Ok((
                    row.get::<_, i64>(0)?,
                    row.get::<_, i64>(1)?,
                    row.get::<_, i64>(2)?,
                    row.get::<_, i64>(3)?,
                ))
            },
        )
        .optional()
        .map_err(sql)?;
    let Some((id, taken_at_ms, schema_version, overlay_rows)) = row else {
        return Ok(None);
    };
    let mut statement = connection
        .prepare(
            "SELECT content_id, length, hash FROM kv_backup_pins
             WHERE manifest_id=?1 ORDER BY content_id",
        )
        .map_err(sql)?;
    let pinned_files = statement
        .query_map(params![id], |row| {
            Ok(PinnedFile {
                content_id: row.get(0)?,
                length: unsigned(row.get(1)?),
                hash: row.get(2)?,
            })
        })
        .map_err(sql)?
        .collect::<Result<_, _>>()
        .map_err(sql)?;
    Ok(Some(Manifest {
        id: unsigned(id),
        taken_at_ms,
        schema_version,
        overlay_rows: unsigned(overlay_rows),
        pinned_files,
    }))
}

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |elapsed| {
            i64::try_from(elapsed.as_millis()).unwrap_or(i64::MAX)
        })
}

fn sidecar(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(suffix);
    PathBuf::from(name)
}

fn partial_path(path: &Path) -> PathBuf {
    sidecar(path, ".partial")
}

/// Where a snapshot keeps the working files its manifest pins.
pub fn files_dir(snapshot: &Path) -> PathBuf {
    sidecar(snapshot, ".files")
}

fn remove_dir_if_present(path: &Path) -> io::Result<()> {
    match fs::remove_dir_all(path) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

fn remove_if_present(path: &Path) -> io::Result<()> {
    match fs::remove_file(path) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

/// Sync `partial`, rename it to `dest` and sync the directory, so `dest`
/// is either absent or complete after a crash.
fn publish(partial: &Path, dest: &Path) -> io::Result<()> {
    File::open(partial)?.sync_all()?;
    fs::rename(partial, dest)?;
    if let Some(parent) = dest
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
    {
        // Directory fsync is best effort: not every platform allows opening
        // a directory for sync, and the rename has already happened.
        if let Ok(directory) = File::open(parent) {
            let _ = directory.sync_all();
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Identity;

    fn me() -> Identity<'static> {
        Identity::new("owner", "context", "ses_backup")
    }

    struct Scratch(PathBuf);

    impl Scratch {
        fn new(label: &str) -> Self {
            let suffix = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .expect("clock")
                .as_nanos();
            let dir = std::env::temp_dir().join(format!(
                "fleet-kv-backup-{label}-{}-{suffix}",
                std::process::id()
            ));
            fs::create_dir_all(&dir).expect("scratch dir");
            Self(dir)
        }

        fn path(&self, name: &str) -> PathBuf {
            self.0.join(name)
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn a_snapshot_restores_on_a_fresh_host_to_the_same_reads() {
        let source_host = Scratch::new("source");
        let fresh_host = Scratch::new("fresh");
        let store = LocalStore::open(source_host.path("local.db")).expect("open");
        store.set(&me(), "notes", "a", b"one").expect("set a");
        store.set(&me(), "notes", "a", b"two").expect("set a again");
        store.set(&me(), "notes", "b", b"bee").expect("set b");
        store.delete(&me(), "notes", "b").expect("delete b");
        store
            .set(&me(), "other", "c/d", b"\x00\xff")
            .expect("set c/d");
        // These rows are still in the WAL: the live file alone would miss them.
        let snapshot = source_host.path("snap.db");
        let taken = store.snapshot(&snapshot).expect("snapshot");
        assert_eq!(taken.overlay_rows, 3);
        assert!(taken.pinned_files.is_empty());
        assert_eq!(taken.schema_version, SCHEMA_VERSION);
        assert!(!partial_path(&snapshot).exists());

        let target = fresh_host.path("local.db");
        let restored = restore(&snapshot, &target).expect("restore");
        assert_eq!(restored, taken);
        let copy = LocalStore::open(&target).expect("open restored");
        assert_eq!(
            copy.get(&me(), "notes", "a").expect("get a"),
            Some(b"two".to_vec())
        );
        assert_eq!(copy.get(&me(), "notes", "b").expect("get b"), None);
        assert_eq!(
            copy.get(&me(), "other", "c/d").expect("get c/d"),
            Some(b"\x00\xff".to_vec())
        );
        assert_eq!(
            copy.list(&me(), "notes", true).expect("list"),
            store.list(&me(), "notes", true).expect("list source")
        );
        assert_eq!(
            copy.outbox(&me(), "notes", "a").expect("outbox"),
            store.outbox(&me(), "notes", "a").expect("outbox source")
        );
        assert_eq!(copy.latest_manifest().expect("manifest"), Some(taken));
        // History restores too: the restored host can revert to version 1.
        assert_eq!(copy.revert(&me(), "notes", "a", 1).expect("revert"), 3);
        assert_eq!(
            copy.get(&me(), "notes", "a").expect("get a"),
            Some(b"one".to_vec())
        );
    }

    #[test]
    fn snapshot_and_restore_refuse_to_overwrite() {
        let host = Scratch::new("overwrite");
        let store = LocalStore::open(host.path("local.db")).expect("open");
        store.set(&me(), "notes", "k", b"v").expect("set");
        let snapshot = host.path("snap.db");
        fs::write(&snapshot, b"keep me").expect("occupy");
        let refused = store.snapshot(&snapshot).expect_err("must refuse");
        assert_eq!(refused.code(), "backup_target_exists");
        assert_eq!(fs::read(&snapshot).expect("read"), b"keep me");
        assert!(store.latest_manifest().expect("manifest").is_none());

        fs::remove_file(&snapshot).expect("clear");
        store.snapshot(&snapshot).expect("snapshot");
        let refused = restore(&snapshot, &host.path("local.db")).expect_err("must refuse");
        assert_eq!(refused.code(), "backup_target_exists");
        let wal_only = host.path("other.db");
        fs::write(sidecar(&wal_only, "-wal"), b"stale wal").expect("occupy wal");
        let refused = restore(&snapshot, &wal_only).expect_err("must refuse a stray WAL");
        assert_eq!(refused.code(), "backup_target_exists");
        assert!(!wal_only.exists());
    }

    #[test]
    fn restore_refuses_files_that_are_not_snapshots() {
        let host = Scratch::new("refuse");
        let plain = host.path("plain.db");
        LocalStore::open(&plain)
            .expect("open")
            .set(&me(), "notes", "k", b"v")
            .expect("set");
        let refused = restore(&plain, &host.path("target.db")).expect_err("no manifest");
        assert_eq!(refused.code(), "not_a_snapshot");

        let junk = host.path("junk.db");
        fs::write(&junk, b"definitely not sqlite").expect("junk");
        let refused = restore(&junk, &host.path("target2.db")).expect_err("junk");
        assert!(
            matches!(refused.code(), "not_a_snapshot" | "snapshot_corrupt"),
            "{refused:?}"
        );
        assert!(!host.path("target.db").exists());
        assert!(!host.path("target2.db").exists());
    }

    #[test]
    fn restore_refuses_a_newer_schema() {
        let host = Scratch::new("newer");
        let store = LocalStore::open(host.path("local.db")).expect("open");
        let snapshot = host.path("snap.db");
        store.snapshot(&snapshot).expect("snapshot");
        Connection::open(&snapshot)
            .expect("open snapshot")
            .pragma_update(None, "user_version", SCHEMA_VERSION + 1)
            .expect("bump");
        let refused = restore(&snapshot, &host.path("target.db")).expect_err("newer");
        assert_eq!(refused.code(), "unknown_schema_version");
    }

    #[test]
    fn version_two_stores_gain_the_manifest_tables_in_place() {
        let host = Scratch::new("v2");
        let path = host.path("local.db");
        LocalStore::open(&path)
            .expect("open")
            .set(&me(), "notes", "k", b"kept")
            .expect("set");
        Connection::open(&path)
            .expect("raw")
            .execute_batch(
                "DROP TABLE kv_backup_pins; DROP TABLE kv_backup_manifest;
                 PRAGMA user_version=2;",
            )
            .expect("downgrade to v2");
        let store = LocalStore::open(&path).expect("migrate");
        assert_eq!(
            store.get(&me(), "notes", "k").expect("get"),
            Some(b"kept".to_vec())
        );
        assert_eq!(store.outbox(&me(), "notes", "k").expect("outbox").len(), 1);
        let taken = store.snapshot(&host.path("snap.db")).expect("snapshot");
        assert_eq!(taken.schema_version, SCHEMA_VERSION);
    }

    #[test]
    fn each_snapshot_records_its_own_manifest() {
        let host = Scratch::new("twice");
        let store = LocalStore::open(host.path("local.db")).expect("open");
        store.set(&me(), "notes", "k", b"v").expect("set");
        let first = store.snapshot(&host.path("one.db")).expect("first");
        store.set(&me(), "notes", "j", b"w").expect("set j");
        let second = store.snapshot(&host.path("two.db")).expect("second");
        assert!(second.id > first.id);
        assert_eq!((first.overlay_rows, second.overlay_rows), (1, 2));
        assert_eq!(inspect(&host.path("one.db")).expect("inspect one"), first);
        assert_eq!(inspect(&host.path("two.db")).expect("inspect two"), second);
    }

    #[test]
    fn restore_refuses_stray_shm_sidecar() {
        let host = Scratch::new("shm");
        let store = LocalStore::open(host.path("local.db")).expect("open");
        let snapshot = host.path("snap.db");
        store.snapshot(&snapshot).expect("snapshot");
        let target = host.path("fresh.db");
        fs::write(sidecar(&target, "-shm"), b"stale shm").expect("occupy shm");
        let refused = restore(&snapshot, &target).expect_err("must refuse stray shm");
        assert_eq!(refused.code(), "backup_target_exists");
        assert!(!target.exists());
    }

    #[test]
    fn inspect_refuses_manifest_schema_version_mismatch_and_overlay_drift() {
        let host = Scratch::new("drift");
        let store = LocalStore::open(host.path("local.db")).expect("open");
        store.set(&me(), "notes", "k", b"v").expect("set");
        let snap_schema = host.path("snap_schema.db");
        store.snapshot(&snap_schema).expect("snapshot schema");
        Connection::open(&snap_schema)
            .expect("open")
            .execute(
                "UPDATE kv_backup_manifest SET schema_version = ?1",
                params![SCHEMA_VERSION - 1],
            )
            .expect("tamper schema_version");
        let err = inspect(&snap_schema).expect_err("must refuse schema mismatch");
        assert_eq!(err.code(), "snapshot_corrupt");

        let snap_rows = host.path("snap_rows.db");
        store.snapshot(&snap_rows).expect("snapshot rows");
        Connection::open(&snap_rows)
            .expect("open")
            .execute("UPDATE kv_backup_manifest SET overlay_rows = 999", [])
            .expect("tamper overlay_rows");
        let err = inspect(&snap_rows).expect_err("must refuse overlay row count drift");
        assert_eq!(err.code(), "snapshot_corrupt");
    }

    #[test]
    fn inspect_refuses_tampered_pin_hash_or_traversal_content_id() {
        let host = Scratch::new("pins");
        let store = LocalStore::open(host.path("local.db")).expect("open");
        let snap = host.path("snap.db");
        let manifest = store.snapshot(&snap).expect("snapshot");
        Connection::open(&snap)
            .expect("open")
            .execute(
                "INSERT INTO kv_backup_pins(manifest_id, content_id, length, hash)                  VALUES (?1, '../escape', 10, 'blake3-256:../escape')",
                params![signed(manifest.id)],
            )
            .expect("insert traversal pin");
        let err = inspect(&snap).expect_err("must refuse path traversal content_id");
        assert_eq!(err.code(), "snapshot_corrupt");

        let snap2 = host.path("snap2.db");
        let manifest2 = store.snapshot(&snap2).expect("snapshot2");
        Connection::open(&snap2)
            .expect("open")
            .execute(
                "INSERT INTO kv_backup_pins(manifest_id, content_id, length, hash)                  VALUES (?1, 'deadbeef', 10, 'blake3-256:other')",
                params![signed(manifest2.id)],
            )
            .expect("insert mismatched hash pin");
        let err = inspect(&snap2).expect_err("must refuse mismatched pin hash");
        assert_eq!(err.code(), "snapshot_corrupt");
    }
}
