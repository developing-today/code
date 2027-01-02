//! Property-based integration invariants for `id_worlds::world_storage`.
//!
//! Verifies file classification (`journal`, `modules`, `other`), saturating
//! total byte conservation, nested-world skipping, `WalkLimits` truncation
//! bounds, vanished entry accounting, and root validation error variants
//! through a deterministic in-memory `FsRead` implementation.

use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf};

use id_worlds::world_storage::{
    ByteCount, EntryKind, FsRead, JOURNAL_FILE, MODULES_DIR, StorageError, WalkLimits,
    inventory_with,
};
use proptest::prelude::*;

const VALID_MODULE_HASH: &str =
    "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

#[derive(Default)]
struct MockFs {
    entries: BTreeMap<PathBuf, EntryKind>,
    children: BTreeMap<PathBuf, Vec<PathBuf>>,
}

impl MockFs {
    fn add_dir(&mut self, dir: PathBuf) {
        if let Some(parent) = dir.parent()
            && !parent.as_os_str().is_empty()
            && parent != dir
            && self.entries.contains_key(parent)
        {
            self.children
                .entry(parent.to_path_buf())
                .or_default()
                .push(dir.clone());
        }
        self.entries.insert(dir.clone(), EntryKind::Dir);
        self.children.entry(dir).or_default();
    }

    fn add_entry(&mut self, path: PathBuf, kind: EntryKind) {
        if let Some(parent) = path.parent() {
            self.children
                .entry(parent.to_path_buf())
                .or_default()
                .push(path.clone());
        }
        self.entries.insert(path, kind);
    }

    fn add_vanished_child(&mut self, dir: &Path, child: PathBuf) {
        self.children
            .entry(dir.to_path_buf())
            .or_default()
            .push(child);
    }
}

impl FsRead for MockFs {
    fn kind(&self, path: &Path) -> io::Result<EntryKind> {
        self.entries
            .get(path)
            .copied()
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "not found"))
    }

    fn list(&self, dir: &Path, cap: usize) -> io::Result<Vec<PathBuf>> {
        self.children
            .get(dir)
            .map(|items| items.iter().take(cap).cloned().collect())
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "dir not found"))
    }
}

