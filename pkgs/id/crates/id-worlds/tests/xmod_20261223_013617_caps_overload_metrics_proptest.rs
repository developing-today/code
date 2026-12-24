//! Cross-module property-based integration tests coupling `world::metrics`,
//! `world::hotness`, and `world::overload` (`Refs #20785`).
//!
//! Run telemetry:
//! - Runtime model: `Gemini` (generic runtime identifier only)
//! - Local timestamp: `2026-12-23T01:36:17-06:00` (`America/Chicago`)
//! - UTC timestamp: `2026-12-23T07:36:17Z`
//! - Seed: `Gemini|2026-12-23T01:36:17-06:00|2026-12-23T07:36:17Z`

use std::sync::Arc;
use std::time::Duration;

use id_worlds::world::hotness::{HotnessSample, HotnessThresholds, evaluate};
use id_worlds::world::overload::OVERLOAD_RECOVERY_WINDOW_SAMPLES;
use id_worlds::world::{
    HostCapacitySnapshot, HotnessBand, HotnessReport, HotnessSignal, MetricsSnapshot,
    OVERLOAD_POLICY_VERSION, OverloadActions, OverloadController, OverloadLevel, OverloadReport,
    OverloadSignal, SessionQueueMetrics, WorldMetrics,
};
use proptest::prelude::*;

#[derive(Clone, Copy, Debug)]
enum QueueOutcome {
    Deliver,
    Refuse,
    Coalesce,
    LeaveInFlight,
}

fn outcome_strategy() -> impl Strategy<Value = QueueOutcome> {
    prop_oneof![
        Just(QueueOutcome::Deliver),
        Just(QueueOutcome::Refuse),
        Just(QueueOutcome::Coalesce),
        Just(QueueOutcome::LeaveInFlight),
    ]
}

fn expected_actions(level: OverloadLevel) -> OverloadActions {
    match level {
        OverloadLevel::Healthy => OverloadActions {
            coalesce_replaceable_presence: false,
            bound_history: false,
            refuse_new_guest_work: false,
        },
        OverloadLevel::Warning => OverloadActions {
            coalesce_replaceable_presence: true,
            bound_history: false,
            refuse_new_guest_work: false,
        },
        OverloadLevel::Critical => OverloadActions {
            coalesce_replaceable_presence: true,
            bound_history: true,
            refuse_new_guest_work: false,
        },
        OverloadLevel::RefusingNewWork => OverloadActions {
            coalesce_replaceable_presence: true,
            bound_history: true,
            refuse_new_guest_work: true,
        },
    }
}

