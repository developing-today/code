#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Property-based and invariant tests for `world_doctor` and `node_control`.
//!
//! Audited modules:
//! - `pkgs/id/crates/id-worlds/src/world_doctor.rs`
//! - `pkgs/id/crates/id-worlds/src/node_control.rs`

use id_worlds::world::JOURNAL_VERSION;
use id_worlds::world_doctor::{
    ABSURD_FUTURE_NOW_MS, DoctorInputs, DoctorReport, Finding, Severity, check_clock,
    journal_facts, run, validate_journal_file,
};
use proptest::prelude::*;

fn arb_severity() -> impl Strategy<Value = Severity> {
    prop_oneof![
        Just(Severity::Ok),
        Just(Severity::Warn),
        Just(Severity::Fail),
    ]
}

proptest! {
    #[test]
    fn doctor_report_healthy_failure_count_exit_and_serde_invariants(
        specs in proptest::collection::vec(
            (
                "[a-z]{3,9}",
                arb_severity(),
                "[A-Za-z0-9 _-]{1,32}",
                proptest::option::of("[A-Za-z0-9 _-]{1,24}"),
            ),
            0..12,
        )
    ) {
        let findings: Vec<Finding> = specs
            .into_iter()
            .map(|(check, severity, detail, fix)| Finding {
                check,
                severity,
                detail,
                fix: fix.unwrap_or_default(),
            })
            .collect();
        let expected_healthy = findings.iter().all(|f| f.severity == Severity::Ok);
        let expected_failures = findings
            .iter()
            .filter(|f| f.severity == Severity::Fail)
            .count();

        let report = DoctorReport { findings };
        prop_assert_eq!(report.healthy(), expected_healthy);
        prop_assert_eq!(report.failure_count(), expected_failures);
        prop_assert_eq!(report.has_failures(), expected_failures > 0);
        prop_assert_eq!(report.exit_result().is_ok(), expected_failures == 0);

        let rendered = report.render_text();
        for f in &report.findings {
            prop_assert!(rendered.contains(&f.check));
            if !f.fix.is_empty() {
                prop_assert!(rendered.contains(&format!("fix: {}", f.fix)), "expected match");
            }
        }

        let encoded = serde_json::to_string(&report);
        prop_assert!(encoded.is_ok());
        if let Ok(json) = encoded {
            let decoded: Result<DoctorReport, _> = serde_json::from_str(&json);
            prop_assert_eq!(decoded.ok(), Some(report));
        }
    }

    #[test]
    fn doctor_check_clock_enforces_epoch_and_absurd_future_bounds(
        now_ms in proptest::option::of(any::<u64>()),
    ) {
        let inputs = DoctorInputs {
            now_ms,
            ..DoctorInputs::default()
        };
        let finding = check_clock(&inputs);
        prop_assert_eq!(finding.check, "clock");
        let expected_ok = matches!(now_ms, Some(t) if t > 0 && t < ABSURD_FUTURE_NOW_MS);
        if expected_ok {
            prop_assert_eq!(finding.severity, Severity::Ok);
            prop_assert!(finding.fix.is_empty());
        } else {
            prop_assert_eq!(finding.severity, Severity::Fail);
            prop_assert!(!finding.fix.is_empty());
        }
    }
}

#[test]
fn doctor_run_emits_six_checks_in_fixed_order() {
    let inputs = DoctorInputs {
        roc_resolved: Some(Ok("/usr/local/bin/roc".to_owned())),
        now_ms: Some(1_700_000_000_000),
        ..DoctorInputs::default()
    };
    let report = run(&inputs);
    let checks: Vec<&str> = report.findings.iter().map(|f| f.check.as_str()).collect();
    assert_eq!(
        checks,
        vec![
            "toolchain",
            "platform",
            "ceiling",
            "profile",
            "journal",
            "clock"
        ]
    );
    assert_eq!(report.findings[0].severity, Severity::Ok);
    assert_eq!(report.findings[5].severity, Severity::Ok);
}

