//! Hybrid logical clocks with a max-offset quarantine (#22897).
//!
//! An [`Hlc`] timestamp is a physical part (milliseconds) and a logical
//! counter, ordered lexicographically. [`HlcClock`] follows the standard
//! hybrid logical clock rules: a local event takes the larger of the wall
//! clock and the last timestamp, bumping the counter on a tie, and
//! receiving a remote timestamp moves the clock to the larger of the
//! three.
//!
//! The one addition is the bound that keeps a peer with a fast clock from
//! dragging this host into the future. A remote timestamp whose physical
//! part is more than `max_offset_ms` ahead of the local wall clock is
//! refused with [`Drift`] and changes nothing. [`Quarantine`] holds such
//! envelopes and releases them, in timestamp order, once the local wall
//! clock has caught up, so nothing is lost and nothing jumps the clock.

use std::collections::BTreeMap;
use std::fmt;

/// One hybrid logical clock timestamp.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct Hlc {
    /// Wall-clock milliseconds.
    pub physical_ms: u64,
    /// Counter that orders events within one millisecond.
    pub logical: u32,
}

impl Hlc {
    /// The 12-byte big-endian encoding, which sorts like the timestamp.
    #[must_use]
    pub fn to_bytes(self) -> [u8; 12] {
        let mut out = [0; 12];
        out[..8].copy_from_slice(&self.physical_ms.to_be_bytes());
        out[8..].copy_from_slice(&self.logical.to_be_bytes());
        out
    }

    /// Reads [`Hlc::to_bytes`].
    #[must_use]
    pub fn from_bytes(bytes: [u8; 12]) -> Self {
        let mut physical = [0; 8];
        let mut logical = [0; 4];
        physical.copy_from_slice(&bytes[..8]);
        logical.copy_from_slice(&bytes[8..]);
        Self {
            physical_ms: u64::from_be_bytes(physical),
            logical: u32::from_be_bytes(logical),
        }
    }
}

/// A remote timestamp too far ahead of the local wall clock.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Drift {
    /// The remote timestamp.
    pub remote: Hlc,
    /// The local wall clock when it arrived.
    pub local_ms: u64,
    /// How far ahead it is, in milliseconds.
    pub ahead_ms: u64,
    /// The bound it exceeded.
    pub max_offset_ms: u64,
}

impl fmt::Display for Drift {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "remote clock is {} ms ahead of local time, more than the {} ms bound",
            self.ahead_ms, self.max_offset_ms
        )
    }
}

impl std::error::Error for Drift {}

/// Why a clock could not move.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HlcError {
    /// The remote timestamp is too far ahead.
    Drift(Drift),
    /// The logical counter would overflow within one millisecond.
    CounterOverflow,
}

impl fmt::Display for HlcError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Drift(drift) => write!(f, "{drift}"),
            Self::CounterOverflow => write!(f, "hybrid logical clock counter overflow"),
        }
    }
}

impl std::error::Error for HlcError {}

/// One host's hybrid logical clock.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HlcClock {
    last: Hlc,
    max_offset_ms: u64,
}

impl HlcClock {
    /// A clock that refuses remote timestamps more than `max_offset_ms`
    /// ahead of local time.
    #[must_use]
    pub const fn new(max_offset_ms: u64) -> Self {
        Self {
            last: Hlc {
                physical_ms: 0,
                logical: 0,
            },
            max_offset_ms,
        }
    }

    /// The last timestamp this clock issued or accepted.
    #[must_use]
    pub const fn last(&self) -> Hlc {
        self.last
    }

    /// The bound on remote drift.
    #[must_use]
    pub const fn max_offset_ms(&self) -> u64 {
        self.max_offset_ms
    }

    /// The timestamp for a local event at wall clock `now_ms`.
    ///
    /// # Errors
    ///
    /// [`HlcError::CounterOverflow`] after `u32::MAX` events in one
    /// millisecond while the wall clock stands still.
    pub fn now(&mut self, now_ms: u64) -> Result<Hlc, HlcError> {
        let next = if now_ms > self.last.physical_ms {
            Hlc {
                physical_ms: now_ms,
                logical: 0,
            }
        } else {
            Hlc {
                physical_ms: self.last.physical_ms,
                logical: self
                    .last
                    .logical
                    .checked_add(1)
                    .ok_or(HlcError::CounterOverflow)?,
            }
        };
        self.last = next;
        Ok(next)
    }

    /// Whether `remote` is within the bound at wall clock `now_ms`.
    ///
    /// # Errors
    ///
    /// [`Drift`] when it is too far ahead.
    pub const fn check(&self, remote: Hlc, now_ms: u64) -> Result<(), Drift> {
        let ahead_ms = remote.physical_ms.saturating_sub(now_ms);
        if ahead_ms > self.max_offset_ms {
            return Err(Drift {
                remote,
                local_ms: now_ms,
                ahead_ms,
                max_offset_ms: self.max_offset_ms,
            });
        }
        Ok(())
    }

