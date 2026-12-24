//! One world's on-disk storage, inspected read-only (#11776, design
//! #6308 §§2–3, 7–9).
//!
//! [`inventory`] walks one selected world directory and reports logical
//! file bytes split three ways, by the layout [`crate::world_store`]
//! writes:
//!
//! ```text
//! <dir>/journal.jsonl            journal, with its siblings
//! <dir>/journal.jsonl.*          (lock, compaction and install files)
//! <dir>/modules/<blake3>.wasm    content-addressed modules
//! everything else                other
//! ```
//!
//! The walk is a point-in-time filesystem observation, never an exact
//! figure: a file written, grown or removed while it runs is counted as
//! it was seen, and a file that disappears between listing and reading
//! is counted in [`StorageInventory::vanished`], not as an error. It
//! never follows a symlink (each one is counted and skipped), never
//! enters a nested directory that holds its own `journal.jsonl` (that is
//! another world), and stops at [`WalkLimits`], saying so in
//! [`StorageInventory::truncated`]. It opens no file for writing and
//! changes nothing.
//!
//! Filesystem access goes through [`FsRead`], so tests can stage races
//! the real filesystem cannot stage on demand.

use std::fmt;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::Serialize;

/// The journal file at a world directory's root.
pub const JOURNAL_FILE: &str = "journal.jsonl";
/// The content-addressed module directory at a world directory's root.
pub const MODULES_DIR: &str = "modules";

/// What one path is, as the walk sees it without following links.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EntryKind {
    /// A regular file of this many logical bytes.
    File(u64),
    /// A directory.
    Dir,
    /// A symbolic link (never followed).
    Symlink,
    /// Anything else (socket, fifo, device): counted, not sized.
    Other,
}

/// Read-only filesystem access for the walk.
pub trait FsRead {
    /// What `path` is, without following a symlink at `path`.
    ///
    /// # Errors
    ///
    /// The underlying I/O error; `NotFound` when the path vanished.
    fn kind(&self, path: &Path) -> io::Result<EntryKind>;

    /// The entries of directory `path`, as full paths: at most `cap` of
    /// them, read in the filesystem's own order and cut at `cap`, so a
    /// very wide directory is never listed in full.
    ///
    /// # Errors
    ///
    /// The underlying I/O error; `NotFound` when the directory vanished.
    fn list(&self, path: &Path, cap: usize) -> io::Result<Vec<PathBuf>>;
}

/// The real filesystem.
#[derive(Clone, Copy, Debug, Default)]
pub struct RealFs;

impl FsRead for RealFs {
    // Sockets, fifos and devices are told apart from regular files on
    // purpose: they are counted, not sized.
    #[allow(clippy::filetype_is_file)]
    fn kind(&self, path: &Path) -> io::Result<EntryKind> {
        let meta = std::fs::symlink_metadata(path)?;
        let file_type = meta.file_type();
        Ok(if file_type.is_symlink() {
            EntryKind::Symlink
        } else if file_type.is_dir() {
            EntryKind::Dir
        } else if file_type.is_file() {
            EntryKind::File(meta.len())
        } else {
            EntryKind::Other
        })
    }

    fn list(&self, path: &Path, cap: usize) -> io::Result<Vec<PathBuf>> {
        std::fs::read_dir(path)?
            .take(cap)
            .map(|entry| entry.map(|entry| entry.path()))
            .collect()
    }
}

/// Bounds on one walk.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WalkLimits {
    /// Most entries (files, directories, links) the walk examines.
    pub max_entries: u64,
    /// Deepest directory level the walk enters below the root (the root
    /// is depth 0).
    pub max_depth: usize,
}

impl Default for WalkLimits {
    fn default() -> Self {
        Self {
            max_entries: 1_000_000,
            max_depth: 32,
        }
    }
}

/// Bytes and file count for one storage class.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub struct ByteCount {
    /// Logical bytes (file length), not allocated blocks.
    pub bytes: u64,
    /// Regular files counted.
    pub files: u64,
}

impl ByteCount {
    const fn add(&mut self, bytes: u64) {
        self.bytes = self.bytes.saturating_add(bytes);
        self.files = self.files.saturating_add(1);
    }
}

