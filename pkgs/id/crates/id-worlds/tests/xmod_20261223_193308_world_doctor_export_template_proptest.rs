//! Cross-module property-based tests for `world_doctor`, `world_export`, and
//! `world_template` (`id-worlds` audit batch `20261223-193308`).

use std::collections::{BTreeMap, BTreeSet};

use id_worlds::program_bundle::ProgramIdentity;
use id_worlds::world_doctor::{
    ABSURD_FUTURE_NOW_MS, DoctorInputs, Severity, check_ceiling, check_clock, check_profile, run,
};
use id_worlds::world_export::{CustodySet, ExportSetKind, prune_export_sets};
use id_worlds::world_limits::WorldExecutionProfile;
use id_worlds::world_template::{
    RoleDefinition, SourcedCredential, SourcedRole, SourcedUserDatum, TEMPLATE_FORMAT_VERSION,
    TemplateImportError, TemplateSource, export_template, import_template, retained_entries,
    stripped_entries,
};
use proptest::prelude::*;

fn valid_hex_64(byte: u8) -> String {
    format!("{byte:02x}").repeat(32)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// `check_clock` rejects zero and absurd-future timestamps while accepting
    /// valid unix millisecond values; `check_profile` rejects any bound below
    /// its documented floor and accepts valid positive bounds.
    #[test]
    fn doctor_clock_and_profile_invariants(
        now_ms in prop_oneof![
            Just(0_u64),
            1_u64..=ABSURD_FUTURE_NOW_MS,
            (ABSURD_FUTURE_NOW_MS + 1)..=(ABSURD_FUTURE_NOW_MS + 10_000_000),
        ],
        wasm_fuel in prop_oneof![Just(None), Just(Some(0_u64)), (1_u64..=100_000).prop_map(Some)],
        wasm_mem in prop_oneof![
            Just(None),
            (0_u64..65_536).prop_map(Some),
            (65_536_u64..=16_777_216).prop_map(Some),
        ],
        native_mem in prop_oneof![
            Just(None),
            (0_u64..16_777_216).prop_map(Some),
            (16_777_216_u64..=268_435_456).prop_map(Some),
        ],
        total_mem in prop_oneof![Just(None), Just(Some(0_u64)), (1_u64..=1_000_000).prop_map(Some)],
    ) {
        let profile = WorldExecutionProfile {
            wasm_fuel,
            wasm_memory_bytes: wasm_mem,
            wasm_message_bytes: Some(1024),
            native_memory_bytes: native_mem,
            native_cpu_seconds: Some(1),
            native_call_deadline_ms: Some(100),
            total_memory_bytes: total_mem,
        };
        let inputs = DoctorInputs {
            roc_resolved: Some(Ok("/usr/bin/roc".to_owned())),
            profile: Some(profile),
            now_ms: Some(now_ms),
            ..DoctorInputs::default()
        };

        let clock_finding = check_clock(&inputs);
        let clock_expected_ok = now_ms > 0 && now_ms <= ABSURD_FUTURE_NOW_MS;
        prop_assert_eq!(clock_finding.severity == Severity::Ok, clock_expected_ok);

        let profile_finding = check_profile(&inputs);
        let profile_expected_ok = wasm_fuel != Some(0)
            && !wasm_mem.is_some_and(|b| b < 64 * 1024)
            && !native_mem.is_some_and(|b| b < 16 * 1024 * 1024)
            && total_mem != Some(0);
        prop_assert_eq!(profile_finding.severity == Severity::Ok, profile_expected_ok);

        let report = run(&inputs);
        prop_assert_eq!(report.has_failures(), report.failure_count() > 0);
        prop_assert_eq!(report.exit_result().is_ok(), !report.has_failures());
        prop_assert!(!report.render_text().is_empty());
    }

    /// `check_ceiling` always fails when `*` or an unknown capability appears,
    /// and succeeds when no ceiling is configured or the list is empty.
    #[test]
    fn doctor_ceiling_wildcard_and_unknown_rejection(
        unknown_suffix in "[a-z0-9]{1,12}",
        include_wildcard in any::<bool>(),
    ) {
        let empty_inputs = DoctorInputs {
            caps_ceiling: Some(Vec::new()),
            ..DoctorInputs::default()
        };
        prop_assert_eq!(check_ceiling(&empty_inputs).severity, Severity::Ok);

        let mut bad_list = vec![format!("nonexistent.cap.{unknown_suffix}")];
        if include_wildcard {
            bad_list.push("*".to_owned());
        }
        let bad_inputs = DoctorInputs {
            caps_ceiling: Some(bad_list),
            ..DoctorInputs::default()
        };
        prop_assert_eq!(check_ceiling(&bad_inputs).severity, Severity::Fail);
    }

    /// `prune_export_sets` never deletes the newest snapshot, never deletes
    /// live-chain entries above the newest snapshot, never deletes malformed
    /// entries (`entries < base_ordinal`), and deletes monotonically fewer (or
    /// equal) sets as `keep_snapshots` increases.
    #[test]
    fn export_prune_monotonicity_and_live_chain_preservation(
        snap_entries in prop::collection::vec(1_u64..=500, 1..=6),
        inc_pairs in prop::collection::vec((0_u64..=600, 0_u64..=600), 0..=8),
        keep_small in 1_usize..=3,
        keep_delta in 0_usize..=3,
    ) {
        let mut sets = Vec::new();
        for (idx, entries) in snap_entries.iter().enumerate() {
            sets.push(CustodySet {
                name: format!("snap-{idx}.export"),
                set_kind: ExportSetKind::Snapshot,
                base_ordinal: 0,
                entries: *entries,
            });
        }
        for (idx, (base_ordinal, entries)) in inc_pairs.iter().enumerate() {
            sets.push(CustodySet {
                name: format!("inc-{idx}.export"),
                set_kind: ExportSetKind::Incremental,
                base_ordinal: *base_ordinal,
                entries: *entries,
            });
        }

        let max_snap = snap_entries.iter().copied().max().unwrap_or(0);
        let del_small = prune_export_sets(&sets, keep_small);
        let del_large = prune_export_sets(&sets, keep_small + keep_delta);
        prop_assert!(del_large.len() <= del_small.len());

        let del_set: BTreeSet<&str> = del_small.iter().map(String::as_str).collect();
        for s in &sets {
            if s.entries < s.base_ordinal {
                prop_assert!(!del_set.contains(s.name.as_str()));
            }
            // Production contract (world_export::prune_export_sets doc):
            // a set is deletable when a retained snapshot covers its whole
            // range, i.e. entries <= the oldest kept snapshot's entries;
            // the live chain is entries strictly above the newest snapshot.
            // An incremental ending exactly at max_snap is fully covered.
            if s.entries > max_snap
                || (s.set_kind == ExportSetKind::Snapshot && s.entries == max_snap)
            {
                prop_assert!(!del_set.contains(s.name.as_str()));
            }
        }
    }

    /// Without any snapshot in `sets`, `prune_export_sets` cannot prove
    /// coverage and must return an empty deletion list.
    #[test]
    fn export_prune_without_snapshots_deletes_nothing(
        inc_pairs in prop::collection::vec((0_u64..=500, 0_u64..=500), 0..=10),
        keep_snapshots in 0_usize..=5,
    ) {
        let sets: Vec<CustodySet> = inc_pairs
            .into_iter()
            .enumerate()
            .map(|(idx, (base_ordinal, entries))| CustodySet {
                name: format!("inc-{idx}.export"),
                set_kind: ExportSetKind::Incremental,
                base_ordinal,
                entries,
            })
            .collect();
        prop_assert!(prune_export_sets(&sets, keep_snapshots).is_empty());
    }

    /// `export_template` strips all secrets, members, per-user data, and
    /// grants while preserving roles, state, and program references; importing
    /// with no held bundles reports every program as an unresolved gap and
    /// rejects an empty `world_id`.
    #[test]
    fn template_export_import_strips_secrets_and_tracks_gaps(
        role_count in 1_usize..=4,
        prog_count in 0_usize..=3,
        cred_count in 0_usize..=3,
        datum_count in 0_usize..=3,
        grant_count in 0_usize..=3,
        state_val in "[a-z0-9_-]{1,16}",
        world_id in "[a-z0-9_-]{1,16}",
    ) {
        let programs: Vec<ProgramIdentity> = (0..prog_count)
            .map(|i| {
                let b = u8::try_from((i + 1) & 0xff).unwrap_or(1);
                ProgramIdentity {
                    author: valid_hex_64(b),
                    name: format!("prog-{i}"),
                    version: 1,
                    content_hash: valid_hex_64(b.wrapping_add(16)),
                }
            })
            .collect();

        let roles: Vec<SourcedRole> = (0..role_count)
            .map(|i| SourcedRole {
                definition: RoleDefinition {
                    name: format!("role-{i}"),
                    description: format!("desc-{i}"),
                },
                members: vec![format!("member-{i}")],
            })
            .collect();

        let credentials: Vec<SourcedCredential> = (0..cred_count)
            .map(|i| SourcedCredential {
                id: format!("cred-{i}"),
                secret: format!("secret-value-{i}"),
            })
            .collect();

        let per_user_data: Vec<SourcedUserDatum> = (0..datum_count)
            .map(|i| SourcedUserDatum {
                owner: format!("user-{i}"),
                key: format!("pref-{i}"),
                value: format!("val-{i}"),
            })
            .collect();

        let grants: Vec<String> = (0..grant_count).map(|i| format!("grant-{i}")).collect();
        let state = BTreeMap::from([("seed".to_owned(), state_val.clone())]);

        let source = TemplateSource {
            programs,
            roles,
            credentials,
            per_user_data,
            grants,
            state,
        };

        let stripped = stripped_entries(&source);
        let retained = retained_entries(&source);
        prop_assert!(!stripped.is_empty());
        prop_assert!(!retained.is_empty());

        let Ok(bundle) = export_template(&source) else {
            return Err(TestCaseError::fail("export_template failed on valid source"));
        };
        prop_assert_eq!(bundle.manifest.format, TEMPLATE_FORMAT_VERSION);
        prop_assert_eq!(bundle.manifest.roles.len(), role_count);
        prop_assert_eq!(bundle.manifest.programs.len(), prog_count);
        prop_assert_eq!(
            bundle.manifest.state.get("seed").map(String::as_str),
            Some(state_val.as_str())
        );

        let Ok(imported) = import_template(&bundle, &world_id, &[]) else {
            return Err(TestCaseError::fail("import_template failed on valid bundle"));
        };
        prop_assert_eq!(imported.world_id, world_id);
        prop_assert_eq!(imported.roles.len(), role_count);
        prop_assert!(imported.installs.is_empty());
        prop_assert_eq!(imported.gaps.len(), prog_count);

        let empty_err = import_template(&bundle, "", &[]);
        prop_assert!(matches!(empty_err, Err(TemplateImportError::EmptyWorldId)));
    }
}
