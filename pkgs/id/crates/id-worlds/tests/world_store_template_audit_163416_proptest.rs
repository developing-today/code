//! Deep property-based invariants for `id_worlds::world_store::template`
//! (`template_source_from_dir`, `TEMPLATE_GAPS_FILE`, `TemplateWorld`, `TemplateResume`).
//!
//! Audited module: `pkgs/id/crates/id-worlds/src/world_store/template.rs`
//! Run: `20261227-163416` (`Gemini`, `Refs #20785`).

use std::collections::BTreeMap;
use std::io::Write as _;

use id_worlds::world::{JournalEntry, WorldJournal as _};
use id_worlds::world_store::{
    FileJournal, TEMPLATE_GAPS_FILE, TemplateResume, TemplateWorld, template_source_from_dir,
};
use proptest::prelude::*;

fn world_id_strategy() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{0,19}".prop_map(|s| s)
}

fn kv_key_strategy() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_.-]{0,15}".prop_map(|s| s)
}

fn kv_val_strategy() -> impl Strategy<Value = String> {
    "[a-zA-Z0-9 _.:-]{0,32}".prop_map(|s| s)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn prop_template_source_from_dir_projects_only_kept_keys(
        world_id in world_id_strategy(),
        entries in prop::collection::btree_map(kv_key_strategy(), kv_val_strategy(), 1..8),
        keep_mask in prop::collection::vec(any::<bool>(), 1..8),
    ) {
        let Ok(dir) = tempfile::tempdir() else {
            return Err(TestCaseError::fail("failed to create tempdir"));
        };
        let journal_path = dir.path().join("journal.jsonl");
        let Ok((mut journal, _)) = FileJournal::open(&journal_path, &world_id) else {
            return Err(TestCaseError::fail("failed to open FileJournal"));
        };

        for (k, v) in &entries {
            if journal
                .append(&JournalEntry::KvSet {
                    key: k.clone(),
                    value: v.clone(),
                })
                .is_err()
            {
                return Err(TestCaseError::fail("failed to append KvSet"));
            }
        }
        drop(journal);

        let keys: Vec<String> = entries.keys().cloned().collect();
        let mut keep_state = Vec::new();
        let mut expected = BTreeMap::new();
        for (idx, k) in keys.iter().enumerate() {
            if keep_mask.get(idx).copied().unwrap_or(false) {
                keep_state.push(k.clone());
                if let Some(v) = entries.get(k) {
                    expected.insert(k.clone(), v.clone());
                }
            }
        }

        let Ok(source) = template_source_from_dir(dir.path(), &keep_state) else {
            return Err(TestCaseError::fail("template_source_from_dir failed on valid journal"));
        };
        prop_assert_eq!(source.state, expected);
        prop_assert_eq!(TEMPLATE_GAPS_FILE, "template-gaps.json");
    }

    #[test]
    fn prop_template_source_from_dir_refuses_absent_key_and_missing_journal(
        world_id in world_id_strategy(),
        present_key in kv_key_strategy(),
        present_val in kv_val_strategy(),
        absent_suffix in "[0-9]{1,6}",
    ) {
        let Ok(empty_dir) = tempfile::tempdir() else {
            return Err(TestCaseError::fail("failed to create empty tempdir"));
        };
        // Missing journal.jsonl must fail cleanly.
        prop_assert!(template_source_from_dir(empty_dir.path(), &[]).is_err());

        let Ok(dir) = tempfile::tempdir() else {
            return Err(TestCaseError::fail("failed to create tempdir"));
        };
        let journal_path = dir.path().join("journal.jsonl");
        let Ok((mut journal, _)) = FileJournal::open(&journal_path, &world_id) else {
            return Err(TestCaseError::fail("failed to open FileJournal"));
        };
        if journal
            .append(&JournalEntry::KvSet {
                key: present_key.clone(),
                value: present_val,
            })
            .is_err()
        {
            return Err(TestCaseError::fail("failed to append KvSet"));
        }
        drop(journal);

        let absent_key = format!("{present_key}_absent_{absent_suffix}");
        prop_assert!(template_source_from_dir(dir.path(), &[absent_key]).is_err());
    }

    #[test]
    fn prop_template_source_from_dir_tolerates_torn_final_line(
        world_id in world_id_strategy(),
        key in kv_key_strategy(),
        value in kv_val_strategy(),
        torn_fragment in "\\{\"kind\":\"kv_set\",\"key\":\"[a-z]{1,8}",
    ) {
        let Ok(dir) = tempfile::tempdir() else {
            return Err(TestCaseError::fail("failed to create tempdir"));
        };
        let journal_path = dir.path().join("journal.jsonl");
        let Ok((mut journal, _)) = FileJournal::open(&journal_path, &world_id) else {
            return Err(TestCaseError::fail("failed to open FileJournal"));
        };
        if journal
            .append(&JournalEntry::KvSet {
                key: key.clone(),
                value: value.clone(),
            })
            .is_err()
        {
            return Err(TestCaseError::fail("failed to append KvSet"));
        }
        drop(journal);

        // Append a torn final line without a closing brace or newline.
        let Ok(mut file) = std::fs::OpenOptions::new().append(true).open(&journal_path) else {
            return Err(TestCaseError::fail("failed to reopen journal for torn tail"));
        };
        if file.write_all(torn_fragment.as_bytes()).is_err() {
            return Err(TestCaseError::fail("failed to write torn tail"));
        }
        drop(file);

        let Ok(source) = template_source_from_dir(dir.path(), std::slice::from_ref(&key)) else {
            return Err(TestCaseError::fail("expected torn final line to be tolerated"));
        };
        prop_assert_eq!(source.state.get(&key).map(String::as_str), Some(value.as_str()));
    }

    #[test]
    fn prop_template_world_and_resume_clone_eq_debug(
        world_id in world_id_strategy(),
        hashes in prop::collection::vec("[0-9a-f]{16}", 0..4),
        keys in prop::collection::vec(kv_key_strategy(), 0..4),
    ) {
        let tw = TemplateWorld {
            world_id,
            installed: hashes.clone(),
            gaps: Vec::new(),
            state_keys: keys,
        };
        let tw_debug = format!("{:?}", tw);
        prop_assert_eq!(tw.clone(), tw);
        prop_assert!(!tw_debug.is_empty());

        let tr = TemplateResume {
            installed: hashes,
            gaps: Vec::new(),
        };
        let tr_debug = format!("{:?}", tr);
        prop_assert_eq!(tr.clone(), tr);
        prop_assert!(!tr_debug.is_empty());
    }
}
