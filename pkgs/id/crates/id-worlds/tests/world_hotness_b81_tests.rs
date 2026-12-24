#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_worlds::world::hotness::{
    HotnessBand, HotnessSample, HotnessSignal, HotnessThresholds, evaluate,
};

#[test]
fn hotness_evaluate_reports_healthy_for_idle_samples() {
    let thresholds = HotnessThresholds::default();
    let samples = vec![
        HotnessSample {
            at_ms: 1_000,
            commands_total: 10,
            queue_depth: 0,
            command_p95_us: Some(100),
            journal_p95_us: Some(100),
        },
        HotnessSample {
            at_ms: 2_000,
            commands_total: 12,
            queue_depth: 0,
            command_p95_us: Some(120),
            journal_p95_us: Some(110),
        },
    ];
    let report = evaluate(&samples, &thresholds);
    assert_eq!(report.band, HotnessBand::Healthy);
    assert!(report.fired.is_empty());
}

#[test]
fn hotness_evaluate_fires_critical_on_extreme_command_latency() {
    let thresholds = HotnessThresholds::default();
    let samples = vec![
        HotnessSample {
            at_ms: 1_000,
            commands_total: 1,
            queue_depth: 0,
            command_p95_us: Some(thresholds.command_latency_critical_us + 5_000),
            journal_p95_us: Some(100),
        },
        HotnessSample {
            at_ms: 2_000,
            commands_total: 2,
            queue_depth: 0,
            command_p95_us: Some(thresholds.command_latency_critical_us + 5_000),
            journal_p95_us: Some(100),
        },
        HotnessSample {
            at_ms: 3_000,
            commands_total: 3,
            queue_depth: 0,
            command_p95_us: Some(thresholds.command_latency_critical_us + 5_000),
            journal_p95_us: Some(100),
        },
    ];
    let report = evaluate(&samples, &thresholds);
    assert_eq!(report.band, HotnessBand::Critical);
    assert!(
        report
            .fired
            .iter()
            .any(|f| f.signal == HotnessSignal::CommandLatency)
    );
}
