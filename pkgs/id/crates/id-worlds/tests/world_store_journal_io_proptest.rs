//! Property-based tests for `id_worlds::world_store::FileJournal` and
//! `world_bound_to_partition`.
//!
//! Audited source: `pkgs/id/crates/id-worlds/src/world_store/journal_io.rs`.
//! Covers ack-mode durability counters, append/reopen round-trips, atomic
//! batch byte-cap enforcement, partition binding fences, and replication
//! snapshot/source byte parity.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use id_worlds::world::{JournalAckMode, JournalEntry, WorldJournal};
use id_worlds::world_store::{FileJournal, JOURNAL_ACK_BATCH_SIZE, world_bound_to_partition};
use proptest::prelude::*;

fn arb_world_id() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{1,16}"
}

fn arb_jurisdiction() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9-]{1,20}"
}

fn arb_ack_mode() -> impl Strategy<Value = JournalAckMode> {
    prop_oneof![
        Just(JournalAckMode::Sync),
        Just(JournalAckMode::Batched),
        Just(JournalAckMode::Async),
    ]
}

fn arb_revoked_entry() -> impl Strategy<Value = JournalEntry> {
    (any::<u64>(), proptest::option::of(any::<u64>())).prop_map(|(participant_id, by)| {
        JournalEntry::Revoked {
            participant_id,
            by,
            revoked_at: None,
        }
    })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(24))]

    #[test]
    fn file_journal_open_append_and_reopen_roundtrip_across_ack_modes(
        world_id in arb_world_id(),
        ack_mode in arb_ack_mode(),
        entries in prop::collection::vec(arb_revoked_entry(), 1..=8),
    ) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("journal.jsonl");

        {
            let (mut journal, initial) =
                FileJournal::open_with_ack_mode(&path, &world_id, ack_mode).unwrap();
            prop_assert_eq!(journal.ack_mode(), ack_mode);
            // The header append itself is unsynced in the relaxed modes
            // (journal_io.rs append_write counts it; Sync syncs it).
            let header_pending = match ack_mode {
                JournalAckMode::Sync => 0,
                JournalAckMode::Batched | JournalAckMode::Async => 1,
            };
            prop_assert_eq!(journal.unsynced_appends(), header_pending);
            prop_assert_eq!(initial.len(), 1);

            for (idx, entry) in entries.iter().enumerate() {
                journal.append(entry).unwrap();
                let written = (idx as u64) + 1;
                match ack_mode {
                    JournalAckMode::Sync => prop_assert_eq!(journal.unsynced_appends(), 0),
                    JournalAckMode::Batched => {
                        prop_assert_eq!(journal.unsynced_appends(), (header_pending + written) % JOURNAL_ACK_BATCH_SIZE);
                    }
                    JournalAckMode::Async => prop_assert_eq!(journal.unsynced_appends(), header_pending + written),
                }
            }

            journal.sync().unwrap();
            prop_assert_eq!(journal.unsynced_appends(), 0);
        }

        let (_reopened, all) = FileJournal::open(&path, &world_id).unwrap();
        prop_assert_eq!(all.len(), 1 + entries.len());
        prop_assert_eq!(&all[1..], entries.as_slice());
    }

    #[test]
    fn file_journal_append_batch_and_byte_cap_are_atomic(
        world_id in arb_world_id(),
        entries in prop::collection::vec(arb_revoked_entry(), 1..=6),
    ) {
        let dir = tempfile::tempdir().unwrap();
        let tight_path = dir.path().join("tight").join("journal.jsonl");

        {
            let (mut tight, initial) =
                FileJournal::open_with_max_bytes(&tight_path, &world_id, 64).unwrap();
            prop_assert_eq!(initial.len(), 1);
            let res = tight.append_batch(&entries);
            prop_assert!(res.is_err(), "batch exceeding 64-byte cap must fail");
        }
        let (_reopened_tight, after_refusal) = FileJournal::open(&tight_path, &world_id).unwrap();
        prop_assert_eq!(
            after_refusal.len(),
            1,
            "refused batch must not write any partial prefix"
        );

        let room_path = dir.path().join("roomy").join("journal.jsonl");
        {
            let (mut roomy, _) =
                FileJournal::open_with_max_bytes(&room_path, &world_id, 64 * 1024).unwrap();
            roomy.append_batch(&entries).unwrap();
        }
        let (_reopened_roomy, after_accept) = FileJournal::open(&room_path, &world_id).unwrap();
        prop_assert_eq!(after_accept.len(), 1 + entries.len());
        prop_assert_eq!(&after_accept[1..], entries.as_slice());
    }

    #[test]
    fn file_journal_partition_binding_fences_and_discovery(
        world_id in arb_world_id(),
        jurisdiction in arb_jurisdiction(),
        other_jurisdiction in arb_jurisdiction(),
        ack_mode in arb_ack_mode(),
    ) {
        prop_assume!(jurisdiction != other_jurisdiction);
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("journal.jsonl");

        prop_assert!(!world_bound_to_partition(dir.path(), &world_id, &jurisdiction));

        // Invalid jurisdiction labels are refused before creating files.
        prop_assert!(FileJournal::open_in_partition(&path, &world_id, "", ack_mode).is_err());
        prop_assert!(FileJournal::open_in_partition(&path, &world_id, "US-EAST", ack_mode).is_err());
        let too_long = "a".repeat(64);
        prop_assert!(FileJournal::open_in_partition(&path, &world_id, &too_long, ack_mode).is_err());
        prop_assert!(!path.exists());

        {
            let (_journal, _) =
                FileJournal::open_in_partition(&path, &world_id, &jurisdiction, ack_mode).unwrap();
            prop_assert!(world_bound_to_partition(dir.path(), &world_id, &jurisdiction));
            prop_assert!(!world_bound_to_partition(dir.path(), &world_id, &other_jurisdiction));
            prop_assert!(!world_bound_to_partition(dir.path(), "different-world", &jurisdiction));
        }

        // Reopening under a different jurisdiction must fail.
        prop_assert!(
            FileJournal::open_in_partition(&path, &world_id, &other_jurisdiction, ack_mode).is_err()
        );
        // Reopening under the bound jurisdiction succeeds.
        let (_reopened, entries) =
            FileJournal::open_in_partition(&path, &world_id, &jurisdiction, ack_mode).unwrap();
        prop_assert_eq!(entries.len(), 1);
    }

    #[test]
    fn file_journal_replication_snapshot_and_source_match_bytes(
        world_id in arb_world_id(),
        entries in prop::collection::vec(arb_revoked_entry(), 1..=5),
    ) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("journal.jsonl");
        let (mut journal, _) = FileJournal::open(&path, &world_id).unwrap();
        journal.append_batch(&entries).unwrap();

        let snap = journal.replication_snapshot().unwrap();
        let source = journal.replication_snapshot_source().unwrap();
        let from_source = source.read().unwrap();

        prop_assert!(snap.bytes.ends_with(b"\n"));
        prop_assert_eq!(snap.bytes, from_source.bytes);
        prop_assert_eq!(snap.header_version, from_source.header_version);
        prop_assert_eq!(Some(snap.header_version), journal.replication_header_version());
    }
}
