//! Integration tests for `id_worlds::world::overload` action ladder,
//! escalation, host outbound backlog interaction, and hysteresis recovery (Refs #19837).

use id_worlds::world::overload::{
    OVERLOAD_POLICY_VERSION, OVERLOAD_RECOVERY_WINDOW_SAMPLES, OverloadController, OverloadLevel,
    OverloadReport, OverloadSignal,
};
use id_worlds::world::{
    FiredSignal, HostCapacitySnapshot, HotnessBand, HotnessReport, HotnessSignal, OutboundSnapshot,
};

fn hotness(band: HotnessBand, samples: usize) -> HotnessReport {
    let fired = if band == HotnessBand::Healthy {
        Vec::new()
    } else {
        vec![FiredSignal {
            signal: HotnessSignal::CommandLatency,
            band,
        }]
    };
    HotnessReport {
        band,
        fired,
        samples,
    }
}

fn host_with_backlog(frames: usize, bytes: usize, age_ms: u64) -> HostCapacitySnapshot {
    HostCapacitySnapshot {
        outbound: OutboundSnapshot {
            queued_frames: u64::try_from(frames).unwrap_or(u64::MAX),
            queued_bytes: u64::try_from(bytes).unwrap_or(u64::MAX),
            ..OutboundSnapshot::default()
        },
        oldest_session_queued_age_ms: age_ms,
        ..HostCapacitySnapshot::default()
    }
}

#[test]
fn overload_level_action_ladder_and_labels_are_monotonic() {
    assert!(OverloadLevel::Healthy.is_healthy());
    assert!(!OverloadLevel::Healthy.is_degraded());
    assert!(!OverloadLevel::Healthy.actions().any_active());
    assert_eq!(OverloadLevel::Healthy.as_str(), "healthy");

    let warn = OverloadLevel::Warning.actions();
    assert!(OverloadLevel::Warning.is_degraded());
    assert!(warn.any_active());
    assert!(warn.coalesce_replaceable_presence);
    assert!(!warn.bound_history);
    assert!(!warn.refuse_new_guest_work);
    assert_eq!(OverloadLevel::Warning.as_str(), "warning");

    let crit = OverloadLevel::Critical.actions();
    assert!(crit.coalesce_replaceable_presence);
    assert!(crit.bound_history);
    assert!(!crit.refuse_new_guest_work);
    assert_eq!(OverloadLevel::Critical.as_str(), "critical");

    let refuse = OverloadLevel::RefusingNewWork.actions();
    assert!(OverloadLevel::RefusingNewWork.is_refusing_new_work());
    assert!(refuse.coalesce_replaceable_presence);
    assert!(refuse.bound_history);
    assert!(refuse.refuse_new_guest_work);
    assert_eq!(OverloadLevel::RefusingNewWork.as_str(), "refusing_new_work");

    assert!(OverloadLevel::Healthy < OverloadLevel::Warning);
    assert!(OverloadLevel::Warning < OverloadLevel::Critical);
    assert!(OverloadLevel::Critical < OverloadLevel::RefusingNewWork);
}

#[test]
fn controller_escalates_immediately_and_refuses_new_work_only_with_critical_plus_backlog() {
    let mut ctrl = OverloadController::default();
    assert_eq!(ctrl.level(), OverloadLevel::Healthy);
    assert!(!ctrl.is_degraded());
    assert!(!ctrl.is_refusing_new_work());

    // Backlog alone while world hotness is Healthy stays Healthy (does not change rung).
    let healthy_backlog = ctrl.observe(
        &hotness(HotnessBand::Healthy, 4),
        &host_with_backlog(2, 512, 0),
    );
    assert_eq!(healthy_backlog.policy_version, OVERLOAD_POLICY_VERSION);
    assert_eq!(healthy_backlog.level, OverloadLevel::Healthy);
    assert!(healthy_backlog.has_host_backlog());
    assert_eq!(healthy_backlog.signal_count(), 1);

    // Critical hotness without host backlog enters Critical (does not refuse new work).
    let critical_only = ctrl.observe(
        &hotness(HotnessBand::Critical, 4),
        &HostCapacitySnapshot::default(),
    );
    assert_eq!(critical_only.level, OverloadLevel::Critical);
    assert!(ctrl.is_degraded());
    assert!(!ctrl.is_refusing_new_work());
    assert!(!critical_only.has_host_backlog());

    // Critical hotness + queued outbound backlog escalates to RefusingNewWork.
    let refusing = ctrl.observe(
        &hotness(HotnessBand::Critical, 4),
        &host_with_backlog(0, 0, 25),
    );
    assert_eq!(refusing.level, OverloadLevel::RefusingNewWork);
    assert!(ctrl.is_refusing_new_work());
    assert!(refusing.has_host_backlog());
    assert!(
        refusing
            .signals
            .contains(&OverloadSignal::HostOutboundBacklog)
    );
    assert_eq!(ctrl.report_ref(), &refusing);
    assert_eq!(ctrl.report(), refusing);
}

#[test]
fn controller_recovery_requires_full_healthy_window_and_zero_outbound_backlog() {
    let mut ctrl = OverloadController::default();
    let _ = ctrl.observe(
        &hotness(HotnessBand::Warning, 2),
        &HostCapacitySnapshot::default(),
    );
    assert_eq!(ctrl.level(), OverloadLevel::Warning);

    // Partial healthy window does not step down.
    let partial = ctrl.observe(
        &hotness(HotnessBand::Healthy, OVERLOAD_RECOVERY_WINDOW_SAMPLES - 1),
        &HostCapacitySnapshot::default(),
    );
    assert_eq!(partial.level, OverloadLevel::Warning);
    assert!(partial.is_degraded());

    // Full healthy window WITH live backlog still blocks step-down.
    let blocked = ctrl.observe(
        &hotness(HotnessBand::Healthy, OVERLOAD_RECOVERY_WINDOW_SAMPLES),
        &host_with_backlog(1, 64, 0),
    );
    assert_eq!(blocked.level, OverloadLevel::Warning);

    // Full healthy window with zero backlog recovers cleanly to Healthy.
    let recovered = ctrl.observe(
        &hotness(HotnessBand::Healthy, OVERLOAD_RECOVERY_WINDOW_SAMPLES),
        &HostCapacitySnapshot::default(),
    );
    assert_eq!(recovered.level, OverloadLevel::Healthy);
    assert!(!recovered.is_degraded());
    assert_eq!(recovered.signal_count(), 0);
    assert!(!ctrl.actions().any_active());
}

#[test]
fn default_overload_report_is_healthy_and_versioned() {
    let report = OverloadReport::default();
    assert_eq!(report.policy_version, OVERLOAD_POLICY_VERSION);
    assert_eq!(report.level, OverloadLevel::Healthy);
    assert!(!report.is_degraded());
    assert!(!report.has_host_backlog());
    assert_eq!(report.signal_count(), 0);
    assert_eq!(report.hotness_samples, 0);
}
