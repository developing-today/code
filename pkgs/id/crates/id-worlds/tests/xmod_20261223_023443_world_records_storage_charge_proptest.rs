//! Cross-module property-based integration tests coupling `world_records`,
//! `world_storage`, and `account_charge` (`Refs #20785`).
//!
//! Run telemetry:
//! - Runtime model: `Gemini` (generic runtime identifier only)
//! - Local timestamp: `2026-12-23T02:34:43-06:00` (`America/Chicago`)
//! - UTC timestamp: `2026-12-23T08:34:43Z`
//! - Seed: `Gemini|2026-12-23T02:34:43-06:00|2026-12-23T08:34:43Z`

use std::collections::{BTreeMap, BTreeSet};
use std::io;
use std::path::{Path, PathBuf};

use id_worlds::account_charge::{
    AccountStorageQuota, AccountStorageRefusal, AccountWorldQuota, AccountWorldRefusal, ChargeMode,
    ChargeResolutionError, WorldAccountRegistry, WorldChargeConfig, resolve_charge_account,
};
use id_worlds::program_publish_state::RECORD_KEY_PREFIX;
use id_worlds::world::Records;
use id_worlds::world_records::program_publish_facts;
use id_worlds::world_storage::{
    EntryKind, FsRead, JOURNAL_FILE, MODULES_DIR, StorageError, WalkLimits, inventory_with,
};
use proptest::prelude::*;

struct MemFs {
    kinds: BTreeMap<PathBuf, EntryKind>,
    children: BTreeMap<PathBuf, Vec<PathBuf>>,
}

impl MemFs {
    fn new() -> Self {
        Self {
            kinds: BTreeMap::new(),
            children: BTreeMap::new(),
        }
    }

    fn add_dir(&mut self, path: PathBuf) {
        self.kinds.insert(path.clone(), EntryKind::Dir);
        self.children.entry(path).or_default();
    }

