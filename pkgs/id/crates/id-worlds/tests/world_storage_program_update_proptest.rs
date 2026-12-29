//! Property-based tests for `world_storage` (`inventory_with`, `FsRead`,
//! `WalkLimits`) and `program_update` (`check_line`, `decide_update`,
//! `discover`, `updated_install_record`).
//!
//! Refs #20785.

use std::collections::{BTreeMap, BTreeSet};
use std::io;
use std::path::{Path, PathBuf};

use ed25519_dalek::SigningKey;
use id_worlds::program_bundle::{ProgramBundle, ProgramSpec, export};
use id_worlds::program_update::{
    EnvelopeBreach, MigrationProbe, NO_CHANGELOG, RequiredCapabilities, UpdateDecision,
    UpdateRefusal, check_line, decide_update, discover, updated_install_record,
};
use id_worlds::world::{BundleProvenance, InstallPolicy};
use id_worlds::world_storage::{
    EntryKind, FsRead, JOURNAL_FILE, MODULES_DIR, StorageError, WalkLimits, inventory_with,
};
use proptest::prelude::*;

struct MemFs {
    kinds: BTreeMap<PathBuf, EntryKind>,
    children: BTreeMap<PathBuf, Vec<PathBuf>>,
    vanished: BTreeSet<PathBuf>,
}

impl MemFs {
    fn new(root: &Path) -> Self {
        let mut kinds = BTreeMap::new();
        kinds.insert(root.to_path_buf(), EntryKind::Dir);
        Self {
            kinds,
            children: BTreeMap::new(),
            vanished: BTreeSet::new(),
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

    fn add_vanished(&mut self, parent: &Path, name: &str) -> PathBuf {
        let path = parent.join(name);
        self.vanished.insert(path.clone());
        self.children
            .entry(parent.to_path_buf())
            .or_default()
            .push(path.clone());
        path
    }
}

impl FsRead for MemFs {
    fn kind(&self, path: &Path) -> io::Result<EntryKind> {
        if self.vanished.contains(path) {
            return Err(io::Error::new(io::ErrorKind::NotFound, "vanished"));
        }
        self.kinds
            .get(path)
            .copied()
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "missing"))
    }

    fn list(&self, path: &Path, cap: usize) -> io::Result<Vec<PathBuf>> {
        if self.vanished.contains(path) {
            return Err(io::Error::new(io::ErrorKind::NotFound, "vanished dir"));
        }
        match self.kinds.get(path) {
            Some(EntryKind::Dir) => Ok(self
                .children
                .get(path)
                .map(|v| v.iter().take(cap).cloned().collect())
                .unwrap_or_default()),
            Some(_) => Err(io::Error::new(io::ErrorKind::InvalidInput, "not a dir")),
            None => Err(io::Error::new(io::ErrorKind::NotFound, "missing dir")),
        }
    }
}

fn make_bundle(seed: [u8; 32], name: &str, version: u64) -> Result<ProgramBundle, String> {
    let author = SigningKey::from_bytes(&seed);
    let mut payload = b"\0asm\x01\0\0\0".to_vec();
    payload.extend_from_slice(&version.to_le_bytes());
    export(
        payload,
        ProgramSpec {
            name,
            version,
            licence: Some("MIT"),
            description: None,
            categories: &[],
            http_fetch_sources: &[],
            level: None,
        },
        &author,
    )
    .map_err(|err| err.to_string())
}

