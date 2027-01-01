//! Property-based and boundary audit tests for `id_worlds::world_storage`
//! (`pkgs/id/crates/id-worlds/src/world_storage.rs`).
//!
//! Refs #11776, Refs #20785.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeMap;
use std::error::Error;
use std::io;
use std::path::{Path, PathBuf};

use id_worlds::world_storage::{
    ByteCount, EntryKind, FsRead, JOURNAL_FILE, MODULES_DIR, StorageError, StorageInventory,
    WalkLimits, inventory_with,
};
use proptest::prelude::*;

/// In-memory `FsRead` fixture supporting deterministic listings, vanished
/// entries, and injected per-path I/O failures.
struct MemFs {
    kinds: BTreeMap<PathBuf, io::Result<EntryKind>>,
    listings: BTreeMap<PathBuf, io::Result<Vec<PathBuf>>>,
}

impl MemFs {
    fn new() -> Self {
        Self {
            kinds: BTreeMap::new(),
            listings: BTreeMap::new(),
        }
    }

    fn insert_kind(&mut self, path: PathBuf, kind: EntryKind) {
        self.kinds.insert(path, Ok(kind));
    }

    fn insert_kind_err(&mut self, path: PathBuf, kind: io::ErrorKind) {
        self.kinds.insert(path, Err(io::Error::from(kind)));
    }

    fn insert_listing(&mut self, dir: PathBuf, entries: Vec<PathBuf>) {
        self.listings.insert(dir, Ok(entries));
    }

    fn insert_listing_err(&mut self, dir: PathBuf, kind: io::ErrorKind) {
        self.listings.insert(dir, Err(io::Error::from(kind)));
    }
}

impl FsRead for MemFs {
    fn kind(&self, path: &Path) -> io::Result<EntryKind> {
        match self.kinds.get(path) {
            Some(Ok(kind)) => Ok(*kind),
            Some(Err(err)) => Err(io::Error::from(err.kind())),
            None => Err(io::Error::from(io::ErrorKind::NotFound)),
        }
    }

    fn list(&self, path: &Path, cap: usize) -> io::Result<Vec<PathBuf>> {
        match self.listings.get(path) {
            Some(Ok(entries)) => Ok(entries.iter().take(cap).cloned().collect()),
            Some(Err(err)) => Err(io::Error::from(err.kind())),
            None => Err(io::Error::from(io::ErrorKind::NotFound)),
        }
    }
}

/// Deterministic splitmix64 PRNG for shuffling directory listings without extra crates.
fn shuffle_deterministic(items: &mut [PathBuf], mut state: u64) {
    let len = items.len();
    if len <= 1 {
        return;
    }
    for i in (1..len).rev() {
        state = state.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = state;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^= z >> 31;
        let j = usize::try_from(z % u64::try_from(i + 1).unwrap()).unwrap();
        items.swap(i, j);
    }
}

fn assert_inventory_eq_ignoring_timestamp(lhs: &StorageInventory, rhs: &StorageInventory) {
    assert_eq!(lhs.journal, rhs.journal);
    assert_eq!(lhs.modules, rhs.modules);
    assert_eq!(lhs.other, rhs.other);
    assert_eq!(lhs.total_bytes, rhs.total_bytes);
    assert_eq!(lhs.exact, rhs.exact);
    assert_eq!(lhs.symlinks_skipped, rhs.symlinks_skipped);
    assert_eq!(lhs.nested_worlds_skipped, rhs.nested_worlds_skipped);
    assert_eq!(lhs.vanished, rhs.vanished);
    assert_eq!(lhs.special_files, rhs.special_files);
    assert_eq!(lhs.truncated, rhs.truncated);
}