    fn add_entry(&mut self, parent: &Path, name: &str, kind: EntryKind) -> PathBuf {
        let full = parent.join(name);
        self.kinds.insert(full.clone(), kind);
        self.children
            .entry(parent.to_path_buf())
            .or_default()
            .push(full.clone());
        if kind == EntryKind::Dir {
            self.children.entry(full.clone()).or_default();
        }
        full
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
            .map(|v| v.iter().take(cap).cloned().collect())
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "missing dir"))
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// `world_storage::inventory_with` classifies journal, 64-hex `.wasm` modules,
    /// other files, symlinks, and special files accurately, and feeds directly into
    /// `AccountStorageQuota::try_charge` + `release` without leaking bytes on refusal.
    #[test]
    fn storage_inventory_to_account_storage_quota_pipeline(
        journal_size in 0u64..=100_000,
        module_sizes in prop::collection::vec(1u64..=50_000, 0..6),
        other_sizes in prop::collection::vec(1u64..=10_000, 0..6),
        symlinks in 0usize..=4,
        specials in 0usize..=4,
        quota_cap in 0u64..=200_000,
    ) {
        let root = PathBuf::from("/worlds/alpha");
        let mut fs = MemFs::new();
        fs.add_dir(root.clone());
        fs.add_entry(&root, JOURNAL_FILE, EntryKind::File(journal_size));

        let mod_dir = fs.add_entry(&root, MODULES_DIR, EntryKind::Dir);
        let mut expected_mod_bytes = 0u64;
        for (i, &sz) in module_sizes.iter().enumerate() {
            let hex_name = format!("{:064x}.wasm", i + 1);
            fs.add_entry(&mod_dir, &hex_name, EntryKind::File(sz));
            expected_mod_bytes = expected_mod_bytes.saturating_add(sz);
        }

        let mut expected_other_bytes = 0u64;
        for (i, &sz) in other_sizes.iter().enumerate() {
            let name = format!("extra-{i}.dat");
            fs.add_entry(&root, &name, EntryKind::File(sz));
            expected_other_bytes = expected_other_bytes.saturating_add(sz);
        }

        for i in 0..symlinks {
            fs.add_entry(&root, &format!("link-{i}"), EntryKind::Symlink);
        }
        for i in 0..specials {
            fs.add_entry(&root, &format!("sock-{i}"), EntryKind::Other);
        }

        let inv_res = inventory_with(&fs, &root, WalkLimits::default());
        prop_assert!(inv_res.is_ok());
        if let Ok(inv) = inv_res {
            prop_assert!(!inv.exact);
            prop_assert!(!inv.truncated);
            prop_assert_eq!(inv.journal.bytes, journal_size);
            prop_assert_eq!(inv.journal.files, 1);
            prop_assert_eq!(inv.modules.bytes, expected_mod_bytes);
            prop_assert_eq!(inv.modules.files, module_sizes.len() as u64);
            prop_assert_eq!(inv.other.bytes, expected_other_bytes);
            prop_assert_eq!(inv.other.files, other_sizes.len() as u64);
            prop_assert_eq!(
                inv.total_bytes,
                journal_size
                    .saturating_add(expected_mod_bytes)
                    .saturating_add(expected_other_bytes)
            );
            prop_assert_eq!(inv.symlinks_skipped, symlinks as u64);
            prop_assert_eq!(inv.special_files, specials as u64);

            // Feed total_bytes into AccountStorageQuota
            let mut quota = AccountStorageQuota::new(quota_cap);
            prop_assert_eq!(quota.max_bytes(), quota_cap);
            let charge_res = quota.try_charge("acct-1", inv.total_bytes);
            if quota_cap == 0 || inv.total_bytes <= quota_cap {
                prop_assert_eq!(charge_res, Ok(()));
                prop_assert_eq!(quota.charged_by("acct-1"), inv.total_bytes);
                quota.release("acct-1", inv.total_bytes);
                prop_assert_eq!(quota.charged_by("acct-1"), 0);
            } else {
                prop_assert_eq!(
                    charge_res,
                    Err(AccountStorageRefusal {
                        account: "acct-1".to_owned(),
                        limit_bytes: quota_cap,
                        charged_bytes: 0,
                        requested_bytes: inv.total_bytes,
                    })
                );
                // Refusal leaves ledger unchanged
                prop_assert_eq!(quota.charged_by("acct-1"), 0);
            }
        }
    }

    /// Root symlink / missing / non-dir paths fail closed with typed `StorageError`.
    #[test]
    fn storage_inventory_root_errors_fail_closed(
        file_len in 0u64..=4096,
    ) {
        let mut fs = MemFs::new();
        let sym_root = PathBuf::from("/worlds/link");
        let file_root = PathBuf::from("/worlds/notdir");
        let missing_root = PathBuf::from("/worlds/missing");
        fs.kinds.insert(sym_root.clone(), EntryKind::Symlink);
        fs.kinds.insert(file_root.clone(), EntryKind::File(file_len));

        prop_assert!(matches!(
            inventory_with(&fs, &sym_root, WalkLimits::default()),
            Err(StorageError::RootIsSymlink(_))
        ));
        prop_assert!(matches!(
            inventory_with(&fs, &file_root, WalkLimits::default()),
            Err(StorageError::NotADirectory(_))
        ));
        prop_assert!(matches!(
            inventory_with(&fs, &missing_root, WalkLimits::default()),
            Err(StorageError::NotFound(_))
        ));
    }

    /// `WorldAccountRegistry` JSON round-trips, `resolve_charge_account` enforces
    /// exact precedence (explicit account > creator mode > caller > world), and
    /// `AccountWorldQuota` enforces idempotent reopens and exact hold caps.
    #[test]
    fn charge_resolution_precedence_and_world_quota_invariants(
        world_id in "[a-z][a-z0-9-]{1,12}",
        override_acct in prop::option::of("[a-z]{3,8}"),
        creator_acct in prop::option::of("[a-z]{3,8}"),
        caller_acct in prop::option::of("[a-z]{3,8}"),
        creator_mode in any::<bool>(),
        max_worlds in 1u32..=5,
        extra_worlds in prop::collection::vec("[a-z][a-z0-9]{2,8}", 1..10),
    ) {
        let config = WorldChargeConfig {
            account: override_acct.clone(),
            mode: if creator_mode {
                ChargeMode::Creator
            } else {
                ChargeMode::Caller
            },
        };

        let mut registry = WorldAccountRegistry::new();
        prop_assert!(registry.is_empty());
        registry.insert(world_id.clone(), config.clone());
        prop_assert!(!registry.is_empty());
        prop_assert_eq!(registry.config_for(&world_id), Some(&config));
        prop_assert_eq!(registry.account_for(&world_id), override_acct.as_deref());

        let json = serde_json::to_string(&registry);
        prop_assert!(json.is_ok());
        if let Ok(s) = json {
            let parsed = WorldAccountRegistry::from_json_str(&s);
            prop_assert!(parsed.is_ok());
            if let Ok(roundtrip) = parsed {
                prop_assert_eq!(roundtrip, registry);
            }
        }

        let resolved = resolve_charge_account(
            &world_id,
            &config,
            creator_acct.as_deref(),
            caller_acct.as_deref(),
        );
        if let Some(ref acct) = override_acct {
            prop_assert!(matches!(resolved, Ok(ref a) if a == acct));
        } else if creator_mode {
            match creator_acct {
                Some(ref c) => prop_assert!(matches!(resolved, Ok(ref a) if a == c)),
                None => prop_assert!(matches!(
                    resolved,
                    Err(ChargeResolutionError::CreatorNotRecorded { ref world }) if world == &world_id
                ), "assertion failed"),
            }
        } else {
            let expected = caller_acct.as_deref().unwrap_or(world_id.as_str());
            prop_assert!(matches!(resolved, Ok(ref a) if a == expected));
        }

        // AccountWorldQuota: distinct holds capped at max_worlds; reopen is idempotent
        let mut quota = AccountWorldQuota::new(max_worlds);
        let mut held_set = BTreeSet::new();
        for w in extra_worlds {
            let already = held_set.contains(&w);
            let res = quota.try_acquire("acct-x", &w);
            if already {
                prop_assert_eq!(res, Ok(false));
            } else if (held_set.len() as u32) < max_worlds {
                prop_assert_eq!(res, Ok(true));
                held_set.insert(w);
            } else {
                prop_assert_eq!(
                    res,
                    Err(AccountWorldRefusal {
                        account: "acct-x".to_owned(),
                        limit: max_worlds,
                        held: max_worlds,
                    })
                );
            }
            prop_assert_eq!(quota.held_by("acct-x"), held_set.len() as u32);
        }
        for w in &held_set {
            prop_assert!(quota.contains("acct-x", w));
            quota.release("acct-x", w);
        }
        prop_assert_eq!(quota.held_by("acct-x"), 0);
    }

    /// `world_records::program_publish_facts` ignores unrelated record keys and
    /// rejects malformed values under `RECORD_KEY_PREFIX`.
    #[test]
    fn world_records_publish_facts_ignores_non_prefix_and_rejects_malformed(
        other_keys in prop::collection::vec("[a-z]{2,8}:[a-z]{2,8}", 0..8),
        bad_suffix in "[a-z0-9_-]{1,12}",
    ) {
        let mut records = Records::new();
        for k in other_keys {
            if !k.starts_with(RECORD_KEY_PREFIX) {
                records.insert(k, serde_json::json!({"ok": true}));
            }
        }
        let ok_facts = program_publish_facts(&records);
        prop_assert!(matches!(ok_facts, Ok(ref v) if v.is_empty()));

        // Injecting an invalid JSON payload under RECORD_KEY_PREFIX must fail
        records.insert(
            format!("{RECORD_KEY_PREFIX}{bad_suffix}"),
            serde_json::json!({"not_a_valid_fact": 123}),
        );
        prop_assert!(program_publish_facts(&records).is_err());
    }
}