proptest! {
    #[test]
    fn prop_inventory_classifies_journal_modules_and_other_with_saturating_totals(
        journal_sizes in proptest::collection::vec(0u64..=10_000_000u64, 0..=4),
        module_sizes in proptest::collection::vec(0u64..=10_000_000u64, 0..=4),
        other_sizes in proptest::collection::vec(0u64..=10_000_000u64, 0..=4),
        symlink_count in 0usize..=4usize,
        special_count in 0usize..=4usize,
        as_of_unix_ms in any::<u64>(),
    ) {
        let root = PathBuf::from("/world");
        let mut fs = MockFs::default();
        fs.add_dir(root.clone());

        let mut expected_journal = ByteCount::default();
        for (idx, size) in journal_sizes.iter().enumerate() {
            let name = if idx == 0 {
                JOURNAL_FILE.to_owned()
            } else {
                format!("{JOURNAL_FILE}.seg{idx}")
            };
            fs.add_entry(root.join(name), EntryKind::File(*size));
            expected_journal.bytes = expected_journal.bytes.saturating_add(*size);
            expected_journal.files = expected_journal.files.saturating_add(1);
        }

        let mut expected_modules = ByteCount::default();
        if !module_sizes.is_empty() {
            let modules_dir = root.join(MODULES_DIR);
            fs.add_dir(modules_dir.clone());
            for (idx, size) in module_sizes.iter().enumerate() {
                let prefix = format!("{idx:02x}");
                let hash = format!("{prefix}{}", &VALID_MODULE_HASH[2..]);
                fs.add_entry(modules_dir.join(format!("{hash}.wasm")), EntryKind::File(*size));
                expected_modules.bytes = expected_modules.bytes.saturating_add(*size);
                expected_modules.files = expected_modules.files.saturating_add(1);
            }
        }

        let mut expected_other = ByteCount::default();
        for (idx, size) in other_sizes.iter().enumerate() {
            fs.add_entry(root.join(format!("blob_{idx}.dat")), EntryKind::File(*size));
            expected_other.bytes = expected_other.bytes.saturating_add(*size);
            expected_other.files = expected_other.files.saturating_add(1);
        }

        for idx in 0..symlink_count {
            fs.add_entry(root.join(format!("link_{idx}")), EntryKind::Symlink);
        }
        for idx in 0..special_count {
            fs.add_entry(root.join(format!("fifo_{idx}")), EntryKind::Other);
        }

        let Ok(report) = inventory_with(&fs, &root, WalkLimits::default(), as_of_unix_ms) else {
            return Err(TestCaseError::fail("inventory_with unexpectedly failed"));
        };
        let Ok(expected_symlinks) = u64::try_from(symlink_count) else {
            return Err(TestCaseError::fail("symlink_count conversion failed"));
        };
        let Ok(expected_special) = u64::try_from(special_count) else {
            return Err(TestCaseError::fail("special_count conversion failed"));
        };

        prop_assert_eq!(report.journal, expected_journal);
        prop_assert_eq!(report.modules, expected_modules);
        prop_assert_eq!(report.other, expected_other);
        prop_assert_eq!(
            report.total_bytes,
            report
                .journal
                .bytes
                .saturating_add(report.modules.bytes)
                .saturating_add(report.other.bytes)
        );
        prop_assert_eq!(report.symlinks_skipped, expected_symlinks);
        prop_assert_eq!(report.special_files, expected_special);
        prop_assert_eq!(report.nested_worlds_skipped, 0);
        prop_assert_eq!(report.vanished, 0);
        prop_assert!(!report.exact);
        prop_assert!(!report.truncated);
        prop_assert_eq!(report.as_of_unix_ms, as_of_unix_ms);
    }

    #[test]
    fn prop_nested_world_directories_are_skipped_and_inner_bytes_excluded(
        nested_count in 1usize..=5usize,
        inner_bytes in 1u64..=1_000_000u64,
        root_bytes in 0u64..=1_000_000u64,
        marker_is_symlink in any::<bool>(),
    ) {
        let root = PathBuf::from("/world");
        let mut fs = MockFs::default();
        fs.add_dir(root.clone());
        fs.add_entry(root.join("readme.txt"), EntryKind::File(root_bytes));

        for idx in 0..nested_count {
            let sub = root.join(format!("nested_{idx}"));
            fs.add_dir(sub.clone());
            let marker_kind = if marker_is_symlink {
                EntryKind::Symlink
            } else {
                EntryKind::File(inner_bytes)
            };
            fs.add_entry(sub.join(JOURNAL_FILE), marker_kind);
            fs.add_entry(sub.join("payload.bin"), EntryKind::File(inner_bytes));
        }

        let Ok(report) = inventory_with(&fs, &root, WalkLimits::default(), 42) else {
            return Err(TestCaseError::fail("inventory_with unexpectedly failed"));
        };
        let Ok(expected_nested) = u64::try_from(nested_count) else {
            return Err(TestCaseError::fail("nested_count conversion failed"));
        };

        prop_assert_eq!(report.nested_worlds_skipped, expected_nested);
        prop_assert_eq!(report.journal, ByteCount::default());
        prop_assert_eq!(report.modules, ByteCount::default());
        prop_assert_eq!(
            report.other,
            ByteCount {
                bytes: root_bytes,
                files: 1,
            }
        );
        prop_assert_eq!(report.total_bytes, root_bytes);
        prop_assert!(!report.truncated);
    }

    #[test]
    fn prop_walk_limits_max_entries_sets_truncated_and_bounds_counted_files(
        file_count in 2usize..=12usize,
        max_entries_offset in 1usize..=11usize,
    ) {
        let max_entries = max_entries_offset.min(file_count - 1);
        let root = PathBuf::from("/world");
        let mut fs = MockFs::default();
        fs.add_dir(root.clone());
        for idx in 0..file_count {
            fs.add_entry(root.join(format!("f_{idx:02}.dat")), EntryKind::File(10));
        }

        let Ok(max_entries_u64) = u64::try_from(max_entries) else {
            return Err(TestCaseError::fail("max_entries conversion failed"));
        };
        let limits = WalkLimits {
            max_entries: max_entries_u64,
            max_depth: 32,
        };
        let Ok(report) = inventory_with(&fs, &root, limits, 0) else {
            return Err(TestCaseError::fail("inventory_with unexpectedly failed"));
        };

        let counted_files = report
            .journal
            .files
            .saturating_add(report.modules.files)
            .saturating_add(report.other.files);
        prop_assert!(report.truncated);
        prop_assert!(counted_files <= max_entries_u64);
    }

    #[test]
    fn prop_vanished_entries_and_root_errors_are_accounted(
        vanished_count in 1usize..=6usize,
        root_file_bytes in any::<u64>(),
    ) {
        let root = PathBuf::from("/world");
        let mut fs = MockFs::default();
        fs.add_dir(root.clone());
        for idx in 0..vanished_count {
            fs.add_vanished_child(&root, root.join(format!("ghost_{idx}.tmp")));
        }

        let Ok(report) = inventory_with(&fs, &root, WalkLimits::default(), 99) else {
            return Err(TestCaseError::fail("inventory_with on vanished children failed"));
        };
        let Ok(expected_vanished) = u64::try_from(vanished_count) else {
            return Err(TestCaseError::fail("vanished_count conversion failed"));
        };
        prop_assert_eq!(report.vanished, expected_vanished);
        prop_assert_eq!(report.total_bytes, 0);

        let missing_res = inventory_with(&fs, Path::new("/missing"), WalkLimits::default(), 0);
        prop_assert!(matches!(missing_res, Err(StorageError::NotFound(_))));

        let mut sym_fs = MockFs::default();
        sym_fs.entries.insert(root.clone(), EntryKind::Symlink);
        let sym_res = inventory_with(&sym_fs, &root, WalkLimits::default(), 0);
        prop_assert!(matches!(sym_res, Err(StorageError::RootIsSymlink(_))));

        let mut file_fs = MockFs::default();
        file_fs
            .entries
            .insert(root.clone(), EntryKind::File(root_file_bytes));
        let file_res = inventory_with(&file_fs, &root, WalkLimits::default(), 0);
        prop_assert!(matches!(file_res, Err(StorageError::NotADirectory(_))));
    }
}
