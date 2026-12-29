#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;

use id_worlds::world::{HostCapacitySnapshot, SessionQueueMetrics, WorldMetrics};

#[test]
fn session_queue_metrics_tracks_deliver_refuse_and_coalesce() {
    let world_metrics = WorldMetrics::default();
    let session = Arc::new(SessionQueueMetrics::default());
    world_metrics.register_session_outbound(&session);

    // The world's own queue and a registered session queue are separate
    // counters (src/world/metrics.rs capacity test): the session snapshot
    // reports the session queue, and the host aggregate's `outbound` sums
    // each world's own queue — registered sessions surface through
    // `outbound_sessions`, not `outbound`. Drive both queues with the same
    // operations, as the production test does.
    let world_queue = world_metrics.outbound_metrics();

    let t1 = session.enqueue(100);
    let t2 = session.enqueue(200);
    let t3 = session.enqueue(50);
    let w1 = world_queue.enqueue(100);
    let w2 = world_queue.enqueue(200);
    let w3 = world_queue.enqueue(50);

    session.deliver(t1);
    session.refuse(t2);
    session.coalesce(t3);
    world_queue.deliver(w1);
    world_queue.refuse(w2);
    world_queue.coalesce(w3);

    let snap = session.snapshot();
    assert_eq!(snap.queued_frames, 0);
    assert_eq!(snap.queued_bytes, 0);
    assert_eq!(snap.refused_frames, 1);
    assert_eq!(snap.coalesced_frames, 1);

    let agg = HostCapacitySnapshot::aggregate(&[world_metrics.snapshot(1)]);
    assert_eq!(agg.outbound.refused_frames, 1);
    assert_eq!(agg.outbound.coalesced_frames, 1);
}
