//! Property-based audit tests for `id_worlds::world_store::journal_io`
//! (Run 123035, Refs #20785).
//!
//! Exercises public, ungated APIs re-exported through `id_worlds::world_store`:
//! 1. `world_bound_to_partition` exact-match, mismatch, missing-file,
//!    malformed-JSON, wrong-version, and unknown-field rejection.
//! 2. `FileJournal::open_in_partition` jurisdiction label syntax validation
//!    (accepting `1..=63` lowercase ASCII / digit / `-`; rejecting empty,
//!    overlong, uppercase, underscore, slash, and whitespace labels without
//!    creating `journal.jsonl`).
//! 3. Refusal of legacy unassigned journals and mismatched `(world_id,
//!    jurisdiction)` reopen attempts.
//! 4. Exclusive sibling-file lock enforcement (`FileJournal` rejects concurrent
//!    second open, allows reopen after drop).
//! 5. `JOURNAL_ACK_BATCH_SIZE` bound and `FileJournal::open_with_max_bytes`
//!    read-existing-over-cap contract.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use id_worlds::world::{JournalAckMode, JournalEntry};
use id_worlds::world_store::{FileJournal, JOURNAL_ACK_BATCH_SIZE, world_bound_to_partition};
use proptest::prelude::*;

static TEMP_SEQ: AtomicU64 = AtomicU64::new(0);

#[derive(Debug)]
struct TempRoot {
    path: PathBuf,
}

impl TempRoot {
    fn new(tag: &str) -> Result<Self, std::io::Error> {
        let seq = TEMP_SEQ.fetch_add(1, Ordering::Relaxed);
        let pid = std::process::id();
        let path = std::env::temp_dir().join(format!("id-worlds-jio-123035-{tag}-{pid}-{seq}"));
        fs::create_dir_all(&path)?;
        Ok(Self { path })
    }

    fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for TempRoot {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

fn valid_label() -> impl Strategy<Value = String> {
    "[a-z0-9-]{1,63}"
}

fn valid_world_id() -> impl Strategy<Value = String> {
    "[a-z0-9_-]{1,24}"
}

fn invalid_label() -> impl Strategy<Value = String> {
    prop_oneof![
        Just(String::new()),
        "[a-z0-9-]{64,72}",
        "[A-Z]{1,12}",
        Just("us_east".to_owned()),
        Just("eu/west".to_owned()),
        Just("us east".to_owned()),
        Just("eu.central".to_owned()),
    ]
}

proptest! {
    #[test]
    fn world_bound_to_partition_matches_exact_binding_only(
        world_id in valid_world_id(),
        jurisdiction in valid_label(),
        wrong_suffix in "[a-z0-9]{1,4}",
    ) {
        let Ok(root) = TempRoot::new("exact") else {
            return Err(TestCaseError::fail("failed to create temp root"));
        };
        let journal_path = root.path().join("journal.jsonl");
        let Ok((journal, entries)) = FileJournal::open_in_partition(
            &journal_path,
            &world_id,
            &jurisdiction,
            JournalAckMode::Sync,
        ) else {
            return Err(TestCaseError::fail("open_in_partition unexpectedly failed"));
        };
        prop_assert!(!entries.is_empty());
        // Bind first: `prop_assert!` stringifies its condition into a format
        // string, so struct-pattern braces cannot appear inside it directly.
        let created_for_world = matches!(
            entries.first(),
            Some(JournalEntry::Created { world_id: w, .. }) if w == &world_id
        );
        prop_assert!(created_for_world);
        drop(journal);

        prop_assert!(world_bound_to_partition(root.path(), &world_id, &jurisdiction));

        let other_world = format!("{world_id}-{wrong_suffix}");
        let other_jurisdiction = format!("x{wrong_suffix}");
        prop_assert!(!world_bound_to_partition(root.path(), &other_world, &jurisdiction));
        if other_jurisdiction != jurisdiction {
            prop_assert!(!world_bound_to_partition(root.path(), &world_id, &other_jurisdiction));
        }
    }

    #[test]
    fn open_in_partition_rejects_invalid_jurisdiction_without_creating_journal(
        world_id in valid_world_id(),
        bad_label in invalid_label(),
    ) {
        let Ok(root) = TempRoot::new("badlabel") else {
            return Err(TestCaseError::fail("failed to create temp root"));
        };
        let journal_path = root.path().join("journal.jsonl");
        let res = FileJournal::open_in_partition(
            &journal_path,
            &world_id,
            &bad_label,
            JournalAckMode::Sync,
        );
        prop_assert!(res.is_err());
        if let Err(err) = res {
            prop_assert!(err.to_string().contains("world partition unavailable"));
        }
        prop_assert!(!journal_path.exists());
    }

    #[test]
    fn open_in_partition_refuses_mismatched_reopen_and_legacy_journals(
        world_id in valid_world_id(),
        jurisdiction in valid_label(),
        other_tag in "[a-z0-9]{1,4}",
    ) {
        let Ok(root_bound) = TempRoot::new("mismatch") else {
            return Err(TestCaseError::fail("failed to create temp root"));
        };
        let bound_path = root_bound.path().join("journal.jsonl");
        let opened = FileJournal::open_in_partition(
            &bound_path,
            &world_id,
            &jurisdiction,
            JournalAckMode::Sync,
        );
        prop_assert!(opened.is_ok());
        drop(opened);

        let wrong_world = format!("{world_id}-{other_tag}");
        prop_assert!(
            FileJournal::open_in_partition(
                &bound_path,
                &wrong_world,
                &jurisdiction,
                JournalAckMode::Sync,
            )
            .is_err()
        );

        let wrong_jurisdiction = format!("z{other_tag}");
        if wrong_jurisdiction != jurisdiction {
            prop_assert!(
                FileJournal::open_in_partition(
                    &bound_path,
                    &world_id,
                    &wrong_jurisdiction,
                    JournalAckMode::Sync,
                )
                .is_err()
            );
        }

        let Ok(root_legacy) = TempRoot::new("legacy") else {
            return Err(TestCaseError::fail("failed to create temp root"));
        };
        let legacy_path = root_legacy.path().join("journal.jsonl");
        let legacy = FileJournal::open(&legacy_path, &world_id);
        prop_assert!(legacy.is_ok());
        drop(legacy);

        prop_assert!(!world_bound_to_partition(
            root_legacy.path(),
            &world_id,
            &jurisdiction
        ));
        prop_assert!(
            FileJournal::open_in_partition(
                &legacy_path,
                &world_id,
                &jurisdiction,
                JournalAckMode::Sync,
            )
            .is_err()
        );
    }

    #[test]
    fn world_bound_to_partition_rejects_malformed_or_unknown_field_sidecar(
        world_id in valid_world_id(),
        jurisdiction in valid_label(),
        variant in 0_u8..4_u8,
    ) {
        let Ok(root) = TempRoot::new("sidecar") else {
            return Err(TestCaseError::fail("failed to create temp root"));
        };
        let journal_path = root.path().join("journal.jsonl");
        let sidecar_path = root.path().join("journal.jsonl.partition.json");
        if fs::write(&journal_path, b"").is_err() {
            return Err(TestCaseError::fail("failed to seed journal file"));
        }

        let payload = match variant {
            0 => "{not-json".to_owned(),
            1 => format!(
                r#"{{"version":2,"world_id":"{world_id}","jurisdiction":"{jurisdiction}"}}"#
            ),
            2 => format!(
                r#"{{"version":1,"world_id":"{world_id}","jurisdiction":"{jurisdiction}","extra":true}}"#
            ),
            _ => String::new(),
        };
        if fs::write(&sidecar_path, payload.as_bytes()).is_err() {
            return Err(TestCaseError::fail("failed to write sidecar"));
        }

        prop_assert!(!world_bound_to_partition(root.path(), &world_id, &jurisdiction));
    }
}

#[test]
fn journal_lock_is_exclusive_and_max_bytes_keeps_history_readable() -> Result<(), String> {
    assert_eq!(JOURNAL_ACK_BATCH_SIZE, 64);

    let root = TempRoot::new("lock").map_err(|e| format!("failed to create temp root: {e}"))?;
    let path = root.path().join("journal.jsonl");

    let (first, first_entries) =
        FileJournal::open(&path, "world-lock-test").map_err(|e| format!("initial open: {e}"))?;
    assert_eq!(first_entries.len(), 1);

    let second = FileJournal::open(&path, "world-lock-test");
    assert!(second.is_err());
    if let Err(err) = second {
        assert!(err.to_string().contains("already open"));
    }

    drop(first);

    let (_, entries) = FileJournal::open_with_max_bytes(&path, "world-lock-test", 0)
        .map_err(|e| format!("reopen with max_bytes=0: {e}"))?;
    assert_eq!(entries.len(), 1);
    Ok(())
}
