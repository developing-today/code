//! Whole-node streaming `IDBUNDLE/2` backup creation, verification, and
//! fail-closed atomic staging restore (`#22035`).

use std::collections::BTreeSet;
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use id_core::game_persistence::InstancePersistencePolicy;
use id_core::idbundle::{IdBundleError, IdBundleV2Writer};
use id_core::idbundle_v2::{
    BackupEntryKind, BagItError, BagItReport, DEFAULT_MAX_ARCHIVE_BYTES, IDBUNDLE_V2_CHUNK_BYTES,
    IdBundleV2Reader, MAX_MANIFEST_ENTRY_BYTES, NODE_BACKUP_MANIFEST_ENTRY, NodeBackupManifest,
    NodeBackupManifestEntry, is_safe_bundle_v2_path, verify_bagit_companion, write_bagit_companion,
};
use redb::Database;
use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::instance_persistence::{
    DEFAULT_GAME_PERSISTENCE_FILE_NAME, GamePersistenceStore, GamePersistenceStoreError,
};

static NONCE_COUNTER: AtomicU64 = AtomicU64::new(1);

/// Errors returned by whole-node backup, verification, restore, and compaction.
#[derive(Debug, Error)]
pub enum NodeBackupError {
    /// Underlying filesystem I/O failure.
    #[error("node backup I/O error: {0}")]
    Io(#[from] io::Error),
    /// `IDBUNDLE/2` archive format or integrity error.
    #[error("IDBUNDLE/2 error: {0}")]
    Bundle(#[from] IdBundleError),
    /// `BagIt` v1.0 companion error.
    #[error("BagIt companion error: {0}")]
    BagIt(#[from] BagItError),
    /// Manifest JSON encode/decode failure.
    #[error("manifest JSON codec error: {0}")]
    Json(#[from] serde_json::Error),
    /// Embedded `redb` open, verification, or compaction failure.
    #[error("redb store `{}` failed: {detail}", path.display())]
    Redb {
        /// Offending `.redb` file path.
        path: PathBuf,
        /// Underlying `redb` error message.
        detail: String,
    },
    /// `GamePersistenceStore` validation or sovereignty transition failure.
    #[error("game persistence store error: {0}")]
    PersistenceStore(#[from] GamePersistenceStoreError),
    /// Unsafe path, symlink, or path-traversal attempt.
    #[error("unsafe backup/restore path: {0}")]
    UnsafePath(String),
    /// Archive size exceeded configured safety ceiling.
    #[error("archive size {actual} bytes exceeds maximum {limit} bytes")]
    ArchiveTooLarge {
        /// Actual file size in bytes.
        actual: u64,
        /// Configured ceiling in bytes.
        limit: u64,
    },
    /// Restore refused because `target_root` already contains data and
    /// `allow_overwrite` was `false`.
    #[error("restore target `{}` already exists and is non-empty (pass allow_overwrite to replace)", .0.display())]
    TargetNotEmpty(PathBuf),
    /// A restored world journal failed UTF-8 / line integrity verification.
    #[error("corrupt world journal `{path}`: {detail}")]
    CorruptJournal {
        /// Relative entry path.
        path: String,
        /// Verification failure detail.
        detail: String,
    },
}

/// Configuration options for [`create_node_backup`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NodeBackupOptions {
    /// Node identifier recorded in [`NodeBackupManifest::node_id`].
    pub node_id: String,
    /// Optional explicit backup identifier (derived deterministically from
    /// `node_id` and `created_at_ms` when `None`).
    pub backup_id: Option<String>,
    /// Caller-supplied timestamp in milliseconds recorded in the manifest.
    pub created_at_ms: u64,
    /// Optional directory where a `BagIt` v1.0 companion (`bagit.txt`,
    /// `manifest-blake3.txt`, `tagmanifest-blake3.txt`, `data/<archive>`)
    /// is emitted alongside the archive.
    pub write_bagit_dir: Option<PathBuf>,
    /// Hard upper bound on archive bytes (defaults to [`DEFAULT_MAX_ARCHIVE_BYTES`]).
    pub max_archive_bytes: u64,
}

impl NodeBackupOptions {
    /// Construct default options for `node_id` at `created_at_ms`.
    #[must_use]
    pub fn new(node_id: impl Into<String>, created_at_ms: u64) -> Self {
        Self {
            node_id: node_id.into(),
            backup_id: None,
            created_at_ms,
            write_bagit_dir: None,
            max_archive_bytes: DEFAULT_MAX_ARCHIVE_BYTES,
        }
    }
}

/// Summary returned by [`create_node_backup`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NodeBackupSummary {
    /// Final atomic archive file path.
    pub archive_path: PathBuf,
    /// Backup identifier recorded in the manifest.
    pub backup_id: String,
    /// Node identifier recorded in the manifest.
    pub node_id: String,
    /// Lowercase 64-hex-char BLAKE3-256 digest of [`NodeBackupManifest`].
    pub manifest_digest: String,
    /// Lowercase 64-hex-char BLAKE3-256 digest of the complete `.idb2` archive file.
    pub archive_blake3: String,
    /// Total number of archive entries (including `manifest.json`).
    pub entry_count: usize,
    /// Sum of payload lengths across all entries.
    pub total_payload_bytes: u64,
    /// Exact byte size of the written archive file on disk.
    pub archive_bytes: u64,
    /// Included `.redb` store relative paths.
    pub stores: Vec<String>,
    /// Included world identifiers.
    pub worlds: Vec<String>,
    /// Included game/utility instance identifiers.
    pub instances: Vec<String>,
    /// Optional `BagIt` v1.0 companion report when emitted.
    pub bagit_report: Option<BagItReport>,
}

/// Result returned by [`verify_node_backup`] and [`verify_node_backup_with_bagit`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NodeBackupVerification {
    /// Verified archive file path.
    pub archive_path: PathBuf,
    /// Verified archive file size in bytes.
    pub archive_bytes: u64,
    /// Lowercase 64-hex-char BLAKE3-256 digest of the archive file.
    pub archive_blake3: String,
    /// Verified [`NodeBackupManifest`] decoded from `manifest.json`.
    pub manifest: NodeBackupManifest,
    /// Optional verified `BagIt` v1.0 companion report.
    pub bagit_report: Option<BagItReport>,
}

/// Configuration options for [`restore_node_backup`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NodeRestoreOptions {
    /// Allow atomically replacing an existing non-empty `target_root`.
    pub allow_overwrite: bool,
    /// Receiving host sovereignty flag: when `true`, any restored
    /// `PinnedPermanent` instance in `.game-persistence.redb` is explicitly
    /// converted to `AutoSaved` with an audited `PolicyTransitionRecord`.
    pub no_auto_pin: bool,
    /// Caller-supplied monotonic timestamp recorded if `no_auto_pin` emits
    /// sovereignty policy transitions.
    pub restore_mono_ms: u64,
    /// Hard upper bound on archive bytes accepted for restore.
    pub max_archive_bytes: u64,
}

impl Default for NodeRestoreOptions {
    fn default() -> Self {
        Self {
            allow_overwrite: false,
            no_auto_pin: false,
            restore_mono_ms: 1,
            max_archive_bytes: DEFAULT_MAX_ARCHIVE_BYTES,
        }
    }
}

/// Summary returned by [`restore_node_backup`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NodeRestoreSummary {
    /// Final restored target root directory.
    pub target_root: PathBuf,
    /// Backup identifier from the verified manifest.
    pub backup_id: String,
    /// Source node identifier from the verified manifest.
    pub node_id: String,
    /// Verified manifest digest.
    pub manifest_digest: String,
    /// Count of payload files restored (excluding `manifest.json`).
    pub restored_entries: usize,
    /// Total payload bytes restored.
    pub restored_bytes: u64,
    /// Count of `.redb` stores opened and verified cleanly before atomic swap.
    pub stores_verified: usize,
    /// Count of restored `PinnedPermanent` instances converted to `AutoSaved`
    /// under `options.no_auto_pin == true`.
    pub pinned_instances_demoted_to_autosaved: usize,
}