proptest! {
    #[test]
    fn world_storage_classifies_files_skips_symlinks_and_nested_worlds(
        journal_bytes in 0_u64..100_000,
        lock_bytes in 0_u64..10_000,
        mod_bytes in 0_u64..500_000,
        other_bytes in 0_u64..50_000,
        nested_bytes in 1_u64..50_000,
        symlink_count in 0_usize..5,
        vanished_count in 0_usize..4,
    ) {
        let root = PathBuf::from("/world");
        let mut fs = MemFs::new(&root);

        fs.add_entry(&root, JOURNAL_FILE, EntryKind::File(journal_bytes));
        fs.add_entry(&root, "journal.jsonl.lock", EntryKind::File(lock_bytes));

        let mods = fs.add_entry(&root, MODULES_DIR, EntryKind::Dir);
        let valid_mod = format!("{}.wasm", "a".repeat(64));
        fs.add_entry(&mods, &valid_mod, EntryKind::File(mod_bytes));
        // Non-64-hex wasm in modules/ is classified as `other`.
        fs.add_entry(&mods, "not_a_hash.wasm", EntryKind::File(other_bytes));

        // Symlinks are counted and never followed.
        for i in 0..symlink_count {
            fs.add_entry(&root, &format!("link-{i}"), EntryKind::Symlink);
        }
        // Vanished entries are counted, never errored.
        for i in 0..vanished_count {
            fs.add_vanished(&root, &format!("gone-{i}"));
        }
        // A nested directory containing its own journal.jsonl is skipped as another world.
        let nested = fs.add_entry(&root, "child-world", EntryKind::Dir);
        fs.add_entry(&nested, JOURNAL_FILE, EntryKind::File(nested_bytes));

        let Ok(inv) = inventory_with(&fs, &root, WalkLimits::default()) else {
            return Err(TestCaseError::fail("inventory_with should succeed"));
        };
        prop_assert!(!inv.exact);
        prop_assert!(!inv.truncated);
        prop_assert_eq!(inv.journal.files, 2);
        prop_assert_eq!(inv.journal.bytes, journal_bytes.saturating_add(lock_bytes));
        prop_assert_eq!(inv.modules.files, 1);
        prop_assert_eq!(inv.modules.bytes, mod_bytes);
        prop_assert_eq!(inv.other.files, 1);
        prop_assert_eq!(inv.other.bytes, other_bytes);
        prop_assert_eq!(
            inv.total_bytes,
            inv.journal
                .bytes
                .saturating_add(inv.modules.bytes)
                .saturating_add(inv.other.bytes)
        );
        prop_assert_eq!(inv.symlinks_skipped, u64::try_from(symlink_count).unwrap_or(u64::MAX));
        prop_assert_eq!(inv.vanished, u64::try_from(vanished_count).unwrap_or(u64::MAX));
        prop_assert_eq!(inv.nested_worlds_skipped, 1);
    }

    #[test]
    fn world_storage_enforces_root_errors_and_walk_limits(
        file_count in 2_usize..15,
        limit in 1_u64..10,
    ) {
        let root = PathBuf::from("/world");
        let mut sym_fs = MemFs::new(&root);
        sym_fs.kinds.insert(root.clone(), EntryKind::Symlink);
        prop_assert!(matches!(
            inventory_with(&sym_fs, &root, WalkLimits::default()),
            Err(StorageError::RootIsSymlink(_))
        ));

        let mut file_fs = MemFs::new(&root);
        file_fs.kinds.insert(root.clone(), EntryKind::File(42));
        prop_assert!(matches!(
            inventory_with(&file_fs, &root, WalkLimits::default()),
            Err(StorageError::NotADirectory(_))
        ));

        let mut fs = MemFs::new(&root);
        for i in 0..file_count {
            fs.add_entry(&root, &format!("f{i:02}.bin"), EntryKind::File(10));
        }
        let Ok(inv) = inventory_with(
            &fs,
            &root,
            WalkLimits {
                max_entries: limit,
                max_depth: 4,
            },
        ) else {
            return Err(TestCaseError::fail("bounded walk should succeed"));
        };
        let expected_trunc = u64::try_from(file_count).unwrap_or(u64::MAX) > limit;
        prop_assert_eq!(inv.truncated, expected_trunc);
        prop_assert!(inv.other.files <= limit);
    }

    #[test]
    fn program_update_enforces_line_policy_envelope_and_discovery_order(
        seed_a in any::<[u8; 32]>(),
        seed_b in any::<[u8; 32]>(),
        v_installed in 1_u64..50,
        delta in 1_u64..20,
        tracking in any::<bool>(),
        widen_cap in any::<bool>(),
        fail_migration in any::<bool>(),
    ) {
        prop_assume!(seed_a != seed_b);
        let Ok(inst_bundle) = make_bundle(seed_a, "chess", v_installed) else {
            return Err(TestCaseError::fail("installed bundle export failed"));
        };
        let v_next = v_installed + delta;
        let Ok(cand_bundle) = make_bundle(seed_a, "chess", v_next) else {
            return Err(TestCaseError::fail("candidate bundle export failed"));
        };
        let Ok(fork_bundle) = make_bundle(seed_b, "chess", v_next) else {
            return Err(TestCaseError::fail("fork bundle export failed"));
        };

        let policy = if tracking {
            InstallPolicy::Tracking
        } else {
            InstallPolicy::Pinned
        };
        let installed = BundleProvenance {
            policy,
            ..inst_bundle.provenance()
        };

        // Fork (different author) is refused as WrongLine.
        prop_assert!(matches!(
            check_line(&installed, &fork_bundle.manifest()),
            Err(UpdateRefusal::WrongLine { .. })
        ), "expected UpdateRefusal::WrongLine");
        // Same version is refused as NotNewer.
        prop_assert_eq!(
            check_line(&installed, &inst_bundle.manifest()),
            Err(UpdateRefusal::NotNewer {
                installed: v_installed,
                offered: v_installed,
            })
        );

        let inst_caps = BTreeSet::from(["chat.say".to_owned()]);
        let mut cand_caps = inst_caps.clone();
        if widen_cap {
            cand_caps.insert("http.fetch:api".to_owned());
        }
        let probe = if fail_migration {
            MigrationProbe::Failed("schema mismatch".to_owned())
        } else {
            MigrationProbe::Passed
        };

        let Ok(decision) = decide_update(
            &installed,
            &cand_bundle.manifest(),
            RequiredCapabilities {
                installed: &inst_caps,
                candidate: &cand_caps,
            },
            &probe,
        ) else {
            return Err(TestCaseError::fail("decide_update on newer same-line bundle must succeed"));
        };

        let summary = decision.summary();
        prop_assert_eq!(summary.changelog.as_str(), NO_CHANGELOG);
        prop_assert_eq!(summary.policy, policy);

        let expected_breaches = usize::from(widen_cap) + usize::from(fail_migration);
        prop_assert_eq!(summary.breaches.len(), expected_breaches);
        if widen_cap {
            prop_assert!(summary.breaches.iter().any(|b| b.term() == "capability_widening"));
        }
        if fail_migration {
            prop_assert!(summary.breaches.iter().any(|b| matches!(b, EnvelopeBreach::MigrationFailed { .. })), "expected EnvelopeBreach::MigrationFailed");
        }

        if tracking && expected_breaches == 0 {
            prop_assert!(matches!(decision, UpdateDecision::Applies(_)));
        } else {
            prop_assert!(matches!(decision, UpdateDecision::ApprovalRequired(_)));
        }

        // updated_install_record preserves the owner's InstallPolicy.
        let updated = updated_install_record(&installed, &cand_bundle);
        prop_assert_eq!(updated.policy, policy);
        prop_assert_eq!(updated.program.version, v_next);

        // discover deduplicates and sorts ascending, ignoring forks and non-newer releases.
        let rec_next = cand_bundle.record();
        let rec_fork = fork_bundle.record();
        let rec_same = inst_bundle.record();
        let disc = discover(&installed, [&rec_next, &rec_fork, &rec_same, &rec_next]);
        prop_assert!(disc.unverified.is_empty());
        prop_assert_eq!(disc.candidates.len(), 1);
        prop_assert_eq!(disc.candidates[0].version, v_next);
    }
}
