//! Property-based and boundary audit tests for `id_worlds::world::metrics`.
//!
//! Audited source: `pkgs/id/crates/id-worlds/src/world/metrics.rs`
//! Run telemetry: model=Gemini (generic only), UTC=2026-12-30T01:43:51Z,
//! America/Chicago=2026-12-29T19:43:51-06:00.
//!
//! Covers `HostCapacitySnapshot::aggregate` saturation and permutation
//! invariance, `HistogramSnapshot` overflow-sentinel quantiles and
//! schema-mismatch merge semantics, `WorldMetrics::record_write_locality`
//! 16-slot overflow conservation and hex hash formatting, refused-command
//! isolation, 8-sample retained hotness ring cap, weak session-outbound
//! registry pruning / 1024-session overflow cap, and `SessionQueueMetrics`
//! terminal-outcome accounting.

use std::sync::Arc;
use std::time::Duration;

use id_worlds::world::{
    HistogramSnapshot, HostCapacitySnapshot, MemoryBudgetSnapshot, MetricsSnapshot,
    OutboundSnapshot, SessionQueueMetrics, WorldMetrics,
};
use proptest::prelude::*;

fn arb_matching_histogram() -> impl Strategy<Value = HistogramSnapshot> {
    (
        0u64..10_000,
        0u64..10_000,
        0u64..10_000,
        0u64..10_000,
        any::<u64>(),
    )
        .prop_map(|(b0, b1, b2, b3, sum_us)| HistogramSnapshot {
            count: b0.saturating_add(b1).saturating_add(b2).saturating_add(b3),
            sum_us,
            bucket_bounds_us: vec![100, 1_000, 10_000],
            buckets: vec![b0, b1, b2, b3],
        })
}

fn arb_outbound_snapshot() -> impl Strategy<Value = OutboundSnapshot> {
    (
        any::<u64>(),
        any::<u64>(),
        any::<u64>(),
        any::<u64>(),
        any::<u64>(),
        any::<u64>(),
        any::<u64>(),
        any::<u64>(),
        arb_matching_histogram(),
    )
        .prop_map(
            |(
                queued_frames,
                queued_bytes,
                max_queued_bytes,
                oldest_queued_age_ms,
                delivered_frames,
                delivered_bytes,
                coalesced_frames,
                refused_frames,
                send_latency,
            )| OutboundSnapshot {
                queued_frames,
                queued_bytes,
                max_queued_bytes,
                oldest_queued_age_ms,
                delivered_frames,
                delivered_bytes,
                coalesced_frames,
                refused_frames,
                send_latency,
            },
        )
}

