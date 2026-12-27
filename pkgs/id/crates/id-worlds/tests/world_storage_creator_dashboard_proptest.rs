//! Property-based tests for `world_storage` and `creator_dashboard` (#20785).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeMap;
use std::io::{self, Cursor};
use std::path::{Path, PathBuf};

use id_worlds::creator_dashboard::{
    AuthorDashboard, DASHBOARD_SCHEMA_VERSION, DashboardBuilder, DashboardError,
};
use id_worlds::world::Records;
use id_worlds::world_storage::{
    EntryKind, FsRead, JOURNAL_FILE, MODULES_DIR, StorageError, WalkLimits, inventory_with,
};
use proptest::prelude::*;

struct MockFs {
    kinds: BTreeMap<PathBuf, EntryKind>,
    children: BTreeMap<PathBuf, Vec<PathBuf>>,
}

impl MockFs {
    fn new(root: &Path) -> Self {
        let mut kinds = BTreeMap::new();
        kinds.insert(root.to_path_buf(), EntryKind::Dir);
        Self {
            kinds,
            children: BTreeMap::new(),
        }
    }

    fn add_entry(&mut self, parent: &Path, name: &str, kind: EntryKind) -> PathBuf {
        let path = parent.join(name);
        self.kinds.insert(path.clone(), kind);
        self.children
            .entry(parent.to_path_buf())
            .or_default()
            .push(path.clone());
        path
    }

    fn add_vanished_listing(&mut self, parent: &Path, name: &str) -> PathBuf {
        let path = parent.join(name);
        self.children
            .entry(parent.to_path_buf())
            .or_default()
            .push(path.clone());
        path
    }
}

impl FsRead for MockFs {
    fn kind(&self, path: &Path) -> io::Result<EntryKind> {
        self.kinds
            .get(path)
            .copied()
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "missing"))
    }

    fn list(&self, path: &Path, cap: usize) -> io::Result<Vec<PathBuf>> {
        if !matches!(self.kinds.get(path), Some(EntryKind::Dir)) {
            return Err(io::Error::new(io::ErrorKind::NotFound, "not a dir"));
        }
        Ok(self
            .children
            .get(path)
            .cloned()
            .unwrap_or_default()
            .into_iter()
            .take(cap)
            .collect())
    }
}

fn author_hex(byte: u8) -> String {
    format!("{byte:02x}").repeat(32)
}

fn journal_header(world_id: &str, version: u32) -> String {
    format!(
        "{}\n",
        serde_json::json!({"entry": "created", "world_id": world_id, "version": version})
    )
}

fn journal_issued(id: u64, display_name: &str, at: u64) -> String {
    format!(
        "{}\n",
        serde_json::json!({
            "entry": "issued",
            "participant": {"id": id, "display_name": display_name},
            "digest": "ab".repeat(32),
            "scopes": 1,
            "issued_at": at
        })
    )
}

fn journal_revoked(id: u64, at: u64) -> String {
    format!(
        "{}\n",
        serde_json::json!({
            "entry": "revoked",
            "participant_id": id,
            "revoked_at": at
        })
    )
}