/// One world directory's storage at one moment.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct StorageInventory {
    /// `journal.jsonl` and its `journal.jsonl.*` siblings at the root.
    pub journal: ByteCount,
    /// `modules/<64 hex>.wasm`.
    pub modules: ByteCount,
    /// Every other regular file under the root.
    pub other: ByteCount,
    /// Sum of the three classes.
    pub total_bytes: u64,
    /// Always false: a walk is a point-in-time observation that may race
    /// with writes (design #6308 §3).
    pub exact: bool,
    /// Symlinks seen and not followed.
    pub symlinks_skipped: u64,
    /// Nested directories holding their own journal (another world),
    /// not entered.
    pub nested_worlds_skipped: u64,
    /// Entries that were listed but gone by the time they were read.
    pub vanished: u64,
    /// Non-file, non-directory entries (sockets, fifos), not sized.
    pub special_files: u64,
    /// The walk stopped at a [`WalkLimits`] bound, so the totals cover
    /// only part of the directory.
    pub truncated: bool,
    /// When the walk began, as Unix milliseconds (UTC).
    pub as_of_unix_ms: u64,
}

/// Why a world directory could not be inventoried at all.
#[derive(Debug)]
pub enum StorageError {
    /// The world directory does not exist.
    NotFound(PathBuf),
    /// The path is not a directory.
    NotADirectory(PathBuf),
    /// The world directory itself is a symlink, which the walk never
    /// follows.
    RootIsSymlink(PathBuf),
    /// A filesystem read failed for a reason other than a vanished entry.
    Io {
        /// The path being read.
        path: PathBuf,
        /// The failure.
        source: io::Error,
    },
}

impl fmt::Display for StorageError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotFound(path) => write!(f, "no world directory at {}", path.display()),
            Self::NotADirectory(path) => write!(f, "{} is not a directory", path.display()),
            Self::RootIsSymlink(path) => write!(
                f,
                "{} is a symlink; the storage walk does not follow links",
                path.display()
            ),
            Self::Io { path, source } => write!(f, "read {}: {source}", path.display()),
        }
    }
}

impl std::error::Error for StorageError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io { source, .. } => Some(source),
            _ => None,
        }
    }
}

