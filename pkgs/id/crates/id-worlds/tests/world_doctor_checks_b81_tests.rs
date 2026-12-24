#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_worlds::world_doctor::{
    ABSURD_FUTURE_NOW_MS, DoctorInputs, Severity, check_ceiling, check_clock, check_toolchain, run,
};

#[test]
fn doctor_clock_rejects_missing_zero_and_absurd_future() {
    let mut inputs = DoctorInputs::default();
    inputs.now_ms = None;
    assert_eq!(check_clock(&inputs).severity, Severity::Fail);

    inputs.now_ms = Some(0);
    assert_eq!(check_clock(&inputs).severity, Severity::Fail);

    inputs.now_ms = Some(ABSURD_FUTURE_NOW_MS);
    assert_eq!(check_clock(&inputs).severity, Severity::Fail);

    inputs.now_ms = Some(1_750_000_000_000);
    assert_eq!(check_clock(&inputs).severity, Severity::Ok);
}

#[test]
fn doctor_toolchain_and_report_rendering() {
    let mut inputs = DoctorInputs::default();
    inputs.now_ms = Some(1_750_000_000_000);
    inputs.roc_resolved = Some(Ok("/usr/bin/roc".to_owned()));
    assert_eq!(check_toolchain(&inputs).severity, Severity::Ok);
    assert_eq!(check_ceiling(&inputs).severity, Severity::Ok);

    let report = run(&inputs);
    assert!(!report.render_text().is_empty());
    assert_eq!(report.has_failures(), report.failure_count() > 0);
}