struct StagedInput {
    rel_path: String,
    source_path: PathBuf,
    media_type: String,
    kind: BackupEntryKind,
}

struct DirCleanupGuard {
    path: Option<PathBuf>,
}

impl DirCleanupGuard {
    const fn new(path: PathBuf) -> Self {
        Self { path: Some(path) }
    }

    fn disarm(&mut self) {
        self.path = None;
    }
}

impl Drop for DirCleanupGuard {
    fn drop(&mut self) {
        if let Some(dir) = self.path.take() {
            let _ = fs::remove_dir_all(dir);
        }
    }
}

fn next_nonce() -> u64 {
    NONCE_COUNTER.fetch_add(1, Ordering::Relaxed)
}

fn fsync_dir(dir: &Path) {
    if let Ok(handle) = File::open(dir) {
        let _ = handle.sync_all();
    }
}

fn stream_hash_and_len(path: &Path) -> Result<(String, u64), NodeBackupError> {
    let mut file = File::open(path)?;
    let mut hasher = blake3::Hasher::new();
    let mut buf = vec![0_u8; IDBUNDLE_V2_CHUNK_BYTES];
    let mut total = 0_u64;
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
        total = total.saturating_add(n as u64);
    }
    Ok((hasher.finalize().to_hex().to_string(), total))
}

