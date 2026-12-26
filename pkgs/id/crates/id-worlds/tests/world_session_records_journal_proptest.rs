//! Property-based tests for `world_session::records_query` bounds and
//! `world_store::journal_io` (`FileJournal`) durability/ack-mode invariants
//! (`id-worlds` audit wave 50, Refs #20785).

use id_worlds::world::{JournalAckMode, JournalEntry, WorldJournal};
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

        let dir = tempdir().expect("create tempdir");
        let path = dir.path().join("world.journal");

        {
            let (mut journal, initial) =
                FileJournal::open_with_ack_mode(&path, &world_id, mode)
                    .expect("open fresh FileJournal");
            prop_assert!(initial.is_empty());
            prop_assert_eq!(journal.ack_mode(), mode);
            prop_assert_eq!(journal.unsynced_appends(), 0);

            for entry in &entries {
                journal.append(entry).expect("append journal entry");
            }

            let expected_count = u64::try_from(entries.len()).expect("len fits in u64");
            match mode {
                JournalAckMode::Sync => prop_assert_eq!(journal.unsynced_appends(), 0),
                JournalAckMode::Async => prop_assert_eq!(journal.unsynced_appends(), expected_count),
                JournalAckMode::Batched => {
                    prop_assert!(journal.unsynced_appends() < JOURNAL_ACK_BATCH_SIZE);
                }
            }

            journal.sync().expect("sync journal");
            prop_assert_eq!(journal.unsynced_appends(), 0);
        }

        let (_reopened, replayed) =
            FileJournal::open(&path, &world_id).expect("reopen FileJournal");
        prop_assert_eq!(replayed, entries);
    }

    #[test]
    fn file_journal_append_batch_and_unbound_partition_fence_invariants(
        world_id in arb_world_id(),
        jurisdiction in "[a-z]{2}-[a-z0-9]{2,8}",
        entries in prop::collection::vec(arb_membership_entry(), 1..=6),
    ) {
        let dir = tempdir().expect("create tempdir");
        prop_assert!(!world_bound_to_partition(dir.path(), &world_id, &jurisdiction));

        let path = dir.path().join("batch.journal");
        {
            let (mut journal, initial) =
                FileJournal::open(&path, &world_id).expect("open batch FileJournal");
            prop_assert!(initial.is_empty());
            journal.append_batch(&entries).expect("append_batch");
            prop_assert_eq!(journal.unsynced_appends(), 0);
        }

        let (_reopened, replayed) =
            FileJournal::open(&path, &world_id).expect("reopen batch FileJournal");
        prop_assert_eq!(replayed, entries);
    }
}
