//! Integration tests for WorldMetrics histograms, outbound tickets, write locality, and host aggregation (Refs #553).

use std::sync::Arc;
use std::time::Duration;

use id_worlds::world::{
    HostCapacitySnapshot, MetricsSnapshot, SessionQueueMetrics, WorldMetrics,
};

#[test]
fn world_metrics_records_counters_histograms_queue_depth_and_serde_round_trips()
-> Result<(), serde_json::Error> {
    let metrics = WorldMetrics::default();
    let cloned = metrics.clone();

    metrics.record_command(Duration::from_micros(100));
    cloned.record_command(Duration::from_micros(1_000));
    metrics.record_refused_command();
    metrics.record_journal_append(Duration::from_micros(500));
    metrics.record_checkpoint(Duration::from_millis(25));
    metrics.add_frame_bytes(4_096);
    metrics.record_queue_depth(7);
    metrics.record_queue_depth(3);

    let snap = metrics.snapshot_with_participants(4, 2);
    assert_eq!(snap.commands_total, 2);
    assert_eq!(snap.commands_refused_total, 1);
    assert_eq!(snap.command_latency.count, 2);
    assert_eq!(snap.command_latency.sum_us, 1_100);
    assert!(snap.command_latency.p50_us().is_some());
    assert!(snap.command_latency.p95_us().is_some());
    assert!(snap.command_latency.p99_us().is_some());
    assert_eq!(snap.journal_appends_total, 1);
    assert_eq!(snap.journal_append_latency.count, 1);
    assert_eq!(snap.checkpoints_total, 1);
    assert_eq!(snap.checkpoint_duration.count, 1);
    assert_eq!(snap.frame_bytes_total, 4_096);
    assert_eq!(snap.actor_queue_depth, 3);
    assert_eq!(snap.actor_queue_depth_max, 7);
    assert_eq!(snap.sessions, 4);
    assert_eq!(snap.participants, 2);

    let json = serde_json::to_string(&snap)?;
    let decoded: MetricsSnapshot = serde_json::from_str(&json)?;
    assert_eq!(decoded, snap);
    Ok(())
}

#[test]
fn empty_histogram_reports_none_quantiles_and_overflow_reports_u64_max() {
    let metrics = WorldMetrics::default();
    let empty = metrics.snapshot(0);
    assert_eq!(empty.command_latency.p50_us(), None);
    assert_eq!(empty.command_latency.p95_us(), None);
    assert_eq!(empty.command_latency.p99_us(), None);

    metrics.record_command(Duration::from_secs(30));
    let overflow = metrics.snapshot(1);
    assert_eq!(overflow.command_latency.p95_us(), Some(u64::MAX));
    assert_eq!(overflow.command_latency.p99_us(), Some(u64::MAX));
}

#[test]
fn write_locality_sorts_most_active_first_and_tracks_overflow_past_sixteen_slots() {
    let metrics = WorldMetrics::default();
    for _ in 0..5 {
        metrics.record_write_locality("region-hot");
    }
    for _ in 0..2 {
        metrics.record_write_locality("region-warm");
    }
    for idx in 0..16 {
        metrics.record_write_locality(&format!("region-extra-{idx}"));
    }

    let snap = metrics.snapshot(1);
    assert_eq!(snap.write_locality.regions.len(), 16);
    assert_eq!(snap.write_locality.regions[0].writes, 5);
    assert_eq!(snap.write_locality.regions[1].writes, 2);
    assert_eq!(snap.write_locality.overflow_writes, 2);
    assert_eq!(snap.write_locality.total_writes, 23);
}

#[test]
fn session_queue_metrics_tickets_and_host_capacity_aggregation() {
    let world_a = WorldMetrics::default();
    let world_b = WorldMetrics::default();

    let sess_a = Arc::new(SessionQueueMetrics::default());
    world_a.register_session_outbound(&sess_a);

    let t1 = sess_a.enqueue(1_000);
    let t2 = sess_a.enqueue(500);
    let t3 = sess_a.enqueue(250);
    sess_a.deliver(t1);
    sess_a.coalesce(t2);
    sess_a.refuse(t3);

    let out_a = sess_a.snapshot();
    assert_eq!(out_a.queued_frames, 0);
    assert_eq!(out_a.queued_bytes, 0);
    assert_eq!(out_a.max_queued_bytes, 1_750);
    assert_eq!(out_a.delivered_frames, 1);
    assert_eq!(out_a.delivered_bytes, 1_000);
    assert_eq!(out_a.coalesced_frames, 1);
    assert_eq!(out_a.refused_frames, 1);

    let world_out = world_a.outbound_metrics();
    let wt = world_out.enqueue(2_000);
    world_out.deliver(wt);

    world_a.record_journal_append(Duration::from_micros(200));
    world_a.add_frame_bytes(1_000);
    world_b.record_journal_append(Duration::from_micros(400));
    world_b.add_frame_bytes(2_500);

    let snap_a = world_a.snapshot(2);
    let snap_b = world_b.snapshot(3);
    let host = HostCapacitySnapshot::aggregate(&[snap_a, snap_b]);

    assert_eq!(host.active_worlds, 2);
    assert_eq!(host.durable_appends_total, 2);
    assert_eq!(host.durable_append_latency.count, 2);
    assert_eq!(host.sessions, 5);
    assert_eq!(host.delivered_frame_bytes, 3_500);
    assert_eq!(host.outbound.delivered_frames, 1);
    assert_eq!(host.outbound.delivered_bytes, 2_000);
    assert_eq!(host.outbound_sessions_count, 1);
}