fn stream_copy_file(src: &Path, dst: &Path) -> Result<(String, u64), NodeBackupError> {
    if let Some(parent) = dst.parent() {
        fs::create_dir_all(parent)?;
    }
    let mut reader = File::open(src)?;
    let mut writer = File::create(dst)?;
    let mut hasher = blake3::Hasher::new();
    let mut buf = vec![0_u8; IDBUNDLE_V2_CHUNK_BYTES];
    let mut total = 0_u64;
    loop {
        let n = reader.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
        writer.write_all(&buf[..n])?;
        total = total.saturating_add(n as u64);
    }
    writer.sync_all()?;
    Ok((hasher.finalize().to_hex().to_string(), total))
}

fn has_ext_ci(path: &str, ext: &str) -> bool {
    Path::new(path)
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case(ext))
}

fn is_skipped_filename(name: &str) -> bool {
    name == ".iroh-serve.lock"
        || name.starts_with(".iroh-key")
        || name.starts_with(".restore-staging-")
        || name.starts_with(".restore-backup-")
        || name.starts_with(".backup-stage-")
        || has_ext_ci(name, "tmp")
        || has_ext_ci(name, "lock")
}

fn media_type_for_path(rel: &str) -> &'static str {
    if has_ext_ci(rel, "json") {
        "application/json"
    } else if has_ext_ci(rel, "jsonl") {
        "application/x-ndjson"
    } else if has_ext_ci(rel, "toml") {
        "application/toml"
    } else if has_ext_ci(rel, "wasm") {
        "application/wasm"
    } else {
        "application/octet-stream"
    }
}

/// Blob-migration metadata sidecars (#30278): the mutable head
/// `hash.metadata` plus immutable snapshots
/// `hash.metadata.<snapshot-digest hex>` (see `sidecar_snapshot`).
/// These carry no collected extension, so without this check a node
/// backup silently drops them and a restore cannot return them.
fn is_sidecar_snapshot_filename(name: &str) -> bool {
    name == "hash.metadata"
        || name
            .strip_prefix("hash.metadata.")
            .is_some_and(|digest| {
                !digest.is_empty() && digest.bytes().all(|b| b.is_ascii_hexdigit())
            })
}

fn collect_world_files(
    dir: &Path,
    rel_prefix: &str,
    out: &mut Vec<StagedInput>,
) -> Result<(), NodeBackupError> {
    let mut entries: Vec<_> = fs::read_dir(dir)?.collect::<Result<Vec<_>, _>>()?;
    entries.sort_by_key(fs::DirEntry::file_name);
    for entry in entries {
        let path = entry.path();
        let meta = fs::symlink_metadata(&path)?;
        if meta.file_type().is_symlink() {
            continue;
        }
        let name = entry.file_name().to_string_lossy().into_owned();
        if is_skipped_filename(&name) {
            continue;
        }
        let rel = format!("{rel_prefix}/{name}");
        if !is_safe_bundle_v2_path(&rel) {
            return Err(NodeBackupError::UnsafePath(rel));
        }
        if meta.file_type().is_dir() {
            collect_world_files(&path, &rel, out)?;
        } else if meta.is_file() {
            out.push(StagedInput {
                media_type: media_type_for_path(&rel).to_owned(),
                rel_path: rel,
                source_path: path,
                kind: BackupEntryKind::WorldFile,
            });
        }
    }
    Ok(())
}

