//! One shared payload per committed event for the session driver. The
//! existing owned broadcast remains available to host integrations.
use std::sync::{Arc, OnceLock};

use tokio::sync::broadcast;

use super::WorldEvent;

#[derive(Debug)]
pub(crate) struct LiveEvent {
    pub(crate) event: WorldEvent,
    /// Filled by the session encoder only after participant projection.
    pub(crate) encoded: OnceLock<Option<Box<str>>>,
}

impl LiveEvent {
    pub(crate) fn new(event: WorldEvent) -> Self {
        Self {
            event,
            encoded: OnceLock::new(),
        }
    }
}

/// Many worlds have no viewers, and most use only one API. Allocate
/// each ring on first subscription, shared across all handle clones.
#[derive(Default, Debug)]
struct Feeds {
    owned: OnceLock<broadcast::Sender<WorldEvent>>,
    live: OnceLock<broadcast::Sender<Arc<LiveEvent>>>,
}

#[derive(Clone, Default, Debug)]
pub(super) struct EventFanout(Arc<Feeds>);

impl EventFanout {
    const CAPACITY: usize = 256;

    pub(super) fn new() -> Self {
        Self::default()
    }

    pub(super) fn subscribe(&self) -> broadcast::Receiver<WorldEvent> {
        self.0
            .owned
            .get_or_init(|| broadcast::channel(Self::CAPACITY).0)
            .subscribe()
    }

    pub(super) fn subscribe_live(&self) -> broadcast::Receiver<Arc<LiveEvent>> {
        self.0
            .live
            .get_or_init(|| broadcast::channel(Self::CAPACITY).0)
            .subscribe()
    }

    /// Ring capacity configured for each lazily allocated broadcast feed.
    #[allow(dead_code)]
    #[must_use]
    pub(super) const fn capacity() -> usize {
        Self::CAPACITY
    }

    /// Active subscriber count on the owned `WorldEvent` broadcast ring
    /// without allocating the ring if no owned subscriber has joined yet.
    #[allow(dead_code)]
    #[must_use]
    pub(super) fn owned_receiver_count(&self) -> usize {
        self.0
            .owned
            .get()
            .map_or(0, broadcast::Sender::receiver_count)
    }

    /// Active subscriber count on the shared `LiveEvent` broadcast ring
    /// without allocating the ring if no live subscriber has joined yet.
    #[allow(dead_code)]
    #[must_use]
    pub(super) fn live_receiver_count(&self) -> usize {
        self.0
            .live
            .get()
            .map_or(0, broadcast::Sender::receiver_count)
    }

    /// Combined active subscriber count across both owned and live feeds.
    #[allow(dead_code)]
    #[must_use]
    pub(super) fn total_receiver_count(&self) -> usize {
        self.owned_receiver_count() + self.live_receiver_count()
    }

    /// Whether at least one receiver is currently attached to either feed.
    #[allow(dead_code)]
    #[must_use]
    pub(super) fn has_subscribers(&self) -> bool {
        self.total_receiver_count() > 0
    }

    /// Whether the `(owned, live)` broadcast rings have been lazily allocated.
    #[allow(dead_code)]
    #[must_use]
    pub(super) fn rings_allocated(&self) -> (bool, bool) {
        (self.0.owned.get().is_some(), self.0.live.get().is_some())
    }

    /// Send from the single world actor. A session subscribes before
    /// asking that same actor for its snapshot, closing the join race.
    pub(super) fn send(&self, event: WorldEvent) -> usize {
        let owned = self.0.owned.get();
        let Some(live) = self.0.live.get().filter(|tx| tx.receiver_count() > 0) else {
            return owned.map_or(0, |tx| tx.send(event).unwrap_or(0));
        };
        let recipients = owned
            .filter(|tx| tx.receiver_count() > 0)
            .map_or(0, |tx| tx.send(event.clone()).unwrap_or(0));
        recipients + live.send(Arc::new(LiveEvent::new(event))).unwrap_or(0)
    }
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;
    use crate::world::WorldEventKind;

    #[test]
    fn idle_world_allocates_no_ring_and_live_only_skips_the_owned_ring() {
        let actor = EventFanout::new();
        let handle = actor.clone();
        let event = WorldEvent {
            sequence: 1,
            participant_id: 1,
            kind: WorldEventKind::Chat("hello".to_owned()),
        };
        assert_eq!(actor.send(event.clone()), 0);
        assert!(actor.0.owned.get().is_none());
        assert!(actor.0.live.get().is_none());
        let mut live = handle.subscribe_live();
        assert_eq!(actor.send(event.clone()), 1);
        assert!(actor.0.owned.get().is_none());
        assert_eq!(live.try_recv().ok().map(|v| v.event.clone()), Some(event));
    }

    #[test]
    fn observability_helpers_reflect_lazy_rings_and_subscriber_counts() {
        let fanout = EventFanout::new();
        assert_eq!(EventFanout::capacity(), 256);
        assert_eq!(fanout.rings_allocated(), (false, false));
        assert_eq!(fanout.owned_receiver_count(), 0);
        assert_eq!(fanout.live_receiver_count(), 0);
        assert_eq!(fanout.total_receiver_count(), 0);
        assert!(!fanout.has_subscribers());

        let live_rx = fanout.subscribe_live();
        assert_eq!(fanout.rings_allocated(), (false, true));
        assert_eq!(fanout.owned_receiver_count(), 0);
        assert_eq!(fanout.live_receiver_count(), 1);
        assert_eq!(fanout.total_receiver_count(), 1);
        assert!(fanout.has_subscribers());

        let owned_rx = fanout.subscribe();
        assert_eq!(fanout.rings_allocated(), (true, true));
        assert_eq!(fanout.owned_receiver_count(), 1);
        assert_eq!(fanout.live_receiver_count(), 1);
        assert_eq!(fanout.total_receiver_count(), 2);

        drop(live_rx);
        drop(owned_rx);
        assert_eq!(fanout.total_receiver_count(), 0);
        assert!(!fanout.has_subscribers());
        assert_eq!(fanout.rings_allocated(), (true, true));
    }

    proptest! {
        // The existing owned receiver is the oracle for the new feed.
        #[test]
        fn live_and_owned_receivers_agree_on_order_lag_and_closure(
            count in 1_u64..520,
            body in ".{0,24}",
        ) {
            let fanout = EventFanout::new();
            let mut owned = fanout.subscribe();
            let mut live = fanout.subscribe_live();
            for sequence in 1..=count {
                let event = WorldEvent {
                    sequence,
                    participant_id: 1,
                    kind: WorldEventKind::Chat(body.clone()),
                };
                prop_assert_eq!(fanout.send(event), 2);
            }
            drop(fanout);
            if count > 256 {
                let missed = broadcast::error::TryRecvError::Lagged(count - 256);
                prop_assert_eq!(owned.try_recv().err(), Some(missed.clone()));
                prop_assert_eq!(live.try_recv().err(), Some(missed));
            }
            for sequence in count.saturating_sub(256) + 1..=count {
                let expected = owned.try_recv()?;
                let shown = live.try_recv()?;
                prop_assert_eq!(shown.event.sequence, sequence);
                prop_assert_eq!(&shown.event, &expected);
            }
            let closed = broadcast::error::TryRecvError::Closed;
            prop_assert_eq!(owned.try_recv().err(), Some(closed.clone()));
            prop_assert_eq!(live.try_recv().err(), Some(closed));
        }
    }
}
