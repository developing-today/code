//! Property-based invariant tests for `world::metrics` and `world::util`
//! (Wave 19 audit, Refs #20785).

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use id_worlds::world::{
    EventPage, HostCapacitySnapshot, MemoryBudgetSnapshot, SessionQueueMetrics, WorldMetrics,
    hex_encode, publish_records,
};
use proptest::prelude::*;
use tokio::sync::watch;

proptest! {
    #[test]
    fn session_queue_metrics_accounting_conserves_frames_and_bytes(
        delivered_sizes in prop::collection::vec(1u64..4096, 0..16),
        refused_sizes in prop::collection::vec(1u64..4096, 0..8),
        coalesced_sizes in prop::collection::vec(1u64..4096, 0..8),
    ) {
        let q = SessionQueueMetrics::default();
        let mut expected_delivered_bytes = 0u64;

        for sz in &delivered_sizes {
            let t = q.enqueue(*sz);
            q.deliver(t);
            expected_delivered_bytes = expected_delivered_bytes.saturating_add(*sz);
        }
        for sz in &refused_sizes {
            let t = q.enqueue(*sz);
            q.refuse(t);
        }
        for sz in &coalesced_sizes {
            let t = q.enqueue(*sz);
            q.coalesce(t);
        }

        let snap = q.snapshot();
        prop_assert_eq!(snap.queued_frames, 0);
        prop_assert_eq!(snap.queued_bytes, 0);
        prop_assert_eq!(snap.oldest_queued_age_ms, 0);
        prop_assert_eq!(
            snap.delivered_frames,
            u64::try_from(delivered_sizes.len()).unwrap_or(u64::MAX)
        );
        prop_assert_eq!(snap.delivered_bytes, expected_delivered_bytes);
        prop_assert_eq!(
            snap.refused_frames,
            u64::try_from(refused_sizes.len()).unwrap_or(u64::MAX)
        );
        prop_assert_eq!(
            snap.coalesced_frames,
            u64::try_from(coalesced_sizes.len()).unwrap_or(u64::MAX)
        );
    }

    #[test]
    fn world_metrics_counters_histograms_and_memory_budget_roundtrip(
        cmd_latencies_us in prop::collection::vec(0u64..100_000, 1..20),
        refused_cmds in 0usize..12,
        frame_bytes in prop::collection::vec(0u64..8192, 0..12),
        queue_depths in prop::collection::vec(0u64..512, 1..12),
        limit_bytes in 1024u64..1_000_000,
        charged_bytes in 0u64..1_000_000,
        refusals in 0u64..100,
        sessions in 0u64..64,
        participants in 0u64..64,
    ) {
        let metrics = WorldMetrics::default();
        for us in &cmd_latencies_us {
            metrics.record_command(Duration::from_micros(*us));
        }
        for _ in 0..refused_cmds {
            metrics.record_refused_command();
        }
        let mut expected_frame_bytes = 0u64;
        for b in &frame_bytes {
            metrics.add_frame_bytes(*b);
            expected_frame_bytes = expected_frame_bytes.saturating_add(*b);
        }
        let mut max_depth = 0u64;
        for d in &queue_depths {
            metrics.record_queue_depth(*d);
            if *d > max_depth {
                max_depth = *d;
            }
        }
        let budget = MemoryBudgetSnapshot {
            limit_bytes,
            charged_bytes,
            high_water_bytes: charged_bytes,
            refusals,
        };
        metrics.record_memory_budget(&budget);

        let snap = metrics.snapshot_with_participants(sessions, participants);
        prop_assert_eq!(
            snap.commands_total,
            u64::try_from(cmd_latencies_us.len()).unwrap_or(u64::MAX)
        );
        prop_assert_eq!(
            snap.commands_refused_total,
            u64::try_from(refused_cmds).unwrap_or(u64::MAX)
        );
        prop_assert_eq!(snap.frame_bytes_total, expected_frame_bytes);
        prop_assert_eq!(snap.actor_queue_depth_max, max_depth);
        prop_assert_eq!(snap.sessions, sessions);
        prop_assert_eq!(snap.participants, participants);
        prop_assert_eq!(snap.memory_budget.limit_bytes, limit_bytes);
        prop_assert_eq!(snap.memory_budget.charged_bytes, charged_bytes);
        prop_assert_eq!(snap.memory_budget.refusals, refusals);

        // Histogram percentile monotonicity: p50 <= p95 <= p99.
        if let (Some(p50), Some(p95), Some(p99)) = (
            snap.command_latency.p50_us(),
            snap.command_latency.p95_us(),
            snap.command_latency.p99_us(),
        ) {
            prop_assert!(p50 <= p95);
            prop_assert!(p95 <= p99);
        }
    }

    #[test]
    fn world_metrics_write_locality_conserves_total_writes(
        regions in prop::collection::vec("[a-z]{2}-[0-9]{1,2}", 1..40),
    ) {
        let metrics = WorldMetrics::default();
        for r in &regions {
            metrics.record_write_locality(r);
        }
        let snap = metrics.snapshot(1);
        let expected_total = u64::try_from(regions.len()).unwrap_or(u64::MAX);
        prop_assert_eq!(snap.write_locality.total_writes, expected_total);

        let accounted: u64 = snap
            .write_locality
            .regions
            .iter()
            .map(|rw| rw.writes)
            .fold(snap.write_locality.overflow_writes, u64::saturating_add);
        prop_assert_eq!(accounted, expected_total);
    }

    #[test]
    fn host_capacity_snapshot_aggregate_sums_worlds_linearly(
        world_specs in prop::collection::vec((0u64..100, 0u64..10_000, 0u64..50, 0u64..5000), 0..6),
    ) {
        let mut snapshots = Vec::new();
        let mut expected_sessions = 0u64;
        let mut expected_bytes = 0u64;
        let mut expected_appends = 0u64;
        let mut expected_charged = 0u64;

        for (sessions, frame_bytes, appends, charged) in &world_specs {
            let m = WorldMetrics::default();
            m.add_frame_bytes(*frame_bytes);
            for _ in 0..*appends {
                m.record_journal_append(Duration::from_micros(25));
            }
            m.record_memory_budget(&MemoryBudgetSnapshot {
                limit_bytes: 100_000,
                charged_bytes: *charged,
                high_water_bytes: *charged,
                refusals: 0,
            });
            snapshots.push(m.snapshot(*sessions));

            expected_sessions = expected_sessions.saturating_add(*sessions);
            expected_bytes = expected_bytes.saturating_add(*frame_bytes);
            expected_appends = expected_appends.saturating_add(*appends);
            expected_charged = expected_charged.saturating_add(*charged);
        }

        let host = HostCapacitySnapshot::aggregate(&snapshots);
        prop_assert_eq!(
            host.active_worlds,
            u64::try_from(world_specs.len()).unwrap_or(u64::MAX)
        );
        prop_assert_eq!(host.sessions, expected_sessions);
        prop_assert_eq!(host.delivered_frame_bytes, expected_bytes);
        prop_assert_eq!(host.durable_appends_total, expected_appends);
        prop_assert_eq!(host.memory_charged_bytes, expected_charged);
    }

    #[test]
    fn util_hex_encode_produces_exact_lowercase_double_length_hex(
        bytes in prop::collection::vec(any::<u8>(), 0..128),
    ) {
        let encoded = hex_encode(&bytes);
        prop_assert_eq!(encoded.len(), bytes.len().saturating_mul(2));
        prop_assert!(encoded.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')));
    }

    #[test]
    fn util_publish_records_only_notifies_on_change_and_event_page_preserves_fields(
        seq1 in 1u64..10_000,
        seq2 in 1u64..10_000,
        key in "[a-z]{3,8}",
        v1 in any::<i64>(),
        v2 in any::<i64>(),
        oldest in 0u64..5_000,
        needs_snap in any::<bool>(),
    ) {
        let (tx, mut rx) = watch::channel((0u64, Arc::new(BTreeMap::new())));
        let mut r1 = BTreeMap::new();
        r1.insert(key.clone(), serde_json::json!(v1));
        publish_records(&tx, seq1, r1.clone());
        prop_assert!(rx.has_changed().unwrap_or(false));
        let borrowed = rx.borrow_and_update();
        prop_assert_eq!(borrowed.0, seq1);
        prop_assert_eq!(borrowed.1.as_ref(), &r1);
        drop(borrowed);

        // Publishing identical records must not trigger a watch change.
        publish_records(&tx, seq2, r1.clone());
        prop_assert!(!rx.has_changed().unwrap_or(true));

        if v1 != v2 {
            let mut r2 = BTreeMap::new();
            r2.insert(key, serde_json::json!(v2));
            publish_records(&tx, seq2, r2.clone());
            prop_assert!(rx.has_changed().unwrap_or(false));
            let latest = rx.borrow_and_update();
            prop_assert_eq!(latest.0, seq2);
            prop_assert_eq!(latest.1.as_ref(), &r2);
        }

        let page = EventPage {
            current_sequence: seq1,
            oldest_retained_sequence: oldest,
            needs_snapshot: needs_snap,
            events: Vec::new(),
        };
        prop_assert_eq!(page.current_sequence, seq1);
        prop_assert_eq!(page.oldest_retained_sequence, oldest);
        prop_assert_eq!(page.needs_snapshot, needs_snap);
        prop_assert!(page.events.is_empty());
    }
}
