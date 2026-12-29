//! Property-based tests for [`id_worlds::world_storage`] (Refs #20785).

use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf};

use id_worlds::world_storage::{
    EntryKind, FsRead, JOURNAL_FILE, MODULES_DIR, StorageError, WalkLimits, inventory_with,
};
use proptest::prelude::*;

#[derive(Default)]
struct MemFs {
    kinds: BTreeMap<PathBuf, EntryKind>,
    children: BTreeMap<PathBuf, Vec<PathBuf>>,
}

impl MemFs {
    fn add_dir(&mut self, path: &Path) {
        self.kinds.insert(path.to_path_buf(), EntryKind::Dir);
        self.children.entry(path.to_path_buf()).or_default();
        if let Some(parent) = path.parent() {
            if parent != path {
                self.children
                    .entry(parent.to_path_buf())
                    .or_default()
                    .push(path.to_path_buf());
            }
        }
    }

    fn add_entry(&mut self, path: &Path, kind: EntryKind) {
        self.kinds.insert(path.to_path_buf(), kind);
        if let Some(parent) = path.parent() {
            self.children
                .entry(parent.to_path_buf())
                .or_default()
                .push(path.to_path_buf());
        }
    }

    fn add_vanished(&mut self, path: &Path) {
        // Listed in parent directory, absent from `kinds` so `kind()` returns NotFound.
        if let Some(parent) = path.parent() {
            self.children
                .entry(parent.to_path_buf())
                .or_default()
                .push(path.to_path_buf());
        }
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
        let Some(entries) = self.children.get(path) else {
            return Err(io::Error::new(io::ErrorKind::NotFound, "missing dir"));
        };
        Ok(entries.iter().take(cap).cloned().collect())
    }
}

