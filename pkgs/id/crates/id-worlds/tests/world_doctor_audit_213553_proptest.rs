//! Property-based audit tests for `id_worlds::world_doctor` (`DoctorReport`,
//! `Finding`, `Severity`, `DoctorInputs`, `check_clock`, `check_toolchain`,
//! `check_profile`, `run`).
//!
//! Covers `DoctorReport` health vs exit-decision separation, `render_text`
//! formatting and JSON roundtrips, `check_clock` epoch and absurd-future bounds,
//! and fixed 6-check ordering in `run` (Refs #20785).

use id_worlds::world_doctor::{
    ABSURD_FUTURE_NOW_MS, DoctorInputs, DoctorReport, Finding, Severity, check_clock,
    check_profile, check_toolchain, run,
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
        "[a-z]{3,10}",
        arb_severity(),
        "[a-zA-Z0-9 _.-]{1,32}",
        "[a-zA-Z0-9 _.-]{0,32}",
    )
        .prop_map(|(check, severity, detail, fix)| Finding {
            check,
            severity,
            detail,
            fix,
        })
}

proptest! {
    #[test]
    fn doctor_report_health_failure_count_and_exit_result_agree(
        findings in prop::collection::vec(arb_finding(), 0..10),
    ) {
        let report = DoctorReport {
            findings: findings.clone(),
        };

        let expected_ok = findings.iter().all(|f| f.severity == Severity::Ok);
        let expected_fails = findings
            .iter()
            .filter(|f| f.severity == Severity::Fail)
            .count();

        prop_assert_eq!(report.healthy(), expected_ok);
        prop_assert_eq!(report.failure_count(), expected_fails);
        prop_assert_eq!(report.has_failures(), expected_fails > 0);
        prop_assert_eq!(report.exit_result().is_ok(), expected_fails == 0);

        if let Err(err) = report.exit_result() {
            let msg = err.to_string();
            prop_assert!(msg.contains(&expected_fails.to_string()));
        }

        // JSON roundtrip preserves the full report.
        let json = serde_json::to_string(&report);
        prop_assert!(json.is_ok());
        if let Ok(encoded) = json {
            let decoded: Result<DoctorReport, _> = serde_json::from_str(&encoded);
            prop_assert_eq!(decoded.ok(), Some(report.clone()));
        }

        // render_text includes every finding's check name and non-empty fix lines.
        let rendered = report.render_text();
        let expected_lines = findings
            .iter()
            .map(|f| if f.fix.is_empty() { 1 } else { 2 })
            .sum::<usize>();
        prop_assert_eq!(rendered.lines().count(), expected_lines);
    }

    #[test]
    fn check_clock_accepts_strictly_positive_below_absurd_bound(
        valid_now in 1u64..ABSURD_FUTURE_NOW_MS,
        future_offset in 0u64..1_000_000_000,
    ) {
        let ok_inputs = DoctorInputs {
            now_ms: Some(valid_now),
            ..DoctorInputs::default()
        };
        let ok_finding = check_clock(&ok_inputs);
        prop_assert_eq!(ok_finding.check, "clock");
        prop_assert_eq!(ok_finding.severity, Severity::Ok);
        prop_assert!(ok_finding.fix.is_empty());

        let zero_finding = check_clock(&DoctorInputs {
            now_ms: Some(0),
            ..DoctorInputs::default()
        });
        prop_assert_eq!(zero_finding.severity, Severity::Fail);
        prop_assert!(!zero_finding.fix.is_empty());

        let none_finding = check_clock(&DoctorInputs {
            now_ms: None,
            ..DoctorInputs::default()
        });
        prop_assert_eq!(none_finding.severity, Severity::Fail);

        let future_now = ABSURD_FUTURE_NOW_MS.saturating_add(future_offset);
        let future_finding = check_clock(&DoctorInputs {
            now_ms: Some(future_now),
            ..DoctorInputs::default()
        });
        prop_assert_eq!(future_finding.severity, Severity::Fail);
        prop_assert!(!future_finding.fix.is_empty());
    }

    #[test]
    fn check_toolchain_respects_injected_resolution(
        bin_path in "/usr/local/bin/[a-z0-9_-]{1,16}",
        err_msg in "[a-zA-Z0-9 _-]{1,24}",
    ) {
        let ok_inputs = DoctorInputs {
            roc_bin: None,
            roc_resolved: Some(Ok(bin_path.clone())),
            ..DoctorInputs::default()
        };
        let ok_finding = check_toolchain(&ok_inputs);
        prop_assert_eq!(ok_finding.check, "toolchain");
        prop_assert_eq!(ok_finding.severity, Severity::Ok);
        prop_assert!(ok_finding.detail.contains(&bin_path));

        let err_inputs = DoctorInputs {
            roc_bin: None,
            roc_resolved: Some(Err(err_msg)),
            ..DoctorInputs::default()
        };
        let err_finding = check_toolchain(&err_inputs);
        prop_assert_eq!(err_finding.check, "toolchain");
        prop_assert_eq!(err_finding.severity, Severity::Fail);
    }

    #[test]
    fn check_profile_and_run_preserve_fixed_check_order(
        now_ms in 1u64..ABSURD_FUTURE_NOW_MS,
        mem in 1_048_576u64..(1u64 << 30),
        cpu in 1u64..600,
    ) {
        let valid_profile = WorldExecutionProfile {
            total_memory_bytes: Some(mem),
            native_cpu_seconds: Some(cpu),
            ..WorldExecutionProfile::default()
        };
        let inputs = DoctorInputs {
            roc_resolved: Some(Ok("/usr/bin/roc".to_owned())),
            profile: Some(valid_profile),
            now_ms: Some(now_ms),
            ..DoctorInputs::default()
        };

        let prof = check_profile(&inputs);
        prop_assert_eq!(prof.check, "profile");
        prop_assert_eq!(prof.severity, Severity::Ok);

        let report = run(&inputs);
        let checks: Vec<&str> = report.findings.iter().map(|f| f.check.as_str()).collect();
        prop_assert_eq!(
            checks,
            vec!["toolchain", "platform", "ceiling", "profile", "journal", "clock"]
        );

        // Zero cpu profile must fail check_profile.
        let bad_inputs = DoctorInputs {
            profile: Some(WorldExecutionProfile {
                native_cpu_seconds: Some(0),
                ..WorldExecutionProfile::default()
            }),
            ..inputs
        };
        prop_assert_eq!(check_profile(&bad_inputs).severity, Severity::Fail);
    }
}
