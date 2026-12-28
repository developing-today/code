//! Property-based tests for [`id_worlds::world_hub`] and
//! [`id_worlds::world_store`] (`FileJournal` in `src/world_store/journal_io.rs`)
//! (Wave 61 audit, Refs #20785).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use id_worlds::world::{JournalAckMode, JournalEntry, WorldJournal};
use id_worlds::world_hub::{
    DEFAULT_WORLD_NAME, HubLimits, MAX_WORLD_NAME_BYTES, ResolveError, WorldInfo, directory_json,
    validate_world_name,
};
use id_worlds::world_store::{FileJournal, world_bound_to_partition};
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn validate_world_name_accepts_legal_names_and_rejects_illegal_ones(
        valid in "[a-z0-9_-]{1,64}",
        extra_len in 1usize..=16,
        bad_char in prop::sample::select(vec!['A', 'Z', '/', '.', ' ', '\\', ':']),
    ) {
        prop_assert!(validate_world_name(&valid).is_ok());

        let too_long = "a".repeat(MAX_WORLD_NAME_BYTES + extra_len);
        prop_assert!(validate_world_name(&too_long).is_err());

        let with_bad_char = format!("w{bad_char}0");
        prop_assert!(validate_world_name(&with_bad_char).is_err());
    }

    #[test]
    fn directory_json_preserves_world_fields_and_default_marker(
        entries in prop::collection::vec(("[a-z][a-z0-9-]{0,10}", any::<bool>(), 0usize..500), 0..16),
        default_name in "[a-z][a-z0-9-]{0,10}",
    ) {
        let worlds: Vec<WorldInfo> = entries
            .iter()
            .map(|(name, open, presence)| WorldInfo {
                name: name.clone(),
                open: *open,
                presence: *presence,
            })
            .collect();
        let json = directory_json(&worlds, &default_name);
        prop_assert_eq!(json["default"].as_str(), Some(default_name.as_str()));

        let arr = json["worlds"].as_array().unwrap();
        prop_assert_eq!(arr.len(), worlds.len());
        for (item, info) in arr.iter().zip(&worlds) {
            prop_assert_eq!(item["name"].as_str(), Some(info.name.as_str()));
            prop_assert_eq!(item["loaded"].as_bool(), Some(info.open));
            prop_assert_eq!(item["default"].as_bool(), Some(info.name == default_name));
            prop_assert_eq!(
                item["presence"].as_u64(),
                Some(u64::try_from(info.presence).unwrap())
            );
        }
    }

    #[test]
    fn file_journal_ack_mode_unsynced_counter_and_reopen_roundtrip(
        count in 1u64..=10,
        batched in any::<bool>(),
    ) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("world.jsonl");
        let mode = if batched {
            JournalAckMode::Batched
        } else {
            JournalAckMode::Sync
        };

        let mut appended = Vec::new();
        {
            let (mut journal, initial) =
                FileJournal::open_with_ack_mode(&path, "world-prop", mode).unwrap();
            // A fresh journal is created with exactly its `Created` header
            // entry (current production contract); no user entries exist yet.
            prop_assert_eq!(initial.len(), 1);
            prop_assert!(
                matches!(
                    &initial[0],
                    JournalEntry::Created { world_id, .. } if world_id == "world-prop"
                ),
                "expected Created header"
            );
            prop_assert_eq!(journal.ack_mode(), mode);
            // The `Created` header appended by open counts as one unsynced
            // append in relaxed modes (production's own ack-mode test
            // asserts the same); Sync mode is always at zero.
            prop_assert_eq!(journal.unsynced_appends(), if batched { 1 } else { 0 });

            for idx in 1..=count {
                let entry = JournalEntry::LeaseRevoked {
                    former_holder: format!("node-{idx}"),
                    epoch: idx,
                    reason: "audit-test".to_owned(),
                    position: idx,
                };
                journal.append(&entry).unwrap();
                appended.push(entry);
                let expected_unsynced = if batched {
                    // The first LeaseRevoked append (position >= 1) requires
                    // a newer journal header version; the bump-on-first-write
                    // compaction is a sync point that zeroes the counter
                    // (wiping the header's 1), after which each append counts
                    // once. Net: exactly idx. The batch threshold (64) is
                    // never reached in this test's count range.
                    idx
                } else {
                    0
                };
                prop_assert_eq!(journal.unsynced_appends(), expected_unsynced);
            }

            journal.sync().unwrap();
            prop_assert_eq!(journal.unsynced_appends(), 0);
        }

        let (_reopened, entries) = FileJournal::open(&path, "world-prop").unwrap();
        // Reopen returns the `Created` header followed by the appended entries.
        prop_assert_eq!(entries.len(), appended.len() + 1);
        prop_assert!(matches!(&entries[0], JournalEntry::Created { .. }), "expected Created header");
        prop_assert_eq!(&entries[1..], appended.as_slice());
    }

    #[test]
    fn file_journal_partition_binding_enforces_label_and_immutability(
        jurisdiction in "[a-z][a-z0-9-]{1,15}",
        other_jurisdiction in "[a-z][a-z0-9-]{1,15}",
    ) {
        prop_assume!(jurisdiction != other_jurisdiction);
        let dir = tempfile::tempdir().unwrap();
        // `world_bound_to_partition` probes the canonical journal filename
        // in the world directory, so the journal must live at that name.
        let path = dir.path().join("journal.jsonl");

        // Invalid partition labels are refused before creating the journal.
        prop_assert!(
            FileJournal::open_in_partition(&path, "world-p", "", JournalAckMode::Sync).is_err()
        );
        prop_assert!(
            FileJournal::open_in_partition(&path, "world-p", "EU_WEST", JournalAckMode::Sync)
                .is_err()
        );

        let (journal, entries) =
            FileJournal::open_in_partition(&path, "world-p", &jurisdiction, JournalAckMode::Sync)
                .unwrap();
        // Fresh partitioned journal likewise holds only its `Created` header.
        prop_assert_eq!(entries.len(), 1);
        prop_assert!(matches!(&entries[0], JournalEntry::Created { .. }), "expected Created header");
        drop(journal);

        prop_assert!(world_bound_to_partition(dir.path(), "world-p", &jurisdiction));
        prop_assert!(!world_bound_to_partition(
            dir.path(),
            "world-p",
            &other_jurisdiction
        ));

        // Reopening under a different jurisdiction must fail.
        prop_assert!(
            FileJournal::open_in_partition(
                &path,
                "world-p",
                &other_jurisdiction,
                JournalAckMode::Sync,
            )
            .is_err()
        );

        // Reopening under the bound jurisdiction succeeds.
        let (_reopened, entries_after) =
            FileJournal::open_in_partition(&path, "world-p", &jurisdiction, JournalAckMode::Sync)
                .unwrap();
        prop_assert_eq!(entries_after.len(), 1);
        prop_assert!(matches!(&entries_after[0], JournalEntry::Created { .. }), "expected Created header");
    }
}

#[test]
fn world_hub_defaults_and_resolve_error_messages_are_well_formed() {
    assert!(validate_world_name(DEFAULT_WORLD_NAME).is_ok());
    assert!(validate_world_name("").is_err());
    assert!(validate_world_name(".").is_err());
    assert!(validate_world_name("..").is_err());

    let limits = HubLimits::default();
    assert!(limits.max_open_worlds > 0);
    assert!(limits.max_sessions > 0);

    let variants = [
        ResolveError::UnknownWorld,
        ResolveError::InvalidName,
        ResolveError::Busy,
        ResolveError::TooManyWorlds,
        ResolveError::StorageQuota,
        ResolveError::Unavailable,
    ];
    let mut messages = BTreeSet::new();
    for err in variants {
        let msg = err.message();
        assert!(!msg.is_empty());
        assert!(messages.insert(msg));
    }
}
