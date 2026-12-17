//! Receiver-local readings for synthetic peers. These readings do not
//! feed back into the global delivery schedule or loss windows.

use std::collections::BTreeMap;

use super::Observation;

const MAX_OFFSET_PEERS: usize = 128;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ClockError {
    TooManyPeers,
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

    /// Return the local reading, rejecting an unrepresentable time rather
    /// than wrapping or silently clamping it.
    pub fn local_tick(&self, peer: u16, global_tick: u64) -> Result<u64, ClockError> {
        let offset = self.offsets.get(&peer).copied().unwrap_or(0);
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
    use super::*;
    use crate::{Direction, Outcome, Plan};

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
