//! Property-based tests for `id_worlds::world_doctor` (Refs #20785).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_worlds::world::{JOURNAL_VERSION, JournalEntry, MAX_JOURNAL_VERSION};
use id_worlds::world_doctor::{
    ABSURD_FUTURE_NOW_MS, DoctorInputs, DoctorReport, Finding, Severity, check_ceiling,
    check_clock, check_journal, check_profile, journal_facts, validate_journal_file,
};
use id_worlds::world_limits::WorldExecutionProfile;
use proptest::prelude::*;

fn arb_severity() -> impl Strategy<Value = Severity> {
    prop_oneof![
        Just(Severity::Ok),
        Just(Severity::Warn),
        Just(Severity::Fail)
    ]
}

fn arb_finding() -> impl Strategy<Value = Finding> {
    (
        prop_oneof![
            Just("toolchain".to_owned()),
            Just("platform".to_owned()),
            Just("ceiling".to_owned()),
            Just("profile".to_owned()),
            Just("journal".to_owned()),
            Just("clock".to_owned()),
        ],
        arb_severity(),
        "[a-zA-Z0-9 _.:-]{1,40}",
        prop_oneof![Just(String::new()), "[a-zA-Z0-9 _.:-]{1,40}"],
    )
        .prop_map(|(check, severity, detail, fix)| Finding {
            check,
            severity,
            detail,
            fix,
        })
}

