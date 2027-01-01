//! Property-based tests for `id_worlds::world_storage` classification,
//! symlink/nested-world skipping, `WalkLimits` truncation, and vanished-entry
//! resilience via in-memory `FsRead` (Refs #20785).

use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf};

use id_worlds::world_storage::{
    ByteCount, EntryKind, FsRead, JOURNAL_FILE, MODULES_DIR, StorageError, WalkLimits,
    inventory_with,
};
use proptest::prelude::*;

#[derive(Default)]
struct MemFs {
    kinds: BTreeMap<PathBuf, EntryKind>,
    children: BTreeMap<PathBuf, Vec<PathBuf>>,
}

impl MemFs {
    fn add_dir(&mut self, path: impl Into<PathBuf>) {
        let p = path.into();
        self.kinds.insert(p.clone(), EntryKind::Dir);
        self.children.entry(p).or_default();
    }

    fn add_entry(&mut self, parent: &Path, name: &str, kind: EntryKind) -> PathBuf {
        let child = parent.join(name);
        self.kinds.insert(child.clone(), kind);
        self.children
            .entry(parent.to_path_buf())
            .or_default()
            .push(child.clone());
        child
    }

    fn add_vanished(&mut self, parent: &Path, name: &str) {
        let child = parent.join(name);
        self.children
            .entry(parent.to_path_buf())
            .or_default()
            .push(child);
    }
}

impl FsRead for MemFs {
    fn kind(&self, path: &Path) -> io::Result<EntryKind> {
        self.kinds
            .get(path)
            .copied()
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "missing"))
    }

    fn list(&self, path: &Path, cap: usize) -> io::Result<Vec<PathBuf>> {
        self.children
            .get(path)
            .map(|items| items.iter().take(cap).cloned().collect())
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "missing dir"))
    }
}