struct CollectedBackupInputs {
    inputs: Vec<StagedInput>,
    stores: Vec<String>,
    worlds: Vec<String>,
    instances: Vec<String>,
}

fn collect_backup_inputs(
    data_root: &Path,
    staging_dir: &Path,
) -> Result<CollectedBackupInputs, NodeBackupError> {
    let mut inputs = Vec::new();
    let mut stores = Vec::new();
    let mut worlds = BTreeSet::new();
    let mut instances = Vec::new();

    let mut top_entries: Vec<_> = fs::read_dir(data_root)?.collect::<Result<Vec<_>, _>>()?;
    top_entries.sort_by_key(fs::DirEntry::file_name);

    for entry in top_entries {
        let path = entry.path();
        let meta = fs::symlink_metadata(&path)?;
        if meta.file_type().is_symlink() {
            continue;
        }
        let name = entry.file_name().to_string_lossy().into_owned();
        if is_skipped_filename(&name) {
            continue;
        }
        if meta.is_file() {
            if !is_safe_bundle_v2_path(&name) {
                return Err(NodeBackupError::UnsafePath(name));
            }
            if has_ext_ci(&name, "redb") {
                // Stage consistent snapshot copy and verify redb opens cleanly.
                let staged_copy = staging_dir.join(&name);
                let _ = stream_copy_file(&path, &staged_copy)?;
                let db = Database::open(&staged_copy).map_err(|err| NodeBackupError::Redb {
                    path: path.clone(),
                    detail: err.to_string(),
                })?;
                drop(db);
                if name == DEFAULT_GAME_PERSISTENCE_FILE_NAME {
                    let gp = GamePersistenceStore::open(&staged_copy)?;
                    for inst in gp.list_instances()? {
                        instances.push(inst.instance_id);
                    }
                }
                stores.push(name.clone());
                inputs.push(StagedInput {
                    rel_path: name,
                    source_path: staged_copy,
                    media_type: "application/octet-stream".to_owned(),
                    kind: BackupEntryKind::RedbStore,
                });
            } else if has_ext_ci(&name, "json")
                || has_ext_ci(&name, "jsonl")
                || has_ext_ci(&name, "toml")
                || is_sidecar_snapshot_filename(&name)
            {
                if name == NODE_BACKUP_MANIFEST_ENTRY {
                    continue;
                }
                inputs.push(StagedInput {
                    media_type: media_type_for_path(&name).to_owned(),
                    rel_path: name,
                    source_path: path,
                    kind: BackupEntryKind::NodeMetadata,
                });
            }
        } else if meta.file_type().is_dir() {
            if name == "worlds" {
                let mut world_dirs: Vec<_> = fs::read_dir(&path)?.collect::<Result<Vec<_>, _>>()?;
                world_dirs.sort_by_key(fs::DirEntry::file_name);
                for w_entry in world_dirs {
                    let w_path = w_entry.path();
                    let w_meta = fs::symlink_metadata(&w_path)?;
                    if w_meta.file_type().is_symlink() || !w_meta.file_type().is_dir() {
                        continue;
                    }
                    let w_name = w_entry.file_name().to_string_lossy().into_owned();
                    if is_skipped_filename(&w_name) {
                        continue;
                    }
                    worlds.insert(w_name.clone());
                    collect_world_files(&w_path, &format!("worlds/{w_name}"), &mut inputs)?;
                }
            } else if name == ".iroh-store" {
                let mut sub_entries: Vec<_> =
                    fs::read_dir(&path)?.collect::<Result<Vec<_>, _>>()?;
                sub_entries.sort_by_key(fs::DirEntry::file_name);
                for s_entry in sub_entries {
                    let s_path = s_entry.path();
                    let s_meta = fs::symlink_metadata(&s_path)?;
                    if s_meta.file_type().is_symlink() || !s_meta.is_file() {
                        continue;
                    }
                    let s_name = s_entry.file_name().to_string_lossy().into_owned();
                    if !has_ext_ci(&s_name, "redb") || is_skipped_filename(&s_name) {
                        continue;
                    }
                    let rel = format!(".iroh-store/{s_name}");
                    let staged_copy = staging_dir.join(&rel);
                    let _ = stream_copy_file(&s_path, &staged_copy)?;
                    let db = Database::open(&staged_copy).map_err(|err| NodeBackupError::Redb {
                        path: s_path.clone(),
                        detail: err.to_string(),
                    })?;
                    drop(db);
                    stores.push(rel.clone());
                    inputs.push(StagedInput {
                        rel_path: rel,
                        source_path: staged_copy,
                        media_type: "application/octet-stream".to_owned(),
                        kind: BackupEntryKind::RedbStore,
                    });
                }
            }
        }
    }

    inputs.sort_by(|a, b| a.rel_path.cmp(&b.rel_path));
    stores.sort();
    instances.sort();
    instances.dedup();
    Ok(CollectedBackupInputs {
        inputs,
        stores,
        worlds: worlds.into_iter().collect(),
        instances,
    })
}

