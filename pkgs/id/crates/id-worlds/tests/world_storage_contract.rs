#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf};

use id_worlds::world_storage::{
    EntryKind, FsRead, JOURNAL_FILE, MODULES_DIR, StorageError, WalkLimits, inventory_with,
};

struct FakeFs {
    kinds: BTreeMap<PathBuf, EntryKind>,
    children: BTreeMap<PathBuf, Vec<PathBuf>>,
}

impl FsRead for FakeFs {
    fn kind(&self, path: &Path) -> io::Result<EntryKind> {
        self.kinds
            .get(path)
            .copied()
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "missing"))
    }

    fn list(&self, path: &Path, cap: usize) -> io::Result<Vec<PathBuf>> {
        self.children
            .get(path)
            .cloned()
            .map(|mut children| {
                children.truncate(cap);
                children
            })
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "missing"))
    }
}

#[test]
fn inventory_with_classifies_journal_modules_other_and_skips_symlinks() {
    let root = PathBuf::from("/world");
    let journal = root.join(JOURNAL_FILE);
    let mods = root.join(MODULES_DIR);
    let mod_file = mods.join(format!("{}.wasm", "aa".repeat(32)));
    let extra = root.join("notes.txt");
    let link = root.join("escape");

    let fs = FakeFs {
        kinds: BTreeMap::from([
            (root.clone(), EntryKind::Dir),
            (journal.clone(), EntryKind::File(120)),
            (mods.clone(), EntryKind::Dir),
            (mod_file.clone(), EntryKind::File(400)),
            (extra.clone(), EntryKind::File(30)),
            (link.clone(), EntryKind::Symlink),
        ]),
        children: BTreeMap::from([
            (root.clone(), vec![journal, mods.clone(), extra, link]),
            (mods, vec![mod_file]),
        ]),
    };

    let inv = inventory_with(&fs, &root, WalkLimits::default()).unwrap();
    assert_eq!(inv.journal.bytes, 120);
    assert_eq!(inv.modules.bytes, 400);
    assert_eq!(inv.other.bytes, 30);
    assert_eq!(inv.total_bytes, 550);
    assert_eq!(inv.symlinks_skipped, 1);
    assert!(!inv.exact);

    assert!(matches!(
        inventory_with(&fs, Path::new("/missing"), WalkLimits::default()),
        Err(StorageError::NotFound(_))
    ));
}