proptest! {
    #[test]
    fn untruncated_walk_is_listing_order_invariant_and_exact_sum(
        journal_sizes in prop::collection::vec(
            prop_oneof![Just(0u64), Just(u64::MAX / 3), 1u64..=8_192],
            0..=5,
        ),
        module_sizes in prop::collection::vec(
            prop_oneof![Just(0u64), Just(u64::MAX / 3), 1u64..=8_192],
            0..=5,
        ),
        other_sizes in prop::collection::vec(
            prop_oneof![Just(0u64), Just(u64::MAX / 3), 1u64..=8_192],
            0..=5,
        ),
        symlink_count in 0usize..=4,
        special_count in 0usize..=4,
        vanished_count in 0usize..=4,
        perm_seed in any::<u64>(),
    ) {
        let root = PathBuf::from("/world");
        let modules_dir = root.join(MODULES_DIR);
        let misc_dir = root.join("misc");

        let mut base_fs = MemFs::new();
        let mut perm_fs = MemFs::new();

        base_fs.insert_kind(root.clone(), EntryKind::Dir);
        perm_fs.insert_kind(root.clone(), EntryKind::Dir);

        let mut root_entries = Vec::new();

        for (i, &size) in journal_sizes.iter().enumerate() {
            let name = if i == 0 {
                JOURNAL_FILE.to_owned()
            } else {
                format!("{JOURNAL_FILE}.s{i}")
            };
            let p = root.join(name);
            base_fs.insert_kind(p.clone(), EntryKind::File(size));
            perm_fs.insert_kind(p.clone(), EntryKind::File(size));
            root_entries.push(p);
        }

        let mut module_entries = Vec::new();
        if !module_sizes.is_empty() {
            base_fs.insert_kind(modules_dir.clone(), EntryKind::Dir);
            perm_fs.insert_kind(modules_dir.clone(), EntryKind::Dir);
            root_entries.push(modules_dir.clone());
            for (i, &size) in module_sizes.iter().enumerate() {
                let hash = if i % 2 == 0 {
                    format!("{i:064x}")
                } else {
                    format!("{i:064X}")
                };
                let p = modules_dir.join(format!("{hash}.wasm"));
                base_fs.insert_kind(p.clone(), EntryKind::File(size));
                perm_fs.insert_kind(p.clone(), EntryKind::File(size));
                module_entries.push(p);
            }
        }

        let mut misc_entries = Vec::new();
        if !other_sizes.is_empty() {
            base_fs.insert_kind(misc_dir.clone(), EntryKind::Dir);
            perm_fs.insert_kind(misc_dir.clone(), EntryKind::Dir);
            root_entries.push(misc_dir.clone());
            for (i, &size) in other_sizes.iter().enumerate() {
                let p = misc_dir.join(format!("other_{i}.bin"));
                base_fs.insert_kind(p.clone(), EntryKind::File(size));
                perm_fs.insert_kind(p.clone(), EntryKind::File(size));
                misc_entries.push(p);
            }
        }

        for i in 0..symlink_count {
            let p = root.join(format!("link_{i}"));
            base_fs.insert_kind(p.clone(), EntryKind::Symlink);
            perm_fs.insert_kind(p.clone(), EntryKind::Symlink);
            root_entries.push(p);
        }

        for i in 0..special_count {
            let p = root.join(format!("sock_{i}"));
            base_fs.insert_kind(p.clone(), EntryKind::Other);
            perm_fs.insert_kind(p.clone(), EntryKind::Other);
            root_entries.push(p);
        }

        for i in 0..vanished_count {
            // Listed in root, absent from kinds -> NotFound -> vanished.
            root_entries.push(root.join(format!("vanished_{i}")));
        }

        let mut root_perm = root_entries.clone();
        shuffle_deterministic(&mut root_perm, perm_seed);
        base_fs.insert_listing(root.clone(), root_entries);
        perm_fs.insert_listing(root.clone(), root_perm);

        if !module_entries.is_empty() {
            let mut mod_perm = module_entries.clone();
            shuffle_deterministic(&mut mod_perm, perm_seed.wrapping_add(1));
            base_fs.insert_listing(modules_dir.clone(), module_entries);
            perm_fs.insert_listing(modules_dir, mod_perm);
        }

        if !misc_entries.is_empty() {
            let mut misc_perm = misc_entries.clone();
            shuffle_deterministic(&mut misc_perm, perm_seed.wrapping_add(2));
            base_fs.insert_listing(misc_dir.clone(), misc_entries);
            perm_fs.insert_listing(misc_dir, misc_perm);
        }

        let r1 = inventory_with(&base_fs, &root, WalkLimits::default()).unwrap();
        let r2 = inventory_with(&perm_fs, &root, WalkLimits::default()).unwrap();

        assert_inventory_eq_ignoring_timestamp(&r1, &r2);

        let exp_journal = journal_sizes.iter().copied().fold(0u64, u64::saturating_add);
        let exp_modules = module_sizes.iter().copied().fold(0u64, u64::saturating_add);
        let exp_other = other_sizes.iter().copied().fold(0u64, u64::saturating_add);

        prop_assert_eq!(r1.journal.bytes, exp_journal);
        prop_assert_eq!(r1.journal.files, u64::try_from(journal_sizes.len()).unwrap());
        prop_assert_eq!(r1.modules.bytes, exp_modules);
        prop_assert_eq!(r1.modules.files, u64::try_from(module_sizes.len()).unwrap());
        prop_assert_eq!(r1.other.bytes, exp_other);
        prop_assert_eq!(r1.other.files, u64::try_from(other_sizes.len()).unwrap());
        prop_assert_eq!(
            r1.total_bytes,
            exp_journal.saturating_add(exp_modules).saturating_add(exp_other)
        );
        prop_assert_eq!(r1.symlinks_skipped, u64::try_from(symlink_count).unwrap());
        prop_assert_eq!(r1.special_files, u64::try_from(special_count).unwrap());
        prop_assert_eq!(r1.vanished, u64::try_from(vanished_count).unwrap());
        prop_assert_eq!(r1.nested_worlds_skipped, 0);
        prop_assert!(!r1.exact);
        prop_assert!(!r1.truncated);

        let json = serde_json::to_value(&r1).unwrap();
        prop_assert_eq!(json["total_bytes"].as_u64(), Some(r1.total_bytes));
        prop_assert_eq!(json["symlinks_skipped"].as_u64(), Some(r1.symlinks_skipped));
        prop_assert_eq!(json["special_files"].as_u64(), Some(r1.special_files));
        prop_assert_eq!(json["vanished"].as_u64(), Some(r1.vanished));
    }

    #[test]
    fn nested_worlds_are_isolated_regardless_of_journal_kind_or_payload(
        parent_other in prop::collection::vec(1u64..=10_000, 0..=4),
        nested_specs in prop::collection::vec(
            (
                any::<bool>(),
                prop::collection::vec(1u64..=10_000, 0..=3),
                prop::collection::vec(1u64..=10_000, 0..=3),
                0u8..=2,
                0u8..=2,
            ),
            1..=4,
        ),
    ) {
        let root = PathBuf::from("/parent");
        let forks_dir = root.join("forks");
        let mut fs = MemFs::new();

        fs.insert_kind(root.clone(), EntryKind::Dir);
        fs.insert_kind(forks_dir.clone(), EntryKind::Dir);

        let mut root_entries = vec![forks_dir.clone()];
        for (i, &size) in parent_other.iter().enumerate() {
            let p = root.join(format!("parent_{i}.txt"));
            fs.insert_kind(p.clone(), EntryKind::File(size));
            root_entries.push(p);
        }
        fs.insert_listing(root.clone(), root_entries);

        let mut forks_entries = Vec::new();
        for (idx, (journal_is_symlink, nested_mods, nested_files, nested_links, nested_specials)) in
            nested_specs.iter().enumerate()
        {
            let nested_root = forks_dir.join(format!("child_world_{idx}"));
            fs.insert_kind(nested_root.clone(), EntryKind::Dir);
            forks_entries.push(nested_root.clone());

            let nested_journal = nested_root.join(JOURNAL_FILE);
            let journal_kind = if *journal_is_symlink {
                EntryKind::Symlink
            } else {
                EntryKind::File(999)
            };
            fs.insert_kind(nested_journal.clone(), journal_kind);

            let mut nested_entries = vec![nested_journal];
            let nested_mod_dir = nested_root.join(MODULES_DIR);
            if !nested_mods.is_empty() {
                fs.insert_kind(nested_mod_dir.clone(), EntryKind::Dir);
                nested_entries.push(nested_mod_dir.clone());
                let mut m_entries = Vec::new();
                for (mi, &msize) in nested_mods.iter().enumerate() {
                    let p = nested_mod_dir.join(format!("{mi:064x}.wasm"));
                    fs.insert_kind(p.clone(), EntryKind::File(msize));
                    m_entries.push(p);
                }
                fs.insert_listing(nested_mod_dir, m_entries);
            }
            for (fi, &fsize) in nested_files.iter().enumerate() {
                let p = nested_root.join(format!("secret_{fi}.dat"));
                fs.insert_kind(p.clone(), EntryKind::File(fsize));
                nested_entries.push(p);
            }
            for li in 0..*nested_links {
                let p = nested_root.join(format!("nlink_{li}"));
                fs.insert_kind(p.clone(), EntryKind::Symlink);
                nested_entries.push(p);
            }
            for si in 0..*nested_specials {
                let p = nested_root.join(format!("nsock_{si}"));
                fs.insert_kind(p.clone(), EntryKind::Other);
                nested_entries.push(p);
            }
            fs.insert_listing(nested_root, nested_entries);
        }
        fs.insert_listing(forks_dir, forks_entries);

        let report = inventory_with(&fs, &root, WalkLimits::default()).unwrap();
        let expected_other = parent_other.iter().copied().fold(0u64, u64::saturating_add);

        prop_assert_eq!(report.nested_worlds_skipped, u64::try_from(nested_specs.len()).unwrap());
        prop_assert_eq!(report.journal, ByteCount::default());
        prop_assert_eq!(report.modules, ByteCount::default());
        prop_assert_eq!(report.other.bytes, expected_other);
        prop_assert_eq!(report.other.files, u64::try_from(parent_other.len()).unwrap());
        prop_assert_eq!(report.total_bytes, expected_other);
        prop_assert_eq!(report.symlinks_skipped, 0);
        prop_assert_eq!(report.special_files, 0);
        prop_assert!(!report.truncated);
    }

    #[test]
    fn max_depth_bounds_traversal_monotonically_and_sets_truncated(
        level_bytes in prop::collection::vec(1u64..=4_096, 1..=10),
        max_depth in 0usize..=10,
    ) {
        let root = PathBuf::from("/chain");
        let mut fs = MemFs::new();

        let mut dirs = vec![root.clone()];
        for d in 1..level_bytes.len() {
            let next = dirs[d - 1].join(format!("d{d}"));
            dirs.push(next);
        }

        for (d, dir) in dirs.iter().enumerate() {
            fs.insert_kind(dir.clone(), EntryKind::Dir);
            let file = dir.join(format!("level_{d}.bin"));
            fs.insert_kind(file.clone(), EntryKind::File(level_bytes[d]));
            let mut entries = vec![file];
            if let Some(child_dir) = dirs.get(d + 1) {
                entries.push(child_dir.clone());
            }
            fs.insert_listing(dir.clone(), entries);
        }

        let report = inventory_with(
            &fs,
            &root,
            WalkLimits {
                max_entries: 1_000,
                max_depth,
            },
        )
        .unwrap();

        let chain_depth = level_bytes.len() - 1;
        let expected_truncated = max_depth < chain_depth;
        let included_levels = (max_depth + 1).min(level_bytes.len());
        let expected_bytes = level_bytes[..included_levels]
            .iter()
            .copied()
            .fold(0u64, u64::saturating_add);

        prop_assert_eq!(report.truncated, expected_truncated);
        prop_assert_eq!(report.other.files, u64::try_from(included_levels).unwrap());
        prop_assert_eq!(report.other.bytes, expected_bytes);
        prop_assert_eq!(report.total_bytes, expected_bytes);

        let deeper = inventory_with(
            &fs,
            &root,
            WalkLimits {
                max_entries: 1_000,
                max_depth: max_depth.saturating_add(1),
            },
        )
        .unwrap();
        prop_assert!(deeper.total_bytes >= report.total_bytes);
        prop_assert!(deeper.other.files >= report.other.files);
    }
}