proptest! {
    #[test]
    fn inventory_classifies_storage_classes_and_skips_symlinks_specials_and_nested_worlds(
        journal_bytes in 0u64..=100_000,
        lock_bytes in 0u64..=10_000,
        module_sizes in proptest::collection::vec(0u64..=100_000, 0..=4),
        other_sizes in proptest::collection::vec(0u64..=100_000, 0..=4),
        symlinks in 0usize..=3,
        specials in 0usize..=3,
        nested_worlds in 0usize..=2,
    ) {
        let root = Path::new("/world");
        let mut fs = MemFs::default();
        fs.add_dir(root);

        fs.add_entry(root, JOURNAL_FILE, EntryKind::File(journal_bytes));
        fs.add_entry(root, "journal.jsonl.lock", EntryKind::File(lock_bytes));

        let modules_dir = fs.add_entry(root, MODULES_DIR, EntryKind::Dir);
        fs.children.entry(modules_dir.clone()).or_default();
        let mut expected_mod_bytes = 0u64;
        for (idx, size) in module_sizes.iter().copied().enumerate() {
            let hex = format!("{idx:064x}.wasm");
            fs.add_entry(&modules_dir, &hex, EntryKind::File(size));
            expected_mod_bytes = expected_mod_bytes.saturating_add(size);
        }

        let mut expected_other_bytes = 0u64;
        for (idx, size) in other_sizes.iter().copied().enumerate() {
            let name = format!("extra-{idx}.bin");
            fs.add_entry(root, &name, EntryKind::File(size));
            expected_other_bytes = expected_other_bytes.saturating_add(size);
        }

        for idx in 0..symlinks {
            fs.add_entry(root, &format!("link-{idx}"), EntryKind::Symlink);
        }
        for idx in 0..specials {
            fs.add_entry(root, &format!("sock-{idx}"), EntryKind::Other);
        }
        for idx in 0..nested_worlds {
            let nested = fs.add_entry(root, &format!("subworld-{idx}"), EntryKind::Dir);
            fs.children.entry(nested.clone()).or_default();
            fs.add_entry(&nested, JOURNAL_FILE, EntryKind::File(9999));
        }

        let res = inventory_with(&fs, root, WalkLimits::default());
        prop_assert!(res.is_ok());
        if let Ok(inv) = res {
            let expected_journal = ByteCount {
                bytes: journal_bytes.saturating_add(lock_bytes),
                files: 2,
            };
            let expected_modules = ByteCount {
                bytes: expected_mod_bytes,
                files: u64::try_from(module_sizes.len()).unwrap_or(u64::MAX),
            };
            let expected_other = ByteCount {
                bytes: expected_other_bytes,
                files: u64::try_from(other_sizes.len()).unwrap_or(u64::MAX),
            };

            prop_assert_eq!(inv.journal, expected_journal);
            prop_assert_eq!(inv.modules, expected_modules);
            prop_assert_eq!(inv.other, expected_other);
            prop_assert_eq!(
                inv.total_bytes,
                expected_journal
                    .bytes
                    .saturating_add(expected_modules.bytes)
                    .saturating_add(expected_other.bytes)
            );
            prop_assert!(!inv.exact);
            prop_assert!(!inv.truncated);
            prop_assert_eq!(inv.vanished, 0);
            prop_assert_eq!(
                inv.symlinks_skipped,
                u64::try_from(symlinks).unwrap_or(u64::MAX)
            );
            prop_assert_eq!(
                inv.special_files,
                u64::try_from(specials).unwrap_or(u64::MAX)
            );
            prop_assert_eq!(
                inv.nested_worlds_skipped,
                u64::try_from(nested_worlds).unwrap_or(u64::MAX)
            );
        }
    }

    #[test]
    fn inventory_enforces_max_entries_and_counts_vanished_entries(
        file_count in 2usize..=10,
        limit_fraction in 1usize..=9,
        vanished_count in 0usize..=4,
    ) {
        let root = Path::new("/world");
        let mut fs = MemFs::default();
        fs.add_dir(root);
        for idx in 0..file_count {
            fs.add_entry(root, &format!("f-{idx:02}.dat"), EntryKind::File(10));
        }

        let max_entries = u64::try_from(limit_fraction.min(file_count.saturating_sub(1))).unwrap_or(1);
        let limited = inventory_with(
            &fs,
            root,
            WalkLimits {
                max_entries,
                max_depth: 4,
            },
        );
        prop_assert!(limited.is_ok());
        if let Ok(inv) = limited {
            prop_assert!(inv.truncated);
            prop_assert!(inv.other.files <= max_entries);
        }

        // Vanished entries are counted cleanly without error.
        let mut vanish_fs = MemFs::default();
        vanish_fs.add_dir(root);
        for idx in 0..vanished_count {
            vanish_fs.add_vanished(root, &format!("gone-{idx}"));
        }
        let vanish_res = inventory_with(&vanish_fs, root, WalkLimits::default());
        prop_assert!(vanish_res.is_ok());
        if let Ok(inv) = vanish_res {
            prop_assert_eq!(
                inv.vanished,
                u64::try_from(vanished_count).unwrap_or(u64::MAX)
            );
            prop_assert!(!inv.truncated);
        }
    }

    #[test]
    fn inventory_rejects_missing_symlink_or_non_dir_roots(
        name in "[a-z][a-z0-9-]{1,12}",
    ) {
        let root = PathBuf::from(format!("/{name}"));
        let empty = MemFs::default();
        prop_assert!(matches!(
            inventory_with(&empty, &root, WalkLimits::default()),
            Err(StorageError::NotFound(_))
        ));

        let mut sym_fs = MemFs::default();
        sym_fs.kinds.insert(root.clone(), EntryKind::Symlink);
        let trailing = PathBuf::from(format!("/{name}/"));
        prop_assert!(matches!(
            inventory_with(&sym_fs, &trailing, WalkLimits::default()),
            Err(StorageError::RootIsSymlink(_))
        ));

        let mut file_fs = MemFs::default();
        file_fs.kinds.insert(root.clone(), EntryKind::File(42));
        prop_assert!(matches!(
            inventory_with(&file_fs, &root, WalkLimits::default()),
            Err(StorageError::NotADirectory(_))
        ));
    }
}
