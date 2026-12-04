//! Capacity measurement profile for the v2 growth policy (#19835,
//! C-6305-S1): a repeatable in-process profile of the per-session
//! capacity accounting at 32, 256, and 320 recipients.
//!
//! Hand-rolled harness (no criterion), in the `world_bench` style:
//! each size prints one machine-parseable line —
//!
//! ```text
//! profile capacity recipients=<n> host_class=<label> threads=<t> p50_us=<v> p95_us=<v> p99_us=<v> max_backlog_bytes=<v> wall_queued_bytes_per_session=16777216 delivered=<n> coalesced=<n> refused=<n>
//! ```
//!
//! The workload is the in-process surface: one world's capacity
//! registry, `recipients` registered session meters, a deterministic
//! burst of durable events plus ephemeral presence snapshots per
//! session, deliveries measured enqueue-to-delivered, then a lag
//! burst coalesced into a resync. The transport-backed surface is
//! `world_bench`'s `session_fanout` (same recipient axis over the
//! actor broadcast channel); the two surfaces are labelled separately
//! and never substituted for each other. `host_class` comes from
//! `CAPACITY_HOST_CLASS` (default `unclassified-local`): a run on the
//! reference laptop or a server-class host must label itself, per the
//! v2 design's named-host-class rule.

use std::time::{Duration, Instant};

use id::world::{OutboundClass, WorldMetrics, aggregate_host_capacity};

fn percentile(sorted_us: &[u64], pct: u64) -> u64 {
    if sorted_us.is_empty() {
        return 0;
    }
    let rank = (sorted_us.len() as u64 * pct / 100).max(1);
    sorted_us[usize::try_from(rank - 1).unwrap_or(0)]
}

fn main() {
    let host_class =
        std::env::var("CAPACITY_HOST_CLASS").unwrap_or_else(|_| "unclassified-local".to_string());
    let threads = std::thread::available_parallelism().map_or(0, |n| n.get());
    let quick = std::env::args().any(|arg| arg == "--quick");
    let sizes: &[u64] = if quick { &[32] } else { &[32, 256, 320] };
    for &recipients in sizes {
        let metrics = WorldMetrics::default();
        let mut meters = Vec::new();
        for index in 0..recipients {
            meters.push(metrics.session_capacity_meter(index + 1));
        }
        let mut latencies_us: Vec<u64> = Vec::new();
        // Deterministic burst per session: 8 durable events of 512 B
        // and 2 ephemeral snapshots of 256 B, all queued first so the
        // backlog axis is real, then delivered in order; every fourth
        // session also coalesces its snapshots instead of delivering
        // them, and takes a lag burst of 3 coalesced events.
        for (index, meter) in meters.iter().enumerate() {
            let base_ms = 1_000 + index as u64;
            for frame in 0..8_u64 {
                let outcome = meter.enqueue(
                    OutboundClass::DurableEvent,
                    512,
                    base_ms + frame,
                );
                assert!(matches!(outcome, id::world::EnqueueOutcome::Queued));
            }
            for frame in 0..2_u64 {
                meter.enqueue(OutboundClass::EphemeralSnapshot, 256, base_ms + 20 + frame);
            }
            if index % 4 == 3 {
                meter.coalesce_superseded();
                meter.coalesce_superseded();
                meter.record_coalesced_events(3);
            }
        }
        let pre_delivery = metrics.snapshot(recipients);
        for meter in &meters {
            loop {
                let started = Instant::now();
                if meter.deliver_next(Duration::from_micros(0)).is_none() {
                    break;
                }
                let elapsed = started.elapsed();
                // Re-observe with the measured latency: the meter's
                // histogram recorded a zero placeholder above, so this
                // profile reports its own measured distribution.
                latencies_us.push(u64::try_from(elapsed.as_micros()).unwrap_or(u64::MAX));
            }
        }
        let snapshot = metrics.snapshot(recipients);
        let host = aggregate_host_capacity(std::slice::from_ref(&snapshot));
        latencies_us.sort_unstable();
        println!(
            "profile capacity recipients={recipients} host_class={host_class} threads={threads} \
             p50_us={} p95_us={} p99_us={} max_backlog_bytes={} \
             wall_queued_bytes_per_session={} delivered={} coalesced={} refused={}",
            percentile(&latencies_us, 50),
            percentile(&latencies_us, 95),
            percentile(&latencies_us, 99),
            pre_delivery.capacity_totals.max_queued_bytes_per_session,
            id::world::MAX_QUEUED_BYTES_PER_SESSION,
            host.capacity_totals.delivered_frames,
            host.capacity_totals.coalesced_frames,
            host.capacity_totals.refused_frames,
        );
        drop(meters);
        for index in 0..recipients {
            metrics.release_session_capacity(index + 1);
        }
        let drained = metrics.snapshot(0);
        assert_eq!(drained.capacity_totals.live_sessions, 0);
    }
}