    /// Receive `remote` at wall clock `now_ms`, returning the timestamp of
    /// the receive event. A refused timestamp leaves the clock unchanged.
    ///
    /// # Errors
    ///
    /// [`HlcError::Drift`] when `remote` is too far ahead, or
    /// [`HlcError::CounterOverflow`].
    pub fn observe(&mut self, remote: Hlc, now_ms: u64) -> Result<Hlc, HlcError> {
        self.check(remote, now_ms).map_err(HlcError::Drift)?;
        let physical_ms = now_ms.max(self.last.physical_ms).max(remote.physical_ms);
        let bump = |logical: u32| logical.checked_add(1).ok_or(HlcError::CounterOverflow);
        let logical = match (
            physical_ms == self.last.physical_ms,
            physical_ms == remote.physical_ms,
        ) {
            (true, true) => bump(self.last.logical.max(remote.logical))?,
            (true, false) => bump(self.last.logical)?,
            (false, true) => bump(remote.logical)?,
            (false, false) => 0,
        };
        let next = Hlc {
            physical_ms,
            logical,
        };
        self.last = next;
        Ok(next)
    }
}

/// Envelopes held back for drift, released once local time catches up.
#[derive(Debug, Clone)]
pub struct Quarantine<T> {
    held: BTreeMap<(Hlc, u64), T>,
    next_id: u64,
    capacity: usize,
}

/// What [`Quarantine::hold`] did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Held<T> {
    /// The envelope is held.
    Held,
    /// The quarantine was full; the envelope is handed back, refused.
    Full(T),
}

impl<T> Quarantine<T> {
    /// A quarantine holding at most `capacity` envelopes.
    #[must_use]
    pub const fn new(capacity: usize) -> Self {
        Self {
            held: BTreeMap::new(),
            next_id: 0,
            capacity,
        }
    }

    /// How many envelopes are held.
    #[must_use]
    pub fn len(&self) -> usize {
        self.held.len()
    }

    /// Whether nothing is held.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.held.is_empty()
    }

    /// Hold `envelope`, stamped `remote`, until it is within the bound.
    pub fn hold(&mut self, remote: Hlc, envelope: T) -> Held<T> {
        if self.held.len() >= self.capacity {
            return Held::Full(envelope);
        }
        self.held.insert((remote, self.next_id), envelope);
        self.next_id = self.next_id.wrapping_add(1);
        Held::Held
    }

    /// Release, in timestamp order, every held envelope `clock` would now
    /// accept at `now_ms`, observing each into the clock. An envelope
    /// that cannot be observed yet, including on counter exhaustion,
    /// stays held with all later envelopes to preserve release order.
    pub fn release(&mut self, clock: &mut HlcClock, now_ms: u64) -> Vec<(Hlc, T)> {
        let mut out = Vec::new();
        while let Some(entry) = self.held.first_entry() {
            let remote = entry.key().0;
            if clock.observe(remote, now_ms).is_err() {
                break;
            }
            out.push((remote, entry.remove()));
        }
        out
    }
}

/// Accept `envelope` stamped `remote` at `now_ms`, or quarantine it when
/// it is too far ahead. A full quarantine hands the envelope back as
/// [`Admitted::Refused`].
pub fn admit<T>(
    clock: &mut HlcClock,
    quarantine: &mut Quarantine<T>,
    remote: Hlc,
    envelope: T,
    now_ms: u64,
) -> Admitted<T> {
    match clock.observe(remote, now_ms) {
        Ok(at) => Admitted::Accepted(at, envelope),
        Err(HlcError::Drift(drift)) => match quarantine.hold(remote, envelope) {
            Held::Held => Admitted::Quarantined(drift),
            Held::Full(envelope) => Admitted::Refused(drift, envelope),
        },
        Err(HlcError::CounterOverflow) => Admitted::Overflow(envelope),
    }
}

