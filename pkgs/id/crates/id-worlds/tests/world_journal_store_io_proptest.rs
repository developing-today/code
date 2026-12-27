//! Property-based tests for `world::journal` and `world_store::journal_io`
//! (`FileJournal`, `JournalAckMode`, `JOURNAL_ACK_BATCH_SIZE`, and partition
//! binding invariants).
//!
//! ABI scope: host-side native Rust property test exercising file-backed
//! JSONL journal persistence, ack-mode sync accounting, byte caps, and
//! partition sidecar binding in-process. Does not export or invoke Wasm32
//! guest `plaza_*` (`../../../examples/roc-world/ABI.md`), browser Wasm32
//! `web_*` (`../../../examples/roc-web-wasm/ABI.md`), or native `x64musl`
//! stdio (`../../../examples/roc-stdio/platform.roc`) FFI symbols directly.

use id_worlds::world::{JournalAckMode, JournalEntry, WorldJournal};
use id_worlds::world_store::{
    FileJournal, JOURNAL_ACK_BATCH_SIZE, world_bound_to_partition,
};
use proptest::prelude::*;

fn world_id_strategy() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9-]{2,18}"
}

fn tag_strategy() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{1,14}"
}

proptest! {
    #[test]
    fn prop_file_journal_sync_mode_roundtrips_appended_entries(
        world_id in world_id_strategy(),
        tags in proptest::collection::vec(tag_strategy(), 1..=6),
    ) {
        let dir = tempfile::tempdir();
        prop_assert!(dir.is_ok());
        let Ok(dir) = dir else {
            return Ok(());
        };
        let path = dir.path().join("journal.jsonl");

        let opened = FileJournal::open_with_ack_mode(&path, &world_id, JournalAckMode::Sync);
        prop_assert!(opened.is_ok());
        let Ok((mut journal, initial_entries)) = opened else {
            return Ok(());
        };
        prop_assert_eq!(journal.ack_mode(), JournalAckMode::Sync);
        prop_assert_eq!(journal.unsynced_appends(), 0);
        prop_assert!(!initial_entries.is_empty());

        let mut appended = Vec::new();
        for tag in tags {
            let entry = JournalEntry::TagAdded {
                subject: "acct-1".to_owned(),
                tag,
                by: None,
                at_ms: Some(1_700_000_000_000),
            };
            prop_assert!(journal.append(&entry).is_ok());
            prop_assert_eq!(journal.unsynced_appends(), 0);
            appended.push(entry);
        }
        drop(journal);

        let reopened = FileJournal::open(&path, &world_id);
        prop_assert!(reopened.is_ok());
        if let Ok((_, entries)) = reopened {
            prop_assert_eq!(entries.len(), initial_entries.len().saturating_add(appended.len()));
            prop_assert_eq!(&entries[initial_entries.len()..], appended.as_slice());
        }
    }

    #[test]
    fn prop_file_journal_batched_mode_tracks_unsynced_and_resets_on_sync(
        world_id in world_id_strategy(),
        count in 1usize..=12usize,
    ) {
        let dir = tempfile::tempdir();
        prop_assert!(dir.is_ok());
        let Ok(dir) = dir else {
            return Ok(());
        };
        let path = dir.path().join("journal.jsonl");

        let opened = FileJournal::open_with_ack_mode(&path, &world_id, JournalAckMode::Batched);
        prop_assert!(opened.is_ok());
        let Ok((mut journal, _)) = opened else {
            return Ok(());
        };
        prop_assert_eq!(journal.ack_mode(), JournalAckMode::Batched);

        for i in 0..count {
            let entry = JournalEntry::TagAdded {
                subject: format!("acct-{i}"),
                tag: "member".to_owned(),
                by: None,
                at_ms: Some(1_700_000_000_000u64.saturating_add(u64::try_from(i).unwrap_or(0))),
            };
            prop_assert!(journal.append(&entry).is_ok());
        }
        let expected_unsynced = u64::try_from(count).unwrap_or(0) % JOURNAL_ACK_BATCH_SIZE;
        prop_assert_eq!(journal.unsynced_appends(), expected_unsynced);

        prop_assert!(journal.sync().is_ok());
        prop_assert_eq!(journal.unsynced_appends(), 0);
    }

    #[test]
    fn prop_file_journal_max_bytes_rejects_oversized_append(
        world_id in world_id_strategy(),
        padding in "[a-z]{64,128}",
    ) {
        let dir = tempfile::tempdir();
        prop_assert!(dir.is_ok());
        let Ok(dir) = dir else {
            return Ok(());
        };
        let path = dir.path().join("journal.jsonl");

        // Small cap that allows the Created header but rejects large TagAdded entries.
        let opened = FileJournal::open_with_max_bytes(&path, &world_id, 120);
        prop_assert!(opened.is_ok());
        let Ok((mut journal, _)) = opened else {
            return Ok(());
        };

        let entry = JournalEntry::TagAdded {
            subject: padding,
            tag: "oversized".to_owned(),
            by: None,
            at_ms: Some(1_700_000_000_000),
        };
        prop_assert!(journal.append(&entry).is_err());
    }

    #[test]
    fn prop_file_journal_partition_binding_matches_only_declared_world_and_jurisdiction(
        world_id in world_id_strategy(),
        jurisdiction in prop::sample::select(vec!["us-central", "eu-west", "ap-northeast"]),
    ) {
        let dir = tempfile::tempdir();
        prop_assert!(dir.is_ok());
        let Ok(dir) = dir else {
            return Ok(());
        };
        let path = dir.path().join("journal.jsonl");

        let opened = FileJournal::open_in_partition(
            &path,
            &world_id,
            jurisdiction,
            JournalAckMode::Sync,
        );
        prop_assert!(opened.is_ok());
        drop(opened);

        prop_assert!(world_bound_to_partition(dir.path(), &world_id, jurisdiction));
        let other_world = format!("{world_id}-other");
        prop_assert!(!world_bound_to_partition(
            dir.path(),
            &other_world,
            jurisdiction
        ));
        prop_assert!(!world_bound_to_partition(
            dir.path(),
            &world_id,
            "unmatched-region"
        ));
    }

    #[test]
    fn prop_file_journal_append_transaction_persists_all_entries_atomically(
        world_id in world_id_strategy(),
        tags in proptest::collection::vec(tag_strategy(), 2..=6),
    ) {
        let dir = tempfile::tempdir();
        prop_assert!(dir.is_ok());
        let Ok(dir) = dir else {
            return Ok(());
        };
        let path = dir.path().join("journal.jsonl");

        let opened = FileJournal::open_with_ack_mode(&path, &world_id, JournalAckMode::Batched);
        prop_assert!(opened.is_ok());
        let Ok((mut journal, initial)) = opened else {
            return Ok(());
        };

        let tx_entries: Vec<JournalEntry> = tags
            .into_iter()
            .map(|tag| JournalEntry::TagAdded {
                subject: "acct-tx".to_owned(),
                tag,
                by: None,
                at_ms: Some(1_700_000_000_000),
            })
            .collect();
        prop_assert!(journal.append_transaction(&tx_entries).is_ok());
        // Transactions always sync and reset unsynced_appends to zero.
        prop_assert_eq!(journal.unsynced_appends(), 0);
        drop(journal);

        let reopened = FileJournal::open(&path, &world_id);
        prop_assert!(reopened.is_ok());
        if let Ok((_, entries)) = reopened {
            prop_assert_eq!(entries.len(), initial.len().saturating_add(tx_entries.len()));
            prop_assert_eq!(&entries[initial.len()..], tx_entries.as_slice());
        }
    }
}
