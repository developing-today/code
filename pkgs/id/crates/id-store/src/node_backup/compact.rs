//! Real `redb::Database::compact()` compaction for single `.redb` files and
//! whole-node store directories (`#22035`).

use std::fs;
use std::path::{Path, PathBuf};

use redb::{CompactionMode, Database};
use serde::{Deserialize, Serialize};

use super::archive::NodeBackupError;

/// Exact before/after byte accounting for one compacted `.redb` file.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RedbCompactionReport {
    /// Path to the compacted `.redb` file.
    pub path: PathBuf,
    /// File length in bytes before calling `redb::Database::compact()`.
    pub before_bytes: u64,
    /// File length in bytes after compaction completed.
    pub after_bytes: u64,
    /// Reclaimed bytes (`before_bytes.saturating_sub(after_bytes)`).
    pub bytes_reclaimed: u64,
    /// Whether `redb::Database::compact()` performed physical page compaction.
    pub compacted: bool,
}

/// Aggregate compaction report across all `.redb` stores in a node data root.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NodeCompactionReport {
    /// Node data root directory scanned.
    pub data_root: PathBuf,
    /// Per-store compaction reports in deterministic sorted path order.
    pub stores: Vec<RedbCompactionReport>,
    /// Total bytes across all compacted stores before compaction.
    pub total_before_bytes: u64,
    /// Total bytes across all compacted stores after compaction.
    pub total_after_bytes: u64,
    /// Total bytes reclaimed across all stores.
    pub total_reclaimed_bytes: u64,
}

/// Compact a single `.redb` database file in place using
/// [`redb::Database::compact`] and report exact before/after byte counts.
///
/// Rejects symlinks and non-regular files fail-closed.
pub fn compact_redb_file(path: &Path) -> Result<RedbCompactionReport, NodeBackupError> {
    let meta = fs::symlink_metadata(path)?;
    if meta.file_type().is_symlink() || !meta.is_file() {
        return Err(NodeBackupError::UnsafePath(format!(
            "refusing to compact non-regular or symlink path: {}",
            path.display()
        )));
    }
    let before_bytes = meta.len();

    let mut db = Database::open(path).map_err(|err| NodeBackupError::Redb {
        path: path.to_path_buf(),
        detail: err.to_string(),
    })?;
    let compacted = db
        .compact(CompactionMode::Maximum)
        .map_err(|err| NodeBackupError::Redb {
            path: path.to_path_buf(),
            detail: err.to_string(),
        })?;
    drop(db);

    let after_bytes = fs::metadata(path)?.len();
    let bytes_reclaimed = before_bytes.saturating_sub(after_bytes);

    Ok(RedbCompactionReport {
        path: path.to_path_buf(),
        before_bytes,
        after_bytes,
        bytes_reclaimed,
        compacted,
    })
}

/// Discover and compact all `.redb` database files under `data_root`
/// (top-level and `.iroh-store/` if present, skipping symlinks).
pub fn compact_node_redb_stores(data_root: &Path) -> Result<NodeCompactionReport, NodeBackupError> {
    let meta = fs::symlink_metadata(data_root)?;
    if meta.file_type().is_symlink() || !meta.file_type().is_dir() {
        return Err(NodeBackupError::UnsafePath(format!(
            "data root is not a regular directory: {}",
            data_root.display()
        )));
    }

    let mut candidates = Vec::new();
    collect_redb_in_dir(data_root, &mut candidates)?;
    let iroh_dir = data_root.join(".iroh-store");
    if let Ok(imeta) = fs::symlink_metadata(&iroh_dir)
        && !imeta.file_type().is_symlink()
        && imeta.file_type().is_dir()
    {
        collect_redb_in_dir(&iroh_dir, &mut candidates)?;
    }
    candidates.sort();
    candidates.dedup();

    let mut stores = Vec::with_capacity(candidates.len());
    let mut total_before_bytes = 0_u64;
    let mut total_after_bytes = 0_u64;
    let mut total_reclaimed_bytes = 0_u64;

    for path in candidates {
        let report = compact_redb_file(&path)?;
        total_before_bytes = total_before_bytes.saturating_add(report.before_bytes);
        total_after_bytes = total_after_bytes.saturating_add(report.after_bytes);
        total_reclaimed_bytes = total_reclaimed_bytes.saturating_add(report.bytes_reclaimed);
        stores.push(report);
    }

    Ok(NodeCompactionReport {
        data_root: data_root.to_path_buf(),
        stores,
        total_before_bytes,
        total_after_bytes,
        total_reclaimed_bytes,
    })
}

fn collect_redb_in_dir(dir: &Path, out: &mut Vec<PathBuf>) -> Result<(), NodeBackupError> {
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        let meta = fs::symlink_metadata(&path)?;
        if meta.file_type().is_symlink() || !meta.is_file() {
            continue;
        }
        let is_redb = path
            .extension()
            .and_then(|ext| ext.to_str())
            .is_some_and(|ext| ext.eq_ignore_ascii_case("redb"));
        if is_redb {
            out.push(path);
        }
    }
    Ok(())
}