#[test]
fn doctor_validate_journal_file_handles_valid_truncated_and_invalid_headers() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;

    // Valid Created header + trailing unterminated append (ignored like FileJournal::open).
    let valid_path = dir.path().join("valid.jsonl");
    let created_line = format!(
        "{{\"entry\":\"created\",\"world_id\":\"doc-w1\",\"version\":{JOURNAL_VERSION}}}\n"
    );
    std::fs::write(&valid_path, format!("{created_line}{{\"truncated\":"))?;
    let (count, version) = validate_journal_file(&valid_path)?;
    assert_eq!(count, 1);
    assert_eq!(version, JOURNAL_VERSION);
    let facts = journal_facts(&valid_path)?;
    assert_eq!(facts.entries, 1);
    assert_eq!(facts.version, JOURNAL_VERSION);

    // Empty file must fail validation.
    let empty_path = dir.path().join("empty.jsonl");
    std::fs::write(&empty_path, "")?;
    assert!(validate_journal_file(&empty_path).is_err());

    // Unsupported future format version must fail validation.
    let bad_ver_path = dir.path().join("bad_ver.jsonl");
    std::fs::write(
        &bad_ver_path,
        "{\"entry\":\"created\",\"world_id\":\"doc-w2\",\"version\":9999}\n",
    )?;
    assert!(validate_journal_file(&bad_ver_path).is_err());

    Ok(())
}

#[cfg(unix)]
#[tokio::test]
async fn node_control_debug_redacts_key_and_handles_requests_without_panicking() -> anyhow::Result<()> {
    use std::sync::Arc;

    use ed25519_dalek::SigningKey;
    use id_worlds::host::HostLifecycle;
    use id_worlds::host_control::ControlRequest;
    use id_worlds::node_control::NodeControl;
    use id_worlds::world::{WorldCore, WorldHandle, WorldLimits};
    use id_worlds::world_hub::WorldHub;
    use id_worlds::world_session::WorldService;

    let dir = tempfile::tempdir()?;
    let host = Arc::new(HostLifecycle::open(dir.path())?);
    let core = WorldCore::new("main", WorldLimits::default())?;
    let handle = WorldHandle::spawn(core);
    let hub = WorldHub::single(WorldService::new(handle, None));
    let key_bytes = [0xA5u8; 32];
    let signing_key = SigningKey::from_bytes(&key_bytes);

    let ctrl_with_key = NodeControl::new(hub.clone(), Arc::clone(&host), Some(signing_key));
    assert_eq!(ctrl_with_key.root(), dir.path());
    let dbg_with_key = format!("{ctrl_with_key:?}");
    assert!(dbg_with_key.contains("exports: true"));
    assert!(!dbg_with_key.contains("165, 165, 165"));

    let ctrl_no_key = NodeControl::new(hub, host, None);
    let dbg_no_key = format!("{ctrl_no_key:?}");
    assert!(dbg_no_key.contains("exports: false"));

    let list_resp = ctrl_no_key.handle(ControlRequest::List).await;
    assert!(list_resp.ok);
    assert!(list_resp.body.is_some());

    let snap_resp = ctrl_no_key
        .handle(ControlRequest::Snapshots { world: None })
        .await;
    assert!(snap_resp.ok);

    for missing_req in [
        ControlRequest::Inspect {
            world: "missing-world".to_owned(),
        },
        ControlRequest::Archive {
            world: "missing-world".to_owned(),
            actor: "operator".to_owned(),
        },
        ControlRequest::Restore {
            world: "missing-world".to_owned(),
            actor: "operator".to_owned(),
        },
    ] {
        let resp = ctrl_no_key.handle(missing_req).await;
        assert!(!resp.ok);
        assert!(resp.error.is_some());
    }

    Ok(())
}