/// Create a consistent online whole-node `IDBUNDLE/2` backup archive from
/// `data_root` and atomically publish it to `out_path` (temp file + `fsync` +
/// atomic rename + parent directory `fsync`).
///
/// Optionally emits a `BagIt` v1.0 companion directory when
/// `options.write_bagit_dir` is `Some(...)`.
pub fn create_node_backup(
    data_root: &Path,
    out_path: &Path,
    options: &NodeBackupOptions,
) -> Result<NodeBackupSummary, NodeBackupError> {
    let root_meta = fs::symlink_metadata(data_root)?;
    if root_meta.file_type().is_symlink() || !root_meta.file_type().is_dir() {
        return Err(NodeBackupError::UnsafePath(format!(
            "backup data_root is not a regular directory: {}",
            data_root.display()
        )));
    }

    let out_parent = out_path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    fs::create_dir_all(out_parent)?;

    let pid = std::process::id();
    let nonce = next_nonce();
    let stage_dir = out_parent.join(format!(".backup-stage-{pid}-{nonce}"));
    create_private_staging_dir(&stage_dir)?;
    let _stage_cleanup = DirCleanupGuard::new(stage_dir.clone());

    let CollectedBackupInputs {
        inputs,
        stores,
        worlds,
        instances,
    } = collect_backup_inputs(data_root, &stage_dir)?;

    let backup_id = options.backup_id.clone().unwrap_or_else(|| {
        let mut h = blake3::Hasher::new();
        h.update(b"developing-today/id/node-backup-id/v2\0");
        h.update(options.node_id.as_bytes());
        h.update(&options.created_at_ms.to_le_bytes());
        let short = &h.finalize().to_hex()[..16];
        format!("bkp-{}-{short}", options.created_at_ms)
    });

    let tmp_archive = out_parent.join(format!(".backup-archive-{pid}-{nonce}.tmp"));
    let tmp_file = File::create(&tmp_archive)?;
    let mut writer = IdBundleV2Writer::new(tmp_file)?;

    let mut manifest_entries = Vec::with_capacity(inputs.len());
    let mut total_payload_bytes = 0_u64;

    for input in &inputs {
        let (digest, len) = stream_hash_and_len(&input.source_path)?;
        total_payload_bytes = total_payload_bytes.saturating_add(len);
        let src_file = File::open(&input.source_path)?;
        if let Err(err) = writer.add_entry(&input.rel_path, &input.media_type, len, src_file) {
            let _ = fs::remove_file(&tmp_archive);
            return Err(err.into());
        }
        manifest_entries.push(NodeBackupManifestEntry {
            name: input.rel_path.clone(),
            media_type: input.media_type.clone(),
            length: len,
            blake3: digest,
            kind: input.kind,
        });
    }

    let manifest = NodeBackupManifest::build(
        options.node_id.clone(),
        backup_id.clone(),
        options.created_at_ms,
        stores.clone(),
        worlds.clone(),
        instances.clone(),
        manifest_entries,
    )?;
    let manifest_bytes = serde_json::to_vec_pretty(&manifest)?;
    let manifest_len = manifest_bytes.len() as u64;
    total_payload_bytes = total_payload_bytes.saturating_add(manifest_len);
    if let Err(err) = writer.add_entry(
        NODE_BACKUP_MANIFEST_ENTRY,
        "application/json",
        manifest_len,
        io::Cursor::new(&manifest_bytes),
    ) {
        let _ = fs::remove_file(&tmp_archive);
        return Err(err.into());
    }

    let mut finished_file = match writer.finish() {
        Ok(f) => f,
        Err(err) => {
            let _ = fs::remove_file(&tmp_archive);
            return Err(err.into());
        }
    };
    finished_file.flush()?;
    finished_file.sync_all()?;
    drop(finished_file);

    let archive_bytes = fs::metadata(&tmp_archive)?.len();
    if archive_bytes > options.max_archive_bytes {
        let _ = fs::remove_file(&tmp_archive);
        return Err(NodeBackupError::ArchiveTooLarge {
            actual: archive_bytes,
            limit: options.max_archive_bytes,
        });
    }

    fs::rename(&tmp_archive, out_path)?;
    fsync_dir(out_parent);

    // Self-verify the published archive before returning.
    let verified = verify_node_backup(out_path)?;

    let bagit_report = if let Some(bag_dir) = &options.write_bagit_dir {
        let data_dir = bag_dir.join("data");
        fs::create_dir_all(&data_dir)?;
        let file_name = out_path
            .file_name()
            .and_then(|n| n.to_str())
            .filter(|n| is_safe_bundle_v2_path(n))
            .unwrap_or("node-backup.idb2");
        let _ = stream_copy_file(out_path, &data_dir.join(file_name))?;
        Some(write_bagit_companion(bag_dir)?)
    } else {
        None
    };

    Ok(NodeBackupSummary {
        archive_path: out_path.to_path_buf(),
        backup_id,
        node_id: options.node_id.clone(),
        manifest_digest: verified.manifest.manifest_digest,
        archive_blake3: verified.archive_blake3,
        entry_count: verified.manifest.entries.len() + 1,
        total_payload_bytes,
        archive_bytes,
        stores,
        worlds,
        instances,
        bagit_report,
    })
}

