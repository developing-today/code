//! Property-based invariant tests for `id_worlds::world_store::journal_io` (Wave 225, Refs #20785).

use id_worlds::world::{JournalAckMode, JournalEntry, WorldJournal};
use id_worlds::world_store::{FileJournal, JOURNAL_ACK_BATCH_SIZE, world_bound_to_partition};
use proptest::prelude::*;

fn valid_label() -> impl Strategy<Value = String> {
    "[a-z0-9][a-z0-9-]{0,20}"
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn open_append_and_reopen_roundtrip_preserves_entries_in_order(
        world_id in valid_label(),
        payloads in prop::collection::vec(prop::collection::vec(any::<u8>(), 0..32), 0..6),
        blocked_flags in prop::collection::vec(any::<bool>(), 6..7),
    ) {
        let Ok(tmp) = tempfile::tempdir() else {
            prop_assert!(false, "tempdir must be created");
            return Ok(());
        };
        let journal_path = tmp.path().join("journal.jsonl");

        let Ok((mut journal, initial)) = FileJournal::open(&journal_path, &world_id) else {
            prop_assert!(false, "fresh FileJournal::open must succeed");
            return Ok(());
        };
        prop_assert!(initial.is_empty());
        prop_assert_eq!(journal.ack_mode(), JournalAckMode::Sync);
        prop_assert_eq!(journal.unsynced_appends(), 0);

        let mut expected = Vec::with_capacity(payloads.len());
        for (idx, payload) in payloads.iter().enumerate() {
            let blocked = blocked_flags.get(idx).copied().unwrap_or(true);
            let ts = u64::try_from(idx).unwrap_or(0);
            let entry = JournalEntry::block_recorded("peer", payload, blocked, ts);
            prop_assert!(journal.append(&entry).is_ok());
            prop_assert_eq!(journal.unsynced_appends(), 0);
            expected.push(entry);
        }
        drop(journal);

        let Ok((_reopened, loaded)) = FileJournal::open(&journal_path, &world_id) else {
            prop_assert!(false, "reopening FileJournal must succeed");
            return Ok(());
        };
        prop_assert_eq!(loaded, expected);
    }

    #[test]
    fn ack_mode_unsynced_accounting_and_explicit_sync_reset(
        world_id in valid_label(),
        mode_idx in 0usize..3,
        count in 1usize..6,
    ) {
        let ack_mode = match mode_idx {
            0 => JournalAckMode::Sync,
            1 => JournalAckMode::Batched,
            _ => JournalAckMode::Async,
        };
        let Ok(tmp) = tempfile::tempdir() else {
            prop_assert!(false, "tempdir must be created");
            return Ok(());
        };
        let journal_path = tmp.path().join("journal.jsonl");

        let Ok((mut journal, _)) = FileJournal::open_with_ack_mode(&journal_path, &world_id, ack_mode) else {
            prop_assert!(false, "open_with_ack_mode must succeed");
            return Ok(());
        };
        prop_assert_eq!(journal.ack_mode(), ack_mode);
        prop_assert_eq!(journal.unsynced_appends(), 0);

        for i in 0..count {
            let ts = u64::try_from(i).unwrap_or(0);
            let entry = JournalEntry::block_recorded("peer", b"v", true, ts);
            prop_assert!(journal.append(&entry).is_ok());
        }

        let count_u64 = u64::try_from(count).unwrap_or(0);
        match ack_mode {
            JournalAckMode::Sync => prop_assert_eq!(journal.unsynced_appends(), 0),
            JournalAckMode::Async => prop_assert_eq!(journal.unsynced_appends(), count_u64),
            JournalAckMode::Batched => {
                prop_assert!(journal.unsynced_appends() < JOURNAL_ACK_BATCH_SIZE);
                prop_assert_eq!(journal.unsynced_appends(), count_u64 % JOURNAL_ACK_BATCH_SIZE);
            }
        }

        prop_assert!(journal.sync().is_ok());
        prop_assert_eq!(journal.unsynced_appends(), 0);
    }

    #[test]
    fn partition_binding_enforces_exact_world_and_jurisdiction_isolation(
        world_id in valid_label(),
        other_world in valid_label(),
        jurisdiction in valid_label(),
        other_jurisdiction in valid_label(),
    ) {
        let Ok(tmp) = tempfile::tempdir() else {
            prop_assert!(false, "tempdir must be created");
            return Ok(());
        };
        let journal_path = tmp.path().join("journal.jsonl");

        // Uncreated directory is never bound.
        prop_assert!(!world_bound_to_partition(tmp.path(), &world_id, &jurisdiction));

        // Invalid jurisdiction labels are refused before creating files.
        prop_assert!(
            FileJournal::open_in_partition(&journal_path, &world_id, "", JournalAckMode::Sync).is_err()
        );
        prop_assert!(
            FileJournal::open_in_partition(&journal_path, &world_id, "US-EAST", JournalAckMode::Sync).is_err()
        );
        let too_long = "a".repeat(64);
        prop_assert!(
            FileJournal::open_in_partition(&journal_path, &world_id, &too_long, JournalAckMode::Sync).is_err()
        );

        let Ok((journal, _)) =
            FileJournal::open_in_partition(&journal_path, &world_id, &jurisdiction, JournalAckMode::Sync)
        else {
            prop_assert!(false, "valid open_in_partition must succeed");
            return Ok(());
        };
        drop(journal);

        prop_assert!(world_bound_to_partition(tmp.path(), &world_id, &jurisdiction));
        if other_world != world_id {
            prop_assert!(!world_bound_to_partition(tmp.path(), &other_world, &jurisdiction));
        }
        if other_jurisdiction != jurisdiction {
            prop_assert!(!world_bound_to_partition(tmp.path(), &world_id, &other_jurisdiction));
            prop_assert!(
                FileJournal::open_in_partition(
                    &journal_path,
                    &world_id,
                    &other_jurisdiction,
                    JournalAckMode::Sync,
                )
                .is_err()
            );
        }
    }

    #[test]
    fn max_bytes_cap_refuses_oversized_append_while_keeping_journal_readable(
        world_id in valid_label(),
        tiny_cap in 1u64..=32,
        payload in prop::collection::vec(any::<u8>(), 1..32),
    ) {
        let Ok(tmp) = tempfile::tempdir() else {
            prop_assert!(false, "tempdir must be created");
            return Ok(());
        };
        let journal_path = tmp.path().join("journal.jsonl");

        let Ok((mut journal, initial)) =
            FileJournal::open_with_max_bytes(&journal_path, &world_id, tiny_cap)
        else {
            prop_assert!(false, "open_with_max_bytes must succeed on empty journal");
            return Ok(());
        };
        prop_assert!(initial.is_empty());

        let entry = JournalEntry::block_recorded("peer", &payload, true, 1);
        prop_assert!(journal.append(&entry).is_err());
        drop(journal);

        // Journal remains cleanly readable after refused oversized append.
        let Ok((_, loaded)) = FileJournal::open_with_max_bytes(&journal_path, &world_id, tiny_cap) else {
            prop_assert!(false, "reopening after refused write must succeed");
            return Ok(());
        };
        prop_assert!(loaded.is_empty());
    }
}
