//! Defensive offline-replay verification tests for `id_bevy_presenter::journal_store`.
//!
//! Covers `JournalStore::create`, `JournalStore::open`, and header/tail validation:
//! - rejection of empty files and torn headers without trailing newline,
//! - rejection of format-1 headers with a checkpoint marker and format-2 without one,
//! - rejection of unknown header fields (`#[serde(deny_unknown_fields)]`) and bad format numbers,
//! - rejection of format-2 journals whose checkpoint position is absent,
//! - recovery (truncation) of a torn trailing append after a valid header,
//! - refusal to overwrite an existing file on `create` and empty-store head invariants.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use id_bevy_presenter::journal_store::{JOURNAL_FORMAT, JournalStore, StoreError};

static NEXT_ID: AtomicU64 = AtomicU64::new(0);

struct TempJournal {
    path: PathBuf,
}

impl TempJournal {
    fn new(name: &str) -> Self {
        let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
        let pid = std::process::id();
        let path = std::env::temp_dir().join(format!(
            "id_bevy_journal_offline_replay_{pid}_{id}_{name}.jsonl"
        ));
        Self { path }
    }

    fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for TempJournal {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
    }
}

#[test]
fn open_rejects_empty_file_and_torn_header() -> Result<(), Box<dyn std::error::Error>> {
    let empty = TempJournal::new("empty");
    fs::write(empty.path(), b"")?;
    assert!(matches!(
        JournalStore::open(empty.path()),
        Err(StoreError::Corrupt { line: 1, .. })
    ));

    let torn_header = TempJournal::new("torn_header");
    fs::write(torn_header.path(), r#"{"id_bevy_journal":1}"#)?;
    assert!(matches!(
        JournalStore::open(torn_header.path()),
        Err(StoreError::Corrupt { line: 1, .. })
    ));
    Ok(())
}

#[test]
fn open_rejects_invalid_checkpoint_markers_for_formats_1_and_2()
-> Result<(), Box<dyn std::error::Error>> {
    let f1_with_cp = TempJournal::new("f1_with_cp");
    fs::write(
        f1_with_cp.path(),
        format!("{{\"id_bevy_journal\":{JOURNAL_FORMAT},\"checkpoint_position\":1}}\n"),
    )?;
    assert!(matches!(
        JournalStore::open(f1_with_cp.path()),
        Err(StoreError::Corrupt { line: 1, .. })
    ));

    let f2_without_cp = TempJournal::new("f2_without_cp");
    fs::write(f2_without_cp.path(), "{\"id_bevy_journal\":2}\n")?;
    assert!(matches!(
        JournalStore::open(f2_without_cp.path()),
        Err(StoreError::Corrupt { line: 1, .. })
    ));
    Ok(())
}

#[test]
fn open_rejects_unknown_header_field_and_unsupported_format()
-> Result<(), Box<dyn std::error::Error>> {
    let unknown_field = TempJournal::new("unknown_field");
    fs::write(
        unknown_field.path(),
        "{\"id_bevy_journal\":1,\"extra\":true}\n",
    )?;
    assert!(matches!(
        JournalStore::open(unknown_field.path()),
        Err(StoreError::Corrupt { line: 1, .. })
    ));

    let bad_format = TempJournal::new("bad_format");
    fs::write(bad_format.path(), "{\"id_bevy_journal\":99}\n")?;
    assert!(matches!(
        JournalStore::open(bad_format.path()),
        Err(StoreError::Corrupt { line: 1, .. })
    ));
    Ok(())
}

#[test]
fn open_rejects_format_2_missing_checkpoint_position()
-> Result<(), Box<dyn std::error::Error>> {
    let missing_cp = TempJournal::new("missing_cp");
    fs::write(
        missing_cp.path(),
        "{\"id_bevy_journal\":2,\"checkpoint_position\":5}\n",
    )?;
    assert!(matches!(
        JournalStore::open(missing_cp.path()),
        Err(StoreError::Corrupt { line: 1, .. })
    ));
    Ok(())
}

#[test]
fn open_truncates_torn_tail_line_after_valid_header()
-> Result<(), Box<dyn std::error::Error>> {
    let torn_tail = TempJournal::new("torn_tail");
    let header = "{\"id_bevy_journal\":1}\n";
    let partial = "{\"position\":1,\"deltas\":[";
    fs::write(torn_tail.path(), format!("{header}{partial}"))?;

    let store = JournalStore::open(torn_tail.path())?;
    assert_eq!(store.head(), None);
    assert!(store.batches().is_empty());
    store.close()?;

    let after = fs::read_to_string(torn_tail.path())?;
    assert_eq!(after, header);
    Ok(())
}

#[test]
fn create_refuses_overwrite_and_empty_store_reports_none_head()
-> Result<(), Box<dyn std::error::Error>> {
    let fresh = TempJournal::new("fresh");
    let store = JournalStore::create(fresh.path())?;
    assert_eq!(store.head(), None);
    assert_eq!(store.durable_head(), None);
    assert!(store.durable_batches().is_empty());
    store.close()?;

    assert!(matches!(
        JournalStore::create(fresh.path()),
        Err(StoreError::Io { .. })
    ));
    Ok(())
}