/// Stream-verify an `IDBUNDLE/2` whole-node backup archive and validate its
/// embedded [`NodeBackupManifest`] 1:1 against every verified archive entry.
pub fn verify_node_backup(archive_path: &Path) -> Result<NodeBackupVerification, NodeBackupError> {
    verify_node_backup_bounded(archive_path, DEFAULT_MAX_ARCHIVE_BYTES)
}

fn verify_node_backup_bounded(
    archive_path: &Path,
    max_archive_bytes: u64,
) -> Result<NodeBackupVerification, NodeBackupError> {
    let meta = fs::symlink_metadata(archive_path)?;
    if meta.file_type().is_symlink() || !meta.is_file() {
        return Err(NodeBackupError::UnsafePath(format!(
            "backup archive is not a regular file: {}",
            archive_path.display()
        )));
    }
    let archive_bytes = meta.len();
    if archive_bytes > max_archive_bytes {
        return Err(NodeBackupError::ArchiveTooLarge {
            actual: archive_bytes,
            limit: max_archive_bytes,
        });
    }

    let (archive_blake3, _) = stream_hash_and_len(archive_path)?;
    let file = File::open(archive_path)?;
    let mut reader = IdBundleV2Reader::open_verified(file)?;
    let manifest_bytes =
        reader.read_entry_bounded(NODE_BACKUP_MANIFEST_ENTRY, MAX_MANIFEST_ENTRY_BYTES)?;
    let manifest: NodeBackupManifest = serde_json::from_slice(&manifest_bytes)?;
    manifest.verify_against_reader(&reader)?;

    Ok(NodeBackupVerification {
        archive_path: archive_path.to_path_buf(),
        archive_bytes,
        archive_blake3,
        manifest,
        bagit_report: None,
    })
}

