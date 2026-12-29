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
        recipients.saturating_add(live.send(Arc::new(LiveEvent::new(event))).unwrap_or(0))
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

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod proptest_invariants {
    use proptest::prelude::*;

    use super::*;
    use crate::world::WorldEventKind;

    fn chat_event(sequence: u64, body: &str) -> WorldEvent {
        WorldEvent {
            sequence,
            participant_id: 1,
            kind: WorldEventKind::Chat(body.to_owned()),
        }
    }

    proptest! {
        #[test]
        fn lazy_allocation_keeps_unused_rings_unallocated(
            n_sends in 0usize..16,
            owned_only in any::<bool>(),
            body in "[a-z0-9 ]{0,24}",
        ) {
            let fanout = EventFanout::new();
            for seq in 1..=(n_sends as u64) {
                prop_assert_eq!(fanout.send(chat_event(seq, &body)), 0);
                prop_assert!(fanout.0.owned.get().is_none());
                prop_assert!(fanout.0.live.get().is_none());
            }

            if owned_only {
                let mut rx = fanout.subscribe();
                prop_assert!(fanout.0.owned.get().is_some());
                prop_assert!(fanout.0.live.get().is_none());
                prop_assert_eq!(fanout.send(chat_event(100, &body)), 1);
                prop_assert!(fanout.0.live.get().is_none());
                let got = rx.try_recv().expect("owned subscriber receives event");
                prop_assert_eq!(got.sequence, 100);
            } else {
                let mut rx = fanout.subscribe_live();
                prop_assert!(fanout.0.live.get().is_some());
                prop_assert!(fanout.0.owned.get().is_none());
                prop_assert_eq!(fanout.send(chat_event(100, &body)), 1);
                prop_assert!(fanout.0.owned.get().is_none());
                let got = rx.try_recv().expect("live subscriber receives event");
                prop_assert_eq!(got.event.sequence, 100);
            }
        }

        #[test]
        fn multi_subscriber_counts_ptr_sharing_and_drops_stay_exact(
            n_owned in 0usize..6,
            n_live in 0usize..6,
            drop_owned in 0usize..6,
            drop_live in 0usize..6,
            seq in 1u64..10_000,
            body in "[a-z0-9 ]{0,24}",
        ) {
            let fanout = EventFanout::new();
            let mut owned_rxs: Vec<_> = (0..n_owned)
                .map(|_| fanout.clone().subscribe())
                .collect();
            let mut live_rxs: Vec<_> = (0..n_live)
                .map(|_| fanout.clone().subscribe_live())
                .collect();

            let ev1 = chat_event(seq, &body);
            prop_assert_eq!(fanout.send(ev1.clone()), n_owned + n_live);

            for rx in &mut owned_rxs {
                let got = rx.try_recv().expect("owned rx receives ev1");
                prop_assert_eq!(got, ev1.clone());
            }
            let mut first_live: Option<Arc<LiveEvent>> = None;
            for rx in &mut live_rxs {
                let got = rx.try_recv().expect("live rx receives ev1");
                prop_assert_eq!(&got.event, &ev1);
                if let Some(ref first) = first_live {
                    prop_assert!(Arc::ptr_eq(first, &got));
                } else {
                    first_live = Some(got);
                }
            }

            let d_owned = drop_owned.min(n_owned);
            let d_live = drop_live.min(n_live);
            owned_rxs.truncate(n_owned - d_owned);
            live_rxs.truncate(n_live - d_live);

            let ev2 = chat_event(seq.saturating_add(1), &body);
            prop_assert_eq!(
                fanout.send(ev2.clone()),
                (n_owned - d_owned) + (n_live - d_live)
            );
            for rx in &mut owned_rxs {
                let got = rx.try_recv().expect("remaining owned rx receives ev2");
                prop_assert_eq!(got, ev2.clone());
            }
            for rx in &mut live_rxs {
                let got = rx.try_recv().expect("remaining live rx receives ev2");
                prop_assert_eq!(&got.event, &ev2);
            }
        }

        #[test]
        fn live_event_encoded_oncelock_preserves_first_write_across_shared_clones(
            first in proptest::option::of("[a-z0-9]{0,16}"),
            second in proptest::option::of("[a-z0-9]{0,16}"),
        ) {
            let fanout = EventFanout::new();
            let mut rx1 = fanout.subscribe_live();
            let mut rx2 = fanout.subscribe_live();
            prop_assert_eq!(fanout.send(chat_event(1, "msg")), 2);

            let ev1 = rx1.try_recv().expect("rx1 receives");
            let ev2 = rx2.try_recv().expect("rx2 receives");
            prop_assert!(Arc::ptr_eq(&ev1, &ev2));

            let v1 = ev1
                .encoded
                .get_or_init(|| first.clone().map(String::into_boxed_str))
                .as_deref();
            let v2 = ev2
                .encoded
                .get_or_init(|| second.clone().map(String::into_boxed_str))
                .as_deref();
            prop_assert_eq!(v1, first.as_deref());
            prop_assert_eq!(v2, first.as_deref());
        }
    }
}
