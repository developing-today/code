//! Integration contract tests for `id_worlds::world_store` (Batch 78, Refs #10192).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use id_worlds::world::JournalEntry;
use id_worlds::world_store::{
    FileJournal, JOURNAL_ACK_BATCH_SIZE, MAX_JOURNAL_BYTES, ModuleDir, world_bound_to_partition,
};
use tempfile::tempdir;

#[test]
fn module_dir_save_load_and_tamper_detection() {
    assert_eq!(MAX_JOURNAL_BYTES, 64 * 1024 * 1024);
    assert_eq!(JOURNAL_ACK_BATCH_SIZE, 64);

    let dir = tempdir().unwrap();
    let modules = ModuleDir::new(dir.path().join("mods"));
    let wasm = b"\x00asm\x01\x00\x00\x00batch78";

    let hash = modules.save(wasm).unwrap();
    assert_eq!(hash.len(), 64);
    // Saving identical bytes is idempotent.
    assert_eq!(modules.save(wasm).unwrap(), hash);
    assert_eq!(modules.load(&hash).unwrap(), wasm);

    // Invalid hash format is rejected.
    assert!(modules.load("not-a-64-hex-hash").is_err());

    // Tampering with stored file bytes triggers hash mismatch error.
    let stored_path = dir.path().join("mods").join(format!("{hash}.wasm"));
    std::fs::write(&stored_path, b"corrupted").unwrap();
    assert!(modules.load(&hash).is_err());
}

#[test]
fn file_journal_open_and_partition_binding_check() {
    let dir = tempdir().unwrap();
    assert!(!world_bound_to_partition(dir.path(), "w-b78", "us"));

    let journal_path = dir.path().join("w-b78.journal");
    let (journal, entries) = FileJournal::open(&journal_path, "w-b78").unwrap();
    assert_eq!(entries.len(), 1);
    assert!(
        matches!(&entries[0], JournalEntry::Created { world_id, .. } if world_id == "w-b78")
    );
    assert_eq!(journal.unsynced_appends(), 0);
}
