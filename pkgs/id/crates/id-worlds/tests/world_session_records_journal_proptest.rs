//! Property-based tests for `world_session::records_query` bounds and
//! `world_store::journal_io` (`FileJournal`) durability/ack-mode invariants
//! (`id-worlds` audit wave 50, Refs #20785).

use id_worlds::world::{
    JOURNAL_VERSION, JournalAckMode, JournalEntry, WorldJournal, journal_version_required_by,
};
use id_worlds::world_session::MAX_RECORDS_PAGE_BYTES;
use id_worlds::world_store::{
    FileJournal, JOURNAL_ACK_BATCH_SIZE, MAX_JOURNAL_BYTES, world_bound_to_partition,
};
use proptest::prelude::*;
use tempfile::tempdir;

fn arb_world_id() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{1,16}"
}

fn arb_ack_mode() -> impl Strategy<Value = JournalAckMode> {
    prop_oneof![
        Just(JournalAckMode::Sync),
        Just(JournalAckMode::Batched),
        Just(JournalAckMode::Async),
    ]
}

fn arb_membership_entry() -> impl Strategy<Value = JournalEntry> {
    (
        any::<bool>(),
        "[a-z][a-z0-9_-]{1,16}",
        prop::option::of(0u64..1_000_000_000),
    )
        .prop_map(|(is_expel, subject, at_ms)| {
            if is_expel {
                JournalEntry::Expelled {
                    subject,
                    by: None,
                    at_ms,
                }
            } else {
                JournalEntry::Admitted {
                    subject,
                    by: None,
                    at_ms,
                }
            }
        })
}

// Current production contract (world_store::journal_io::open_impl): opening a
// fresh journal appends a `Created` header entry and returns it as the initial
// entries; the header counts as one unsynced append in the relaxed ack modes.
// Appending an entry whose kind requires a newer journal version bumps the
// header on first write, so a reopened journal's header carries the max
// version required by its entries.
fn fresh_header(world_id: &str) -> JournalEntry {
    JournalEntry::Created {
        world_id: world_id.to_owned(),
        version: JOURNAL_VERSION,
    }
}

fn replayed_header(world_id: &str, entries: &[JournalEntry]) -> JournalEntry {
    let version = entries
        .iter()
        .map(journal_version_required_by)
        .max()
        .unwrap_or(JOURNAL_VERSION);
    JournalEntry::Created {
        world_id: world_id.to_owned(),
        version,
    }
}

fn expected_replay(world_id: &str, entries: &[JournalEntry]) -> Vec<JournalEntry> {
    let mut expected = vec![replayed_header(world_id, entries)];
    expected.extend_from_slice(entries);
    expected
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn file_journal_ack_modes_preserve_entry_order_and_sync_accounting(
        world_id in arb_world_id(),
        mode in arb_ack_mode(),
        entries in prop::collection::vec(arb_membership_entry(), 1..=6),
    ) {
        prop_assert!(MAX_RECORDS_PAGE_BYTES > 0);
        prop_assert!(MAX_JOURNAL_BYTES > 0);
        prop_assert!(JOURNAL_ACK_BATCH_SIZE > 0);

        let dir = tempdir()
            .map_err(|err| TestCaseError::fail(format!("create tempdir: {err}")))?;
        let path = dir.path().join("world.journal");

        {
            let (mut journal, initial) =
                FileJournal::open_with_ack_mode(&path, &world_id, mode)
                    .map_err(|err| TestCaseError::fail(format!("open fresh FileJournal: {err}")))?;
            prop_assert_eq!(initial, vec![fresh_header(&world_id)]);
            prop_assert_eq!(journal.ack_mode(), mode);
            prop_assert_eq!(
                journal.unsynced_appends(),
                match mode {
                    JournalAckMode::Sync => 0,
                    JournalAckMode::Batched | JournalAckMode::Async => 1,
                }
            );

            for entry in &entries {
                journal
                    .append(entry)
                    .map_err(|err| TestCaseError::fail(format!("append journal entry: {err}")))?;
            }

            let expected_count = u64::try_from(entries.len())
                .map_err(|err| TestCaseError::fail(format!("len fits in u64: {err}")))?;
            match mode {
                JournalAckMode::Sync => prop_assert_eq!(journal.unsynced_appends(), 0),
                JournalAckMode::Async => {
                    // The first membership append bumps the header version;
                    // that rewrite is a sync point, so it absorbs the header's
                    // own unsynced count and each entry then counts once.
                    prop_assert_eq!(journal.unsynced_appends(), expected_count)
                }
                JournalAckMode::Batched => {
                    prop_assert!(journal.unsynced_appends() < JOURNAL_ACK_BATCH_SIZE);
                }
            }

            journal
                .sync()
                .map_err(|err| TestCaseError::fail(format!("sync journal: {err}")))?;
            prop_assert_eq!(journal.unsynced_appends(), 0);
        }

        let (_reopened, replayed) = FileJournal::open(&path, &world_id)
            .map_err(|err| TestCaseError::fail(format!("reopen FileJournal: {err}")))?;
        prop_assert_eq!(replayed, expected_replay(&world_id, &entries));
    }

    #[test]
    fn file_journal_append_batch_and_unbound_partition_fence_invariants(
        world_id in arb_world_id(),
        jurisdiction in "[a-z]{2}-[a-z0-9]{2,8}",
        entries in prop::collection::vec(arb_membership_entry(), 1..=6),
    ) {
        let dir = tempdir()
            .map_err(|err| TestCaseError::fail(format!("create tempdir: {err}")))?;
        prop_assert!(!world_bound_to_partition(dir.path(), &world_id, &jurisdiction));

        let path = dir.path().join("batch.journal");
        {
            let (mut journal, initial) = FileJournal::open(&path, &world_id)
                .map_err(|err| TestCaseError::fail(format!("open batch FileJournal: {err}")))?;
            prop_assert_eq!(initial, vec![fresh_header(&world_id)]);
            journal
                .append_batch(&entries)
                .map_err(|err| TestCaseError::fail(format!("append_batch: {err}")))?;
            prop_assert_eq!(journal.unsynced_appends(), 0);
        }

        let (_reopened, replayed) = FileJournal::open(&path, &world_id)
            .map_err(|err| TestCaseError::fail(format!("reopen batch FileJournal: {err}")))?;
        prop_assert_eq!(replayed, expected_replay(&world_id, &entries));
    }
}
