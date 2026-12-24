//! Cross-module property-based tests for `world_storage`, `world_store`,
//! and `world_records` (`id-worlds` audit run `20261224-013932`).

use id_worlds::program_publish_state::RECORD_KEY_PREFIX;
use id_worlds::world::{JournalEntry, Records};
use id_worlds::world_records::program_publish_facts;
use id_worlds::world_storage::{
    JOURNAL_FILE, MODULES_DIR, StorageError, WalkLimits, inventory,
};
use id_worlds::world_store::{FileJournal, JOURNAL_ACK_BATCH_SIZE, world_bound_to_partition};
use proptest::prelude::*;
use std::fs;

proptest! {
    /// `world_storage::inventory` classifies journal, `modules/<64hex>.wasm`,
    /// and other files accurately with `total_bytes == journal + modules + other`
    /// and `exact == false`.
    #[test]
    fn world_storage_inventory_classifies_and_sums_bytes(
        journal_bytes in prop::collection::vec(any::<u8>(), 1..128),
        mod_bytes in prop::collection::vec(any::<u8>(), 1..128),
        other_bytes in prop::collection::vec(any::<u8>(), 1..128),
        hex_ch in prop::sample::select(vec!['0', '1', 'a', 'f']),
    ) {
        let Ok(dir) = tempfile::tempdir() else {
            return Err(TestCaseError::fail("failed to create tempdir"));
        };
        let mod_dir = dir.path().join(MODULES_DIR);
        if fs::create_dir_all(&mod_dir).is_err() {
            return Err(TestCaseError::fail("failed to create modules dir"));
        }
        let mod_name = format!("{}.wasm", std::iter::repeat_n(hex_ch, 64).collect::<String>());
        if fs::write(dir.path().join(JOURNAL_FILE), &journal_bytes).is_err()
            || fs::write(mod_dir.join(mod_name), &mod_bytes).is_err()
            || fs::write(dir.path().join("notes.bin"), &other_bytes).is_err()
        {
            return Err(TestCaseError::fail("failed to write test files"));
        }

        let limits = WalkLimits { max_entries: 128, max_depth: 4 };
        let Ok(inv) = inventory(dir.path(), limits) else {
            return Err(TestCaseError::fail("inventory should succeed"));
        };
        prop_assert!(!inv.exact);
        prop_assert_eq!(inv.journal.bytes, u64::try_from(journal_bytes.len()).unwrap_or(0));
        prop_assert_eq!(inv.modules.bytes, u64::try_from(mod_bytes.len()).unwrap_or(0));
        prop_assert_eq!(inv.other.bytes, u64::try_from(other_bytes.len()).unwrap_or(0));
        prop_assert_eq!(
            inv.total_bytes,
            inv.journal.bytes + inv.modules.bytes + inv.other.bytes
        );
    }

    /// `world_storage::inventory` rejects nonexistent paths and regular files,
    /// and skips nested subdirectories that contain their own `journal.jsonl`.
    #[test]
    fn world_storage_errors_and_nested_world_skip(
        nested_name in "[a-z][a-z0-9]{2,10}",
        nested_payload in prop::collection::vec(any::<u8>(), 1..64),
    ) {
        let Ok(dir) = tempfile::tempdir() else {
            return Err(TestCaseError::fail("failed to create tempdir"));
        };
        let missing = dir.path().join("does-not-exist");
        let limits = WalkLimits { max_entries: 128, max_depth: 4 };
        prop_assert!(matches!(inventory(&missing, limits), Err(StorageError::NotFound(_))));

        let file_path = dir.path().join("plain-file");
        if fs::write(&file_path, b"hello").is_err() {
            return Err(TestCaseError::fail("failed to write file"));
        }
        prop_assert!(matches!(inventory(&file_path, limits), Err(StorageError::NotADirectory(_))));

        let nested = dir.path().join(&nested_name);
        if fs::create_dir_all(&nested).is_err()
            || fs::write(nested.join(JOURNAL_FILE), &nested_payload).is_err()
        {
            return Err(TestCaseError::fail("failed to create nested world"));
        }
        let Ok(inv) = inventory(dir.path(), limits) else {
            return Err(TestCaseError::fail("inventory with nested world should succeed"));
        };
        prop_assert_eq!(inv.nested_worlds_skipped, 1);
    }

    /// `world_storage::WalkLimits` never panics under tight entry/depth budgets.
    #[test]
    fn world_storage_walk_limits_bounded(
        max_entries in 1u64..16,
        max_depth in 0usize..4,
        file_count in 1usize..10,
    ) {
        let Ok(dir) = tempfile::tempdir() else {
            return Err(TestCaseError::fail("failed to create tempdir"));
        };
        for i in 0..file_count {
            if fs::write(dir.path().join(format!("f{i}.dat")), b"abc").is_err() {
                return Err(TestCaseError::fail("failed to write file"));
            }
        }
        let limits = WalkLimits { max_entries, max_depth };
        let Ok(inv) = inventory(dir.path(), limits) else {
            return Err(TestCaseError::fail("bounded inventory should succeed"));
        };
        prop_assert!(!inv.exact);
        prop_assert_eq!(
            inv.total_bytes,
            inv.journal.bytes + inv.modules.bytes + inv.other.bytes
        );
    }

    /// `world_store::FileJournal::open` initializes cleanly with zero unsynced
    /// appends, and `world_bound_to_partition` returns false for unbound dirs.
    #[test]
    fn world_store_file_journal_open_and_partition_binding(
        world_id in "[a-z][a-z0-9-]{2,14}",
        jurisdiction in prop::sample::select(vec!["us", "eu", "fedramp"]),
    ) {
        prop_assert_eq!(JOURNAL_ACK_BATCH_SIZE, 64);
        let Ok(dir) = tempfile::tempdir() else {
            return Err(TestCaseError::fail("failed to create tempdir"));
        };
        prop_assert!(!world_bound_to_partition(dir.path(), &world_id, jurisdiction));

        let journal_path = dir.path().join(JOURNAL_FILE);
        let Ok((journal, entries)) = FileJournal::open(&journal_path, &world_id) else {
            return Err(TestCaseError::fail("FileJournal::open should succeed"));
        };
        prop_assert_eq!(entries.len(), 1);
        let is_header = matches!(entries[0], JournalEntry::Created { .. });
        prop_assert!(is_header);
        prop_assert_eq!(journal.unsynced_appends(), 0);
    }

    /// `world_records::program_publish_facts` ignores non-publish keys and
    /// rejects malformed JSON stored under `RECORD_KEY_PREFIX`.
    #[test]
    fn world_records_program_publish_facts_filtering_and_malformed_rejection(
        other_key in "[a-z]{3,10}",
        other_val in "[a-z0-9]{1,20}",
        bad_suffix in "[a-z0-9]{1,8}",
    ) {
        prop_assume!(!other_key.starts_with(RECORD_KEY_PREFIX));
        let mut records = Records::new();
        records.insert(other_key, serde_json::Value::String(other_val));
        let Ok(facts) = program_publish_facts(&records) else {
            return Err(TestCaseError::fail("non-publish records should succeed"));
        };
        prop_assert!(facts.is_empty());

        records.insert(format!("{RECORD_KEY_PREFIX}{bad_suffix}"), serde_json::Value::String("{bad: json}".to_owned()));
        prop_assert!(program_publish_facts(&records).is_err());
    }
}