/// Stream-verify both an `IDBUNDLE/2` archive and its `BagIt` v1.0 companion
/// directory fail-closed, requiring the verified `BagIt` payload manifest to
/// bind the exact BLAKE3-256 digest of `archive_path`.
pub fn verify_node_backup_with_bagit(
    archive_path: &Path,
    bagit_dir: &Path,
) -> Result<NodeBackupVerification, NodeBackupError> {
    let mut verification = verify_node_backup(archive_path)?;
    let bagit = verify_bagit_companion(bagit_dir)?;
    let exact_rel = archive_path
        .file_name()
        .and_then(|n| n.to_str())
        .map(|n| format!("data/{n}"));
    if let Some(ref rel) = exact_rel
        && let Some(bag_digest) = bagit.verified_payload_digests.get(rel)
        && bag_digest != &verification.archive_blake3
    {
        return Err(BagItError::DigestMismatch {
            path: rel.clone(),
            expected: verification.archive_blake3,
            actual: bag_digest.clone(),
        }
        .into());
    }
    if !bagit
        .verified_payload_digests
        .values()
        .any(|digest| digest == &verification.archive_blake3)
    {
        let fallback_actual = bagit
            .verified_payload_digests
            .values()
            .next()
            .cloned()
            .unwrap_or_else(|| "missing".to_owned());
        return Err(BagItError::DigestMismatch {
            path: exact_rel.unwrap_or_else(|| archive_path.display().to_string()),
            expected: verification.archive_blake3,
            actual: fallback_actual,
        }
        .into());
    }
    verification.bagit_report = Some(bagit);
    Ok(verification)
}