proptest! {
    /// `check_clock` enforces strict `(0, ABSURD_FUTURE_NOW_MS)` validity bounds.
    #[test]
    fn clock_check_enforces_positive_and_absurd_future_bounds(
        now_ms in prop::option::of(prop_oneof![
            Just(0u64),
            1u64..ABSURD_FUTURE_NOW_MS,
            ABSURD_FUTURE_NOW_MS..=u64::MAX,
        ]),
    ) {
        let finding = check_clock(&DoctorInputs {
            now_ms,
            ..DoctorInputs::default()
        });
        prop_assert_eq!(finding.check.as_str(), "clock");
        match now_ms {
            Some(ms) if ms > 0 && ms < ABSURD_FUTURE_NOW_MS => {
                prop_assert_eq!(finding.severity, Severity::Ok);
                prop_assert!(finding.fix.is_empty());
            }
            _ => {
                prop_assert_eq!(finding.severity, Severity::Fail);
                prop_assert!(!finding.fix.is_empty());
            }
        }
    }

    /// `check_ceiling` refuses `*` and any unknown capability name while accepting
    /// arbitrary lists of known capabilities.
    #[test]
    fn ceiling_check_rejects_wildcard_and_unknown_accepts_known(
        known_subset in prop::collection::vec(
            prop_oneof![Just("time.now".to_owned()), Just("chat.say".to_owned())],
            0..6,
        ),
        inject_mode in 0u8..3,
        unknown_suffix in "[a-z]{3,10}",
    ) {
        let mut caps = known_subset;
        match inject_mode {
            0 => {}
            1 => caps.push("*".to_owned()),
            _ => caps.push(format!("definitely_unknown.{unknown_suffix}")),
        }
        let finding = check_ceiling(&DoctorInputs {
            caps_ceiling: Some(caps),
            ..DoctorInputs::default()
        });
        prop_assert_eq!(finding.check.as_str(), "ceiling");
        if inject_mode == 0 {
            prop_assert_eq!(finding.severity, Severity::Ok);
            prop_assert!(finding.fix.is_empty());
        } else {
            prop_assert_eq!(finding.severity, Severity::Fail);
            prop_assert!(!finding.fix.is_empty());
        }
    }

    /// `check_profile` accepts an execution profile iff every set bound meets its
    /// exact minimum (`> 0`, `>= 64 KiB` for Wasm memory, `>= 16 MiB` for native memory).
    #[test]
    fn profile_check_enforces_all_seven_bounds(
        wasm_fuel in prop::option::of(0u64..=5),
        wasm_memory_bytes in prop::option::of(prop_oneof![
            Just(0u64),
            1u64..(64 * 1024),
            (64u64 * 1024)..=(128u64 * 1024),
        ]),
        wasm_message_bytes in prop::option::of(0u64..=5),
        native_memory_bytes in prop::option::of(prop_oneof![
            Just(0u64),
            1u64..(16 * 1024 * 1024),
            (16u64 * 1024 * 1024)..=(32u64 * 1024 * 1024),
        ]),
        native_cpu_seconds in prop::option::of(0u64..=5),
        native_call_deadline_ms in prop::option::of(0u64..=5),
        total_memory_bytes in prop::option::of(0u64..=5),
    ) {
        let profile = WorldExecutionProfile {
            wasm_fuel,
            wasm_memory_bytes,
            wasm_message_bytes,
            native_memory_bytes,
            native_cpu_seconds,
            native_call_deadline_ms,
            total_memory_bytes,
        };
        let expected_ok = wasm_fuel != Some(0)
            && !wasm_memory_bytes.is_some_and(|b| b < 64 * 1024)
            && wasm_message_bytes != Some(0)
            && !native_memory_bytes.is_some_and(|b| b < 16 * 1024 * 1024)
            && native_cpu_seconds != Some(0)
            && native_call_deadline_ms != Some(0)
            && total_memory_bytes != Some(0);

        let finding = check_profile(&DoctorInputs {
            profile: Some(profile),
            ..DoctorInputs::default()
        });
        prop_assert_eq!(finding.check.as_str(), "profile");
        if expected_ok {
            prop_assert_eq!(finding.severity, Severity::Ok);
            prop_assert!(finding.fix.is_empty());
        } else {
            prop_assert_eq!(finding.severity, Severity::Fail);
            prop_assert!(!finding.fix.is_empty());
        }
    }

    /// `journal_facts`, `validate_journal_file`, and `check_journal` agree across
    /// valid/invalid format versions, optional `ExecutionProfile` entries, and torn tails.
    #[test]
    fn journal_inspection_handles_versions_profiles_and_torn_tails(
        version in 0u32..=(MAX_JOURNAL_VERSION + 4),
        has_profile in any::<bool>(),
        torn_tail in any::<bool>(),
    ) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("journal.jsonl");
        let created = serde_json::to_string(&JournalEntry::Created {
            world_id: "world-doctor-test".to_owned(),
            version,
        })
        .unwrap();
        let mut contents = format!("{created}\n");
        let mut expected_entries = 1usize;

        let req_profile = WorldExecutionProfile {
            wasm_fuel: Some(50_000),
            ..WorldExecutionProfile::default()
        };
        if has_profile {
            let prof_line = serde_json::to_string(&JournalEntry::ExecutionProfile {
                profile: req_profile,
            })
            .unwrap();
            contents.push_str(&prof_line);
            contents.push('\n');
            expected_entries += 1;
        }
        if torn_tail {
            contents.push_str("{\"partial_unterminated_json\":");
        }
        std::fs::write(&path, contents).unwrap();

        let facts = journal_facts(&path).unwrap();
        prop_assert_eq!(facts.entries, expected_entries);
        prop_assert_eq!(facts.version, version);
        prop_assert_eq!(facts.torn_tail, torn_tail);
        prop_assert_eq!(
            facts.execution_profile,
            if has_profile { Some(req_profile) } else { None }
        );

        let valid_version = (JOURNAL_VERSION..=MAX_JOURNAL_VERSION).contains(&version);
        let validated = validate_journal_file(&path);
        prop_assert_eq!(validated.is_ok(), valid_version);
        if let Ok((entries, v)) = validated {
            prop_assert_eq!(entries, expected_entries);
            prop_assert_eq!(v, version);
        }

        let finding = check_journal(&DoctorInputs {
            journal: Some(path),
            ..DoctorInputs::default()
        });
        if !valid_version {
            prop_assert_eq!(finding.severity, Severity::Fail);
        } else if torn_tail {
            prop_assert_eq!(finding.severity, Severity::Warn);
        } else {
            prop_assert_eq!(finding.severity, Severity::Ok);
        }
    }

    /// `DoctorReport` preserves healthy/failure/exit_result invariants (warnings
    /// never cause non-zero exit), serde round-trip fidelity, and text rendering.
    #[test]
    fn doctor_report_summary_exit_serde_and_render_invariants(
        findings in prop::collection::vec(arb_finding(), 0..10),
    ) {
        let report = DoctorReport { findings };
        let expected_failures = report
            .findings
            .iter()
            .filter(|f| f.severity == Severity::Fail)
            .count();
        let expected_healthy = report
            .findings
            .iter()
            .all(|f| f.severity == Severity::Ok);

        prop_assert_eq!(report.failure_count(), expected_failures);
        prop_assert_eq!(report.has_failures(), expected_failures > 0);
        prop_assert_eq!(report.healthy(), expected_healthy);
        prop_assert_eq!(report.exit_result().is_ok(), expected_failures == 0);

        let json = serde_json::to_string(&report).unwrap();
        let decoded: DoctorReport = serde_json::from_str(&json).unwrap();
        prop_assert_eq!(&decoded, &report);

        let rendered = report.render_text();
        for f in &report.findings {
            prop_assert!(rendered.contains(&f.check));
            if !f.fix.is_empty() {
                prop_assert!(rendered.contains(&f.fix));
            }
        }
    }
}
