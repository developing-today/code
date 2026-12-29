//! Receiver-local readings for synthetic peers. These readings do not
//! feed back into the global delivery schedule or loss windows.
//!
//! Pure native Rust clock-offset simulation module; invokes no Wasm guest ABI
//! exports (see `../roc-world/ABI.md` for Plaza Wasm32 guest ABI v1).

use std::collections::BTreeMap;

use super::Observation;

const MAX_OFFSET_PEERS: usize = 128;
const MAX_OFFSET_CHANGES: usize = 256;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ClockError {
    TooManyPeers,
    TooManyChanges,
    OutOfRange {
        peer: u16,
        global_tick: u64,
        offset: i64,
    },
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ReceiverReading {
    pub event: Observation,
    pub local_tick: u64,
}

#[derive(Default)]
pub struct PeerClocks {
    offsets: BTreeMap<u16, i64>,
    changes: BTreeMap<(u16, u64), i64>,
}

impl PeerClocks {
    /// Set a constant signed offset from global simulation time. A zero
    /// offset restores the default and releases the peer's slot.
    pub fn set_offset(&mut self, peer: u16, offset: i64) -> Result<(), ClockError> {
        if offset == 0 {
            self.offsets.remove(&peer);
        } else {
            if self.offsets.len() == MAX_OFFSET_PEERS && !self.offsets.contains_key(&peer) {
                return Err(ClockError::TooManyPeers);
            }
            self.offsets.insert(peer, offset);
        }
        Ok(())
    }

    /// Change a peer's clock offset beginning at one inclusive global tick.
    /// A zero offset puts that peer back on global time from that tick.
    /// Replacing the same peer and tick does not reserve another slot.
    pub fn schedule_offset(
        &mut self,
        peer: u16,
        starts_at: u64,
        offset: i64,
    ) -> Result<(), ClockError> {
        let key = (peer, starts_at);
        if self.changes.len() == MAX_OFFSET_CHANGES && !self.changes.contains_key(&key) {
            return Err(ClockError::TooManyChanges);
        }
        self.changes.insert(key, offset);
        Ok(())
    }

    /// Remove the change at exactly this peer and tick. Earlier offsets
    /// then remain in effect until the next scheduled change.
    pub fn cancel_offset(&mut self, peer: u16, starts_at: u64) -> bool {
        self.changes.remove(&(peer, starts_at)).is_some()
    }

    /// Return the local reading, rejecting an unrepresentable time rather
    /// than wrapping or silently clamping it.
    pub fn local_tick(&self, peer: u16, global_tick: u64) -> Result<u64, ClockError> {
        let offset = self
            .changes
            .range((peer, 0)..=(peer, global_tick))
            .next_back()
            .map_or_else(
                || self.offsets.get(&peer).copied().unwrap_or(0),
                |(_, &offset)| offset,
            );
        global_tick
            .checked_add_signed(offset)
            .ok_or(ClockError::OutOfRange {
                peer,
                global_tick,
                offset,
            })
    }

    /// Annotate in existing trace order using the receiving peer's clock.
    /// Dropped events retain their outcome; no partial view escapes on error.
    pub fn project(&self, trace: &[Observation]) -> Result<Vec<ReceiverReading>, ClockError> {
        trace
            .iter()
            .copied()
            .map(|event| {
                let local_tick = self.local_tick(event.direction.to, event.arrival)?;
                Ok(ReceiverReading { event, local_tick })
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::super::{Direction, Outcome, Plan};
    use super::*;

    #[test]
    fn canceling_a_scheduled_offset_frees_only_that_slot() {
        let mut clocks = PeerClocks::default();
        clocks.set_offset(1, 4).unwrap();
        clocks.schedule_offset(1, 5, 10).unwrap();
        clocks.schedule_offset(1, 8, 20).unwrap();
        for tick in 0..u64::try_from(MAX_OFFSET_CHANGES - 2).unwrap() {
            clocks.schedule_offset(2, tick, -1).unwrap();
        }
        assert_eq!(
            clocks.schedule_offset(3, 5, 3),
            Err(ClockError::TooManyChanges)
        );
        assert!(!clocks.cancel_offset(1, 6));
        assert_eq!(
            clocks.schedule_offset(3, 5, 3),
            Err(ClockError::TooManyChanges)
        );

        let mut plan = Plan::new(0, 0, 0).unwrap();
        let direction = Direction { from: 2, to: 1 };
        plan.send(5, direction, 1).unwrap();
        plan.send(8, direction, 2).unwrap();
        let trace = plan.trace();
        assert_eq!(clocks.project(&trace).unwrap()[0].local_tick, 15);

        assert!(clocks.cancel_offset(1, 5));
        assert!(!clocks.cancel_offset(1, 5));
        clocks.schedule_offset(3, 5, 3).unwrap();
        assert_eq!(clocks.local_tick(2, 5), Ok(4));
        assert_eq!(clocks.local_tick(3, 5), Ok(8));
        let readings = clocks.project(&trace).unwrap();
        assert_eq!(
            readings[0],
            ReceiverReading {
                event: trace[0],
                local_tick: 9
            }
        );
        assert_eq!(
            readings[1],
            ReceiverReading {
                event: trace[1],
                local_tick: 28
            }
        );
    }

    #[test]
    fn receiver_offsets_annotate_without_reordering_delivery() {
        let a_to_b = Direction { from: 1, to: 2 };
        let b_to_a = Direction { from: 2, to: 1 };
        let mut plan = Plan::new(0, 0, 0).unwrap();
        plan.partition(a_to_b, 9, 10).unwrap();
        plan.send(9, a_to_b, 10).unwrap();
        plan.send(10, b_to_a, 20).unwrap();
        let trace = plan.trace();
        let mut clocks = PeerClocks::default();
        clocks.set_offset(2, 7).unwrap();
        clocks.set_offset(1, -4).unwrap();
        let readings = clocks.project(&trace).unwrap();
        assert_eq!(
            readings,
            vec![
                ReceiverReading {
                    event: trace[0],
                    local_tick: 16
                },
                ReceiverReading {
                    event: trace[1],
                    local_tick: 6
                },
            ]
        );
        assert_eq!(readings[0].event.outcome, Outcome::Partitioned);
        assert_eq!(readings[1].event.outcome, Outcome::Delivered);
    }

    #[test]
    fn negative_and_positive_limits_never_wrap_or_partially_project() {
        let mut clocks = PeerClocks::default();
        clocks.set_offset(1, i64::MIN).unwrap();
        clocks.set_offset(2, 1).unwrap();
        assert_eq!(clocks.local_tick(1, 1_u64 << 63), Ok(0));
        assert_eq!(clocks.local_tick(2, u64::MAX - 1), Ok(u64::MAX));
        assert_eq!(clocks.local_tick(9, u64::MAX), Ok(u64::MAX));
        assert_eq!(
            clocks.local_tick(1, 0),
            Err(ClockError::OutOfRange {
                peer: 1,
                global_tick: 0,
                offset: i64::MIN
            }),
        );
        let mut plan = Plan::new(0, 0, 0).unwrap();
        let a_to_b = Direction { from: 1, to: 2 };
        plan.send(0, a_to_b, 11).unwrap();
        plan.send(u64::MAX, a_to_b, 12).unwrap();
        assert_eq!(
            clocks.project(&plan.trace()),
            Err(ClockError::OutOfRange {
                peer: 2,
                global_tick: u64::MAX,
                offset: 1
            }),
        );
    }

    #[test]
    fn scheduled_clock_changes_use_inclusive_peer_local_boundaries() {
        let to_b = Direction { from: 1, to: 2 };
        let to_a = Direction { from: 2, to: 1 };
        let mut plan = Plan::new(0, 0, 0).unwrap();
        plan.partition(to_b, 10, 11).unwrap();
        for (tick, direction, id) in [(9, to_b, 1), (10, to_b, 2), (10, to_a, 3), (11, to_b, 4)] {
            plan.send(tick, direction, id).unwrap();
        }
        let trace = plan.trace();
        let mut clocks = PeerClocks::default();
        clocks.set_offset(2, 3).unwrap();
        clocks.schedule_offset(2, 11, 0).unwrap();
        clocks.schedule_offset(2, 10, -4).unwrap();
        let result = clocks.project(&trace).unwrap();
        assert_eq!(
            result
                .iter()
                .map(|read| (read.event, read.local_tick))
                .collect::<Vec<_>>(),
            vec![
                (trace[0], 12),
                (trace[1], 6),
                (trace[2], 10),
                (trace[3], 11)
            ],
        );
        assert_eq!(result[1].event.outcome, Outcome::Partitioned);
    }

    #[test]
    fn schedule_capacity_allows_replacing_an_existing_change() {
        let mut clocks = PeerClocks::default();
        for tick in 0..MAX_OFFSET_CHANGES as u64 {
            clocks.schedule_offset(1, tick, 1).unwrap();
        }
        assert_eq!(
            clocks.schedule_offset(2, 5, 1),
            Err(ClockError::TooManyChanges)
        );
        assert_eq!(clocks.local_tick(2, 5), Ok(5));
        clocks.schedule_offset(1, 5, i64::MIN).unwrap();
        assert_eq!(
            clocks.local_tick(1, 5),
            Err(ClockError::OutOfRange {
                peer: 1,
                global_tick: 5,
                offset: i64::MIN,
            })
        );
        assert_eq!(clocks.local_tick(1, 6), Ok(7));
    }

    #[test]
    fn replacing_and_resetting_offsets_have_bounded_slots() {
        let mut clocks = PeerClocks::default();
        for peer in 0..MAX_OFFSET_PEERS as u16 {
            clocks.set_offset(peer, 1).unwrap();
        }
        assert_eq!(clocks.set_offset(999, 1), Err(ClockError::TooManyPeers));
        assert_eq!(clocks.local_tick(999, 5), Ok(5));
        clocks.set_offset(0, 2).unwrap();
        assert_eq!(clocks.local_tick(0, 5), Ok(7));
        clocks.set_offset(0, 0).unwrap();
        clocks.set_offset(999, 8).unwrap();
        assert_eq!(clocks.local_tick(0, 5), Ok(5));
        assert_eq!(clocks.local_tick(999, 5), Ok(13));
    }
}