#[test]
fn error_variants_display_source_and_mid_walk_io_vs_vanished() {
    let root = PathBuf::from("/w");

    // 1. Root NotFound
    let empty_fs = MemFs::new();
    let err = inventory_with(&empty_fs, &root, WalkLimits::default()).unwrap_err();
    assert!(matches!(&err, StorageError::NotFound(p) if p == &root));
    assert!(err.source().is_none());
    assert!(err.to_string().contains("/w"));

    // 2. Root NotADirectory (both File and Other)
    for kind in [EntryKind::File(16), EntryKind::Other] {
        let mut fs = MemFs::new();
        fs.insert_kind(root.clone(), kind);
        let err = inventory_with(&fs, &root, WalkLimits::default()).unwrap_err();
        assert!(matches!(&err, StorageError::NotADirectory(p) if p == &root));
        assert!(err.source().is_none());
        assert!(err.to_string().contains("not a directory"));
    }

    // 3. RootIsSymlink
    let mut sym_fs = MemFs::new();
    sym_fs.insert_kind(root.clone(), EntryKind::Symlink);
    let err = inventory_with(&sym_fs, &root, WalkLimits::default()).unwrap_err();
    assert!(matches!(&err, StorageError::RootIsSymlink(p) if p == &root));
    assert!(err.source().is_none());
    assert!(err.to_string().contains("symlink"));

    // 4. Root kind() PermissionDenied -> StorageError::Io with source()
    let mut denied_root_fs = MemFs::new();
    denied_root_fs.insert_kind_err(root.clone(), io::ErrorKind::PermissionDenied);
    let err = inventory_with(&denied_root_fs, &root, WalkLimits::default()).unwrap_err();
    assert!(
        matches!(&err, StorageError::Io { path, source } if path == &root && source.kind() == io::ErrorKind::PermissionDenied)
    );
    assert!(err.source().is_some());

    // 5. Root vanishes between kind() and list() -> currently returns StorageError::Io
    let mut vanished_root_fs = MemFs::new();
    vanished_root_fs.insert_kind(root.clone(), EntryKind::Dir);
    let err = inventory_with(&vanished_root_fs, &root, WalkLimits::default()).unwrap_err();
    assert!(
        matches!(&err, StorageError::Io { path, source } if path == &root && source.kind() == io::ErrorKind::NotFound)
    );
    assert!(err.source().is_some());

    // 6. Child entry kind() PermissionDenied is fatal with child path
    let bad_child = root.join("unreadable");
    let mut child_err_fs = MemFs::new();
    child_err_fs.insert_kind(root.clone(), EntryKind::Dir);
    child_err_fs.insert_listing(root.clone(), vec![bad_child.clone()]);
    child_err_fs.insert_kind_err(bad_child.clone(), io::ErrorKind::PermissionDenied);
    let err = inventory_with(&child_err_fs, &root, WalkLimits::default()).unwrap_err();
    assert!(
        matches!(&err, StorageError::Io { path, source } if path == &bad_child && source.kind() == io::ErrorKind::PermissionDenied)
    );

    // 7. Vanished non-root subdirectory is counted in `vanished`, not an error
    let gone_sub = root.join("vanished_dir");
    let mut vanished_sub_fs = MemFs::new();
    vanished_sub_fs.insert_kind(root.clone(), EntryKind::Dir);
    vanished_sub_fs.insert_kind(gone_sub.clone(), EntryKind::Dir);
    vanished_sub_fs.insert_listing(root.clone(), vec![gone_sub.clone()]);
    vanished_sub_fs.insert_listing_err(gone_sub, io::ErrorKind::NotFound);
    let report = inventory_with(&vanished_sub_fs, &root, WalkLimits::default()).unwrap();
    assert_eq!(report.vanished, 1);
    assert_eq!(report.total_bytes, 0);
}

