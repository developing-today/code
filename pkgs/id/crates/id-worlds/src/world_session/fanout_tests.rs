//! Concurrent live delivery against direct wire serialization as the oracle.
#![allow(clippy::unwrap_used)]

use std::sync::Arc;

use super::*;
use crate::world::{
    LiveEvent, SessionQueueMetrics, WorldCore, WorldEvent, WorldEventKind, WorldLimits,
};

struct Probe {
    expected: Arc<str>,
    address: Option<usize>,
    owned: usize,
    stall: bool,
    queue: Arc<SessionQueueMetrics>,
}

impl Probe {
    fn new(expected: Arc<str>) -> Self {
        Self {
            expected,
            address: None,
            owned: 0,
            stall: false,
            queue: Arc::default(),
        }
    }
}

impl SessionIo for Probe {
    async fn recv(&mut self) -> Inbound {
        Inbound::Closed
    }

    async fn send(&mut self, frame: String) -> bool {
        self.owned += 1;
        frame == self.expected.as_ref()
    }

    async fn send_shared(&mut self, frame: &str) -> bool {
        self.address = Some(frame.as_ptr() as usize);
        if self.stall {
            return std::future::pending().await;
        }
        frame == self.expected.as_ref()
    }

    fn outbound_metrics(&self) -> Option<Arc<SessionQueueMetrics>> {
        Some(Arc::clone(&self.queue))
    }
}

