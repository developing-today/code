//! Property-based edge-case tests for [`id_worlds::world_storage`].
//!
//! Uses a deterministic in-memory [`FsRead`] implementation to exercise root error
//! classification (including trailing-slash symlink normalization), storage class
//! accounting (`journal`, `modules`, `other`), skipped symlinks/special/vanished/
//! nested-world entries, `WalkLimits` (`max_entries`, `max_depth`), and `u64::MAX`
//! byte-count saturation.

use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf};

use id_worlds::world_storage::{
    ByteCount, EntryKind, FsRead, JOURNAL_FILE, MODULES_DIR, StorageError, WalkLimits,
    inventory_with,
};
use proptest::prelude::*;

#[derive(Default)]
struct MockFs {
    kinds: BTreeMap<PathBuf, io::Result<EntryKind>>,
    dirs: BTreeMap<PathBuf, Vec<PathBuf>>,
}

impl MockFs {
    fn add_dir(&mut self, path: impl Into<PathBuf>) {
        let p = path.into();
        self.kinds.insert(p.clone(), Ok(EntryKind::Dir));
        self.dirs.entry(p).or_default();
    }

    fn add_entry(&mut self, parent: &Path, name: &str, kind: io::Result<EntryKind>) -> PathBuf {
        let child = parent.join(name);
        self.dirs
            .entry(parent.to_path_buf())
            .or_default()
            .push(child.clone());
        if let Ok(EntryKind::Dir) = kind {
            self.dirs.entry(child.clone()).or_default();
        }
        self.kinds.insert(child.clone(), kind);
        child
    }
}

impl FsRead for MockFs {
    fn kind(&self, path: &Path) -> io::Result<EntryKind> {
        match self.kinds.get(path) {
            Some(Ok(k)) => Ok(*k),
            Some(Err(e)) => Err(io::Error::new(e.kind(), e.to_string())),
            None => Err(io::Error::new(io::ErrorKind::NotFound, "not found")),
        }
    }

    fn list(&self, path: &Path, cap: usize) -> io::Result<Vec<PathBuf>> {
        match self.dirs.get(path) {
            Some(entries) => Ok(entries.iter().take(cap).cloned().collect()),
            None => Err(io::Error::new(io::ErrorKind::NotFound, "dir not found")),
        }
    }
}