/// What [`admit`] did with an envelope.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Admitted<T> {
    /// Accepted at this receive timestamp.
    Accepted(Hlc, T),
    /// Too far ahead; held until local time catches up.
    Quarantined(Drift),
    /// Too far ahead and the quarantine is full; handed back.
    Refused(Drift, T),
    /// The clock's counter would overflow; handed back.
    Overflow(T),
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    const fn at(physical_ms: u64, logical: u32) -> Hlc {
        Hlc {
            physical_ms,
            logical,
        }
    }

    #[test]
    fn local_events_follow_the_wall_clock_and_count_ties() {
        let mut clock = HlcClock::new(1_000);
        assert_eq!(clock.now(100).unwrap(), at(100, 0));
        assert_eq!(clock.now(100).unwrap(), at(100, 1));
        assert_eq!(
            clock.now(90).unwrap(),
            at(100, 2),
            "a clock step back never goes back"
        );
        assert_eq!(clock.now(101).unwrap(), at(101, 0));
    }

    #[test]
    fn receiving_takes_the_largest_and_bumps_the_counter() {
        let mut clock = HlcClock::new(1_000);
        clock.now(100).unwrap();
        assert_eq!(clock.observe(at(500, 3), 200).unwrap(), at(500, 4));
        assert_eq!(clock.observe(at(400, 9), 300).unwrap(), at(500, 5));
        assert_eq!(clock.observe(at(100, 0), 600).unwrap(), at(600, 0));
    }

    #[test]
    fn a_fast_peer_cannot_drag_the_clock_into_the_future() {
        let mut clock = HlcClock::new(1_000);
        clock.now(10_000).unwrap();
        let before = clock.last();
        let Err(HlcError::Drift(drift)) = clock.observe(at(11_001, 0), 10_000) else {
            panic!("1001 ms ahead exceeds a 1000 ms bound");
        };
        assert_eq!((drift.ahead_ms, drift.max_offset_ms), (1_001, 1_000));
        assert_eq!(clock.last(), before);
        assert!(
            clock.observe(at(11_000, 0), 10_000).is_ok(),
            "the bound itself is allowed"
        );
    }

    #[test]
    fn quarantined_envelopes_come_back_in_order_once_time_catches_up() {
        let mut clock = HlcClock::new(100);
        let mut quarantine = Quarantine::new(8);
        assert!(matches!(
            admit(&mut clock, &mut quarantine, at(500, 1), "b", 0),
            Admitted::Quarantined(_)
        ));
        assert!(matches!(
            admit(&mut clock, &mut quarantine, at(300, 0), "a", 0),
            Admitted::Quarantined(_)
        ));
        assert!(matches!(
            admit(&mut clock, &mut quarantine, at(50, 0), "now", 0),
            Admitted::Accepted(_, "now")
        ));
        assert_eq!(quarantine.len(), 2);
        assert_eq!(quarantine.release(&mut clock, 150), Vec::new());
        let first = quarantine.release(&mut clock, 250);
        assert_eq!(first, vec![(at(300, 0), "a")]);
        let second = quarantine.release(&mut clock, 450);
        assert_eq!(second, vec![(at(500, 1), "b")]);
        assert!(quarantine.is_empty());
        assert_eq!(clock.last(), at(500, 2));
    }

    #[test]
    fn counter_exhaustion_retains_queued_envelopes_in_order() {
        let mut clock = HlcClock::new(10);
        let mut quarantine = Quarantine::new(2);
        assert_eq!(quarantine.hold(at(201, 0), "later"), Held::Held);
        assert_eq!(quarantine.hold(at(200, 1), "first"), Held::Held);
        let before = clock.observe(at(200, u32::MAX - 1), 200).unwrap();

        assert!(quarantine.release(&mut clock, 200).is_empty());
        assert_eq!(clock.last(), before);
        assert_eq!(quarantine.len(), 2);

        assert_eq!(
            quarantine.release(&mut clock, 202),
            vec![(at(200, 1), "first"), (at(201, 0), "later")]
        );
        assert!(quarantine.is_empty());
    }

    #[test]
    fn a_full_quarantine_hands_the_envelope_back() {
        let mut clock = HlcClock::new(10);
        let mut quarantine = Quarantine::new(1);
        admit(&mut clock, &mut quarantine, at(1_000, 0), 1, 0);
        assert!(matches!(
            admit(&mut clock, &mut quarantine, at(2_000, 0), 2, 0),
            Admitted::Refused(_, 2)
        ));
        assert_eq!(clock.last(), Hlc::default());
    }

    #[test]
    fn the_counter_refuses_to_overflow() {
        let mut clock = HlcClock::new(10);
        clock.observe(at(5, u32::MAX - 1), 5).unwrap();
        assert_eq!(clock.now(5), Err(HlcError::CounterOverflow));
    }

    proptest! {
        #[test]
        fn timestamps_only_move_forward_and_never_past_the_bound(
            steps in proptest::collection::vec((0u64..5_000, 0u64..5_000, 0u32..4, any::<bool>()), 1..64),
        ) {
            let max_offset = 500;
            let mut clock = HlcClock::new(max_offset);
            let mut wall = 0u64;
            let mut last = clock.last();
            for (advance, remote_physical, remote_logical, local) in steps {
                wall += advance % 50;
                let result = if local {
                    clock.now(wall)
                } else {
                    clock.observe(at(remote_physical, remote_logical), wall)
                };
                match result {
                    Ok(stamp) => {
                        prop_assert!(stamp > last);
                        last = stamp;
                    }
                    Err(HlcError::Drift(_)) => prop_assert_eq!(clock.last(), last),
                    Err(HlcError::CounterOverflow) => prop_assert!(false, "no overflow at these sizes"),
                }
                prop_assert!(clock.last().physical_ms <= wall + max_offset);
            }
        }

        #[test]
        fn bytes_round_trip_and_sort_like_timestamps(a in any::<(u64, u32)>(), b in any::<(u64, u32)>()) {
            let (a, b) = (at(a.0, a.1), at(b.0, b.1));
            prop_assert_eq!(Hlc::from_bytes(a.to_bytes()), a);
            prop_assert_eq!(a.cmp(&b), a.to_bytes().cmp(&b.to_bytes()));
        }
    }
}
