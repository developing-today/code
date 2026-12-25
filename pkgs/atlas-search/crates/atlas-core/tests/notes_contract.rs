//! Contract tests for `atlas_core::notes`.

use std::fs;
use std::time::{SystemTime, UNIX_EPOCH};

use atlas_core::notes::{ZETTELKASTEN_UNIT, scan_note_files};

#[test]
fn zettelkasten_unit_and_empty_scan() {
    assert_eq!(ZETTELKASTEN_UNIT, "zettelkasten");

    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!(
        "atlas-notes-contract-{}-{nanos}",
        std::process::id()
    ));
    fs::create_dir_all(&dir).expect("create temp dir");

    let notes = scan_note_files(&dir).expect("empty dir scan succeeds");
    assert!(notes.is_empty());

    let _ = fs::remove_dir_all(&dir);
}