/// Which class a regular file at `relative` (to the world root) is in.
fn classify(relative: &Path) -> Class {
    let mut parts = relative.components().map(|c| c.as_os_str().to_str());
    match (parts.next(), parts.next(), parts.next()) {
        (Some(Some(name)), None, None)
            if name == JOURNAL_FILE
                || name
                    .strip_prefix(JOURNAL_FILE)
                    .is_some_and(|rest| rest.starts_with('.')) =>
        {
            Class::Journal
        }
        (Some(Some(MODULES_DIR)), Some(Some(name)), None)
            if name.strip_suffix(".wasm").is_some_and(|hash| {
                hash.len() == 64 && hash.bytes().all(|b| b.is_ascii_hexdigit())
            }) =>
        {
            Class::Module
        }
        _ => Class::Other,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Class {
    Journal,
    Module,
    Other,
}

/// Inventory the real world directory `root`.
///
/// # Errors
///
/// See [`inventory_with`].
pub fn inventory(root: &Path, limits: WalkLimits) -> Result<StorageInventory, StorageError> {
    inventory_with(&RealFs, root, limits)
}

/// Inventory world directory `root` through `fs`.
///
/// # Errors
///
/// [`StorageError`] when the root is missing, not a directory or a
/// symlink, or a read fails for a reason other than a vanished entry.
pub fn inventory_with(
    fs: &impl FsRead,
    root: &Path,
    limits: WalkLimits,
) -> Result<StorageInventory, StorageError> {
    // A trailing separator makes `symlink_metadata` resolve through a
    // directory symlink, so `/world-link/` would read as a directory and
    // the walk would enter the linked tree. Rebuilding the path from its
    // components drops trailing separators before the root is checked.
    let root_path: PathBuf = root.components().collect();
    let root = root_path.as_path();
    let as_of_unix_ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX));
    match fs.kind(root) {
        Ok(EntryKind::Dir) => {}
        Ok(EntryKind::Symlink) => return Err(StorageError::RootIsSymlink(root.to_owned())),
        Ok(_) => return Err(StorageError::NotADirectory(root.to_owned())),
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            return Err(StorageError::NotFound(root.to_owned()));
        }
        Err(source) => {
            return Err(StorageError::Io {
                path: root.to_owned(),
                source,
            });
        }
    }
    let mut report = StorageInventory {
        journal: ByteCount::default(),
        modules: ByteCount::default(),
        other: ByteCount::default(),
        total_bytes: 0,
        exact: false,
        symlinks_skipped: 0,
        nested_worlds_skipped: 0,
        vanished: 0,
        special_files: 0,
        truncated: false,
        as_of_unix_ms,
    };
    let mut seen: u64 = 0;
    // Depth-first, one directory listing held per level, and each listing
    // is cut at the entries the walk may still examine plus one (the one
    // that shows the bound was hit). Memory is bounded by depth times
    // `max_entries`, however wide a directory is.
    let mut stack: Vec<(PathBuf, usize)> = vec![(root.to_owned(), 0)];
    'walk: while let Some((dir, depth)) = stack.pop() {
        let cap = usize::try_from(limits.max_entries.saturating_sub(seen))
            .unwrap_or(usize::MAX)
            .saturating_add(1);
        let mut entries = match fs.list(&dir, cap) {
            Ok(entries) => entries,
            Err(e) if e.kind() == io::ErrorKind::NotFound && dir != root => {
                report.vanished = report.vanished.saturating_add(1);
                continue;
            }
            Err(source) => return Err(StorageError::Io { path: dir, source }),
        };
        // A stable order makes an untruncated walk deterministic. When a
        // listing was cut, which entries it holds is the filesystem's
        // order, and the report says `truncated` either way.
        entries.sort();
        for path in entries {
            if seen >= limits.max_entries {
                report.truncated = true;
                break 'walk;
            }
            seen = seen.saturating_add(1);
            let kind = match fs.kind(&path) {
                Ok(kind) => kind,
                Err(e) if e.kind() == io::ErrorKind::NotFound => {
                    report.vanished = report.vanished.saturating_add(1);
                    continue;
                }
                Err(source) => return Err(StorageError::Io { path, source }),
            };
            match kind {
                EntryKind::Symlink => {
                    report.symlinks_skipped = report.symlinks_skipped.saturating_add(1);
                }
                EntryKind::Other => {
                    report.special_files = report.special_files.saturating_add(1);
                }
                EntryKind::File(bytes) => {
                    let relative = path.strip_prefix(root).unwrap_or(&path);
                    match classify(relative) {
                        Class::Journal => report.journal.add(bytes),
                        Class::Module => report.modules.add(bytes),
                        Class::Other => report.other.add(bytes),
                    }
                }
                EntryKind::Dir => {
                    if depth >= limits.max_depth {
                        report.truncated = true;
                        continue;
                    }
                    match fs.kind(&path.join(JOURNAL_FILE)) {
                        Ok(EntryKind::File(_) | EntryKind::Symlink) => {
                            report.nested_worlds_skipped =
                                report.nested_worlds_skipped.saturating_add(1);
                        }
                        _ => stack.push((path, depth.saturating_add(1))),
                    }
                }
            }
        }
    }
    report.total_bytes = report
        .journal
        .bytes
        .saturating_add(report.modules.bytes)
        .saturating_add(report.other.bytes);
    Ok(report)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use proptest::prelude::*;
    use std::collections::BTreeMap;
    use std::fs;

    const HASH: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

    fn write(root: &Path, rel: &str, bytes: usize) {
        let path = root.join(rel);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, vec![b'x'; bytes]).unwrap();
    }

    #[test]
    fn known_bytes_split_into_journal_modules_and_other() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        write(root, "journal.jsonl", 100);
        write(root, "journal.jsonl.lock", 0);
        write(root, "journal.jsonl.tmp", 7);
        write(root, &format!("modules/{HASH}.wasm"), 40);
        write(root, &format!("modules/.{HASH}.tmp"), 3);
        write(root, "modules/not-a-hash.wasm", 5);
        write(root, "notes/journal.jsonl.bak", 11);
        write(root, "journal.jsonlx", 2);

        let report = inventory(root, WalkLimits::default()).unwrap();
        assert_eq!(
            report.journal,
            ByteCount {
                bytes: 107,
                files: 3
            }
        );
        assert_eq!(
            report.modules,
            ByteCount {
                bytes: 40,
                files: 1
            }
        );
        assert_eq!(
            report.other,
            ByteCount {
                bytes: 21,
                files: 4
            }
        );
        assert_eq!(report.total_bytes, 168);
        assert!(!report.exact);
        assert!(!report.truncated);
        assert_eq!(report.vanished, 0);
    }

    #[test]
    fn an_empty_world_is_zero_not_an_error() {
        let dir = tempfile::tempdir().unwrap();
        let report = inventory(dir.path(), WalkLimits::default()).unwrap();
        assert_eq!(report.total_bytes, 0);
        assert_eq!(
            report.journal.files + report.modules.files + report.other.files,
            0
        );
    }

    #[cfg(unix)]
    #[test]
    fn symlinks_are_counted_and_never_followed() {
        let outside = tempfile::tempdir().unwrap();
        write(outside.path(), "secret.bin", 1000);
        write(outside.path(), "deep/more.bin", 1000);
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        write(root, "journal.jsonl", 10);
        std::os::unix::fs::symlink(outside.path().join("secret.bin"), root.join("file-link"))
            .unwrap();
        std::os::unix::fs::symlink(outside.path(), root.join("dir-link")).unwrap();
        std::os::unix::fs::symlink(outside.path(), root.join(MODULES_DIR)).unwrap();

        let report = inventory(root, WalkLimits::default()).unwrap();
        assert_eq!(report.total_bytes, 10);
        assert_eq!(report.symlinks_skipped, 3);

        let link = tempfile::tempdir().unwrap();
        let root_link = link.path().join("world");
        std::os::unix::fs::symlink(root, &root_link).unwrap();
        assert!(matches!(
            inventory(&root_link, WalkLimits::default()),
            Err(StorageError::RootIsSymlink(_))
        ));
    }

    #[cfg(unix)]
    #[test]
    fn a_symlinked_root_with_a_trailing_separator_is_still_refused() {
        let dir = tempfile::tempdir().unwrap();
        write(dir.path(), "journal.jsonl", 10);
        let link = tempfile::tempdir().unwrap();
        let root_link = link.path().join("world");
        std::os::unix::fs::symlink(dir.path(), &root_link).unwrap();
        for form in ["world/", "world//", "world/."] {
            let path = PathBuf::from(format!("{}/{form}", link.path().display()));
            assert!(
                matches!(
                    inventory(&path, WalkLimits::default()),
                    Err(StorageError::RootIsSymlink(_))
                ),
                "{form}"
            );
        }
        // A real directory with a trailing separator is still walked.
        let trailing = PathBuf::from(format!("{}/", dir.path().display()));
        assert_eq!(
            inventory(&trailing, WalkLimits::default())
                .unwrap()
                .total_bytes,
            10
        );
    }

    /// A directory far wider than the walk's bound, counting how many
    /// entries each listing was asked for.
    struct Wide {
        width: usize,
        asked: std::cell::Cell<usize>,
    }

    impl FsRead for Wide {
        fn kind(&self, path: &Path) -> io::Result<EntryKind> {
            Ok(if path == Path::new("/w") {
                EntryKind::Dir
            } else {
                EntryKind::File(1)
            })
        }

        fn list(&self, path: &Path, cap: usize) -> io::Result<Vec<PathBuf>> {
            self.asked.set(self.asked.get().max(cap.min(self.width)));
            Ok((0..self.width)
                .take(cap)
                .map(|i| path.join(format!("f{i}")))
                .collect())
        }
    }

    #[test]
    fn a_wide_directory_is_listed_only_up_to_the_entry_bound() {
        let fs = Wide {
            width: 1_000_000,
            asked: std::cell::Cell::new(0),
        };
        let report = inventory_with(
            &fs,
            Path::new("/w"),
            WalkLimits {
                max_entries: 5,
                max_depth: 32,
            },
        )
        .unwrap();
        assert!(report.truncated);
        assert_eq!(report.other.files, 5);
        assert_eq!(fs.asked.get(), 6, "listing cut at the bound plus one");

        let exact = Wide {
            width: 5,
            asked: std::cell::Cell::new(0),
        };
        let report = inventory_with(
            &exact,
            Path::new("/w"),
            WalkLimits {
                max_entries: 5,
                max_depth: 32,
            },
        )
        .unwrap();
        assert!(!report.truncated, "exactly max_entries is not truncated");
        assert_eq!(report.other.files, 5);
    }

    #[test]
    fn a_nested_world_is_not_traversed() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        write(root, "journal.jsonl", 10);
        write(root, "forks/other/journal.jsonl", 500);
        write(root, &format!("forks/other/modules/{HASH}.wasm"), 500);
        write(root, "forks/readme.txt", 4);

        let report = inventory(root, WalkLimits::default()).unwrap();
        assert_eq!(report.total_bytes, 14);
        assert_eq!(report.nested_worlds_skipped, 1);
    }

    #[test]
    fn missing_and_non_directory_roots_are_typed() {
        let dir = tempfile::tempdir().unwrap();
        assert!(matches!(
            inventory(&dir.path().join("absent"), WalkLimits::default()),
            Err(StorageError::NotFound(_))
        ));
        write(dir.path(), "file", 1);
        assert!(matches!(
            inventory(&dir.path().join("file"), WalkLimits::default()),
            Err(StorageError::NotADirectory(_))
        ));
    }

    #[test]
    fn limits_bound_the_walk_and_say_so() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        for i in 0..10 {
            write(root, &format!("f{i}"), 1);
        }
        write(root, "a/b/c/deep.bin", 9);

        let capped = inventory(
            root,
            WalkLimits {
                max_entries: 4,
                max_depth: 32,
            },
        )
        .unwrap();
        assert!(capped.truncated);
        assert!(capped.other.files <= 4);

        let shallow = inventory(
            root,
            WalkLimits {
                max_entries: 1_000,
                max_depth: 1,
            },
        )
        .unwrap();
        assert!(shallow.truncated);
        assert_eq!(shallow.other.bytes, 10);

        let full = inventory(root, WalkLimits::default()).unwrap();
        assert!(!full.truncated);
        assert_eq!(full.other.bytes, 19);
    }

    /// A filesystem whose listings name entries that are gone when read.
    struct Racy {
        kinds: BTreeMap<PathBuf, EntryKind>,
        listings: BTreeMap<PathBuf, Vec<PathBuf>>,
    }

    impl FsRead for Racy {
        fn kind(&self, path: &Path) -> io::Result<EntryKind> {
            self.kinds
                .get(path)
                .copied()
                .ok_or_else(|| io::Error::from(io::ErrorKind::NotFound))
        }

        fn list(&self, path: &Path, cap: usize) -> io::Result<Vec<PathBuf>> {
            self.listings
                .get(path)
                .map(|entries| entries.iter().take(cap).cloned().collect())
                .ok_or_else(|| io::Error::from(io::ErrorKind::NotFound))
        }
    }

    #[test]
    fn a_file_or_directory_that_vanishes_mid_walk_is_counted_not_fatal() {
        let root = PathBuf::from("/w");
        let kinds = BTreeMap::from([
            (root.clone(), EntryKind::Dir),
            (root.join(JOURNAL_FILE), EntryKind::File(10)),
            (root.join("gone-dir"), EntryKind::Dir),
        ]);
        let listings = BTreeMap::from([(
            root.clone(),
            vec![
                root.join(JOURNAL_FILE),
                root.join("gone-file"),
                root.join("gone-dir"),
            ],
        )]);
        let report =
            inventory_with(&Racy { kinds, listings }, &root, WalkLimits::default()).unwrap();
        assert_eq!(report.total_bytes, 10);
        assert_eq!(report.vanished, 2);
        assert!(!report.exact);
    }

    #[test]
    fn other_read_failures_are_typed_with_their_path() {
        struct Denied;
        impl FsRead for Denied {
            fn kind(&self, _: &Path) -> io::Result<EntryKind> {
                Ok(EntryKind::Dir)
            }
            fn list(&self, _: &Path, _: usize) -> io::Result<Vec<PathBuf>> {
                Err(io::Error::from(io::ErrorKind::PermissionDenied))
            }
        }
        let err = inventory_with(&Denied, Path::new("/w"), WalkLimits::default()).unwrap_err();
        assert!(matches!(&err, StorageError::Io { path, .. } if path == Path::new("/w")));
        assert!(err.to_string().contains("/w"));
    }

    #[test]
    fn the_report_serializes_with_stable_field_names() {
        let dir = tempfile::tempdir().unwrap();
        write(dir.path(), "journal.jsonl", 3);
        let value =
            serde_json::to_value(inventory(dir.path(), WalkLimits::default()).unwrap()).unwrap();
        for key in [
            "journal",
            "modules",
            "other",
            "total_bytes",
            "exact",
            "symlinks_skipped",
            "nested_worlds_skipped",
            "vanished",
            "special_files",
            "truncated",
            "as_of_unix_ms",
        ] {
            assert!(value.get(key).is_some(), "{key}");
        }
        assert_eq!(value["journal"]["bytes"], 3);
        assert_eq!(value["exact"], false);
    }

    #[test]
    fn extreme_walk_limits_do_not_overflow() {
        let root = PathBuf::from("/w");
        let sub = root.join("sub");
        let kinds = BTreeMap::from([
            (root.clone(), EntryKind::Dir),
            (root.join(JOURNAL_FILE), EntryKind::File(12)),
            (root.join("link"), EntryKind::Symlink),
            (root.join("sock"), EntryKind::Other),
            (sub.clone(), EntryKind::Dir),
            (sub.join("deep.bin"), EntryKind::File(34)),
        ]);
        let listings = BTreeMap::from([
            (
                root.clone(),
                vec![
                    root.join(JOURNAL_FILE),
                    root.join("link"),
                    root.join("sock"),
                    sub.clone(),
                ],
            ),
            (sub.clone(), vec![sub.join("deep.bin")]),
        ]);
        let fs = Racy { kinds, listings };

        let max_report = inventory_with(
            &fs,
            &root,
            WalkLimits {
                max_entries: u64::MAX,
                max_depth: usize::MAX,
            },
        )
        .unwrap();
        assert!(!max_report.truncated);
        assert_eq!(max_report.total_bytes, 46);
        assert_eq!(max_report.symlinks_skipped, 1);
        assert_eq!(max_report.special_files, 1);

        let zero_depth = inventory_with(
            &fs,
            &root,
            WalkLimits {
                max_entries: 100,
                max_depth: 0,
            },
        )
        .unwrap();
        assert!(zero_depth.truncated);
        assert_eq!(zero_depth.total_bytes, 12);

        let zero_entries = inventory_with(
            &fs,
            &root,
            WalkLimits {
                max_entries: 0,
                max_depth: 32,
            },
        )
        .unwrap();
        assert!(zero_entries.truncated);
        assert_eq!(zero_entries.total_bytes, 0);
    }

    proptest! {
        #[test]
        fn total_bytes_matches_saturating_sum_and_serializes_consistently(
            journal_sizes in prop::collection::vec(
                prop_oneof![Just(0u64), Just(u64::MAX / 2), Just(u64::MAX), 0u64..=10_000],
                0..=6,
            ),
            module_sizes in prop::collection::vec(
                prop_oneof![Just(0u64), Just(u64::MAX / 2), Just(u64::MAX), 0u64..=10_000],
                0..=6,
            ),
            other_sizes in prop::collection::vec(
                prop_oneof![Just(0u64), Just(u64::MAX / 2), Just(u64::MAX), 0u64..=10_000],
                0..=6,
            ),
        ) {
            let root = PathBuf::from("/w");
            let modules_dir = root.join(MODULES_DIR);
            let mut kinds = BTreeMap::from([(root.clone(), EntryKind::Dir)]);
            let mut root_entries = Vec::new();

            for (i, &size) in journal_sizes.iter().enumerate() {
                let name = if i == 0 {
                    JOURNAL_FILE.to_owned()
                } else {
                    format!("{JOURNAL_FILE}.part{i}")
                };
                let p = root.join(name);
                kinds.insert(p.clone(), EntryKind::File(size));
                root_entries.push(p);
            }

            let mut module_entries = Vec::new();
            if !module_sizes.is_empty() {
                kinds.insert(modules_dir.clone(), EntryKind::Dir);
                root_entries.push(modules_dir.clone());
                for (i, &size) in module_sizes.iter().enumerate() {
                    let hash = format!("{i:064x}");
                    let p = modules_dir.join(format!("{hash}.wasm"));
                    kinds.insert(p.clone(), EntryKind::File(size));
                    module_entries.push(p);
                }
            }

            for (i, &size) in other_sizes.iter().enumerate() {
                let p = root.join(format!("misc_{i}.dat"));
                kinds.insert(p.clone(), EntryKind::File(size));
                root_entries.push(p);
            }

            let mut listings = BTreeMap::from([(root.clone(), root_entries)]);
            if !module_entries.is_empty() {
                listings.insert(modules_dir, module_entries);
            }

            let report = inventory_with(
                &Racy { kinds, listings },
                &root,
                WalkLimits::default(),
            )
            .unwrap();

            let expected_journal = journal_sizes
                .iter()
                .copied()
                .fold(0u64, u64::saturating_add);
            let expected_modules = module_sizes
                .iter()
                .copied()
                .fold(0u64, u64::saturating_add);
            let expected_other = other_sizes
                .iter()
                .copied()
                .fold(0u64, u64::saturating_add);

            prop_assert_eq!(report.journal.bytes, expected_journal);
            prop_assert_eq!(report.journal.files, journal_sizes.len() as u64);
            prop_assert_eq!(report.modules.bytes, expected_modules);
            prop_assert_eq!(report.modules.files, module_sizes.len() as u64);
            prop_assert_eq!(report.other.bytes, expected_other);
            prop_assert_eq!(report.other.files, other_sizes.len() as u64);
            prop_assert_eq!(
                report.total_bytes,
                expected_journal
                    .saturating_add(expected_modules)
                    .saturating_add(expected_other)
            );
            prop_assert!(!report.exact);
            prop_assert!(!report.truncated);

            let serialized = serde_json::to_value(&report).unwrap();
            prop_assert_eq!(serialized["total_bytes"].as_u64(), Some(report.total_bytes));
            prop_assert_eq!(serialized["journal"]["bytes"].as_u64(), Some(report.journal.bytes));
            prop_assert_eq!(serialized["modules"]["bytes"].as_u64(), Some(report.modules.bytes));
            prop_assert_eq!(serialized["other"]["bytes"].as_u64(), Some(report.other.bytes));
            prop_assert_eq!(serialized["exact"].as_bool(), Some(false));
            prop_assert_eq!(serialized["truncated"].as_bool(), Some(false));
        }

        #[test]
        fn flat_directory_truncation_matches_max_entries_bound(
            width in 0usize..=48,
            max_entries in 0u64..=48,
        ) {
            let fs = Wide {
                width,
                asked: std::cell::Cell::new(0),
            };
            let report = inventory_with(
                &fs,
                Path::new("/w"),
                WalkLimits {
                    max_entries,
                    max_depth: 32,
                },
            )
            .unwrap();
            let width_u64 = width as u64;
            prop_assert_eq!(report.truncated, width_u64 > max_entries);
            prop_assert_eq!(report.other.files, width_u64.min(max_entries));
            prop_assert_eq!(report.total_bytes, report.other.files);
            let max_entries_usize = usize::try_from(max_entries).unwrap_or(usize::MAX);
            prop_assert!(fs.asked.get() <= max_entries_usize.saturating_add(1).min(width));
        }

        #[test]
        fn classify_only_accepts_64_hex_wasm_in_modules_dir(
            stem in "[0-9a-fA-F]{0,70}",
            ext in prop_oneof![Just(".wasm"), Just(".tmp"), Just("")],
        ) {
            let path = PathBuf::from(MODULES_DIR).join(format!("{stem}{ext}"));
            let expected = if ext == ".wasm"
                && stem.len() == 64
                && stem.bytes().all(|b| b.is_ascii_hexdigit())
            {
                Class::Module
            } else {
                Class::Other
            };
            prop_assert_eq!(classify(&path), expected);
        }
    }
}
