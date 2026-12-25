//! Property-based tests for `world::metrics`, `world::overload`, and
//! `world::util` invariants (`id-worlds`, Refs #20785).

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use id_worlds::world::{
    FiredSignal, HostCapacitySnapshot, HotnessBand, HotnessReport, HotnessSignal,
    MemoryBudgetSnapshot, MetricsSnapshot, OVERLOAD_POLICY_VERSION, OutboundSnapshot,
    OverloadController, OverloadLevel, OverloadSignal, Records, SessionQueueMetrics,
    WorldMetrics, hex_encode, publish_records,
};
use id_worlds::world::overload::OVERLOAD_RECOVERY_WINDOW_SAMPLES;
use proptest::prelude::*;
use tokio::sync::watch;

fn arb_hotness_band() -> impl Strategy<Value = HotnessBand> {
    prop_oneof![
        Just(HotnessBand::Healthy),
        Just(HotnessBand::Warning),
        Just(HotnessBand::Critical),
    ]
}

fn arb_hotness_signal() -> impl Strategy<Value = HotnessSignal> {
    prop_oneof![
        Just(HotnessSignal::CommandRate),
        Just(HotnessSignal::QueueGrowth),
        Just(HotnessSignal::CommandLatency),
        Just(HotnessSignal::JournalLatency),
    ]
}

#[derive(Clone, Debug)]
enum QueueOp {
    Enqueue(u64),
    Deliver,
    Coalesce,
    Refuse,
}

fn arb_queue_op() -> impl Strategy<Value = QueueOp> {
    prop_oneof![
        (1_u64..=65_536).prop_map(QueueOp::Enqueue),
        Just(QueueOp::Deliver),
        Just(QueueOp::Coalesce),
        Just(QueueOp::Refuse),
    ]
}

