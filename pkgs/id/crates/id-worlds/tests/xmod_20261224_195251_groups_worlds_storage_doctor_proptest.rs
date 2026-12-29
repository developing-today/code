//! Cross-module property-based tests for `groups::worlds`, `world_storage`,
//! and `world_doctor` (Run 20261224-195251, Refs #20785).

use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf};

use id_worlds::groups::policy::Policy;
use id_worlds::groups::worlds::{Isolation, Markers, Worlds};
use id_worlds::groups::{Body, Create, Event, Key, Role, Template};
use id_worlds::world_doctor::{
    ABSURD_FUTURE_NOW_MS, DoctorInputs, DoctorReport, Finding, Severity, check_ceiling,
    check_clock, check_profile, run as run_doctor,
};
use id_worlds::world_limits::WorldExecutionProfile;
use id_worlds::world_storage::{
    EntryKind, FsRead, JOURNAL_FILE, MODULES_DIR, StorageError, WalkLimits, inventory_with,
};
use p2panda_core::Hash;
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
        let p = parent.join(name);
        self.kinds.insert(p.clone(), kind);
        self.children
            .entry(parent.to_path_buf())
            .or_default()
            .push(p.clone());
        if kind == EntryKind::Dir {
            self.children.entry(p.clone()).or_default();
        }
        p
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
        let list = self
            .children
            .get(path)
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "missing dir"))?;
        Ok(list.iter().take(cap).cloned().collect())
    }
}

fn arb_isolation() -> impl Strategy<Value = Isolation> {
    prop_oneof![Just(Isolation::Isolated), Just(Isolation::Unisolated)]
}

fn arb_role() -> impl Strategy<Value = Role> {
    prop_oneof![Just(Role::Read), Just(Role::Write), Just(Role::Admin)]
}

