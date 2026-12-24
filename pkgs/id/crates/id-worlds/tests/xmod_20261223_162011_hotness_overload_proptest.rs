#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

//! Cross-module property-based tests pairing `world::hotness` and
//! `world::overload` (`pkgs/id/crates/id-worlds`).
//!
//! Verifies that sustained hotness evaluation feeds the stateful
//! [`OverloadController`] degradation ladder monotonically without spurious
//! escalation on transient spikes, that [`OverloadLevel::RefusingNewWork`]
//! requires both sustained [`HotnessBand::Critical`] and live host outbound
//! backlog, and that recovery from any degraded rung requires both a full
//! [`OVERLOAD_RECOVERY_WINDOW_SAMPLES`]-sample healthy window and a cleared
//! outbound backlog.

use id_worlds::world::hotness::{
    HotnessBand, HotnessSample, HotnessSignal, HotnessThresholds, evaluate,
};
use id_worlds::world::overload::{
    OVERLOAD_POLICY_VERSION, OVERLOAD_RECOVERY_WINDOW_SAMPLES, OverloadController, OverloadLevel,
    OverloadSignal,
};
use id_worlds::world::{HostCapacitySnapshot, OutboundSnapshot};
use proptest::prelude::*;

fn healthy_sample(at_ms: u64, commands_total: u64, queue_depth: u64) -> HotnessSample {
    HotnessSample {
        at_ms,
        commands_total,
        queue_depth,
        command_p95_us: Some(500),
        journal_p95_us: Some(200),
    }
}

fn critical_latency_window(
    count: usize,
    base_ms: u64,
    thresholds: &HotnessThresholds,
) -> Vec<HotnessSample> {
    (0..count)
        .map(|idx| HotnessSample {
            at_ms: base_ms + (idx as u64) * 1_000,
            commands_total: 100 + (idx as u64) * 10,
            queue_depth: 1,
            command_p95_us: Some(thresholds.command_latency_critical_us),
            journal_p95_us: Some(100),
        })
        .collect()
}

fn warning_latency_window(
    count: usize,
    base_ms: u64,
    thresholds: &HotnessThresholds,
) -> Vec<HotnessSample> {
    (0..count)
        .map(|idx| HotnessSample {
            at_ms: base_ms + (idx as u64) * 1_000,
            commands_total: 100 + (idx as u64) * 10,
            queue_depth: 1,
            command_p95_us: Some(thresholds.command_latency_warning_us),
            journal_p95_us: Some(100),
        })
        .collect()
}

fn host_with_backlog(
    queued_bytes: u64,
    queued_frames: u64,
    oldest_age_ms: u64,
) -> HostCapacitySnapshot {
    HostCapacitySnapshot {
        outbound: OutboundSnapshot {
            queued_bytes,
            queued_frames,
            ..OutboundSnapshot::default()
        },
        oldest_session_queued_age_ms: oldest_age_ms,
        ..HostCapacitySnapshot::default()
    }
}

