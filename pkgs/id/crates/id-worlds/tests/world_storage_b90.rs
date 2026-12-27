#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::fs;

use id_worlds::world_storage::{
    JOURNAL_FILE, MODULES_DIR, StorageError, WalkLimits, inventory,
};

#[test]
fn inventory_classifies_journal_modules_and_other_files() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join(JOURNAL_FILE), b"{\"entry\":1}\n").unwrap();
    let mods = dir.path().join(MODULES_DIR);
    fs::create_dir(&mods).unwrap();
    // Module classification now requires a 64-hex content-hash filename
    // (`classify`, src/world_storage.rs); a plain `a.wasm` counts as other.
    fs::write(mods.join(format!("{}.wasm", "a".repeat(64))), b"12345678").unwrap();
    fs::write(dir.path().join("notes.txt"), b"hello").unwrap();

    let inv = inventory(dir.path(), WalkLimits::default()).unwrap();
    assert_eq!(inv.journal.files, 1);
    assert_eq!(inv.journal.bytes, 12);
    assert_eq!(inv.modules.files, 1);
    assert_eq!(inv.modules.bytes, 8);
    assert_eq!(inv.other.files, 1);
    assert_eq!(inv.other.bytes, 5);
    assert_eq!(inv.total_bytes, 25);
    // `exact` is always false by design: a walk is a point-in-time
    // observation that may race with writes (src/world_storage.rs,
    // `StorageInventory::exact` doc).
    assert!(!inv.exact);
    assert!(!inv.truncated);
}

#[test]
fn inventory_reports_not_found_and_not_a_directory() {
    let dir = tempfile::tempdir().unwrap();
    let missing = dir.path().join("does-not-exist");
    assert!(matches!(
        inventory(&missing, WalkLimits::default()).unwrap_err(),
        StorageError::NotFound(_)
    ));

    let file = dir.path().join("plain.txt");
    fs::write(&file, b"abc").unwrap();
    assert!(matches!(
        inventory(&file, WalkLimits::default()).unwrap_err(),
        StorageError::NotADirectory(_)
    ));
}

#[test]
fn inventory_truncates_when_max_entries_is_exceeded() {
    let dir = tempfile::tempdir().unwrap();
    for i in 0..5 {
        fs::write(dir.path().join(format!("f{i}.txt")), b"abcd").unwrap();
    }

    let inv = inventory(
        dir.path(),
        WalkLimits {
            max_entries: 2,
            max_depth: 8,
        },
    )
    .unwrap();
    assert!(inv.truncated);
    assert!(!inv.exact);
}
