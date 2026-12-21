//! Atomic file creation & crash-safe writes (#25399).
//!
//! Replaces check-then-create patterns (`Path::exists()` followed by
//! `File::create`, a TOCTOU race that also silently truncates) with
//! `OpenOptions::create_new(true)`, and standardises the durable
//! write sequence for state files:
//!
//! 1. write the payload to a fresh temp file in the SAME directory
//!    (`create_new`, so a stale temp can never be clobbered either),
//! 2. `sync_all` the temp file (data + metadata on stable storage),
//! 3. `rename` over the target (atomic on POSIX within one fs),
//! 4. `sync_all` the parent directory so the rename itself survives
//!    a crash.
//!
//! std-only; no external crates.

use std::fs::{File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

/// Create a brand-new file for writing, failing with
/// [`io::ErrorKind::AlreadyExists`] if `path` already exists.
/// Never truncates an existing file (unlike `File::create`).
pub fn create_new_file(path: &Path) -> io::Result<File> {
    OpenOptions::new().write(true).create_new(true).open(path)
}

/// Write `bytes` to a brand-new file at `path` and `sync_all` it
/// before returning. Fails with `AlreadyExists` if `path` exists —
/// the existing file's contents are left untouched.
pub fn write_new(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let mut f = create_new_file(path)?;
    f.write_all(bytes)?;
    f.sync_all()
}

/// `sync_all` a directory so a creation/rename inside it is durable.
/// On platforms where directories cannot be opened/synced this is a
/// no-op Ok (the file-level syncs still apply).
pub fn sync_dir(dir: &Path) -> io::Result<()> {
    match File::open(dir) {
        Ok(d) => d.sync_all(),
        Err(_) => Ok(()),
    }
}

/// The temp path `write_atomic` will use for `target`: same
/// directory, hidden name unique to this process + call.
pub fn temp_path_for(target: &Path) -> PathBuf {
    let n = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
    let name = target
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "file".to_string());
    let tmp_name = format!(".{name}.tmp-{}-{n}", std::process::id());
    match target.parent() {
        Some(p) => p.join(tmp_name),
        None => PathBuf::from(tmp_name),
    }
}

/// Atomically replace (or create) `path` with `bytes`, crash-safely:
/// temp file in the same directory -> write -> `sync_all` ->
/// `rename` -> parent-dir `sync_all`. On any failure before the
/// rename, the temp file is removed and the target is untouched.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let tmp = temp_path_for(path);
    let result = (|| -> io::Result<()> {
        let mut f = create_new_file(&tmp)?;
        f.write_all(bytes)?;
        f.sync_all()?;
        drop(f);
        std::fs::rename(&tmp, path)?;
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                sync_dir(parent)?;
            }
        }
        Ok(())
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn unique_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "atomic-write-{tag}-{}-{}",
            std::process::id(),
            TEMP_COUNTER.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn create_new_fails_on_existing_and_never_truncates() {
        let dir = unique_dir("create-new");
        let p = dir.join("state.bin");
        write_new(&p, b"original").unwrap();
        let err = create_new_file(&p).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::AlreadyExists);
        let err = write_new(&p, b"overwrite").unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::AlreadyExists);
        assert_eq!(fs::read(&p).unwrap(), b"original");
        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn write_atomic_creates_then_replaces() {
        let dir = unique_dir("atomic");
        let p = dir.join("state.bin");
        write_atomic(&p, b"v1").unwrap();
        assert_eq!(fs::read(&p).unwrap(), b"v1");
        write_atomic(&p, b"v2-longer-payload").unwrap();
        assert_eq!(fs::read(&p).unwrap(), b"v2-longer-payload");
        // No temp residue remains after a successful write.
        let leftovers: Vec<_> = fs::read_dir(&dir)
            .unwrap()
            .filter_map(|e| e.ok())
            .filter(|e| e.file_name().to_string_lossy().contains(".tmp-"))
            .collect();
        assert!(leftovers.is_empty(), "temp residue: {leftovers:?}");
        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn write_atomic_into_missing_parent_fails_without_creating() {
        let dir = unique_dir("missing-parent");
        let p = dir.join("nope").join("state.bin");
        assert!(write_atomic(&p, b"x").is_err());
        assert!(!p.exists());
        fs::remove_dir_all(&dir).ok();
    }
}
