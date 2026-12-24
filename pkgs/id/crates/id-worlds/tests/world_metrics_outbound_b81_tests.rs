#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;

use id_worlds::world::{SessionQueueMetrics, WorldMetrics};

#[test]
fn session_queue_metrics_tracks_deliver_refuse_and_coalesce() {
    let world_metrics = WorldMetrics::default();
    let session = Arc::new(SessionQueueMetrics::default());
    world_metrics.register_session_outbound(&session);

    let t1 = session.enqueue(100);
    let t2 = session.enqueue(200);
    let t3 = session.enqueue(50);

    session.deliver(t1);
    session.refuse(t2);
    session.coalesce(t3);

    let snap = session.snapshot();
    assert_eq!(snap.queued_frames, 0);
    assert_eq!(snap.queued_bytes, 0);
    assert_eq!(snap.refused_frames, 1);
    assert_eq!(snap.coalesced_frames, 1);

    let agg = world_metrics.outbound_metrics().snapshot();
    assert_eq!(agg.refused_frames, 1);
    assert_eq!(agg.coalesced_frames, 1);
}
