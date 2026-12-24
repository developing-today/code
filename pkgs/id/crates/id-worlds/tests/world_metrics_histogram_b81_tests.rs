#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::time::Duration;

use id_worlds::world::{HostCapacitySnapshot, WorldMetrics};

#[test]
fn world_metrics_records_commands_latencies_and_aggregates_capacity() {
    let m1 = WorldMetrics::default();
    m1.record_command(Duration::from_micros(250));
    m1.record_command(Duration::from_micros(750));
    m1.record_refused_command();
    m1.record_journal_append(Duration::from_micros(120));
    m1.record_checkpoint(Duration::from_millis(2));
    m1.add_frame_bytes(512);
    m1.record_queue_depth(4);
    m1.record_write_locality("us-east");

    let snap1 = m1.snapshot_with_participants(2, 3);
    assert_eq!(snap1.commands_total, 2);
    assert_eq!(snap1.commands_refused_total, 1);
    assert_eq!(snap1.frame_bytes_total, 512);
    assert_eq!(snap1.sessions, 2);
    assert_eq!(snap1.participants, 3);
    assert!(snap1.command_latency.p95_us() >= snap1.command_latency.p50_us());

    let host = HostCapacitySnapshot::aggregate(&[snap1]);
    assert_eq!(host.active_worlds, 1);
    assert_eq!(host.sessions, 2);
}