proptest! {
    #[test]
    fn overload_controller_entry_escalation_and_recovery_hysteresis(
        steps in prop::collection::vec(
            (
                arb_hotness_band(),
                arb_hotness_signal(),
                0_usize..=16,
                0_u64..=4,
                0_u64..=4,
                0_u64..=4,
            ),
            1..=32,
        )
    ) {
        // Monotonicity of actions across levels.
        let healthy = OverloadLevel::Healthy.actions();
        let warning = OverloadLevel::Warning.actions();
        let critical = OverloadLevel::Critical.actions();
        let refusing = OverloadLevel::RefusingNewWork.actions();
        prop_assert!(!healthy.coalesce_replaceable_presence && !healthy.bound_history && !healthy.refuse_new_guest_work);
        prop_assert!(warning.coalesce_replaceable_presence && !warning.bound_history && !warning.refuse_new_guest_work);
        prop_assert!(critical.coalesce_replaceable_presence && critical.bound_history && !critical.refuse_new_guest_work);
        prop_assert!(refusing.coalesce_replaceable_presence && refusing.bound_history && refusing.refuse_new_guest_work);

        let mut controller = OverloadController::default();
        let mut expected_level = OverloadLevel::Healthy;

        for (band, signal, samples, queued_bytes, queued_frames, oldest_age_ms) in steps {
            let fired = if band == HotnessBand::Healthy {
                Vec::new()
            } else {
                vec![FiredSignal { signal, band }]
            };
            let hotness = HotnessReport {
                band,
                fired,
                samples,
            };
            let host = HostCapacitySnapshot {
                outbound: OutboundSnapshot {
                    queued_bytes,
                    queued_frames,
                    ..OutboundSnapshot::default()
                },
                oldest_session_queued_age_ms: oldest_age_ms,
                ..HostCapacitySnapshot::default()
            };

            let has_backlog = queued_bytes > 0 || queued_frames > 0 || oldest_age_ms > 0;
            let mut target = match band {
                HotnessBand::Healthy => OverloadLevel::Healthy,
                HotnessBand::Warning => OverloadLevel::Warning,
                HotnessBand::Critical => OverloadLevel::Critical,
            };
            if has_backlog && target == OverloadLevel::Critical {
                target = OverloadLevel::RefusingNewWork;
            }

            let can_update =
                target >= expected_level || (samples >= OVERLOAD_RECOVERY_WINDOW_SAMPLES && !has_backlog);
            if can_update {
                expected_level = target;
            }

            let report = controller.observe(&hotness, &host);
            prop_assert_eq!(report.policy_version, OVERLOAD_POLICY_VERSION);
            prop_assert_eq!(report.level, expected_level);
            prop_assert_eq!(controller.level(), expected_level);
            prop_assert_eq!(report.actions, expected_level.actions());
            prop_assert_eq!(controller.actions(), expected_level.actions());
            prop_assert_eq!(report.hotness_samples, samples);
            prop_assert_eq!(controller.report_ref(), &report);
            prop_assert_eq!(controller.report(), report.clone());

            if can_update {
                let has_backlog_sig = report
                    .signals
                    .iter()
                    .any(|s| matches!(s, OverloadSignal::HostOutboundBacklog));
                prop_assert_eq!(has_backlog_sig, has_backlog);
            }
        }
    }

    #[test]
    fn session_queue_metrics_conservation_and_high_water(
        ops in prop::collection::vec(arb_queue_op(), 1..=64),
    ) {
        let queue = SessionQueueMetrics::default();
        let mut inflight = Vec::new();
        let mut inflight_bytes = Vec::new();
        let mut total_enqueued: u64 = 0;
        let mut delivered_frames: u64 = 0;
        let mut delivered_bytes: u64 = 0;
        let mut coalesced_frames: u64 = 0;
        let mut refused_frames: u64 = 0;
        let mut expected_max_bytes: u64 = 0;

        for op in ops {
            match op {
                QueueOp::Enqueue(bytes) => {
                    inflight.push(queue.enqueue(bytes));
                    inflight_bytes.push(bytes);
                    total_enqueued += 1;
                    let cur: u64 = inflight_bytes.iter().copied().sum();
                    if cur > expected_max_bytes {
                        expected_max_bytes = cur;
                    }
                }
                QueueOp::Deliver => {
                    if let (Some(ticket), Some(bytes)) = (inflight.pop(), inflight_bytes.pop()) {
                        queue.deliver(ticket);
                        delivered_frames += 1;
                        delivered_bytes += bytes;
                    }
                }
                QueueOp::Coalesce => {
                    if let (Some(ticket), Some(_bytes)) = (inflight.pop(), inflight_bytes.pop()) {
                        queue.coalesce(ticket);
                        coalesced_frames += 1;
                    }
                }
                QueueOp::Refuse => {
                    if let (Some(ticket), Some(_bytes)) = (inflight.pop(), inflight_bytes.pop()) {
                        queue.refuse(ticket);
                        refused_frames += 1;
                    }
                }
            }
        }

        let snap = queue.snapshot();
        let expected_queued_bytes: u64 = inflight_bytes.iter().copied().sum();
        let expected_queued_frames = inflight.len() as u64;

        prop_assert_eq!(snap.queued_frames, expected_queued_frames);
        prop_assert_eq!(snap.queued_bytes, expected_queued_bytes);
        prop_assert_eq!(snap.max_queued_bytes, expected_max_bytes);
        prop_assert!(snap.max_queued_bytes >= snap.queued_bytes);
        prop_assert_eq!(snap.delivered_frames, delivered_frames);
        prop_assert_eq!(snap.delivered_bytes, delivered_bytes);
        prop_assert_eq!(snap.coalesced_frames, coalesced_frames);
        prop_assert_eq!(snap.refused_frames, refused_frames);
        prop_assert_eq!(
            snap.delivered_frames + snap.coalesced_frames + snap.refused_frames + snap.queued_frames,
            total_enqueued
        );
    }

    #[test]
    fn world_metrics_counters_histograms_and_locality_conservation(
        cmd_latencies_us in prop::collection::vec(0_u64..=200_000, 0..=24),
        refusals in 0_u64..=16,
        append_latencies_us in prop::collection::vec(0_u64..=100_000, 0..=16),
        checkpoint_us in prop::collection::vec(0_u64..=100_000, 0..=8),
        frame_chunks in prop::collection::vec(0_u64..=4096, 0..=16),
        queue_depths in prop::collection::vec(0_u64..=512, 1..=16),
        regions in prop::collection::vec("[a-z]{1,4}", 0..=40),
        sessions in 0_u64..=64,
        participants in 0_u64..=64,
    ) {
        let metrics = WorldMetrics::default();

        for &us in &cmd_latencies_us {
            metrics.record_command(Duration::from_micros(us));
        }
        for _ in 0..refusals {
            metrics.record_refused_command();
        }
        for &us in &append_latencies_us {
            metrics.record_journal_append(Duration::from_micros(us));
        }
        for &us in &checkpoint_us {
            metrics.record_checkpoint(Duration::from_micros(us));
        }
        for &b in &frame_chunks {
            metrics.add_frame_bytes(b);
        }
        for &d in &queue_depths {
            metrics.record_queue_depth(d);
        }
        for r in &regions {
            metrics.record_write_locality(r);
        }

        let snap = metrics.snapshot_with_participants(sessions, participants);
        prop_assert_eq!(snap.commands_total, cmd_latencies_us.len() as u64);
        prop_assert_eq!(snap.commands_refused_total, refusals);
        prop_assert_eq!(snap.journal_appends_total, append_latencies_us.len() as u64);
        prop_assert_eq!(snap.checkpoints_total, checkpoint_us.len() as u64);
        prop_assert_eq!(snap.frame_bytes_total, frame_chunks.iter().copied().sum::<u64>());
        prop_assert_eq!(snap.sessions, sessions);
        prop_assert_eq!(snap.participants, participants);

        let expected_last_depth = queue_depths.last().copied().unwrap_or(0);
        let expected_max_depth = queue_depths.iter().copied().max().unwrap_or(0);
        prop_assert_eq!(snap.actor_queue_depth, expected_last_depth);
        prop_assert_eq!(snap.actor_queue_depth_max, expected_max_depth);
        prop_assert!(snap.actor_queue_depth_max >= snap.actor_queue_depth);

        if cmd_latencies_us.is_empty() {
            prop_assert_eq!(snap.command_latency.p50_us(), None);
            prop_assert_eq!(snap.command_latency.p95_us(), None);
            prop_assert_eq!(snap.command_latency.p99_us(), None);
        } else {
            let p50 = snap.command_latency.p50_us().unwrap_or(0);
            let p95 = snap.command_latency.p95_us().unwrap_or(0);
            let p99 = snap.command_latency.p99_us().unwrap_or(0);
            prop_assert!(p50 <= p95);
            prop_assert!(p95 <= p99);
        }

        let accounted_writes: u64 = snap
            .write_locality
            .regions
            .iter()
            .map(|entry| entry.writes)
            .sum();
        prop_assert_eq!(
            accounted_writes + snap.write_locality.overflow_writes,
            snap.write_locality.total_writes
        );
        prop_assert_eq!(snap.write_locality.total_writes, regions.len() as u64);
    }

    #[test]
    fn host_capacity_snapshot_aggregate_additivity_and_maxima(
        world_inputs in prop::collection::vec(
            (
                0_u64..=1000,
                0_u64..=100,
                0_u64..=10_000,
                0_u64..=500,
                0_u64..=5_000,
                0_u64..=5_000,
                0_u64..=10_000,
                0_u64..=10_000,
                0_u64..=50,
            ),
            0..=8,
        )
    ) {
        let worlds: Vec<MetricsSnapshot> = world_inputs
            .iter()
            .map(
                |&(
                    appends,
                    sessions,
                    frame_bytes,
                    queued_frames,
                    queued_bytes,
                    oldest_age,
                    limit_bytes,
                    charged_bytes,
                    refusals,
                )| MetricsSnapshot {
                    journal_appends_total: appends,
                    sessions,
                    frame_bytes_total: frame_bytes,
                    outbound: OutboundSnapshot {
                        queued_frames,
                        queued_bytes,
                        oldest_queued_age_ms: oldest_age,
                        ..OutboundSnapshot::default()
                    },
                    memory_budget: MemoryBudgetSnapshot {
                        limit_bytes,
                        charged_bytes,
                        high_water_bytes: charged_bytes,
                        refusals,
                    },
                    ..MetricsSnapshot::default()
                },
            )
            .collect();

        let agg = HostCapacitySnapshot::aggregate(&worlds);
        prop_assert_eq!(agg.active_worlds, worlds.len() as u64);
        prop_assert_eq!(
            agg.durable_appends_total,
            worlds.iter().map(|w| w.journal_appends_total).sum::<u64>()
        );
        prop_assert_eq!(
            agg.sessions,
            worlds.iter().map(|w| w.sessions).sum::<u64>()
        );
        prop_assert_eq!(
            agg.delivered_frame_bytes,
            worlds.iter().map(|w| w.frame_bytes_total).sum::<u64>()
        );
        prop_assert_eq!(
            agg.outbound.queued_frames,
            worlds.iter().map(|w| w.outbound.queued_frames).sum::<u64>()
        );
        prop_assert_eq!(
            agg.outbound.queued_bytes,
            worlds.iter().map(|w| w.outbound.queued_bytes).sum::<u64>()
        );
        prop_assert_eq!(
            agg.memory_budget_limit_bytes,
            worlds.iter().map(|w| w.memory_budget.limit_bytes).sum::<u64>()
        );
        prop_assert_eq!(
            agg.memory_charged_bytes,
            worlds.iter().map(|w| w.memory_budget.charged_bytes).sum::<u64>()
        );
        prop_assert_eq!(
            agg.memory_budget_refusals,
            worlds.iter().map(|w| w.memory_budget.refusals).sum::<u64>()
        );
    }

    #[test]
    fn hex_encode_length_alphabet_and_injectivity(
        a in prop::collection::vec(any::<u8>(), 0..=256),
        b in prop::collection::vec(any::<u8>(), 0..=256),
    ) {
        let ha = hex_encode(&a);
        let hb = hex_encode(&b);
        prop_assert_eq!(ha.len(), 2 * a.len());
        prop_assert!(ha.bytes().all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c)));
        prop_assert_eq!(a == b, ha == hb);
    }

    #[test]
    fn publish_records_watch_deduplication_and_sequence_update(
        updates in prop::collection::vec(
            (
                1_u64..=1000,
                prop::collection::btree_map("[a-z]{1,6}", any::<i32>(), 0..=6),
            ),
            1..=16,
        )
    ) {
        let (tx, mut rx) = watch::channel((0_u64, Arc::new(Records::new())));
        let mut last_seq = 0_u64;
        let mut last_records = Records::new();

        for (seq, raw_map) in updates {
            let mut records: Records = BTreeMap::new();
            for (k, v) in raw_map {
                records.insert(k, serde_json::json!(v));
            }
            let changed_expected = records != last_records;
            publish_records(&tx, seq, records.clone());

            let has_changed = rx.has_changed().unwrap_or(false);
            prop_assert_eq!(has_changed, changed_expected);

            if changed_expected {
                last_seq = seq;
                last_records = records;
            }
            let observed = rx.borrow_and_update().clone();
            prop_assert_eq!(observed.0, last_seq);
            prop_assert_eq!(observed.1.as_ref(), &last_records);
        }
    }
}