fn arb_world_snapshot() -> impl Strategy<Value = MetricsSnapshot> {
    (
        any::<u64>(),
        arb_matching_histogram(),
        any::<u64>(),
        any::<u64>(),
        (any::<u64>(), any::<u64>(), any::<u64>(), any::<u64>()),
        arb_outbound_snapshot(),
        prop::collection::vec(arb_outbound_snapshot(), 0..=3),
        any::<u64>(),
    )
        .prop_map(
            |(
                journal_appends_total,
                journal_append_latency,
                sessions,
                frame_bytes_total,
                (limit_bytes, charged_bytes, high_water_bytes, refusals),
                outbound,
                outbound_sessions,
                outbound_sessions_overflow,
            )| {
                let mut snap = MetricsSnapshot::default();
                snap.journal_appends_total = journal_appends_total;
                snap.journal_append_latency = journal_append_latency;
                snap.sessions = sessions;
                snap.frame_bytes_total = frame_bytes_total;
                snap.memory_budget = MemoryBudgetSnapshot {
                    limit_bytes,
                    charged_bytes,
                    high_water_bytes,
                    refusals,
                };
                snap.outbound = outbound;
                snap.outbound_sessions = outbound_sessions;
                snap.outbound_sessions_overflow = outbound_sessions_overflow;
                snap
            },
        )
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// `HostCapacitySnapshot::aggregate` uses saturating addition and maxima
    /// across the full `u64` domain, is permutation-invariant when all worlds
    /// share matching histogram bucket bounds, and round-trips cleanly via JSON.
    #[test]
    fn host_capacity_aggregate_saturates_and_is_order_invariant_for_matching_histograms(
        worlds in prop::collection::vec(arb_world_snapshot(), 1..=4),
    ) {
        let forward = HostCapacitySnapshot::aggregate(&worlds);
        let mut reversed_worlds = worlds.clone();
        reversed_worlds.reverse();
        let reversed = HostCapacitySnapshot::aggregate(&reversed_worlds);

        prop_assert_eq!(&forward, &reversed);
        prop_assert_eq!(
            forward.active_worlds,
            u64::try_from(worlds.len()).unwrap_or(u64::MAX)
        );

        let expected_limit = worlds
            .iter()
            .fold(0u64, |acc, w| acc.saturating_add(w.memory_budget.limit_bytes));
        let expected_charged = worlds
            .iter()
            .fold(0u64, |acc, w| acc.saturating_add(w.memory_budget.charged_bytes));
        let expected_refusals = worlds
            .iter()
            .fold(0u64, |acc, w| acc.saturating_add(w.memory_budget.refusals));
        let expected_sessions = worlds
            .iter()
            .fold(0u64, |acc, w| acc.saturating_add(w.sessions));
        let expected_max_sess_bytes = worlds
            .iter()
            .flat_map(|w| w.outbound_sessions.iter())
            .map(|s| s.max_queued_bytes)
            .max()
            .unwrap_or(0);
        let expected_oldest_sess_age = worlds
            .iter()
            .flat_map(|w| w.outbound_sessions.iter())
            .map(|s| s.oldest_queued_age_ms)
            .max()
            .unwrap_or(0);

        prop_assert_eq!(forward.memory_budget_limit_bytes, expected_limit);
        prop_assert_eq!(forward.memory_charged_bytes, expected_charged);
        prop_assert_eq!(forward.memory_budget_refusals, expected_refusals);
        prop_assert_eq!(forward.sessions, expected_sessions);
        prop_assert_eq!(forward.max_session_queued_bytes, expected_max_sess_bytes);
        prop_assert_eq!(forward.oldest_session_queued_age_ms, expected_oldest_sess_age);

        let encoded = serde_json::to_string(&forward)
            .map_err(|err| TestCaseError::fail(format!("serialize HostCapacitySnapshot: {err}")))?;
        let decoded: HostCapacitySnapshot = serde_json::from_str(&encoded)
            .map_err(|err| TestCaseError::fail(format!("deserialize HostCapacitySnapshot: {err}")))?;
        prop_assert_eq!(decoded, forward);
    }

    /// `HistogramSnapshot` quantiles remain monotonic (`p50 <= p95 <= p99`),
    /// return `Some(u64::MAX)` when observations fall into the overflow bucket
    /// or `buckets` sum is smaller than `count`, and `HostCapacitySnapshot::aggregate`
    /// skips mismatched-schema histograms while still summing `journal_appends_total`.
    #[test]
    fn histogram_quantile_overflow_sentinel_and_schema_mismatch_merge(
        count in 1u64..10_000,
        low_bucket in 0u64..10_000,
        appends_a in 1u64..1_000,
        appends_b in 1u64..1_000,
    ) {
        let hist = HistogramSnapshot {
            count,
            sum_us: count.saturating_mul(500),
            bucket_bounds_us: vec![100, 1_000],
            buckets: vec![low_bucket.min(count), 0, count.saturating_sub(low_bucket.min(count))],
        };
        let p50 = hist.p50_us();
        let p95 = hist.p95_us();
        let p99 = hist.p99_us();
        prop_assert!(p50.is_some() && p95.is_some() && p99.is_some());
        prop_assert!(p50 <= p95 && p95 <= p99);

        // A histogram with count > sum(buckets) falls through to Some(u64::MAX).
        let short = HistogramSnapshot {
            count,
            sum_us: 0,
            bucket_bounds_us: vec![100],
            buckets: vec![0, 0],
        };
        prop_assert_eq!(short.p50_us(), Some(u64::MAX));
        prop_assert_eq!(short.p95_us(), Some(u64::MAX));
        prop_assert_eq!(short.p99_us(), Some(u64::MAX));

        // Schema mismatch during aggregate: world B has different bucket_bounds_us.
        let mut world_a = MetricsSnapshot::default();
        world_a.journal_appends_total = appends_a;
        world_a.journal_append_latency = HistogramSnapshot {
            count: appends_a,
            sum_us: appends_a.saturating_mul(100),
            bucket_bounds_us: vec![100, 1_000],
            buckets: vec![appends_a, 0, 0],
        };

        let mut world_b = MetricsSnapshot::default();
        world_b.journal_appends_total = appends_b;
        world_b.journal_append_latency = HistogramSnapshot {
            count: appends_b,
            sum_us: appends_b.saturating_mul(500),
            bucket_bounds_us: vec![50, 500, 5_000],
            buckets: vec![0, appends_b, 0, 0],
        };

        let agg = HostCapacitySnapshot::aggregate(&[world_a, world_b]);
        prop_assert_eq!(agg.durable_appends_total, appends_a.saturating_add(appends_b));
        prop_assert_eq!(agg.durable_append_latency.count, appends_a);
        prop_assert_eq!(agg.durable_append_latency.bucket_bounds_us, vec![100, 1_000]);
    }

    /// `WorldMetrics::record_write_locality` caps tracked regions at 16 slots,
    /// routes additional distinct regions to `overflow_writes`, conserves
    /// `sum(regions.writes) + overflow_writes == total_writes`, sorts regions
    /// descending by write count, and emits 16-char lowercase non-zero hex hashes.
    #[test]
    fn write_locality_enforces_16_slot_bound_overflow_conservation_and_hex_hashes(
        counts in prop::collection::vec(1u64..=5, 17..=36),
    ) {
        let metrics = WorldMetrics::default();
        let mut expected_total = 0u64;
        for (idx, &n) in counts.iter().enumerate() {
            let name = format!("region-audit-194351-{idx}");
            for _ in 0..n {
                metrics.record_write_locality(&name);
                expected_total = expected_total.saturating_add(1);
            }
        }

        let snap = metrics.snapshot(0);
        let loc = &snap.write_locality;
        prop_assert!(loc.regions.len() <= 16);
        prop_assert_eq!(loc.total_writes, expected_total);

        let region_sum: u64 = loc.regions.iter().map(|r| r.writes).sum();
        prop_assert_eq!(region_sum.saturating_add(loc.overflow_writes), loc.total_writes);
        if loc.regions.len() == 16 {
            prop_assert!(loc.overflow_writes > 0);
        }

        for pair in loc.regions.windows(2) {
            prop_assert!(pair[0].writes >= pair[1].writes);
        }
        for region in &loc.regions {
            prop_assert_eq!(region.region_hash.len(), 16);
            prop_assert_ne!(region.region_hash.as_str(), "0000000000000000");
            prop_assert!(
                region
                    .region_hash
                    .bytes()
                    .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
            );
        }
    }

    /// `record_refused_command` increments only `commands_refused_total` without
    /// altering `commands_total` or `command_latency`, while repeated snapshots
    /// cap `hotness.samples` at `HOTNESS_WINDOW` (8).
    #[test]
    fn refused_commands_stay_isolated_and_hotness_ring_caps_at_8_samples(
        handled in 0usize..15,
        refused in 0usize..20,
        snap_calls in 1usize..14,
        sessions in 0u64..500,
        participants in 0u64..500,
    ) {
        let metrics = WorldMetrics::default();
        for _ in 0..handled {
            metrics.record_command(Duration::from_micros(50));
        }
        for _ in 0..refused {
            metrics.record_refused_command();
        }

        let mut last = MetricsSnapshot::default();
        for _ in 0..snap_calls {
            last = metrics.snapshot_with_participants(sessions, participants);
        }

        let handled_u64 = u64::try_from(handled).unwrap_or(u64::MAX);
        let refused_u64 = u64::try_from(refused).unwrap_or(u64::MAX);
        prop_assert_eq!(last.commands_total, handled_u64);
        prop_assert_eq!(last.command_latency.count, handled_u64);
        prop_assert_eq!(last.commands_refused_total, refused_u64);
        prop_assert_eq!(last.sessions, sessions);
        prop_assert_eq!(last.participants, participants);
        prop_assert_eq!(last.hotness.samples, snap_calls.min(8));
    }
}