fn hex64(seed: u8) -> String {
    let mut s = String::with_capacity(64);
    for i in 0u8..32 {
        use std::fmt::Write as _;
        let _ = write!(s, "{:02x}", seed.wrapping_add(i));
    }
    s
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn inventory_with_classifies_files_skips_symlinks_and_nested_worlds_with_saturating_totals(
        journal_main in any::<u64>(),
        journal_siblings in prop::collection::vec(any::<u64>(), 0..5),
        module_sizes in prop::collection::vec(any::<u64>(), 0..6),
        other_sizes in prop::collection::vec(any::<u64>(), 0..6),
        symlink_count in 0usize..5,
        special_count in 0usize..5,
        nested_world_count in 0usize..4,
        vanished_count in 0usize..4,
    ) {
        let root = Path::new("/world");
        let mut fs = MemFs::default();
        fs.add_dir(root);

        fs.add_entry(&root.join(JOURNAL_FILE), EntryKind::File(journal_main));
        let mut exp_journal_bytes = journal_main;
        let mut exp_journal_files = 1u64;
        for (i, &sz) in journal_siblings.iter().enumerate() {
            fs.add_entry(&root.join(format!("{JOURNAL_FILE}.s{i}")), EntryKind::File(sz));
            exp_journal_bytes = exp_journal_bytes.saturating_add(sz);
            exp_journal_files += 1;
        }

        let modules_dir = root.join(MODULES_DIR);
        fs.add_dir(&modules_dir);
        let mut exp_mod_bytes = 0u64;
        let mut exp_mod_files = 0u64;
        for (i, &sz) in module_sizes.iter().enumerate() {
            let name = format!("{}.wasm", hex64(i as u8));
            fs.add_entry(&modules_dir.join(name), EntryKind::File(sz));
            exp_mod_bytes = exp_mod_bytes.saturating_add(sz);
            exp_mod_files += 1;
        }

        let mut exp_other_bytes = 0u64;
        let mut exp_other_files = 0u64;
        for (i, &sz) in other_sizes.iter().enumerate() {
            // Non-64-hex filename in modules/ and arbitrary files in root both count as `other`.
            fs.add_entry(&root.join(format!("extra_{i}.bin")), EntryKind::File(sz));
            exp_other_bytes = exp_other_bytes.saturating_add(sz);
            exp_other_files += 1;
        }

        for i in 0..symlink_count {
            fs.add_entry(&root.join(format!("link_{i}")), EntryKind::Symlink);
        }
        for i in 0..special_count {
            fs.add_entry(&root.join(format!("sock_{i}")), EntryKind::Other);
        }
        for i in 0..nested_world_count {
            let sub = root.join(format!("subworld_{i}"));
            fs.add_dir(&sub);
            fs.add_entry(&sub.join(JOURNAL_FILE), EntryKind::File(999));
            fs.add_entry(&sub.join("inside.dat"), EntryKind::File(888));
        }
        for i in 0..vanished_count {
            fs.add_vanished(&root.join(format!("gone_{i}")));
        }

        let Ok(inv) = inventory_with(&fs, root, WalkLimits::default()) else {
            prop_assert!(false, "valid directory inventory should succeed");
            return Ok(());
        };

        prop_assert!(!inv.exact);
        prop_assert!(!inv.truncated);
        prop_assert_eq!(inv.journal.bytes, exp_journal_bytes);
        prop_assert_eq!(inv.journal.files, exp_journal_files);
        prop_assert_eq!(inv.modules.bytes, exp_mod_bytes);
        prop_assert_eq!(inv.modules.files, exp_mod_files);
        prop_assert_eq!(inv.other.bytes, exp_other_bytes);
        prop_assert_eq!(inv.other.files, exp_other_files);
        prop_assert_eq!(
            inv.total_bytes,
            exp_journal_bytes
                .saturating_add(exp_mod_bytes)
                .saturating_add(exp_other_bytes)
        );
        prop_assert_eq!(inv.symlinks_skipped, symlink_count as u64);
        prop_assert_eq!(inv.special_files, special_count as u64);
        prop_assert_eq!(inv.nested_worlds_skipped, nested_world_count as u64);
        prop_assert_eq!(inv.vanished, vanished_count as u64);
    }

    #[test]
    fn inventory_with_enforces_entry_and_depth_walk_limits(
        file_count in 3usize..20,
        max_entries in 0u64..15,
        depth_limit in 0usize..3,
    ) {
        let root = Path::new("/bounded");
        let mut fs = MemFs::default();
        fs.add_dir(root);
        for i in 0..file_count {
            fs.add_entry(&root.join(format!("f_{i:02}.txt")), EntryKind::File(10));
        }

        let limits = WalkLimits {
            max_entries,
            max_depth: 8,
        };
        let Ok(inv) = inventory_with(&fs, root, limits) else {
            prop_assert!(false, "bounded walk should succeed");
            return Ok(());
        };

        let expected_truncated = (file_count as u64) > max_entries;
        prop_assert_eq!(inv.truncated, expected_truncated);
        prop_assert!(inv.other.files <= max_entries);

        // Depth limit check: create a 3-level nested directory tree
        let deep_root = Path::new("/deep");
        let mut dfs = MemFs::default();
        dfs.add_dir(deep_root);
        let d1 = deep_root.join("a");
        let d2 = d1.join("b");
        let d3 = d2.join("c");
        dfs.add_dir(&d1);
        dfs.add_dir(&d2);
        dfs.add_dir(&d3);
        dfs.add_entry(&d3.join("leaf.txt"), EntryKind::File(42));

        let Ok(dinv) = inventory_with(
            &dfs,
            deep_root,
            WalkLimits {
                max_entries: 100,
                max_depth: depth_limit,
            },
        ) else {
            prop_assert!(false, "depth-limited walk should succeed");
            return Ok(());
        };
        // d3 is at depth 3; any max_depth < 3 truncates before entering d3
        prop_assert!(dinv.truncated);
        prop_assert_eq!(dinv.other.files, 0);
    }

    #[test]
    fn inventory_with_rejects_missing_non_dir_and_symlink_roots(
        suffix in "[a-z]{1,6}",
    ) {
        let mut fs = MemFs::default();
        let missing = PathBuf::from(format!("/missing_{suffix}"));
        prop_assert!(matches!(
            inventory_with(&fs, &missing, WalkLimits::default()),
            Err(StorageError::NotFound(_))
        ));

        let file_root = PathBuf::from(format!("/file_{suffix}"));
        fs.kinds.insert(file_root.clone(), EntryKind::File(12));
        prop_assert!(matches!(
            inventory_with(&fs, &file_root, WalkLimits::default()),
            Err(StorageError::NotADirectory(_))
        ));

        let link_root = PathBuf::from(format!("/link_{suffix}"));
        fs.kinds.insert(link_root.clone(), EntryKind::Symlink);
        let link_with_slash = PathBuf::from(format!("/link_{suffix}/"));
        prop_assert!(matches!(
            inventory_with(&fs, &link_with_slash, WalkLimits::default()),
            Err(StorageError::RootIsSymlink(_))
        ));
    }
}
