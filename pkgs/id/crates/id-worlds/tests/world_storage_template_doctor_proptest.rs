//! Property-based invariant tests for `world_storage`, `world_template`,
//! and `world_doctor` (Wave 18 audit, Refs #20785).

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use id_worlds::world_doctor::{
    ABSURD_FUTURE_NOW_MS, DoctorInputs, Severity, check_clock, run,
};
use id_worlds::world_storage::{
    JOURNAL_FILE, MODULES_DIR, StorageError, WalkLimits, inventory,
};
use id_worlds::world_template::{
    RoleDefinition, SourcedCredential, SourcedRole, SourcedUserDatum,
    TEMPLATE_FORMAT_VERSION, TemplateError, TemplateSource, export_template,
    retained_entries, stripped_entries,
};
use proptest::prelude::*;

static TEMP_DIR_SEQ: AtomicU64 = AtomicU64::new(0);

struct ScopedTempDir {
    path: PathBuf,
}

impl ScopedTempDir {
    fn new(label: &str) -> Result<Self, String> {
        let seq = TEMP_DIR_SEQ.fetch_add(1, Ordering::Relaxed);
        let pid = std::process::id();
        let path = std::env::temp_dir()
            .join(format!("id-worlds-w18-{label}-{pid}-{seq}"));
        fs::create_dir_all(&path)
            .map_err(|err| format!("failed to create temp dir: {err}"))?;
        Ok(Self { path })
    }

    fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for ScopedTempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

fn hex64_name(byte: u8) -> String {
    let mut out = String::with_capacity(69);
    for _ in 0..32 {
        out.push_str(&format!("{byte:02x}"));
    }
    out.push_str(".wasm");
    out
}

proptest! {
    #[test]
    fn storage_inventory_classifies_totals_and_never_marks_exact(
        journal_len in 0usize..256,
        sibling_len in 0usize..256,
        module_len in 0usize..256,
        other_len in 0usize..256,
        hex_byte in any::<u8>(),
    ) {
        let dir = match ScopedTempDir::new("storage-totals") {
            Ok(d) => d,
            Err(err) => return Err(TestCaseError::fail(err)),
        };

        let modules_dir = dir.path().join(MODULES_DIR);
        let extra_dir = dir.path().join("extra");
        if let Err(err) = fs::create_dir_all(&modules_dir) {
            return Err(TestCaseError::fail(format!("mkdir modules failed: {err}")));
        }
        if let Err(err) = fs::create_dir_all(&extra_dir) {
            return Err(TestCaseError::fail(format!("mkdir extra failed: {err}")));
        }

        if let Err(err) = fs::write(dir.path().join(JOURNAL_FILE), vec![b'j'; journal_len]) {
            return Err(TestCaseError::fail(format!("write journal failed: {err}")));
        }
        if let Err(err) = fs::write(
            dir.path().join(format!("{JOURNAL_FILE}.bak")),
            vec![b's'; sibling_len],
        ) {
            return Err(TestCaseError::fail(format!("write sibling failed: {err}")));
        }
        if let Err(err) = fs::write(modules_dir.join(hex64_name(hex_byte)), vec![b'm'; module_len]) {
            return Err(TestCaseError::fail(format!("write module failed: {err}")));
        }
        if let Err(err) = fs::write(extra_dir.join("note.txt"), vec![b'o'; other_len]) {
            return Err(TestCaseError::fail(format!("write other failed: {err}")));
        }

        let inv = match inventory(dir.path(), WalkLimits::default()) {
            Ok(inv) => inv,
            Err(err) => return Err(TestCaseError::fail(format!("inventory failed: {err:?}"))),
        };

        let expected_journal = u64::try_from(journal_len).unwrap_or(u64::MAX)
            .saturating_add(u64::try_from(sibling_len).unwrap_or(u64::MAX));
        let expected_modules = u64::try_from(module_len).unwrap_or(u64::MAX);
        let expected_other = u64::try_from(other_len).unwrap_or(u64::MAX);

        prop_assert!(!inv.exact);
        prop_assert!(!inv.truncated);
        prop_assert_eq!(inv.journal.files, 2);
        prop_assert_eq!(inv.journal.bytes, expected_journal);
        prop_assert_eq!(inv.modules.files, 1);
        prop_assert_eq!(inv.modules.bytes, expected_modules);
        prop_assert_eq!(inv.other.files, 1);
        prop_assert_eq!(inv.other.bytes, expected_other);
        prop_assert_eq!(
            inv.total_bytes,
            inv.journal.bytes
                .saturating_add(inv.modules.bytes)
                .saturating_add(inv.other.bytes)
        );
    }

    #[test]
    fn storage_inventory_walk_limits_truncates_and_bounds_bytes(
        file_count in 4usize..12,
        limit in 1u64..4,
    ) {
        let dir = match ScopedTempDir::new("storage-limits") {
            Ok(d) => d,
            Err(err) => return Err(TestCaseError::fail(err)),
        };

        for idx in 0..file_count {
            let file_path = dir.path().join(format!("item-{idx}.bin"));
            if let Err(err) = fs::write(&file_path, vec![b'x'; 16]) {
                return Err(TestCaseError::fail(format!("write item failed: {err}")));
            }
        }

        let full = match inventory(dir.path(), WalkLimits::default()) {
            Ok(inv) => inv,
            Err(err) => return Err(TestCaseError::fail(format!("full inventory failed: {err:?}"))),
        };
        let bounded = match inventory(
            dir.path(),
            WalkLimits {
                max_entries: limit,
                max_depth: 4,
            },
        ) {
            Ok(inv) => inv,
            Err(err) => return Err(TestCaseError::fail(format!("bounded inventory failed: {err:?}"))),
        };

        prop_assert!(!bounded.exact);
        prop_assert!(bounded.truncated);
        prop_assert!(bounded.total_bytes <= full.total_bytes);
        prop_assert!(bounded.other.files <= limit);
    }

    #[test]
    fn storage_inventory_rejects_missing_and_non_directory_roots(
        suffix in "[a-z0-9]{4,12}",
    ) {
        let dir = match ScopedTempDir::new("storage-errors") {
            Ok(d) => d,
            Err(err) => return Err(TestCaseError::fail(err)),
        };

        let missing = dir.path().join(format!("missing-{suffix}"));
        let missing_res = inventory(&missing, WalkLimits::default());
        prop_assert!(matches!(missing_res, Err(StorageError::NotFound(_))));

        let regular = dir.path().join(format!("file-{suffix}.txt"));
        if let Err(err) = fs::write(&regular, b"hello") {
            return Err(TestCaseError::fail(format!("write regular file failed: {err}")));
        }
        let not_dir_res = inventory(&regular, WalkLimits::default());
        prop_assert!(matches!(not_dir_res, Err(StorageError::NotADirectory(_))));
    }

    #[test]
    fn template_export_strips_all_identity_material_and_matches_accounting(
        role_names in prop::collection::vec("[a-z][a-z0-9_-]{1,10}", 0..4),
        member_tag in "[A-Z]{6,10}",
        secret_tag in "[A-Z]{6,10}",
        owner_tag in "[A-Z]{6,10}",
        grant_tag in "[A-Z]{6,10}",
        state_key in "[a-z]{3,8}",
        state_val in "[a-z0-9]{3,10}",
    ) {
        let member_marker = format!("MEM-{member_tag}");
        let cred_id_marker = format!("CID-{secret_tag}");
        let cred_sec_marker = format!("SEC-{secret_tag}");
        let owner_marker = format!("OWN-{owner_tag}");
        let user_key_marker = format!("UKEY-{owner_tag}");
        let user_val_marker = format!("UVAL-{owner_tag}");
        let grant_marker = format!("GRT-{grant_tag}");

        let roles: Vec<SourcedRole> = role_names
            .iter()
            .enumerate()
            .map(|(i, name)| SourcedRole {
                definition: RoleDefinition {
                    name: format!("{name}-{i}"),
                    description: format!("desc-{i}"),
                },
                members: vec![format!("{member_marker}-{i}")],
            })
            .collect();

        let mut state = BTreeMap::new();
        state.insert(state_key.clone(), state_val.clone());

        let source = TemplateSource {
            programs: Vec::new(),
            roles,
            credentials: vec![SourcedCredential {
                id: cred_id_marker.clone(),
                secret: cred_sec_marker.clone(),
            }],
            per_user_data: vec![SourcedUserDatum {
                owner: owner_marker.clone(),
                key: user_key_marker.clone(),
                value: user_val_marker.clone(),
            }],
            grants: vec![grant_marker.clone()],
            state,
        };

        let bundle = match export_template(&source) {
            Ok(b) => b,
            Err(err) => return Err(TestCaseError::fail(format!("export_template failed: {err}"))),
        };

        prop_assert_eq!(bundle.manifest.format, TEMPLATE_FORMAT_VERSION);
        prop_assert_eq!(bundle.manifest.roles.len(), source.roles.len());
        prop_assert_eq!(&bundle.manifest.state, &source.state);
        prop_assert_eq!(&bundle.manifest.stripped, &stripped_entries(&source));
        prop_assert_eq!(&bundle.manifest.retained, &retained_entries(&source));

        let serialized = match serde_json::to_string(&bundle) {
            Ok(s) => s,
            Err(err) => return Err(TestCaseError::fail(format!("serde_json failed: {err}"))),
        };
        prop_assert!(!serialized.contains(&member_marker));
        prop_assert!(!serialized.contains(&cred_id_marker));
        prop_assert!(!serialized.contains(&cred_sec_marker));
        prop_assert!(!serialized.contains(&owner_marker));
        prop_assert!(!serialized.contains(&user_key_marker));
        prop_assert!(!serialized.contains(&user_val_marker));
        prop_assert!(!serialized.contains(&grant_marker));
    }

    #[test]
    fn template_export_rejects_empty_role_name(
        desc in "[a-z ]{0,16}",
    ) {
        let source = TemplateSource {
            programs: Vec::new(),
            roles: vec![SourcedRole {
                definition: RoleDefinition {
                    name: String::new(),
                    description: desc,
                },
                members: vec!["alice".to_owned()],
            }],
            credentials: Vec::new(),
            per_user_data: Vec::new(),
            grants: Vec::new(),
            state: BTreeMap::new(),
        };

        let result = export_template(&source);
        prop_assert_eq!(result, Err(TemplateError::EmptyRoleName));
    }

    #[test]
    fn doctor_clock_check_enforces_zero_and_absurd_future_bounds(
        valid_ms in 1u64..ABSURD_FUTURE_NOW_MS,
        future_offset in 0u64..1_000_000_000u64,
    ) {
        let none_finding = check_clock(&DoctorInputs::default());
        prop_assert_eq!(none_finding.check, "clock");
        prop_assert_eq!(none_finding.severity, Severity::Fail);
        prop_assert!(!none_finding.fix.is_empty());

        let zero_finding = check_clock(&DoctorInputs {
            now_ms: Some(0),
            ..DoctorInputs::default()
        });
        prop_assert_eq!(zero_finding.severity, Severity::Fail);
        prop_assert!(!zero_finding.fix.is_empty());

        let valid_finding = check_clock(&DoctorInputs {
            now_ms: Some(valid_ms),
            ..DoctorInputs::default()
        });
        prop_assert_eq!(valid_finding.severity, Severity::Ok);
        prop_assert!(valid_finding.fix.is_empty());

        let absurd_ms = ABSURD_FUTURE_NOW_MS.saturating_add(future_offset);
        let future_finding = check_clock(&DoctorInputs {
            now_ms: Some(absurd_ms),
            ..DoctorInputs::default()
        });
        prop_assert_eq!(future_finding.severity, Severity::Fail);
        prop_assert!(!future_finding.fix.is_empty());
    }

    #[test]
    fn doctor_run_report_has_six_checks_and_consistent_failure_accounting(
        toolchain_ok in any::<bool>(),
        clock_ok in any::<bool>(),
        valid_ms in 1u64..ABSURD_FUTURE_NOW_MS,
    ) {
        let inputs = DoctorInputs {
            roc_resolved: Some(if toolchain_ok {
                Ok("/usr/bin/roc".to_owned())
            } else {
                Err("roc not found".to_owned())
            }),
            now_ms: if clock_ok { Some(valid_ms) } else { Some(0) },
            ..DoctorInputs::default()
        };

        let report = run(&inputs);
        prop_assert_eq!(report.findings.len(), 6);
        let counted_fails = report
            .findings
            .iter()
            .filter(|f| f.severity == Severity::Fail)
            .count();
        prop_assert_eq!(report.failure_count(), counted_fails);
        prop_assert_eq!(report.has_failures(), counted_fails > 0);
        prop_assert_eq!(report.exit_result().is_ok(), counted_fails == 0);

        let rendered = report.render_text();
        for finding in &report.findings {
            prop_assert!(rendered.contains(&finding.check));
        }
    }
}
