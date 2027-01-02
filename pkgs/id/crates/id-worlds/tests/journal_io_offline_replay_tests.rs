//! Defensive offline-replay verification tests for `id_worlds::world_store::journal_io`.
//!
//! Covers `FileJournal` and `world_bound_to_partition` invariants:
//! - jurisdiction label validation before creating any files,
//! - sidecar binding checks (version, world_id, jurisdiction, plain-file check, malformed JSON),
//! - cross-partition and unscoped reopen refusal,
//! - symlink rejection on Unix,
//! - exclusive journal-lock enforcement until handle drop.

use std::fs;

use id_worlds::world::JournalAckMode;
use id_worlds::world_store::{FileJournal, JOURNAL_ACK_BATCH_SIZE, world_bound_to_partition};
use tempfile::tempdir;

#[test]
fn open_in_partition_rejects_invalid_jurisdiction_labels() -> Result<(), Box<dyn std::error::Error>>
{
    let dir = tempdir()?;
    let path = dir.path().join("journal.jsonl");
    let too_long = "a".repeat(64);
    let invalid_labels = ["", "EU", "eu_west", "eu/west", "eu west", too_long.as_str()];

    for label in invalid_labels {
        assert!(FileJournal::open_in_partition(&path, "w", label, JournalAckMode::Sync).is_err());
    }
    assert!(!path.exists());
    assert_eq!(JOURNAL_ACK_BATCH_SIZE, 64);
    Ok(())
}

#[test]
fn world_bound_to_partition_checks_sidecar_and_plain_file_invariants()
-> Result<(), Box<dyn std::error::Error>> {
    let dir = tempdir()?;
    let path = dir.path().join("journal.jsonl");
    let sidecar = dir.path().join("journal.jsonl.partition.json");

    assert!(!world_bound_to_partition(dir.path(), "w", "eu"));

    let (journal, _entries) =
        FileJournal::open_in_partition(&path, "w", "eu", JournalAckMode::Sync)?;
    drop(journal);

    assert!(world_bound_to_partition(dir.path(), "w", "eu"));
    assert!(!world_bound_to_partition(dir.path(), "w", "us"));
    assert!(!world_bound_to_partition(dir.path(), "other", "eu"));

    // Overwrite sidecar with wrong version.
    fs::write(
        &sidecar,
        r#"{"version":2,"world_id":"w","jurisdiction":"eu"}"#,
    )?;
    assert!(!world_bound_to_partition(dir.path(), "w", "eu"));

    // Overwrite sidecar with malformed JSON.
    fs::write(&sidecar, b"{not json")?;
    assert!(!world_bound_to_partition(dir.path(), "w", "eu"));
    Ok(())
}

#[test]
fn open_in_partition_refuses_cross_partition_and_unscoped_reopen()
-> Result<(), Box<dyn std::error::Error>> {
    let dir = tempdir()?;
    let path = dir.path().join("journal.jsonl");

    let (journal, _entries) =
        FileJournal::open_in_partition(&path, "w", "eu", JournalAckMode::Sync)?;
    drop(journal);

    assert!(FileJournal::open_in_partition(&path, "w", "us", JournalAckMode::Sync).is_err());
    assert!(FileJournal::open_in_partition(&path, "other", "eu", JournalAckMode::Sync).is_err());
    assert!(FileJournal::open(&path, "w").is_err());

    let (reopened, _entries) =
        FileJournal::open_in_partition(&path, "w", "eu", JournalAckMode::Sync)?;
    assert_eq!(reopened.ack_mode(), JournalAckMode::Sync);
    assert_eq!(reopened.unsynced_appends(), 0);
    Ok(())
}

#[cfg(unix)]
#[test]
fn open_rejects_symlink_journal_path() -> Result<(), Box<dyn std::error::Error>> {
    let dir = tempdir()?;
    let target = dir.path().join("real.jsonl");
    let alias = dir.path().join("journal.jsonl");

    let (journal, _entries) = FileJournal::open(&target, "w")?;
    drop(journal);

    std::os::unix::fs::symlink(&target, &alias)?;
    assert!(FileJournal::open(&alias, "w").is_err());
    assert!(!world_bound_to_partition(dir.path(), "w", "eu"));
    Ok(())
}

#[test]
fn open_enforces_exclusive_lock_until_handle_drop() -> Result<(), Box<dyn std::error::Error>> {
    let dir = tempdir()?;
    let path = dir.path().join("journal.jsonl");

    let (first, _entries) = FileJournal::open(&path, "w")?;
    assert!(FileJournal::open(&path, "w").is_err());
    drop(first);

    let (second, _entries) = FileJournal::open(&path, "w")?;
    assert_eq!(second.unsynced_appends(), 0);
    Ok(())
}