#[test]
fn classification_boundaries_and_root_trailing_separator_normalization() {
    let root = PathBuf::from("/norm");
    let modules_dir = root.join(MODULES_DIR);
    let nested_mod_sub = modules_dir.join("sub");
    let hex64_lower = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
    let hex64_upper = "0123456789ABCDEF0123456789ABCDEF0123456789ABCDEF0123456789ABCDEF";
    let hex63 = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcde";
    let hex65 = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef0";
    let nonhex64 = "zzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzz";

    let mut fs = MemFs::new();
    fs.insert_kind(root.clone(), EntryKind::Dir);
    fs.insert_kind(modules_dir.clone(), EntryKind::Dir);
    fs.insert_kind(nested_mod_sub.clone(), EntryKind::Dir);

    let root_files = [
        (JOURNAL_FILE, 10u64),
        ("journal.jsonl.lock", 5),
        ("journal.jsonl.1", 7),
        ("journal.jsonlx", 13),
    ];
    let mut root_entries = vec![modules_dir.clone()];
    for (name, bytes) in root_files {
        let p = root.join(name);
        fs.insert_kind(p.clone(), EntryKind::File(bytes));
        root_entries.push(p);
    }
    fs.insert_listing(root.clone(), root_entries);

    let mod_files = [
        (format!("{hex64_lower}.wasm"), 100u64),
        (format!("{hex64_upper}.wasm"), 200),
        (format!("{hex63}.wasm"), 17),
        (format!("{hex65}.wasm"), 19),
        (format!("{nonhex64}.wasm"), 23),
    ];
    let mut mod_entries = vec![nested_mod_sub.clone()];
    for (name, bytes) in mod_files {
        let p = modules_dir.join(name);
        fs.insert_kind(p.clone(), EntryKind::File(bytes));
        mod_entries.push(p);
    }
    fs.insert_listing(modules_dir, mod_entries);

    let deep_wasm = nested_mod_sub.join(format!("{hex64_lower}.wasm"));
    fs.insert_kind(deep_wasm.clone(), EntryKind::File(29));
    fs.insert_listing(nested_mod_sub, vec![deep_wasm]);

    // Trailing separators and `/.` normalize to `/norm` before `fs.kind(root)`.
    for raw_root in ["/norm", "/norm/", "/norm///", "/norm/."] {
        let report = inventory_with(&fs, Path::new(raw_root), WalkLimits::default()).unwrap();
        assert_eq!(
            report.journal,
            ByteCount {
                bytes: 22,
                files: 3
            },
            "{raw_root}"
        );
        assert_eq!(
            report.modules,
            ByteCount {
                bytes: 300,
                files: 2
            },
            "{raw_root}"
        );
        assert_eq!(
            report.other,
            ByteCount {
                bytes: 13 + 17 + 19 + 23 + 29,
                files: 5,
            },
            "{raw_root}"
        );
        assert_eq!(report.total_bytes, 423, "{raw_root}");
    }

    // A symlink at `/norm` is still rejected when queried with trailing separators.
    let mut sym_fs = MemFs::new();
    sym_fs.insert_kind(root, EntryKind::Symlink);
    for raw_root in ["/norm/", "/norm///", "/norm/."] {
        assert!(
            matches!(
                inventory_with(&sym_fs, Path::new(raw_root), WalkLimits::default()),
                Err(StorageError::RootIsSymlink(_))
            ),
            "{raw_root}"
        );
    }
}