fn journal_install(seq: u64, module_hash: &str) -> String {
    format!(
        "{}\n",
        serde_json::json!({
            "entry": "committed",
            "event": {
                "sequence": seq,
                "participant_id": 0,
                "kind": {"kind": "program_installed", "data": {"module_hash": module_hash}}
            }
        })
    )
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn prop_inventory_with_classifies_journal_modules_other_and_sums_total(
        journal_bytes in 0u64..=100_000,
        lock_bytes in 0u64..=10_000,
        mod_bytes in 0u64..=500_000,
        bad_mod_bytes in 0u64..=10_000,
        other_bytes in 0u64..=100_000,
        hex_byte in any::<u8>(),
    ) {
        let root = Path::new("/world");
        let mut fs = MockFs::new(root);
        fs.add_entry(root, JOURNAL_FILE, EntryKind::File(journal_bytes));
        fs.add_entry(root, "journal.jsonl.lock", EntryKind::File(lock_bytes));

        let mods = fs.add_entry(root, MODULES_DIR, EntryKind::Dir);
        let valid_wasm = format!("{}.wasm", author_hex(hex_byte));
        fs.add_entry(&mods, &valid_wasm, EntryKind::File(mod_bytes));
        fs.add_entry(&mods, "not-a-64-hex.wasm", EntryKind::File(bad_mod_bytes));

        let sub = fs.add_entry(root, "notes", EntryKind::Dir);
        fs.add_entry(&sub, "readme.txt", EntryKind::File(other_bytes));

        let inv = inventory_with(&fs, root, WalkLimits::default()).expect("inventory succeeds");
        prop_assert!(!inv.exact);
        prop_assert!(!inv.truncated);
        prop_assert_eq!(inv.journal.files, 2);
        prop_assert_eq!(inv.journal.bytes, journal_bytes + lock_bytes);
        prop_assert_eq!(inv.modules.files, 1);
        prop_assert_eq!(inv.modules.bytes, mod_bytes);
        prop_assert_eq!(inv.other.files, 2);
        prop_assert_eq!(inv.other.bytes, bad_mod_bytes + other_bytes);
        prop_assert_eq!(
            inv.total_bytes,
            inv.journal.bytes + inv.modules.bytes + inv.other.bytes
        );
    }

    #[test]
    fn prop_inventory_with_skips_symlinks_nested_worlds_specials_and_vanished(
        symlinks in 0usize..=4,
        specials in 0usize..=4,
        vanished in 0usize..=4,
        nested_bytes in 1u64..=10_000,
    ) {
        let root = Path::new("/world");
        let mut fs = MockFs::new(root);
        for i in 0..symlinks {
            fs.add_entry(root, &format!("link-{i}"), EntryKind::Symlink);
        }
        for i in 0..specials {
            fs.add_entry(root, &format!("fifo-{i}"), EntryKind::Other);
        }
        for i in 0..vanished {
            fs.add_vanished_listing(root, &format!("gone-{i}"));
        }
        let nested = fs.add_entry(root, "child-world", EntryKind::Dir);
        fs.add_entry(&nested, JOURNAL_FILE, EntryKind::File(nested_bytes));

        let inv = inventory_with(&fs, root, WalkLimits::default()).expect("inventory succeeds");
        prop_assert_eq!(inv.symlinks_skipped, symlinks as u64);
        prop_assert_eq!(inv.special_files, specials as u64);
        prop_assert_eq!(inv.vanished, vanished as u64);
        prop_assert_eq!(inv.nested_worlds_skipped, 1);
        prop_assert_eq!(inv.total_bytes, 0);

        // Root error guards.
        let mut symlink_root = MockFs::new(root);
        symlink_root.kinds.insert(root.to_path_buf(), EntryKind::Symlink);
        prop_assert!(matches!(
            inventory_with(&symlink_root, root, WalkLimits::default()),
            Err(StorageError::RootIsSymlink(_))
        ));
        prop_assert!(matches!(
            inventory_with(&fs, Path::new("/missing"), WalkLimits::default()),
            Err(StorageError::NotFound(_))
        ));
    }

    #[test]
    fn prop_inventory_with_respects_entry_and_depth_walk_limits(
        file_count in 2usize..=10,
        max_entries in 1u64..=9,
    ) {
        let root = Path::new("/world");
        let mut fs = MockFs::new(root);
        for i in 0..file_count {
            fs.add_entry(root, &format!("f-{i:02}.dat"), EntryKind::File(10));
        }
        let inv = inventory_with(
            &fs,
            root,
            WalkLimits {
                max_entries,
                max_depth: 4,
            },
        )
        .expect("bounded walk succeeds");
        prop_assert_eq!(inv.truncated, (file_count as u64) > max_entries);
        prop_assert!(inv.other.files <= max_entries);

        // Depth truncation: directory at depth 0 cannot be entered when max_depth == 0.
        let mut deep_fs = MockFs::new(root);
        let d1 = deep_fs.add_entry(root, "sub", EntryKind::Dir);
        deep_fs.add_entry(&d1, "leaf.txt", EntryKind::File(99));
        let shallow = inventory_with(
            &deep_fs,
            root,
            WalkLimits {
                max_entries: 100,
                max_depth: 0,
            },
        )
        .expect("depth-bounded walk");
        prop_assert!(shallow.truncated);
        prop_assert_eq!(shallow.total_bytes, 0);
    }

    #[test]
    fn prop_dashboard_builder_counts_joins_revokes_installs_and_torn_tail(
        author_byte in any::<u8>(),
        built_at_ms in 1_000_000u64..=2_000_000_000_000,
        joins in 0u64..=5,
        revokes in 0u64..=5,
        installs in 0u64..=4,
        torn in any::<bool>(),
        visitor_secret in "[A-Z]{6,12}",
    ) {
        let author = author_hex(author_byte);
        let mut builder = DashboardBuilder::new(&author, built_at_ms).expect("valid author");
        let mut journal = journal_header("world-z", 1);
        let mut max_ts: Option<u64> = None;

        for i in 0..joins {
            let ts = 1_000 + i * 10;
            max_ts = Some(max_ts.map_or(ts, |m| m.max(ts)));
            journal.push_str(&journal_issued(i + 1, &format!("{visitor_secret}-{i}"), ts));
        }
        for i in 0..revokes {
            let ts = 2_000 + i * 10;
            max_ts = Some(max_ts.map_or(ts, |m| m.max(ts)));
            journal.push_str(&journal_revoked(i + 1, ts));
        }
        let mut last_mod = None;
        for i in 0..installs {
            let hash = author_hex((i as u8).wrapping_add(1));
            journal.push_str(&journal_install(i + 1, &hash));
            last_mod = Some(hash);
        }
        if torn {
            journal.push_str("{\"entry\":\"issued\",\"partial\":");
        }

        builder
            .add_world("world-z", Cursor::new(journal.as_bytes()), &Records::new())
            .expect("add world-z");
        let empty_a = journal_header("world-a", 1);
        builder
            .add_world("world-a", Cursor::new(empty_a.as_bytes()), &Records::new())
            .expect("add world-a");

        let dash = builder.finish(None);
        prop_assert_eq!(dash.schema_version, DASHBOARD_SCHEMA_VERSION);
        prop_assert_eq!(dash.built_at_ms, built_at_ms);
        prop_assert_eq!(dash.totals.worlds, 2);
        prop_assert_eq!(dash.totals.joins_issued, joins);
        prop_assert_eq!(dash.totals.joins_revoked, revokes);
        prop_assert_eq!(dash.totals.program_runs, installs);

        // Worlds sorted by world_id.
        let ids: Vec<&str> = dash.worlds.iter().map(|w| w.world_id.as_str()).collect();
        prop_assert_eq!(ids, vec!["world-a", "world-z"]);

        let wz = dash.world("world-z").expect("world-z row");
        prop_assert_eq!(wz.torn_tail, torn);
        prop_assert_eq!(wz.active_module.clone(), last_mod);
        prop_assert_eq!(wz.last_activity_ms, max_ts);

        // No-surveillance invariant: visitor display names never appear in JSON.
        let json = dash.to_json().expect("serialize dashboard");
        prop_assert!(!json.contains(&visitor_secret));

        // Exact JSON round-trip.
        prop_assert_eq!(AuthorDashboard::from_json(&json), Some(dash.clone()));

        // Tampering schema_version or totals must be rejected by from_json.
        let mut val: serde_json::Value = serde_json::from_str(&json).expect("parse json");
        val["schema_version"] = serde_json::Value::from(DASHBOARD_SCHEMA_VERSION + 1);
        prop_assert!(AuthorDashboard::from_json(&val.to_string()).is_none());

        let mut val_totals: serde_json::Value = serde_json::from_str(&json).expect("parse json");
        val_totals["totals"]["joins_issued"] = serde_json::Value::from(joins + 1);
        prop_assert!(AuthorDashboard::from_json(&val_totals.to_string()).is_none());
    }

    #[test]
    fn prop_dashboard_builder_rejects_bad_author_duplicate_wrong_world_and_bad_version(
        bad_author in "[0-9a-f]{1,62}",
        world_id in "[a-z]{3,10}",
        other_world in "[a-z]{3,10}",
    ) {
        prop_assume!(world_id != other_world);
        prop_assert!(matches!(
            DashboardBuilder::new(&bad_author, 0),
            Err(DashboardError::Author)
        ));

        let mut builder = DashboardBuilder::new(&author_hex(7), 0).expect("valid author");
        let empty = "";
        prop_assert!(matches!(
            builder.add_world(&world_id, Cursor::new(empty.as_bytes()), &Records::new()),
            Err(DashboardError::MissingHeader { .. })
        ), "expected MissingHeader");

        let wrong = journal_header(&other_world, 1);
        prop_assert!(matches!(
            builder.add_world(&world_id, Cursor::new(wrong.as_bytes()), &Records::new()),
            Err(DashboardError::WrongWorld { .. })
        ), "expected WrongWorld");

        let bad_ver = journal_header(&world_id, 0);
        prop_assert!(matches!(
            builder.add_world(&world_id, Cursor::new(bad_ver.as_bytes()), &Records::new()),
            Err(DashboardError::UnsupportedJournalVersion { .. })
        ), "expected UnsupportedJournalVersion");

        let ok = journal_header(&world_id, 1);
        builder
            .add_world(&world_id, Cursor::new(ok.as_bytes()), &Records::new())
            .expect("first add");
        prop_assert!(matches!(
            builder.add_world(&world_id, Cursor::new(ok.as_bytes()), &Records::new()),
            Err(DashboardError::DuplicateWorld(_))
        ));
    }
}