proptest! {
    /// A single latency spike inside an otherwise healthy window never fires a
    /// hotness signal and therefore never escalates `OverloadController` above
    /// `Healthy`, even when host outbound backlog is present.
    #[test]
    fn single_spike_in_healthy_window_never_escalates_overload(
        window_len in 3usize..=12,
        spike_idx_raw in 0usize..12,
        spike_cmd_us in 50_000u64..500_000,
        spike_journal_us in 10_000u64..200_000,
        queued_bytes in 0u64..10_000,
        queued_frames in 0u64..64,
        oldest_age_ms in 0u64..5_000,
    ) {
        let thresholds = HotnessThresholds::default();
        let spike_idx = spike_idx_raw % window_len;
        let mut samples: Vec<HotnessSample> = (0..window_len)
            .map(|i| healthy_sample(1_000_000 + (i as u64) * 1_000, 100 + (i as u64) * 5, 1))
            .collect();
        samples[spike_idx].command_p95_us = Some(spike_cmd_us);
        samples[spike_idx].journal_p95_us = Some(spike_journal_us);

        let hotness = evaluate(&samples, &thresholds);
        prop_assert_eq!(hotness.band, HotnessBand::Healthy);
        prop_assert!(hotness.fired.is_empty());

        let host = host_with_backlog(queued_bytes, queued_frames, oldest_age_ms);
        let mut controller = OverloadController::default();
        let report = controller.observe(&hotness, &host);

        prop_assert_eq!(report.policy_version, OVERLOAD_POLICY_VERSION);
        prop_assert_eq!(report.level, OverloadLevel::Healthy);
        prop_assert_eq!(report.actions, OverloadLevel::Healthy.actions());
        prop_assert_eq!(report.hotness_samples, window_len);
        let expected_backlog = queued_bytes > 0 || queued_frames > 0 || oldest_age_ms > 0;
        prop_assert_eq!(
            report.signals.contains(&OverloadSignal::HostOutboundBacklog),
            expected_backlog
        );
    }

    /// Sustained warning and critical windows drive the overload ladder in
    /// order (`Healthy` -> `Warning` -> `Critical` -> `RefusingNewWork`), and
    /// `RefusingNewWork` is entered iff `HotnessBand::Critical` coincides with
    /// at least one non-zero host outbound backlog indicator.
    #[test]
    fn sustained_hotness_and_backlog_drive_ordered_degradation_ladder(
        window_len in 3usize..=10,
        base_ms in 10_000u64..1_000_000,
        queued_bytes in 0u64..4_096,
        queued_frames in 0u64..32,
        oldest_age_ms in 0u64..2_000,
    ) {
        let thresholds = HotnessThresholds::default();
        let empty_host = HostCapacitySnapshot::default();
        let mut controller = OverloadController::default();

        let warn_report = evaluate(&warning_latency_window(window_len, base_ms, &thresholds), &thresholds);
        prop_assert_eq!(warn_report.band, HotnessBand::Warning);
        let o_warn = controller.observe(&warn_report, &empty_host);
        prop_assert_eq!(o_warn.level, OverloadLevel::Warning);
        prop_assert!(o_warn.actions.coalesce_replaceable_presence);
        prop_assert!(!o_warn.actions.bound_history);
        prop_assert!(!o_warn.actions.refuse_new_guest_work);

        let crit_report = evaluate(&critical_latency_window(window_len, base_ms, &thresholds), &thresholds);
        prop_assert_eq!(crit_report.band, HotnessBand::Critical);
        let o_crit = controller.observe(&crit_report, &empty_host);
        prop_assert_eq!(o_crit.level, OverloadLevel::Critical);
        prop_assert!(o_crit.actions.coalesce_replaceable_presence);
        prop_assert!(o_crit.actions.bound_history);
        prop_assert!(!o_crit.actions.refuse_new_guest_work);

        let backlog_host = host_with_backlog(queued_bytes, queued_frames, oldest_age_ms);
        let has_backlog = queued_bytes > 0 || queued_frames > 0 || oldest_age_ms > 0;
        let o_final = controller.observe(&crit_report, &backlog_host);

        if has_backlog {
            prop_assert_eq!(o_final.level, OverloadLevel::RefusingNewWork);
            prop_assert!(o_final.actions.refuse_new_guest_work);
            prop_assert!(o_final.signals.contains(&OverloadSignal::HostOutboundBacklog));
        } else {
            prop_assert_eq!(o_final.level, OverloadLevel::Critical);
            prop_assert!(!o_final.actions.refuse_new_guest_work);
            prop_assert!(!o_final.signals.contains(&OverloadSignal::HostOutboundBacklog));
        }
        prop_assert_eq!(controller.level(), o_final.level);
        prop_assert_eq!(controller.actions(), o_final.level.actions());
        prop_assert_eq!(controller.report_ref(), &o_final);
    }

    /// Recovery from `RefusingNewWork` is blocked by either an undersized
    /// healthy hotness window (`samples < OVERLOAD_RECOVERY_WINDOW_SAMPLES`) or
    /// any remaining host outbound backlog, and succeeds as soon as both clear.
    #[test]
    fn recovery_from_refusing_requires_full_healthy_window_and_zero_backlog(
        short_len in 0usize..OVERLOAD_RECOVERY_WINDOW_SAMPLES,
        full_len in OVERLOAD_RECOVERY_WINDOW_SAMPLES..=16,
        backlog_kind in 0u8..3,
        backlog_val in 1u64..1_000,
    ) {
        let thresholds = HotnessThresholds::default();
        let mut controller = OverloadController::default();

        let crit = evaluate(&critical_latency_window(OVERLOAD_RECOVERY_WINDOW_SAMPLES, 10_000, &thresholds), &thresholds);
        let backlog = match backlog_kind {
            0 => host_with_backlog(backlog_val, 0, 0),
            1 => host_with_backlog(0, backlog_val, 0),
            _ => host_with_backlog(0, 0, backlog_val),
        };
        let entered = controller.observe(&crit, &backlog);
        prop_assert_eq!(entered.level, OverloadLevel::RefusingNewWork);

        // Short healthy window with zero backlog must NOT step down.
        let short_samples: Vec<HotnessSample> = (0..short_len)
            .map(|i| healthy_sample(20_000 + (i as u64) * 1_000, 200 + (i as u64) * 2, 0))
            .collect();
        let short_hotness = evaluate(&short_samples, &thresholds);
        prop_assert_eq!(short_hotness.band, HotnessBand::Healthy);
        let after_short = controller.observe(&short_hotness, &HostCapacitySnapshot::default());
        prop_assert_eq!(after_short.level, OverloadLevel::RefusingNewWork);

        // Full healthy window WITH lingering backlog must still NOT step down.
        let full_samples: Vec<HotnessSample> = (0..full_len)
            .map(|i| healthy_sample(40_000 + (i as u64) * 1_000, 300 + (i as u64) * 2, 0))
            .collect();
        let full_hotness = evaluate(&full_samples, &thresholds);
        prop_assert_eq!(full_hotness.band, HotnessBand::Healthy);
        let after_backlog = controller.observe(&full_hotness, &backlog);
        prop_assert_eq!(after_backlog.level, OverloadLevel::RefusingNewWork);

        // Full healthy window with zero backlog recovers cleanly to Healthy.
        let recovered = controller.observe(&full_hotness, &HostCapacitySnapshot::default());
        prop_assert_eq!(recovered.level, OverloadLevel::Healthy);
        prop_assert_eq!(recovered.actions, OverloadLevel::Healthy.actions());
        prop_assert!(recovered.signals.is_empty());
    }

    /// Windows with fewer than `thresholds.min_samples` snapshots never fire
    /// hotness signals, and sustained queue growth exceeding critical delta and
    /// span fires `HotnessSignal::QueueGrowth` into `OverloadSignal::WorldHotness`.
    #[test]
    fn sustained_queue_growth_propagates_to_overload_world_hotness_signal(
        start_depth in 0u64..100,
        step_inc in 8u64..50,
        step_ms in 20_000u64..40_000,
    ) {
        let thresholds = HotnessThresholds::default();
        // 4 samples => 3 steps: total delta = 3 * step_inc >= 24 >= default critical_min_delta (16),
        // total span = 3 * step_ms >= 60_000 >= default critical_min_span_ms (30_000).
        let samples: Vec<HotnessSample> = (0..4usize)
            .map(|i| {
                healthy_sample(
                    100_000 + (i as u64) * step_ms,
                    500 + (i as u64) * 2,
                    start_depth + (i as u64) * step_inc,
                )
            })
            .collect();

        // Undersized prefix (< min_samples) must stay Healthy.
        let short_hotness = evaluate(&samples[..thresholds.min_samples.saturating_sub(1)], &thresholds);
        prop_assert_eq!(short_hotness.band, HotnessBand::Healthy);

        let full_hotness = evaluate(&samples, &thresholds);
        prop_assert_eq!(full_hotness.band, HotnessBand::Critical);
        prop_assert!(full_hotness.fired.iter().any(|f| {
            f.signal == HotnessSignal::QueueGrowth && f.band == HotnessBand::Critical
        }), "assertion failed");

        let mut controller = OverloadController::default();
        let overload = controller.observe(&full_hotness, &HostCapacitySnapshot::default());
        prop_assert_eq!(overload.level, OverloadLevel::Critical);
        prop_assert!(overload.signals.contains(&OverloadSignal::WorldHotness {
            signal: HotnessSignal::QueueGrowth,
            band: HotnessBand::Critical,
        }), "assertion failed");
    }

    /// Every `OverloadReport` produced from arbitrary hotness/backlog inputs
    /// round-trips losslessly through JSON and preserves `actions == level.actions()`.
    #[test]
    fn overload_report_json_roundtrip_and_action_consistency(
        band_idx in 0u8..3,
        samples in 0usize..=12,
        queued_bytes in 0u64..2_048,
        queued_frames in 0u64..16,
    ) {
        let thresholds = HotnessThresholds::default();
        let window = match band_idx {
            0 => (0..samples)
                .map(|i| healthy_sample(1_000 + (i as u64) * 1_000, 10 + (i as u64), 0))
                .collect::<Vec<_>>(),
            1 => warning_latency_window(samples, 1_000, &thresholds),
            _ => critical_latency_window(samples, 1_000, &thresholds),
        };
        let hotness = evaluate(&window, &thresholds);
        let host = host_with_backlog(queued_bytes, queued_frames, 0);
        let mut controller = OverloadController::default();
        let report = controller.observe(&hotness, &host);

        prop_assert_eq!(report.actions, report.level.actions());
        let json = serde_json::to_string(&report)
            .map_err(|err| TestCaseError::fail(format!("serialize failed: {err}")))?;
        let decoded: id_worlds::world::overload::OverloadReport = serde_json::from_str(&json)
            .map_err(|err| TestCaseError::fail(format!("deserialize failed: {err}")))?;
        prop_assert_eq!(decoded, report);
    }
}