fn make_healthy_window(count: usize) -> HotnessReport {
    let thresholds = HotnessThresholds::default();
    let samples: Vec<HotnessSample> = (0..count)
        .map(|i| HotnessSample {
            at_ms: (i as u64).saturating_mul(15_000),
            commands_total: (i as u64).saturating_mul(10),
            queue_depth: 1,
            command_p95_us: Some(500),
            journal_p95_us: Some(200),
        })
        .collect();
    evaluate(&samples, &thresholds)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// Multi-world outbound queue accounting conserves every enqueued ticket and
    /// aggregates identically into `HostCapacitySnapshot`, with lossless JSON round-trips.
    #[test]
    fn metrics_session_queue_conservation_and_host_aggregate(
        worlds_spec in prop::collection::vec(
            (
                1u64..=16,
                0u64..=10_000,
                0u64..=20,
                prop::collection::vec((1u64..=4096, outcome_strategy()), 0..16),
            ),
            1..5,
        )
    ) {
        let mut snapshots = Vec::with_capacity(worlds_spec.len());
        let mut live_tickets = Vec::new();
        let mut expected_sessions = 0u64;
        let mut expected_frame_bytes = 0u64;
        let mut expected_appends = 0u64;
        let mut expected_queued_frames = 0u64;
        let mut expected_queued_bytes = 0u64;
        let mut expected_delivered_frames = 0u64;
        let mut expected_delivered_bytes = 0u64;
        let mut expected_refused_frames = 0u64;
        let mut expected_coalesced_frames = 0u64;
        let mut expected_max_queued_bytes = 0u64;

        for (sessions, frame_bytes, appends, ops) in worlds_spec {
            let wm = WorldMetrics::default();
            wm.add_frame_bytes(frame_bytes);
            for _ in 0..appends {
                wm.record_journal_append(Duration::from_micros(250));
            }
            let outbound = wm.outbound_metrics();
            let session_q = Arc::new(SessionQueueMetrics::default());
            wm.register_session_outbound(&session_q);

            let mut world_in_flight = 0u64;
            let mut world_in_flight_bytes = 0u64;
            let mut world_peak_bytes = 0u64;

            for (bytes, outcome) in ops {
                let ticket = outbound.enqueue(bytes);
                world_in_flight = world_in_flight.saturating_add(1);
                world_in_flight_bytes = world_in_flight_bytes.saturating_add(bytes);
                world_peak_bytes = world_peak_bytes.max(world_in_flight_bytes);

                match outcome {
                    QueueOutcome::Deliver => {
                        outbound.deliver(ticket);
                        world_in_flight = world_in_flight.saturating_sub(1);
                        world_in_flight_bytes = world_in_flight_bytes.saturating_sub(bytes);
                        expected_delivered_frames = expected_delivered_frames.saturating_add(1);
                        expected_delivered_bytes = expected_delivered_bytes.saturating_add(bytes);
                    }
                    QueueOutcome::Refuse => {
                        outbound.refuse(ticket);
                        world_in_flight = world_in_flight.saturating_sub(1);
                        world_in_flight_bytes = world_in_flight_bytes.saturating_sub(bytes);
                        expected_refused_frames = expected_refused_frames.saturating_add(1);
                    }
                    QueueOutcome::Coalesce => {
                        outbound.coalesce(ticket);
                        world_in_flight = world_in_flight.saturating_sub(1);
                        world_in_flight_bytes = world_in_flight_bytes.saturating_sub(bytes);
                        expected_coalesced_frames = expected_coalesced_frames.saturating_add(1);
                    }
                    QueueOutcome::LeaveInFlight => {
                        live_tickets.push(ticket);
                    }
                }
            }

            let snap = wm.snapshot(sessions);
            prop_assert_eq!(snap.outbound.queued_frames, world_in_flight);
            prop_assert_eq!(snap.outbound.queued_bytes, world_in_flight_bytes);
            prop_assert_eq!(snap.outbound.max_queued_bytes, world_peak_bytes);

            let encoded = serde_json::to_string(&snap);
            prop_assert!(encoded.is_ok());
            if let Ok(json) = encoded {
                let decoded: Result<MetricsSnapshot, _> = serde_json::from_str(&json);
                prop_assert!(decoded.is_ok());
                if let Ok(roundtrip) = decoded {
                    prop_assert_eq!(roundtrip, snap.clone());
                }
            }

            expected_sessions = expected_sessions.saturating_add(sessions);
            expected_frame_bytes = expected_frame_bytes.saturating_add(frame_bytes);
            expected_appends = expected_appends.saturating_add(appends);
            expected_queued_frames = expected_queued_frames.saturating_add(world_in_flight);
            expected_queued_bytes = expected_queued_bytes.saturating_add(world_in_flight_bytes);
            expected_max_queued_bytes = expected_max_queued_bytes.max(world_peak_bytes);
            snapshots.push(snap);
        }

        let host = HostCapacitySnapshot::aggregate(&snapshots);
        prop_assert_eq!(host.active_worlds, snapshots.len() as u64);
        prop_assert_eq!(host.sessions, expected_sessions);
        prop_assert_eq!(host.delivered_frame_bytes, expected_frame_bytes);
        prop_assert_eq!(host.durable_appends_total, expected_appends);
        prop_assert_eq!(host.outbound.queued_frames, expected_queued_frames);
        prop_assert_eq!(host.outbound.queued_bytes, expected_queued_bytes);
        prop_assert_eq!(host.outbound.delivered_frames, expected_delivered_frames);
        prop_assert_eq!(host.outbound.delivered_bytes, expected_delivered_bytes);
        prop_assert_eq!(host.outbound.refused_frames, expected_refused_frames);
        prop_assert_eq!(host.outbound.coalesced_frames, expected_coalesced_frames);
        prop_assert_eq!(host.outbound.max_queued_bytes, expected_max_queued_bytes);

        let host_json = serde_json::to_string(&host);
        prop_assert!(host_json.is_ok());
        if let Ok(json) = host_json {
            let decoded: Result<HostCapacitySnapshot, _> = serde_json::from_str(&json);
            prop_assert!(decoded.is_ok());
            if let Ok(roundtrip) = decoded {
                prop_assert_eq!(roundtrip, host);
            }
        }
        drop(live_tickets);
    }

    /// `HotnessReport` + `HostCapacitySnapshot` drive `OverloadController` with
    /// immediate escalation, backlog-gated `RefusingNewWork`, and strict 8-sample
    /// zero-backlog recovery.
    #[test]
    fn hotness_window_to_overload_ladder_and_recovery(
        latency_us in 10_000u64..=120_000,
        backlog_bytes in 0u64..=8192,
        short_recovery_samples in 0usize..OVERLOAD_RECOVERY_WINDOW_SAMPLES,
        full_recovery_extra in 0usize..=4,
    ) {
        let thresholds = HotnessThresholds::default();
        let samples: Vec<HotnessSample> = (0..4)
            .map(|i| HotnessSample {
                at_ms: (i as u64).saturating_mul(10_000),
                commands_total: (i as u64).saturating_mul(5),
                queue_depth: 1,
                command_p95_us: Some(latency_us),
                journal_p95_us: Some(100),
            })
            .collect();
        let hot = evaluate(&samples, &thresholds);
        let expected_band = if latency_us >= thresholds.command_latency_critical_us {
            HotnessBand::Critical
        } else {
            HotnessBand::Warning
        };
        prop_assert_eq!(hot.band, expected_band);

        let mut host = HostCapacitySnapshot::default();
        if backlog_bytes > 0 {
            host.outbound.queued_frames = 1;
            host.outbound.queued_bytes = backlog_bytes;
        }

        let mut controller = OverloadController::default();
        let report = controller.observe(&hot, &host);
        prop_assert_eq!(report.policy_version, OVERLOAD_POLICY_VERSION);

        let expected_level = match (expected_band, backlog_bytes > 0) {
            (HotnessBand::Critical, true) => OverloadLevel::RefusingNewWork,
            (HotnessBand::Critical, false) => OverloadLevel::Critical,
            (HotnessBand::Warning, _) => OverloadLevel::Warning,
            (HotnessBand::Healthy, _) => OverloadLevel::Healthy,
        };
        prop_assert_eq!(report.level, expected_level);
        prop_assert_eq!(controller.level(), expected_level);
        prop_assert_eq!(report.actions, expected_actions(expected_level));
        prop_assert_eq!(controller.actions(), expected_actions(expected_level));
        prop_assert_eq!(controller.report_ref(), &report);
        prop_assert_eq!(controller.report(), report.clone());

        if backlog_bytes > 0 {
            prop_assert!(report.signals.contains(&OverloadSignal::HostOutboundBacklog));
        }

        // Recovery must NOT step down with fewer than OVERLOAD_RECOVERY_WINDOW_SAMPLES
        // healthy samples, even when backlog is cleared.
        let zero_host = HostCapacitySnapshot::default();
        let short_healthy = make_healthy_window(short_recovery_samples);
        let after_short = controller.observe(&short_healthy, &zero_host);
        prop_assert_eq!(after_short.level, expected_level);

        // Recovery must NOT step down if backlog is still present, even with >= 8 healthy samples.
        let full_healthy = make_healthy_window(OVERLOAD_RECOVERY_WINDOW_SAMPLES + full_recovery_extra);
        if backlog_bytes > 0 {
            let blocked_by_backlog = controller.observe(&full_healthy, &host);
            prop_assert_eq!(blocked_by_backlog.level, expected_level);
        }

        // Once both a full healthy window and zero backlog hold, recovery completes to Healthy.
        let recovered = controller.observe(&full_healthy, &zero_host);
        prop_assert_eq!(recovered.level, OverloadLevel::Healthy);
        prop_assert_eq!(recovered.actions, expected_actions(OverloadLevel::Healthy));
        prop_assert!(recovered.signals.is_empty());

        let encoded = serde_json::to_string(&recovered);
        prop_assert!(encoded.is_ok());
        if let Ok(json) = encoded {
            let decoded: Result<OverloadReport, _> = serde_json::from_str(&json);
            prop_assert!(decoded.is_ok());
            if let Ok(roundtrip) = decoded {
                prop_assert_eq!(roundtrip, recovered);
            }
        }
    }

    /// Refused commands never inflate `commands_total` or command latency histograms,
    /// and histogram percentiles remain monotonically non-decreasing (`p50 <= p95 <= p99`).
    #[test]
    fn metrics_histogram_percentiles_and_refused_command_isolation(
        latencies_us in prop::collection::vec(0u64..=200_000, 1..32),
        refused_count in 0u64..=64,
        queue_depths in prop::collection::vec(0u64..=500, 1..16),
    ) {
        let wm = WorldMetrics::default();
        for &us in &latencies_us {
            wm.record_command(Duration::from_micros(us));
        }
        for _ in 0..refused_count {
            wm.record_refused_command();
        }
        let mut expected_max_depth = 0u64;
        let mut last_depth = 0u64;
        for &d in &queue_depths {
            wm.record_queue_depth(d);
            expected_max_depth = expected_max_depth.max(d);
            last_depth = d;
        }

        let snap = wm.snapshot(1);
        prop_assert_eq!(snap.commands_total, latencies_us.len() as u64);
        prop_assert_eq!(snap.commands_refused_total, refused_count);
        prop_assert_eq!(snap.command_latency.count, latencies_us.len() as u64);
        prop_assert_eq!(snap.actor_queue_depth, last_depth);
        prop_assert_eq!(snap.actor_queue_depth_max, expected_max_depth);

        let p50 = snap.command_latency.p50_us();
        let p95 = snap.command_latency.p95_us();
        let p99 = snap.command_latency.p99_us();
        prop_assert!(p50.is_some() && p95.is_some() && p99.is_some());
        if let (Some(a), Some(b), Some(c)) = (p50, p95, p99) {
            prop_assert!(a <= b);
            prop_assert!(b <= c);
        }
    }

    /// A single latency spike in a healthy window never triggers `HotnessBand::Warning`
    /// or `Critical`, whereas sustained monotonic queue growth over >= 60s with delta >= 10
    /// fires `QueueGrowth` at `Critical` and escalates `OverloadController`.
    #[test]
    fn hotness_single_spike_never_fires_and_monotonic_queue_growth(
        spike_us in 50_000u64..=500_000,
        base_queue in 0u64..=50,
        step in 4u64..=25,
        step_ms in 20_000u64..=60_000,
    ) {
        let thresholds = HotnessThresholds::default();

        // Single spike surrounded by healthy samples must stay Healthy.
        let spike_window = vec![
            HotnessSample {
                at_ms: 0,
                commands_total: 10,
                queue_depth: 1,
                command_p95_us: Some(500),
                journal_p95_us: Some(200),
            },
            HotnessSample {
                at_ms: 15_000,
                commands_total: 20,
                queue_depth: 1,
                command_p95_us: Some(spike_us),
                journal_p95_us: Some(spike_us),
            },
            HotnessSample {
                at_ms: 30_000,
                commands_total: 30,
                queue_depth: 1,
                command_p95_us: Some(500),
                journal_p95_us: Some(200),
            },
        ];
        let spike_report = evaluate(&spike_window, &thresholds);
        prop_assert_eq!(spike_report.band, HotnessBand::Healthy);
        prop_assert!(spike_report.fired.is_empty());

        // Strictly monotonic queue growth across 4 samples (span = 3 * step_ms >= 60_000,
        // delta = 3 * step >= 12 >= 10) must fire QueueGrowth at Critical.
        let growth_window: Vec<HotnessSample> = (0..4u64)
            .map(|i| HotnessSample {
                at_ms: i.saturating_mul(step_ms),
                commands_total: i.saturating_mul(5),
                queue_depth: base_queue.saturating_add(i.saturating_mul(step)),
                command_p95_us: Some(500),
                journal_p95_us: Some(200),
            })
            .collect();
        let growth_report = evaluate(&growth_window, &thresholds);
        prop_assert_eq!(growth_report.band, HotnessBand::Critical);
        let has_queue_growth = growth_report.fired.iter().any(|f| {
            f.signal == HotnessSignal::QueueGrowth && f.band == HotnessBand::Critical
        });
        prop_assert!(has_queue_growth);

        let mut controller = OverloadController::default();
        let obs = controller.observe(&growth_report, &HostCapacitySnapshot::default());
        prop_assert_eq!(obs.level, OverloadLevel::Critical);
    }
}