fn wire(event: &WorldEvent) -> Arc<str> {
    serde_json::to_string(&ServerFrame::Event { event })
        .unwrap()
        .into()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn concurrent_authorized_subscribers_share_one_wire_image() {
    const READERS: usize = 2048;
    let limits = WorldLimits {
        participants: READERS + 1,
        ..WorldLimits::default()
    };
    let world = WorldHandle::spawn(WorldCore::new("lobby", limits).unwrap());
    let mut tokens = Vec::with_capacity(READERS);
    for id in 0..READERS {
        let (_, token) = world
            .issue(format!("peer-{id}"), WorldScopes::GUEST)
            .await
            .unwrap();
        tokens.push(token);
    }
    let (_, writer) = world.issue("sender", WorldScopes::GUEST).await.unwrap();
    let mut owned = world.subscribe();
    let mut witness = world.subscribe_live();
    let meter = WorldMetrics::default();
    let mut tasks = tokio::task::JoinSet::new();
    for token in tokens {
        let mut feed = world.subscribe_live();
        let world = world.clone();
        let meter = meter.clone();
        tasks.spawn(async move {
            let live = feed.recv().await.unwrap();
            let projected = world.project_live(token, live).await.unwrap().unwrap();
            (projected, meter)
        });
    }
    let start = std::time::Instant::now();
    let sent = world.chat(writer, "x".repeat(1536)).await.unwrap();
    let expected = wire(&sent);
    let shared = witness.recv().await.unwrap();
    assert_eq!(owned.recv().await.unwrap(), sent);
    let mut sends = tokio::task::JoinSet::new();
    while let Some(result) = tasks.join_next().await {
        let (projected, meter) = result.unwrap();
        assert!(std::ptr::eq(projected.live(), shared.as_ref()));
        let mut probe = Probe::new(Arc::clone(&expected));
        sends.spawn(async move {
            assert!(send_live(&meter, &mut probe, &projected).await);
            assert_eq!(probe.queue.snapshot().delivered_frames, 1);
            assert_eq!(probe.owned, 0);
            probe.address.unwrap()
        });
    }
    while let Some(result) = sends.join_next().await {
        let address = result.unwrap();
        let encoded = shared.encoded.get().unwrap().as_ref().unwrap();
        assert_eq!(address, encoded.as_ptr() as usize);
    }
    let stats = meter.outbound_metrics().snapshot();
    assert_eq!(stats.delivered_frames, READERS as u64);
    assert_eq!(stats.delivered_bytes, (READERS * expected.len()) as u64);
    println!(
        "FANOUT viewers={READERS} wire_images=1 bytes={} elapsed_us={}",
        stats.delivered_bytes,
        start.elapsed().as_micros()
    );
}

#[tokio::test]
async fn warmed_encoding_never_grants_access_or_exposes_a_redacted_seed() {
    let world = WorldHandle::spawn(WorldCore::new("lobby", WorldLimits::default()).unwrap());
    let (reader, guest) = world.issue("reader", WorldScopes::GUEST).await.unwrap();
    let (_, watcher) = world.issue("watcher", WorldScopes::JOIN).await.unwrap();
    let mut feed = world.subscribe_live();
    let event = world.chat(guest.clone(), "private").await.unwrap();
    let live = feed.recv().await.unwrap();
    let meter = WorldMetrics::default();
    let mut probe = Probe::new(wire(&event));
    let allowed = world
        .project_live(guest.clone(), Arc::clone(&live))
        .await
        .unwrap()
        .unwrap();
    assert!(send_live(&meter, &mut probe, &allowed).await);
    let hidden = world
        .project_live(watcher, Arc::clone(&live))
        .await
        .unwrap();
    assert!(hidden.is_none());
    let install = Arc::new(LiveEvent::new(WorldEvent {
        sequence: 2,
        participant_id: reader.id,
        kind: WorldEventKind::ProgramInstalled {
            module_hash: "module".to_owned(),
            seed: 12345,
            provenance: None,
            trust: None,
        },
    }));
    let redacted = world
        .project_live(guest.clone(), Arc::clone(&install))
        .await
        .unwrap()
        .unwrap();
    assert!(!std::ptr::eq(redacted.live(), install.as_ref()));
    assert!(matches!(
        redacted.live().event.kind,
        WorldEventKind::ProgramInstalled { seed: 0, .. }
    ));
    probe.expected = wire(&redacted.live().event);
    assert!(send_live(&meter, &mut probe, &redacted).await);
    assert!(install.encoded.get().is_none());
    assert!(world.revoke(reader.id).await.unwrap());
    assert!(world.project_live(guest, live).await.is_err());
}

#[tokio::test]
async fn oversized_images_are_not_retained_and_refusals_are_metered() {
    let meter = WorldMetrics::default();
    let event = LiveEvent::new(WorldEvent {
        sequence: 1,
        participant_id: 1,
        kind: WorldEventKind::Chat("x".repeat(20 * 1024)),
    });
    let mut probe = Probe::new(wire(&event.event));
    let world = WorldHandle::spawn(WorldCore::new("lobby", WorldLimits::default()).unwrap());
    let (_, guest) = world.issue("reader", WorldScopes::GUEST).await.unwrap();
    let event = world
        .project_live(guest.clone(), Arc::new(event))
        .await
        .unwrap()
        .unwrap();
    for _ in 0..2 {
        assert!(send_live(&meter, &mut probe, &event).await);
    }
    assert!(matches!(event.live().encoded.get(), Some(None)));
    assert_eq!(probe.owned, 2);
    assert!(probe.address.is_none());
    let small = LiveEvent::new(WorldEvent {
        sequence: 2,
        participant_id: 1,
        kind: WorldEventKind::Chat("refused by probe".to_owned()),
    });
    let small = world
        .project_live(guest, Arc::new(small))
        .await
        .unwrap()
        .unwrap();
    assert!(!send_live(&meter, &mut probe, &small).await);
    assert_eq!(meter.outbound_metrics().snapshot().refused_frames, 1);
    assert_eq!(probe.queue.snapshot().refused_frames, 1);
}

#[tokio::test]
async fn dropping_a_pending_write_releases_session_and_world_bytes_once() {
    let meter = WorldMetrics::default();
    let world = WorldHandle::spawn(WorldCore::new("lobby", WorldLimits::default()).unwrap());
    let (_, guest) = world.issue("reader", WorldScopes::GUEST).await.unwrap();
    let mut feed = world.subscribe_live();
    let event = world.chat(guest.clone(), "frame").await.unwrap();
    let shown = world
        .project_live(guest, feed.recv().await.unwrap())
        .await
        .unwrap()
        .unwrap();
    let mut probe = Probe::new(wire(&event));
    let bytes = probe.expected.len() as u64;
    probe.stall = true;
    let queues = [meter.outbound_metrics(), Arc::clone(&probe.queue)];
    {
        let send = send_live(&meter, &mut probe, &shown);
        let mut send = std::pin::pin!(send);
        assert!(futures_lite::future::poll_once(&mut send).await.is_none());
        for queue in &queues {
            let stats = queue.snapshot();
            assert_eq!(stats.queued_frames, 1);
            assert_eq!(stats.queued_bytes, bytes);
            assert_eq!(stats.refused_frames, 0);
        }
    }
    for queue in &queues {
        let stats = queue.snapshot();
        assert_eq!(stats.queued_frames, 0);
        assert_eq!(stats.queued_bytes, 0);
        assert_eq!(stats.refused_frames, 1);
        assert_eq!(stats.delivered_frames, 0);
    }
    probe.stall = false;
    assert!(send_live(&meter, &mut probe, &shown).await);
    for queue in &queues {
        let stats = queue.snapshot();
        assert_eq!(stats.refused_frames, 1);
        assert_eq!(stats.delivered_frames, 1);
        assert_eq!(stats.delivered_bytes, bytes);
    }
}

#[test]
fn agent_change_reflects_only_the_requested_projected_fields() {
    let mut view = ViewRevisionState::default();
    let event = WorldEvent {
        sequence: 20,
        participant_id: 8,
        kind: WorldEventKind::EntityInput {
            entity_ref: "room".to_owned(),
            input: vec![4, 5, 6],
        },
    };
    view.subscription = Some(ScreenSubscriptionState {
        region: None,
        event_classes: Some(vec!["object_changed".to_owned()]),
    });
    assert!(semantic_event_change(&view, &event).is_none());
    view.agent_profile = true;
    let expected = serde_json::json!({
        "kind": "object_changed",
        "participant_id": 8,
        "entity_ref": "room",
    });
    assert_eq!(semantic_event_change(&view, &event), Some(expected));
    let chat = WorldEvent {
        kind: WorldEventKind::Chat("another class".to_owned()),
        ..event
    };
    assert!(semantic_event_change(&view, &chat).is_none());
}