fn arb_severity() -> impl Strategy<Value = Severity> {
    prop_oneof![
        Just(Severity::Ok),
        Just(Severity::Warn),
        Just(Severity::Fail)
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn groups_worlds_isolation_markers_and_empty_fold_invariants(
        iso_a in arb_isolation(),
        iso_b in arb_isolation(),
        cw_a in any::<bool>(),
        cw_b in any::<bool>(),
        founder_byte in 1u8..=250u8,
        role in arb_role(),
    ) {
        let iso_json = match serde_json::to_string(&iso_a) {
            Ok(s) => s,
            Err(e) => return Err(TestCaseError::fail(format!("iso json: {e}"))),
        };
        prop_assert_eq!(iso_json.clone(), format!("\"{}\"", iso_a.as_str()));
        let iso_back: Isolation = match serde_json::from_str(&iso_json) {
            Ok(v) => v,
            Err(e) => return Err(TestCaseError::fail(format!("iso parse: {e}"))),
        };
        prop_assert_eq!(iso_back, iso_a);

        let founder: Key = [founder_byte; 32];
        let empty = Worlds::empty();
        prop_assert!(!empty.may_act("world-a", founder, role));
        prop_assert!(!empty.holds_here("world-a", founder, role));
        prop_assert!(empty.authority("world-a", &[founder]).is_empty());
        prop_assert_eq!(empty.markers("world-a"), Markers::default());

        let create_event = Event {
            id: Hash::digest(b"world-a-create"),
            author: founder,
            after: Vec::new(),
            group: None,
            at: None,
            body: Body::Create(Create {
                template: Template::Custom,
                policy: Policy::default(),
                members: Vec::new(),
                admins_on_create: false,
            }),
        };
        let mut events = BTreeMap::new();
        events.insert("world-a".to_owned(), vec![create_event]);
        let mut markers = BTreeMap::new();
        let ma = Markers {
            isolation: iso_a,
            cross_write: cw_a,
        };
        let mb = Markers {
            isolation: iso_b,
            cross_write: cw_b,
        };
        markers.insert("world-a".to_owned(), ma);
        markers.insert("world-b".to_owned(), mb);

        let worlds = match Worlds::fold(&events, markers) {
            Ok(w) => w,
            Err(e) => return Err(TestCaseError::fail(format!("fold failed: {e}"))),
        };
        prop_assert_eq!(worlds.markers("world-a"), ma);
        prop_assert_eq!(worlds.markers("world-b"), mb);
        prop_assert!(worlds.projection("world-a").is_some());
        prop_assert!(worlds.holds_here("world-a", founder, role));
        prop_assert!(worlds.may_act("world-a", founder, role));
        // Without a crossing grant, founder in world-a has zero authority in world-b.
        prop_assert!(!worlds.holds_here("world-b", founder, role));
        prop_assert!(!worlds.may_act("world-b", founder, role));
    }

    #[test]
    fn world_storage_inventory_accounting_and_limit_invariants(
        journal_bytes in 0u64..=100_000u64,
        journal_rot_bytes in 0u64..=50_000u64,
        mod_bytes in 0u64..=200_000u64,
        other_bytes in 0u64..=50_000u64,
        symlink_count in 0usize..=4usize,
        special_count in 0usize..=4usize,
    ) {
        let root = PathBuf::from("/world");
        let mut fs = MemFs::default();
        fs.add_dir(&root);
        fs.add_entry(&root, JOURNAL_FILE, EntryKind::File(journal_bytes));
        fs.add_entry(&root, "journal.jsonl.bak", EntryKind::File(journal_rot_bytes));
        let mods = fs.add_entry(&root, MODULES_DIR, EntryKind::Dir);
        let valid_mod_name = format!("{}.wasm", "a".repeat(64));
        fs.add_entry(&mods, &valid_mod_name, EntryKind::File(mod_bytes));
        fs.add_entry(&root, "notes.txt", EntryKind::File(other_bytes));

        for i in 0..symlink_count {
            fs.add_entry(&root, &format!("link_{i}"), EntryKind::Symlink);
        }
        for i in 0..special_count {
            fs.add_entry(&root, &format!("sock_{i}"), EntryKind::Other);
        }
        let nested = fs.add_entry(&root, "child_world", EntryKind::Dir);
        fs.add_entry(&nested, JOURNAL_FILE, EntryKind::File(9999));

        let inv = match inventory_with(&fs, &root, WalkLimits::default()) {
            Ok(i) => i,
            Err(e) => return Err(TestCaseError::fail(format!("inventory failed: {e}"))),
        };
        prop_assert!(!inv.exact);
        prop_assert!(!inv.truncated);
        prop_assert_eq!(inv.journal.bytes, journal_bytes + journal_rot_bytes);
        prop_assert_eq!(inv.journal.files, 2);
        prop_assert_eq!(inv.modules.bytes, mod_bytes);
        prop_assert_eq!(inv.modules.files, 1);
        prop_assert_eq!(inv.other.bytes, other_bytes);
        prop_assert_eq!(inv.other.files, 1);
        prop_assert_eq!(
            inv.total_bytes,
            inv.journal.bytes + inv.modules.bytes + inv.other.bytes
        );
        prop_assert_eq!(inv.symlinks_skipped, symlink_count as u64);
        prop_assert_eq!(inv.special_files, special_count as u64);
        prop_assert_eq!(inv.nested_worlds_skipped, 1);

        // Tight entry limit triggers truncation cleanly without panicking.
        let tight = match inventory_with(
            &fs,
            &root,
            WalkLimits {
                max_entries: 1,
                max_depth: 4,
            },
        ) {
            Ok(i) => i,
            Err(e) => return Err(TestCaseError::fail(format!("tight inventory failed: {e}"))),
        };
        prop_assert!(tight.truncated);

        // Root error variants
        prop_assert!(matches!(
            inventory_with(&fs, Path::new("/missing"), WalkLimits::default()),
            Err(StorageError::NotFound(_))
        ));
        prop_assert!(matches!(
            inventory_with(&fs, &root.join("notes.txt"), WalkLimits::default()),
            Err(StorageError::NotADirectory(_))
        ));
        if symlink_count > 0 {
            prop_assert!(matches!(
                inventory_with(&fs, &root.join("link_0"), WalkLimits::default()),
                Err(StorageError::RootIsSymlink(_))
            ));
        }
    }

    #[test]
    fn world_doctor_clock_ceiling_profile_and_report_invariants(
        now_ms in proptest::option::of(any::<u64>()),
        unknown_cap in "unknown_cap_[a-z]{3,10}",
        severities in proptest::collection::vec(arb_severity(), 1..8),
    ) {
        let clock_finding = check_clock(&DoctorInputs {
            now_ms,
            ..DoctorInputs::default()
        });
        match now_ms {
            Some(t) if t > 0 && t < ABSURD_FUTURE_NOW_MS => {
                prop_assert_eq!(clock_finding.severity, Severity::Ok);
                prop_assert!(clock_finding.fix.is_empty());
            }
            _ => {
                prop_assert_eq!(clock_finding.severity, Severity::Fail);
                prop_assert!(!clock_finding.fix.is_empty());
            }
        }

        let star_finding = check_ceiling(&DoctorInputs {
            caps_ceiling: Some(vec!["*".to_owned()]),
            ..DoctorInputs::default()
        });
        prop_assert_eq!(star_finding.severity, Severity::Fail);

        let unk_finding = check_ceiling(&DoctorInputs {
            caps_ceiling: Some(vec![unknown_cap]),
            ..DoctorInputs::default()
        });
        prop_assert_eq!(unk_finding.severity, Severity::Fail);

        let mut zero_fuel = WorldExecutionProfile::default();
        zero_fuel.wasm_fuel = Some(0);
        let prof_finding = check_profile(&DoctorInputs {
            profile: Some(zero_fuel),
            ..DoctorInputs::default()
        });
        prop_assert_eq!(prof_finding.severity, Severity::Fail);

        let report = DoctorReport {
            findings: severities
                .iter()
                .enumerate()
                .map(|(idx, &sev)| Finding {
                    check: format!("chk_{idx}"),
                    severity: sev,
                    detail: "detail".to_owned(),
                    fix: if sev == Severity::Ok {
                        String::new()
                    } else {
                        "fix".to_owned()
                    },
                })
                .collect(),
        };
        let expected_fails = severities.iter().filter(|&&s| s == Severity::Fail).count();
        prop_assert_eq!(report.failure_count(), expected_fails);
        prop_assert_eq!(report.has_failures(), expected_fails > 0);
        // `healthy()` is strict on current main: every finding must be `Ok`
        // (a warning makes the report unhealthy), while the exit decision
        // only fails on `Fail` findings — see the `DoctorReport::healthy`
        // doc and the warn-only unit test in `world_doctor`.
        let expected_healthy = severities.iter().all(|&s| s == Severity::Ok);
        prop_assert_eq!(report.healthy(), expected_healthy);
        prop_assert_eq!(report.exit_result().is_ok(), expected_fails == 0);

        let text = report.render_text();
        for f in &report.findings {
            prop_assert!(text.contains(&f.check));
        }

        let json = match serde_json::to_string(&report) {
            Ok(s) => s,
            Err(e) => return Err(TestCaseError::fail(format!("report json: {e}"))),
        };
        let back: DoctorReport = match serde_json::from_str(&json) {
            Ok(r) => r,
            Err(e) => return Err(TestCaseError::fail(format!("report parse: {e}"))),
        };
        prop_assert_eq!(back, report);
    }

    #[test]
    fn world_doctor_run_fixed_order_and_determinism(
        now_ms in 1u64..ABSURD_FUTURE_NOW_MS,
    ) {
        let inputs = DoctorInputs {
            roc_resolved: Some(Ok("/usr/bin/roc".to_owned())),
            now_ms: Some(now_ms),
            ..DoctorInputs::default()
        };
        let r1 = run_doctor(&inputs);
        let r2 = run_doctor(&inputs);
        prop_assert_eq!(r1.clone(), r2);
        let checks: Vec<&str> = r1.findings.iter().map(|f| f.check.as_str()).collect();
        prop_assert_eq!(
            checks,
            vec!["toolchain", "platform", "ceiling", "profile", "journal", "clock"]
        );
    }
}