#[test]
fn weak_session_outbound_prunes_dropped_and_caps_at_1024() -> Result<(), Box<dyn std::error::Error>>
{
    let metrics = WorldMetrics::default();
    let live = Arc::new(SessionQueueMetrics::default());
    let dropped = Arc::new(SessionQueueMetrics::default());
    metrics.register_session_outbound(&live);
    metrics.register_session_outbound(&dropped);
    drop(dropped);

    let snap = metrics.snapshot(1);
    assert_eq!(snap.outbound_sessions.len(), 1);
    assert_eq!(snap.outbound_sessions_overflow, 0);

    let capped = WorldMetrics::default();
    let mut guards = Vec::with_capacity(1026);
    for _ in 0..1026 {
        let s = Arc::new(SessionQueueMetrics::default());
        capped.register_session_outbound(&s);
        guards.push(s);
    }

    let capped_snap = capped.snapshot(1026);
    assert_eq!(capped_snap.outbound_sessions.len(), 1024);
    assert_eq!(capped_snap.outbound_sessions_overflow, 2);

    let encoded = serde_json::to_string(&snap)?;
    let decoded: MetricsSnapshot = serde_json::from_str(&encoded)?;
    assert_eq!(decoded, snap);
    drop(guards);
    Ok(())
}

#[test]
fn session_queue_metrics_deliver_refuse_coalesce_and_zero_age_when_drained() {
    let world = WorldMetrics::default();
    let outbound = world.outbound_metrics();

    let t1 = outbound.enqueue(100);
    let t2 = outbound.enqueue(200);
    let t3 = outbound.enqueue(300);

    let mid = outbound.snapshot();
    assert_eq!(mid.queued_frames, 3);
    assert_eq!(mid.queued_bytes, 600);
    assert_eq!(mid.max_queued_bytes, 600);

    outbound.deliver(t1);
    outbound.refuse(t2);
    outbound.coalesce(t3);

    let done = outbound.snapshot();
    assert_eq!(done.queued_frames, 0);
    assert_eq!(done.queued_bytes, 0);
    assert_eq!(done.oldest_queued_age_ms, 0);
    assert_eq!(done.max_queued_bytes, 600);
    assert_eq!(done.delivered_frames, 1);
    assert_eq!(done.delivered_bytes, 100);
    assert_eq!(done.refused_frames, 1);
    assert_eq!(done.coalesced_frames, 1);
    // deliver() and refuse() observe latency; coalesce() intentionally does not.
    assert_eq!(done.send_latency.count, 2);
}
