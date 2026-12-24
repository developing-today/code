//! Contract tests for `atlas_core::opencode`.

use std::fs;
use std::time::{SystemTime, UNIX_EPOCH};

use atlas_core::opencode::{ms_iso, parse_opencode_storage};

#[test]
fn ms_iso_formats_epoch_and_empty_storage_succeeds() {
    assert_eq!(ms_iso(0), "1970-01-01T00:00:00+00:00");

    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!(
        "atlas-opencode-contract-{}-{nanos}",
        std::process::id()
    ));
    fs::create_dir_all(&dir).expect("create temp dir");

    let sessions = parse_opencode_storage(&dir).expect("empty storage must succeed");
    assert!(sessions.is_empty());

    let _ = fs::remove_dir_all(&dir);
}