proptest! {
    #[test]
    fn root_errors_classify_missing_symlink_non_dir_and_io_with_trailing_slash(
        root_name in "[a-z]{2,10}",
        file_bytes in any::<u64>(),
    ) {
        let root = PathBuf::from(format!("/{root_name}"));
        let root_with_slash = PathBuf::from(format!("/{root_name}/"));

        // Missing root -> NotFound.
        let empty = MockFs::default();
        prop_assert!(matches!(
            inventory_with(&empty, &root, WalkLimits::default()),
            Err(StorageError::NotFound(_))
        ));

        // Symlink root (even with trailing slash) -> RootIsSymlink.
        let mut sym = MockFs::default();
        sym.kinds.insert(root.clone(), Ok(EntryKind::Symlink));
        prop_assert!(matches!(
            inventory_with(&sym, &root, WalkLimits::default()),
            Err(StorageError::RootIsSymlink(_))
        ));
        prop_assert!(matches!(
            inventory_with(&sym, &root_with_slash, WalkLimits::default()),
            Err(StorageError::RootIsSymlink(_))
        ));

        // Regular file or Other root -> NotADirectory.
        let mut reg = MockFs::default();
        reg.kinds.insert(root.clone(), Ok(EntryKind::File(file_bytes)));
        prop_assert!(matches!(
            inventory_with(&reg, &root, WalkLimits::default()),
            Err(StorageError::NotADirectory(_))
        ));
        let mut other = MockFs::default();
        other.kinds.insert(root.clone(), Ok(EntryKind::Other));
        prop_assert!(matches!(
            inventory_with(&other, &root, WalkLimits::default()),
            Err(StorageError::NotADirectory(_))
        ));

        // PermissionDenied -> StorageError::Io.
        let mut denied = MockFs::default();
        denied.kinds.insert(
            root.clone(),
            Err(io::Error::new(io::ErrorKind::PermissionDenied, "denied")),
        );
        let denied_is_io = matches!(
            inventory_with(&denied, &root, WalkLimits::default()),
            Err(StorageError::Io { .. })
        );
        prop_assert!(denied_is_io);
    }

    #[test]
    fn classification_splits_journal_modules_and_other_with_exact_total(
        j_main in 0u64..=1_000_000,
        j_lock in 0u64..=1_000_000,
        mod_bytes in 0u64..=1_000_000,
        bad_mod_bytes in 0u64..=1_000_000,
        other_bytes in 0u64..=1_000_000,
        hex_hash in "[0-9a-f]{64}",
    ) {
        let root = PathBuf::from("/world");
        let mut fs = MockFs::default();
        fs.add_dir(&root);

        fs.add_entry(&root, JOURNAL_FILE, Ok(EntryKind::File(j_main)));
        fs.add_entry(&root, "journal.jsonl.lock", Ok(EntryKind::File(j_lock)));
        // Prefix without dot is NOT a journal sibling.
        fs.add_entry(&root, "journal.jsonl_extra", Ok(EntryKind::File(other_bytes)));

        let mods = fs.add_entry(&root, MODULES_DIR, Ok(EntryKind::Dir));
        fs.add_entry(&mods, &format!("{hex_hash}.wasm"), Ok(EntryKind::File(mod_bytes)));
        fs.add_entry(&mods, "not-64-hex.wasm", Ok(EntryKind::File(bad_mod_bytes)));

        let inv = inventory_with(&fs, &root, WalkLimits::default())
            .map_err(|err| TestCaseError::fail(format!("inventory failed: {err}")))?;

        prop_assert!(!inv.exact);
        prop_assert!(!inv.truncated);
        prop_assert_eq!(
            inv.journal,
            ByteCount {
                bytes: j_main + j_lock,
                files: 2,
            }
        );
        prop_assert_eq!(
            inv.modules,
            ByteCount {
                bytes: mod_bytes,
                files: 1,
            }
        );
        prop_assert_eq!(
            inv.other,
            ByteCount {
                bytes: other_bytes + bad_mod_bytes,
                files: 2,
            }
        );
        prop_assert_eq!(
            inv.total_bytes,
            inv.journal.bytes + inv.modules.bytes + inv.other.bytes
        );
    }

    #[test]
    fn symlinks_special_vanished_and_nested_worlds_are_counted_and_isolated(
        n_sym in 0usize..=5,
        n_spec in 0usize..=5,
        n_van in 0usize..=5,
        n_nested in 0usize..=4,
        nested_journal_is_symlink in any::<bool>(),
    ) {
        let root = PathBuf::from("/world");
        let mut fs = MockFs::default();
        fs.add_dir(&root);

        for i in 0..n_sym {
            fs.add_entry(&root, &format!("sym-{i}"), Ok(EntryKind::Symlink));
        }
        for i in 0..n_spec {
            fs.add_entry(&root, &format!("sock-{i}"), Ok(EntryKind::Other));
        }
        for i in 0..n_van {
            fs.add_entry(
                &root,
                &format!("gone-{i}"),
                Err(io::Error::new(io::ErrorKind::NotFound, "vanished")),
            );
        }
        for i in 0..n_nested {
            let child = fs.add_entry(&root, &format!("subworld-{i}"), Ok(EntryKind::Dir));
            let j_kind = if nested_journal_is_symlink {
                EntryKind::Symlink
            } else {
                EntryKind::File(999)
            };
            fs.add_entry(&child, JOURNAL_FILE, Ok(j_kind));
            fs.add_entry(&child, "hidden.bin", Ok(EntryKind::File(12_345)));
        }

        let inv = inventory_with(&fs, &root, WalkLimits::default())
            .map_err(|err| TestCaseError::fail(format!("inventory failed: {err}")))?;

        prop_assert_eq!(inv.symlinks_skipped, u64::try_from(n_sym).unwrap_or(0));
        prop_assert_eq!(inv.special_files, u64::try_from(n_spec).unwrap_or(0));
        prop_assert_eq!(inv.vanished, u64::try_from(n_van).unwrap_or(0));
        prop_assert_eq!(inv.nested_worlds_skipped, u64::try_from(n_nested).unwrap_or(0));
        // Nested world contents must never be entered or counted.
        prop_assert_eq!(inv.total_bytes, 0);
        prop_assert!(!inv.truncated);
    }

    #[test]
    fn walk_limits_max_entries_bounds_examination_and_sets_truncated(
        total_files in 1usize..=20,
        max_entries in 0u64..=25,
    ) {
        let root = PathBuf::from("/world");
        let mut fs = MockFs::default();
        fs.add_dir(&root);

        for i in 0..total_files {
            fs.add_entry(&root, &format!("f-{i:02}.dat"), Ok(EntryKind::File(10)));
        }

        let limits = WalkLimits {
            max_entries,
            max_depth: 8,
        };
        let inv = inventory_with(&fs, &root, limits)
            .map_err(|err| TestCaseError::fail(format!("inventory failed: {err}")))?;

        let total_u64 = u64::try_from(total_files).unwrap_or(0);
        prop_assert_eq!(inv.truncated, total_u64 > max_entries);
        prop_assert_eq!(inv.other.files, total_u64.min(max_entries));
        prop_assert_eq!(inv.total_bytes, inv.other.files.saturating_mul(10));
    }

    #[test]
    fn walk_limits_max_depth_truncates_deep_subdirectories(
        chain_depth in 1usize..=5,
        max_depth in 0usize..=6,
    ) {
        let root = PathBuf::from("/world");
        let mut fs = MockFs::default();
        fs.add_dir(&root);

        let mut cur = root.clone();
        for level in 0..chain_depth {
            cur = fs.add_entry(&cur, &format!("d{level}"), Ok(EntryKind::Dir));
        }
        fs.add_entry(&cur, "leaf.bin", Ok(EntryKind::File(77)));

        let limits = WalkLimits {
            max_entries: 1_000,
            max_depth,
        };
        let inv = inventory_with(&fs, &root, limits)
            .map_err(|err| TestCaseError::fail(format!("inventory failed: {err}")))?;

        if max_depth < chain_depth {
            prop_assert!(inv.truncated);
            prop_assert_eq!(inv.other.files, 0);
            prop_assert_eq!(inv.total_bytes, 0);
        } else {
            prop_assert!(!inv.truncated);
            prop_assert_eq!(inv.other.files, 1);
            prop_assert_eq!(inv.total_bytes, 77);
        }
    }

    #[test]
    fn u64_max_file_sizes_saturate_without_overflow(
        a in (u64::MAX - 100)..=u64::MAX,
        b in (u64::MAX - 100)..=u64::MAX,
        c in (u64::MAX - 100)..=u64::MAX,
    ) {
        let root = PathBuf::from("/world");
        let mut fs = MockFs::default();
        fs.add_dir(&root);

        fs.add_entry(&root, JOURNAL_FILE, Ok(EntryKind::File(a)));
        fs.add_entry(&root, "journal.jsonl.bak", Ok(EntryKind::File(b)));
        fs.add_entry(&root, "extra.bin", Ok(EntryKind::File(c)));

        let inv = inventory_with(&fs, &root, WalkLimits::default())
            .map_err(|err| TestCaseError::fail(format!("inventory failed: {err}")))?;

        prop_assert_eq!(inv.journal.bytes, a.saturating_add(b));
        prop_assert_eq!(inv.other.bytes, c);
        prop_assert_eq!(inv.total_bytes, u64::MAX);
    }
}
