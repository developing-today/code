//! Property-based tests for `id_worlds::world_storage` read-only walk
//! classification, `WalkLimits` truncation, root error guards, and vanished
//! entry accounting via an in-memory `FsRead` double.

#![forbid(unsafe_code)]

use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf};

use id_worlds::world_storage::{
    EntryKind, FsRead, JOURNAL_FILE, MODULES_DIR, StorageError, WalkLimits, inventory_with,
};
use proptest::prelude::*;

#[derive(Clone, Debug)]
enum MemNode {
    File(u64),
    Dir(Vec<PathBuf>),
    Symlink,
    Other,
    Vanished,
    PermissionDenied,
}

#[derive(Default, Debug)]
struct MemFs {
    nodes: BTreeMap<PathBuf, MemNode>,
}

impl MemFs {
    fn insert_dir(&mut self, path: PathBuf, children: Vec<PathBuf>) {
        self.nodes.insert(path, MemNode::Dir(children));
    }

    fn insert_node(&mut self, path: PathBuf, node: MemNode) {
        self.nodes.insert(path, node);
    }
}

impl FsRead for MemFs {
    fn kind(&self, path: &Path) -> io::Result<EntryKind> {
        match self.nodes.get(path) {
            Some(MemNode::File(n)) => Ok(EntryKind::File(*n)),
            Some(MemNode::Dir(_)) => Ok(EntryKind::Dir),
            Some(MemNode::Symlink) => Ok(EntryKind::Symlink),
            Some(MemNode::Other) => Ok(EntryKind::Other),
            Some(MemNode::Vanished) | None => {
                Err(io::Error::new(io::ErrorKind::NotFound, "not found"))
            }
            Some(MemNode::PermissionDenied) => {
                Err(io::Error::new(io::ErrorKind::PermissionDenied, "denied"))
            }
        }
    }

    fn list(&self, path: &Path, cap: usize) -> io::Result<Vec<PathBuf>> {
        match self.nodes.get(path) {
            Some(MemNode::Dir(children)) => Ok(children.iter().take(cap).cloned().collect()),
            Some(MemNode::Vanished) | None => {
                Err(io::Error::new(io::ErrorKind::NotFound, "not found"))
            }
            Some(MemNode::PermissionDenied) => {
                Err(io::Error::new(io::ErrorKind::PermissionDenied, "denied"))
            }
            Some(_) => Err(io::Error::other("not a dir")),
        }
    }
}

fn hex64_str() -> impl Strategy<Value = String> {
    "[0-9a-f]{64}"
}

