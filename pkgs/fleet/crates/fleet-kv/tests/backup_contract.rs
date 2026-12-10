#![allow(clippy::unwrap_used, clippy::expect_used)]

use fleet_kv::backup::{BackupError, files_dir, inspect};
use std::path::Path;

#[test]
fn backup_files_dir_errors_and_missing_snapshot() {
    let dir = files_dir(Path::new("/tmp/snap-sample"));
    assert!(dir.starts_with(Path::new("/tmp/snap-sample")));

    let err = BackupError::UnknownSchemaVersion(999);
    assert!(!err.code().is_empty());
    assert!(!err.to_string().is_empty());

    let missing = std::env::temp_dir().join(format!(
        "fleet_kv_missing_snap_{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&missing);
    assert!(inspect(&missing).is_err());
}