/// Fail-closed atomic streaming restore of a verified `IDBUNDLE/2` node backup
/// into `target_root`.
///
/// Guarantees that `target_root` remains **100% untouched** if the archive is
/// corrupt, tampered, truncated, contains unsafe paths/symlinks, has a
/// manifest mismatch, or contains any unopenable `.redb` store or malformed
/// journal.
pub fn restore_node_backup(
    archive_path: &Path,
    target_root: &Path,
    options: &NodeRestoreOptions,
) -> Result<NodeRestoreSummary, NodeBackupError> {
    // Step 1: Verify archive & manifest completely BEFORE creating any files.
    let verification = verify_node_backup_bounded(archive_path, options.max_archive_bytes)?;

    let target_exists = match fs::symlink_metadata(target_root) {
        Ok(meta) => {
            if meta.file_type().is_symlink() || !meta.file_type().is_dir() {
                return Err(NodeBackupError::UnsafePath(format!(
                    "restore target is not a regular directory: {}",
                    target_root.display()
                )));
            }
            let is_non_empty = fs::read_dir(target_root)?.next().is_some();
            if is_non_empty && !options.allow_overwrite {
                return Err(NodeBackupError::TargetNotEmpty(target_root.to_path_buf()));
            }
            true
        }
        Err(err) if err.kind() == io::ErrorKind::NotFound => false,
        Err(err) => return Err(err.into()),
    };

    let target_parent = target_root
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    fs::create_dir_all(target_parent)?;

    let pid = std::process::id();
    let nonce = next_nonce();
    let staging_dir = target_parent.join(format!(".restore-staging-{pid}-{nonce}"));
    create_private_staging_dir(&staging_dir)?;
    let mut cleanup = DirCleanupGuard::new(staging_dir.clone());

    // Step 2: Stream-extract every payload entry in 64 KiB chunks (re-hashing BLAKE3!).
    let file = File::open(archive_path)?;
    let mut reader = IdBundleV2Reader::open_verified(file)?;
    verification.manifest.verify_against_reader(&reader)?;
    let mut restored_entries = 0_usize;
    let mut restored_bytes = 0_u64;
    let mut redb_paths = Vec::new();
    let mut journal_paths = Vec::new();

    for entry in &verification.manifest.entries {
        if !is_safe_bundle_v2_path(&entry.name) {
            return Err(NodeBackupError::UnsafePath(entry.name.clone()));
        }
        if Path::new(&entry.name)
            .components()
            .any(|c| !matches!(c, Component::Normal(_)))
        {
            return Err(NodeBackupError::UnsafePath(entry.name.clone()));
        }
        let dest = staging_dir.join(&entry.name);
        if let Some(parent) = dest.parent() {
            fs::create_dir_all(parent)?;
        }
        let mut out_file = File::create(&dest)?;
        let verified_meta = reader.extract_entry_to(&entry.name, &mut out_file)?;
        out_file.flush()?;
        out_file.sync_all()?;
        drop(out_file);

        if verified_meta.blake3 != entry.blake3 || verified_meta.length != entry.length {
            return Err(IdBundleError::EntryDigestMismatch {
                name: entry.name.clone(),
                expected: entry.blake3.clone(),
                actual: verified_meta.blake3,
            }
            .into());
        }
        restored_entries += 1;
        restored_bytes = restored_bytes.saturating_add(verified_meta.length);

        if has_ext_ci(&entry.name, "redb") {
            redb_paths.push((entry.name.clone(), dest));
        } else if entry.name.ends_with("journal.jsonl") || entry.name.ends_with("directory.jsonl") {
            journal_paths.push((entry.name.clone(), dest));
        }
    }

    // Step 3: Verify EVERY restored `.redb` store and world journal BEFORE atomic swap!
    let mut stores_verified = 0_usize;
    let mut pinned_instances_demoted_to_autosaved = 0_usize;

    for (rel_name, redb_path) in &redb_paths {
        let db = Database::open(redb_path).map_err(|err| NodeBackupError::Redb {
            path: redb_path.clone(),
            detail: err.to_string(),
        })?;
        drop(db);
        if rel_name == DEFAULT_GAME_PERSISTENCE_FILE_NAME {
            let gp = GamePersistenceStore::open(redb_path)?;
            let instances = gp.list_instances()?;
            // Verify every stored blob in GamePersistenceStore passes BLAKE3 check.
            let _ = gp.export_snapshot()?;
            if options.no_auto_pin {
                for inst in instances {
                    if inst.policy.is_pinned_permanent() {
                        let _ = gp.transition_policy(
                            &inst.instance_id,
                            InstancePersistencePolicy::default_autosaved(),
                            "restore-host-sovereignty:no-auto-pin",
                            [0x01_u8; 32],
                            true,
                            options.restore_mono_ms,
                        )?;
                        pinned_instances_demoted_to_autosaved += 1;
                    }
                }
            }
        }
        stores_verified += 1;
    }

    for (rel_name, journal_path) in &journal_paths {
        let bytes = fs::read(journal_path)?;
        let text = std::str::from_utf8(&bytes).map_err(|err| NodeBackupError::CorruptJournal {
            path: rel_name.clone(),
            detail: format!("invalid UTF-8: {err}"),
        })?;
        for (line_no, line) in text.lines().enumerate() {
            if line.trim().is_empty() {
                continue;
            }
            if serde_json::from_str::<serde_json::Value>(line).is_err() {
                return Err(NodeBackupError::CorruptJournal {
                    path: rel_name.clone(),
                    detail: format!("invalid JSONL at line {}", line_no + 1),
                });
            }
        }
    }

    // Step 4: Atomic swap into `target_root` (rolling back if swap fails).
    if target_exists {
        let backup_old = target_parent.join(format!(".restore-backup-{pid}-{nonce}"));
        fs::rename(target_root, &backup_old)?;
        if let Err(err) = fs::rename(&staging_dir, target_root) {
            let _ = fs::rename(&backup_old, target_root);
            return Err(err.into());
        }
        cleanup.disarm();
        let _ = fs::remove_dir_all(&backup_old);
    } else {
        fs::rename(&staging_dir, target_root)?;
        cleanup.disarm();
    }
    fsync_dir(target_parent);

    Ok(NodeRestoreSummary {
        target_root: target_root.to_path_buf(),
        backup_id: verification.manifest.backup_id,
        node_id: verification.manifest.node_id,
        manifest_digest: verification.manifest.manifest_digest,
        restored_entries,
        restored_bytes,
        stores_verified,
        pinned_instances_demoted_to_autosaved,
    })
}

fn create_private_staging_dir(path: &Path) -> io::Result<()> {
    let mut builder = fs::DirBuilder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt as _;
        builder.mode(0o700);
    }
    builder.create(path)
}