proptest! {
    #[test]
    fn untruncated_walk_classifies_totals_and_skips_nested_world(
        journal_bytes in 0u64..100_000,
        sibling_bytes in 0u64..100_000,
        mod_entries in prop::collection::vec((hex64_str(), 0u64..100_000), 0..5),
        other_sizes in prop::collection::vec(0u64..100_000, 0..5),
        symlink_count in 0usize..4,
        special_count in 0usize..4,
        nested_file_bytes in 1u64..50_000,
    ) {
        let root = PathBuf::from("/world");
        let mut fs = MemFs::default();
        let mut root_children = Vec::new();

        // Root journal.jsonl + journal.jsonl.lock
        let j_main = root.join(JOURNAL_FILE);
        let j_lock = root.join(format!("{JOURNAL_FILE}.lock"));
        root_children.push(j_main.clone());
        root_children.push(j_lock.clone());
        fs.insert_node(j_main, MemNode::File(journal_bytes));
        fs.insert_node(j_lock, MemNode::File(sibling_bytes));

        // modules/<64-hex>.wasm + one non-matching modules/readme.txt
        let mod_dir = root.join(MODULES_DIR);
        let mut mod_children = Vec::new();
        let mut seen_hashes = std::collections::BTreeSet::new();
        let mut expected_mod_bytes: u64 = 0;
        let mut expected_mod_files: u64 = 0;
        for (h, sz) in mod_entries {
            if seen_hashes.insert(h.clone()) {
                let p = mod_dir.join(format!("{h}.wasm"));
                mod_children.push(p.clone());
                fs.insert_node(p, MemNode::File(sz));
                expected_mod_bytes = expected_mod_bytes.saturating_add(sz);
                expected_mod_files = expected_mod_files.saturating_add(1);
            }
        }
        let non_wasm = mod_dir.join("notes.txt");
        mod_children.push(non_wasm.clone());
        fs.insert_node(non_wasm, MemNode::File(77));
        root_children.push(mod_dir.clone());
        fs.insert_dir(mod_dir, mod_children);

        // Other root files
        let mut expected_other_bytes: u64 = 77;
        let mut expected_other_files: u64 = 1;
        for (idx, sz) in other_sizes.into_iter().enumerate() {
            let p = root.join(format!("extra_{idx}.bin"));
            root_children.push(p.clone());
            fs.insert_node(p, MemNode::File(sz));
            expected_other_bytes = expected_other_bytes.saturating_add(sz);
            expected_other_files = expected_other_files.saturating_add(1);
        }

        // Symlinks and special files
        for idx in 0..symlink_count {
            let p = root.join(format!("link_{idx}"));
            root_children.push(p.clone());
            fs.insert_node(p, MemNode::Symlink);
        }
        for idx in 0..special_count {
            let p = root.join(format!("sock_{idx}"));
            root_children.push(p.clone());
            fs.insert_node(p, MemNode::Other);
        }

        // Nested world directory containing its own journal.jsonl (must be skipped)
        let nested_dir = root.join("child_world");
        let nested_j = nested_dir.join(JOURNAL_FILE);
        let nested_payload = nested_dir.join("hidden.dat");
        fs.insert_dir(nested_dir.clone(), vec![nested_j.clone(), nested_payload.clone()]);
        fs.insert_node(nested_j, MemNode::File(nested_file_bytes));
        fs.insert_node(nested_payload, MemNode::File(nested_file_bytes));
        root_children.push(nested_dir);

        fs.insert_dir(root.clone(), root_children);

        let Ok(inv) = inventory_with(&fs, &root, WalkLimits::default()) else {
            return Err(TestCaseError::fail("inventory_with failed on valid MemFs"));
        };

        prop_assert!(!inv.exact);
        prop_assert!(!inv.truncated);
        prop_assert_eq!(inv.journal.files, 2);
        prop_assert_eq!(inv.journal.bytes, journal_bytes.saturating_add(sibling_bytes));
        prop_assert_eq!(inv.modules.files, expected_mod_files);
        prop_assert_eq!(inv.modules.bytes, expected_mod_bytes);
        prop_assert_eq!(inv.other.files, expected_other_files);
        prop_assert_eq!(inv.other.bytes, expected_other_bytes);
        prop_assert_eq!(
            inv.total_bytes,
            inv.journal
                .bytes
                .saturating_add(inv.modules.bytes)
                .saturating_add(inv.other.bytes)
        );
        prop_assert_eq!(inv.symlinks_skipped, u64::try_from(symlink_count).unwrap_or(0));
        prop_assert_eq!(inv.special_files, u64::try_from(special_count).unwrap_or(0));
        prop_assert_eq!(inv.nested_worlds_skipped, 1);
        prop_assert_eq!(inv.vanished, 0);
    }

    #[test]
    fn max_entries_truncates_and_bounds_file_count(
        max_entries in 1u64..8,
        extra in 1usize..6,
    ) {
        let root = PathBuf::from("/bounded");
        let mut fs = MemFs::default();
        let total_files = usize::try_from(max_entries).unwrap_or(1).saturating_add(extra);
        let mut children = Vec::with_capacity(total_files);
        for idx in 0..total_files {
            let p = root.join(format!("f_{idx:03}.dat"));
            children.push(p.clone());
            fs.insert_node(p, MemNode::File(10));
        }
        fs.insert_dir(root.clone(), children);

        let limits = WalkLimits {
            max_entries,
            max_depth: 8,
        };
        let Ok(inv) = inventory_with(&fs, &root, limits) else {
            return Err(TestCaseError::fail("inventory_with failed on bounded MemFs"));
        };
        prop_assert!(inv.truncated);
        prop_assert!(inv.other.files <= max_entries);
        prop_assert_eq!(inv.total_bytes, inv.other.bytes);
    }

    #[test]
    fn max_depth_truncates_deep_directory_chains(
        max_depth in 0usize..4,
        leaf_bytes in 1u64..10_000,
    ) {
        let root = PathBuf::from("/deep");
        let mut fs = MemFs::default();
        let mut cur = root.clone();
        for level in 0..=max_depth {
            let next = cur.join(format!("d_{level}"));
            fs.insert_dir(cur, vec![next.clone()]);
            cur = next;
        }
        let leaf = cur.join("leaf.bin");
        fs.insert_dir(cur, vec![leaf.clone()]);
        fs.insert_node(leaf, MemNode::File(leaf_bytes));

        let limits = WalkLimits {
            max_entries: 1000,
            max_depth,
        };
        let Ok(inv) = inventory_with(&fs, &root, limits) else {
            return Err(TestCaseError::fail("inventory_with failed on deep MemFs"));
        };
        prop_assert!(inv.truncated);
        prop_assert_eq!(inv.total_bytes, 0);
    }

    #[test]
    fn root_errors_and_trailing_slash_symlink_are_rejected(
        root_name in "[a-z]{2,10}",
    ) {
        let root = PathBuf::from(format!("/{root_name}"));
        let root_with_slash = PathBuf::from(format!("/{root_name}/"));

        // Missing root
        let empty_fs = MemFs::default();
        prop_assert!(matches!(
            inventory_with(&empty_fs, &root, WalkLimits::default()),
            Err(StorageError::NotFound(_))
        ));

        // Symlink root (including with trailing slash)
        let mut sym_fs = MemFs::default();
        sym_fs.insert_node(root.clone(), MemNode::Symlink);
        prop_assert!(matches!(
            inventory_with(&sym_fs, &root_with_slash, WalkLimits::default()),
            Err(StorageError::RootIsSymlink(_))
        ));

        // File root
        let mut file_fs = MemFs::default();
        file_fs.insert_node(root.clone(), MemNode::File(42));
        prop_assert!(matches!(
            inventory_with(&file_fs, &root, WalkLimits::default()),
            Err(StorageError::NotADirectory(_))
        ));

        // Non-NotFound I/O error on root
        let mut err_fs = MemFs::default();
        err_fs.insert_node(root.clone(), MemNode::PermissionDenied);
        prop_assert!(matches!(
            inventory_with(&err_fs, &root, WalkLimits::default()),
            Err(StorageError::Io { .. })
        ), "expected Io for permission-denied root");
    }

    #[test]
    fn vanished_entries_are_counted_without_error(
        vanished_count in 1usize..8,
        live_bytes in 0u64..50_000,
    ) {
        let root = PathBuf::from("/racy");
        let mut fs = MemFs::default();
        let mut children = Vec::new();
        for idx in 0..vanished_count {
            let p = root.join(format!("gone_{idx}.tmp"));
            children.push(p.clone());
            fs.insert_node(p, MemNode::Vanished);
        }
        let live = root.join(JOURNAL_FILE);
        children.push(live.clone());
        fs.insert_node(live, MemNode::File(live_bytes));
        fs.insert_dir(root.clone(), children);

        let Ok(inv) = inventory_with(&fs, &root, WalkLimits::default()) else {
            return Err(TestCaseError::fail("inventory_with failed on vanished entries"));
        };
        prop_assert_eq!(inv.vanished, u64::try_from(vanished_count).unwrap_or(0));
        prop_assert_eq!(inv.journal.files, 1);
        prop_assert_eq!(inv.total_bytes, live_bytes);
    }
}
