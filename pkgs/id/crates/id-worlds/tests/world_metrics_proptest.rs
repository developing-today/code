//! Property-based tests for [`id_worlds::world`] metrics and capacity
//! aggregation (`src/world/metrics.rs`).
//!
//! Covers histogram percentile monotonicity, `SessionQueueMetrics` enqueue /
//! deliver / refuse / coalesce conservation laws, `WorldMetrics` counters and
//! write-locality totals, memory budget snapshots, and `HostCapacitySnapshot`
//! multi-world aggregation invariants.

use std::sync::Arc;
use std::time::Duration;

use id_worlds::world::{
    HostCapacitySnapshot, MemoryBudgetSnapshot, SessionQueueMetrics, WorldMetrics,
};
use proptest::prelude::*;

proptest! {
    #[test]
    fn histogram_percentiles_are_monotonic_and_empty_is_none(
        latencies_us in prop::collection::vec(0_u64..5_000_000_u64, 0..32),
    ) {
        let metrics = WorldMetrics::default();
        for &us in &latencies_us {
            metrics.record_command(Duration::from_micros(us));
        }
        let snap = metrics.snapshot(1);
        let hist = &snap.command_latency;
        let expected_count = u64::try_from(latencies_us.len())
            .map_err(|e| TestCaseError::fail(format!("len conversion: {e}")))?;
        prop_assert_eq!(hist.count, expected_count);
        prop_assert_eq!(snap.commands_total, expected_count);

        if latencies_us.is_empty() {
            prop_assert_eq!(hist.p50_us(), None);
            prop_assert_eq!(hist.p95_us(), None);
            prop_assert_eq!(hist.p99_us(), None);
        } else {
            let p50 = hist.p50_us().ok_or_else(|| TestCaseError::fail("missing p50"))?;
            let p95 = hist.p95_us().ok_or_else(|| TestCaseError::fail("missing p95"))?;
            let p99 = hist.p99_us().ok_or_else(|| TestCaseError::fail("missing p99"))?;
            prop_assert!(p50 <= p95);
            prop_assert!(p95 <= p99);
        }
    }

    #[test]
    fn session_queue_metrics_conserves_frames_bytes_and_high_water(
        ops in prop::collection::vec((1_u64..4096_u64, 0_u8..3_u8), 1..24),
    ) {
        let queue = SessionQueueMetrics::default();
        let mut tickets = Vec::with_capacity(ops.len());
        let mut total_enqueued_bytes: u64 = 0;

        for &(bytes, _) in &ops {
            tickets.push(queue.enqueue(bytes));
            total_enqueued_bytes = total_enqueued_bytes.saturating_add(bytes);
        }

        let mid = queue.snapshot();
        prop_assert_eq!(
            mid.queued_frames,
            u64::try_from(ops.len()).unwrap_or(0)
        );
        prop_assert_eq!(mid.queued_bytes, total_enqueued_bytes);
        prop_assert_eq!(mid.max_queued_bytes, total_enqueued_bytes);

        let mut delivered_frames: u64 = 0;
        let mut delivered_bytes: u64 = 0;
        let mut refused_frames: u64 = 0;
        let mut coalesced_frames: u64 = 0;

        for (ticket, &(bytes, outcome)) in tickets.into_iter().zip(ops.iter()) {
            match outcome {
                0 => {
                    queue.deliver(ticket);
                    delivered_frames = delivered_frames.saturating_add(1);
                    delivered_bytes = delivered_bytes.saturating_add(bytes);
                }
                1 => {
                    queue.refuse(ticket);
                    refused_frames = refused_frames.saturating_add(1);
                }
                _ => {
                    queue.coalesce(ticket);
                    coalesced_frames = coalesced_frames.saturating_add(1);
                }
            }
        }

        let end = queue.snapshot();
        prop_assert_eq!(end.queued_frames, 0);
        prop_assert_eq!(end.queued_bytes, 0);
        prop_assert_eq!(end.max_queued_bytes, total_enqueued_bytes);
        prop_assert_eq!(end.delivered_frames, delivered_frames);
        prop_assert_eq!(end.delivered_bytes, delivered_bytes);
        prop_assert_eq!(end.refused_frames, refused_frames);
        prop_assert_eq!(end.coalesced_frames, coalesced_frames);
        prop_assert_eq!(
            end.delivered_frames + end.refused_frames + end.coalesced_frames,
            u64::try_from(ops.len()).unwrap_or(0)
        );
    }

    #[test]
    fn world_metrics_tracks_commands_journal_checkpoints_and_queue_depth(
        cmd_count in 0usize..12usize,
        refused_count in 0usize..12usize,
        append_count in 0usize..10usize,
        checkpoint_count in 0usize..6usize,
        frame_bytes in prop::collection::vec(0_u64..65_536_u64, 0..12),
        depths in prop::collection::vec(0_u64..1024_u64, 1..12),
        sessions in 0_u64..64_u64,
        participants in 0_u64..64_u64,
    ) {
        let metrics = WorldMetrics::default();
        for _ in 0..cmd_count {
            metrics.record_command(Duration::from_micros(50));
        }
        for _ in 0..refused_count {
            metrics.record_refused_command();
        }
        for _ in 0..append_count {
            metrics.record_journal_append(Duration::from_micros(120));
        }
        for _ in 0..checkpoint_count {
            metrics.record_checkpoint(Duration::from_millis(2));
        }
        let mut expected_bytes: u64 = 0;
        for &b in &frame_bytes {
            metrics.add_frame_bytes(b);
            expected_bytes = expected_bytes.saturating_add(b);
        }
        for &d in &depths {
            metrics.record_queue_depth(d);
        }

        let snap = metrics.snapshot_with_participants(sessions, participants);
        prop_assert_eq!(snap.commands_total, u64::try_from(cmd_count).unwrap_or(0));
        prop_assert_eq!(snap.commands_refused_total, u64::try_from(refused_count).unwrap_or(0));
        prop_assert_eq!(snap.journal_appends_total, u64::try_from(append_count).unwrap_or(0));
        prop_assert_eq!(snap.checkpoints_total, u64::try_from(checkpoint_count).unwrap_or(0));
        prop_assert_eq!(snap.frame_bytes_total, expected_bytes);
        prop_assert_eq!(snap.sessions, sessions);
        prop_assert_eq!(snap.participants, participants);
        let expected_last_depth = depths.last().copied().unwrap_or(0);
        let expected_max_depth = depths.iter().copied().max().unwrap_or(0);
        prop_assert_eq!(snap.actor_queue_depth, expected_last_depth);
        prop_assert_eq!(snap.actor_queue_depth_max, expected_max_depth);
    }

    #[test]
    fn world_metrics_write_locality_conserves_total_writes(
        regions in prop::collection::vec("[a-z]{1,6}", 1..40),
    ) {
        let metrics = WorldMetrics::default();
        for region in &regions {
            metrics.record_write_locality(region);
        }
        let snap = metrics.snapshot(1);
        let wl = &snap.write_locality;
        let expected_total = u64::try_from(regions.len()).unwrap_or(0);
        prop_assert_eq!(wl.total_writes, expected_total);

        let sum_tracked: u64 = wl.regions.iter().map(|r| r.writes).sum();
        prop_assert_eq!(sum_tracked.saturating_add(wl.overflow_writes), wl.total_writes);
    }

    #[test]
    fn world_metrics_memory_budget_and_host_capacity_aggregation(
        w1_sessions in 0_u64..20_u64,
        w2_sessions in 0_u64..20_u64,
        w1_appends in 0usize..8usize,
        w2_appends in 0usize..8usize,
        w1_charged in 0_u64..100_000_u64,
        w2_charged in 0_u64..100_000_u64,
        w1_refusals in 0_u64..50_u64,
        w2_refusals in 0_u64..50_u64,
        w1_bytes in 1_u64..2048_u64,
        w2_bytes in 1_u64..2048_u64,
    ) {
        let m1 = WorldMetrics::default();
        let m2 = WorldMetrics::default();

        for _ in 0..w1_appends {
            m1.record_journal_append(Duration::from_micros(100));
        }
        for _ in 0..w2_appends {
            m2.record_journal_append(Duration::from_micros(250));
        }
        m1.record_memory_budget(&MemoryBudgetSnapshot {
            limit_bytes: 200_000,
            charged_bytes: w1_charged,
            high_water_bytes: w1_charged,
            refusals: w1_refusals,
        });
        m2.record_memory_budget(&MemoryBudgetSnapshot {
            limit_bytes: 300_000,
            charged_bytes: w2_charged,
            high_water_bytes: w2_charged,
            refusals: w2_refusals,
        });

        let sq1 = Arc::new(SessionQueueMetrics::default());
        let t1 = sq1.enqueue(w1_bytes);
        m1.register_session_outbound(&sq1);
        let sq2 = Arc::new(SessionQueueMetrics::default());
        let t2 = sq2.enqueue(w2_bytes);
        m2.register_session_outbound(&sq2);

        let s1 = m1.snapshot(w1_sessions);
        let s2 = m2.snapshot(w2_sessions);
        let agg = HostCapacitySnapshot::aggregate(&[s1, s2]);

        prop_assert_eq!(agg.active_worlds, 2);
        prop_assert_eq!(agg.sessions, w1_sessions.saturating_add(w2_sessions));
        prop_assert_eq!(
            agg.durable_appends_total,
            u64::try_from(w1_appends + w2_appends).unwrap_or(0)
        );
        prop_assert_eq!(agg.memory_budget_limit_bytes, 500_000);
        prop_assert_eq!(agg.memory_charged_bytes, w1_charged.saturating_add(w2_charged));
        prop_assert_eq!(agg.memory_budget_refusals, w1_refusals.saturating_add(w2_refusals));
        prop_assert_eq!(agg.max_session_queued_bytes, w1_bytes.max(w2_bytes));

        sq1.deliver(t1);
        sq2.deliver(t2);
    }
}
