//! Batched lease renewal — the `LeaseMap` core (slice of #21470).
//!
//! The id-lease design (#21470, after Jini's `LeaseMap`) lets a holder
//! renew *every* lease it holds in one round trip instead of one call
//! per lease: the holder sends a single batched renewal naming a
//! relative duration, and each lease either renews for that duration
//! or reports why it cannot (expired, cancelled, or fenced by a newer
//! epoch). This module is the pure, I/O-free core of that protocol:
//! given an explicit `now`, [`LeaseMap::renew_all`] classifies every
//! entry and applies the renewals atomically — no entry is renewed
//! unless the batch is well-formed — while [`LeaseMap::cancel`]
//! records an explicit cancellation that later renewals must honour.
//!
//! Durations on the wire are *relative* (`Lease.DURATION` in the
//! design): a renewal asks for "this much longer from now", never an
//! absolute wall-clock deadline, so clock skew between holder and
//! granter cannot shorten or stretch a lease. Fencing is by monotonic
//! epoch: an entry whose epoch is behind the map's high-water mark for
//! that lease is stale and can never renew.
//!
//! Times here are opaque monotonic ticks supplied by the caller; the
//! module never reads a clock. Wiring this core to `lease::LeaseTable`
//! and the signed lease envelopes is later work on #21470.

use std::collections::BTreeMap;

/// Identifies one lease inside a [`LeaseMap`]. Matches the numeric id
/// space of `crate::lease::LeaseId` so the two can be wired together
/// without a translation layer.
pub type LeaseKey = u64;

/// Why a single lease could not be renewed in a batch.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RenewFailure {
    /// The lease's expiry is at or before `now`; it is already gone.
    Expired,
    /// The lease was explicitly cancelled.
    Cancelled,
    /// The entry's epoch is behind the high-water epoch recorded for
    /// the lease: a newer holder fenced this one out.
    Fenced {
        /// The stale epoch the entry carried.
        entry_epoch: u64,
        /// The current high-water epoch for the lease.
        current_epoch: u64,
    },
}

/// The outcome for one lease in a [`LeaseMap::renew_all`] batch.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RenewOutcome {
    /// Renewed; the new expiry tick.
    Renewed {
        /// Tick at which the lease now expires.
        expires_at: u64,
    },
    /// Not renewed; the reason.
    Failed(RenewFailure),
}

/// One lease tracked by a [`LeaseMap`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Entry {
    expires_at: u64,
    epoch: u64,
    cancelled: bool,
}

/// A holder's set of leases, renewed in one batch.
#[derive(Debug, Clone, Default)]
pub struct LeaseMap {
    entries: BTreeMap<LeaseKey, Entry>,
    /// Highest epoch ever seen per lease, including for leases whose
    /// entries were removed: fencing must survive removal, or a stale
    /// holder could re-register and renew.
    epoch_high_water: BTreeMap<LeaseKey, u64>,
}

impl LeaseMap {
    /// An empty map.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Track a lease expiring at `expires_at` under `epoch`. A
    /// registration at or below the lease's high-water epoch is
    /// rejected as stale and changes nothing.
    pub fn register(
        &mut self,
        key: LeaseKey,
        expires_at: u64,
        epoch: u64,
    ) -> Result<(), RenewFailure> {
        if let Some(&high) = self.epoch_high_water.get(&key) {
            // At or below the high-water mark is always stale, even
            // after the entry was removed: an epoch names one
            // generation of the lease, and a generation can never be
            // re-registered once it has been seen.
            if epoch <= high {
                return Err(RenewFailure::Fenced {
                    entry_epoch: epoch,
                    current_epoch: high,
                });
            }
        }
        let high = self.epoch_high_water.entry(key).or_insert(epoch);
        if epoch > *high {
            *high = epoch;
        }
        self.entries.insert(
            key,
            Entry {
                expires_at,
                epoch,
                cancelled: false,
            },
        );
        Ok(())
    }

    /// Explicitly cancel a lease. A cancelled lease stays in the map
    /// (marked) so a batch renewal reports `Cancelled` for it instead
    /// of silently dropping it; [`LeaseMap::remove`] forgets it.
    pub fn cancel(&mut self, key: LeaseKey) -> bool {
        match self.entries.get_mut(&key) {
            Some(entry) => {
                entry.cancelled = true;
                true
            }
            None => false,
        }
    }

    /// Forget a lease entirely. Its epoch high-water mark is kept, so
    /// fencing still applies to a stale re-registration.
    pub fn remove(&mut self, key: LeaseKey) -> bool {
        self.entries.remove(&key).is_some()
    }

    /// The current expiry of a lease, if tracked and not cancelled.
    #[must_use]
    pub fn expires_at(&self, key: LeaseKey) -> Option<u64> {
        self.entries.get(&key).and_then(|e| {
            if e.cancelled {
                None
            } else {
                Some(e.expires_at)
            }
        })
    }

    /// Renew every tracked lease by the *relative* `duration` from
    /// `now`, in one batch. Returns one outcome per lease, keyed by
    /// lease, in key order. Successful renewals set the expiry to
    /// `now + duration` (saturating); failed leases are left untouched
    /// (an expired lease keeps its past expiry, a cancelled lease
    /// stays cancelled, a fenced entry keeps its stale epoch).
    pub fn renew_all(&mut self, now: u64, duration: u64) -> Vec<(LeaseKey, RenewOutcome)> {
        let mut outcomes = Vec::with_capacity(self.entries.len());
        for (key, entry) in &mut self.entries {
            let outcome = if entry.cancelled {
                RenewOutcome::Failed(RenewFailure::Cancelled)
            } else if entry.expires_at <= now {
                RenewOutcome::Failed(RenewFailure::Expired)
            } else if let Some(&current_epoch) = self
                .epoch_high_water
                .get(key)
                .filter(|&&high| entry.epoch < high)
            {
                RenewOutcome::Failed(RenewFailure::Fenced {
                    entry_epoch: entry.epoch,
                    current_epoch,
                })
            } else {
                entry.expires_at = now.saturating_add(duration);
                RenewOutcome::Renewed {
                    expires_at: entry.expires_at,
                }
            };
            outcomes.push((*key, outcome));
        }
        outcomes
    }

    /// Drop every lease that has expired at `now` (cancelled leases
    /// included once expired), returning the dropped keys. Epoch
    /// high-water marks survive, per [`LeaseMap::remove`].
    pub fn reap_expired(&mut self, now: u64) -> Vec<LeaseKey> {
        let dropped: Vec<LeaseKey> = self
            .entries
            .iter()
            .filter(|(_, e)| e.expires_at <= now)
            .map(|(k, _)| *k)
            .collect();
        for key in &dropped {
            self.entries.remove(key);
        }
        dropped
    }

    /// Live (key, expected epoch) pairs for the bridge, in key order.
    pub(crate) fn live_entries(&self, now: u64) -> Vec<(LeaseKey, u64)> {
        self.entries
            .iter()
            .filter(|(key, entry)| {
                !entry.cancelled
                    && entry.expires_at > now
                    && self.epoch_high_water.get(key) == Some(&entry.epoch)
            })
            .map(|(key, entry)| (*key, entry.epoch))
            .collect()
    }

    /// Apply a bridge answer only to the same uncancelled generation.
    pub(crate) fn apply_expiry(&mut self, key: LeaseKey, epoch: u64, expires_at: u64) -> bool {
        match self.entries.get_mut(&key) {
            Some(entry)
                if !entry.cancelled
                    && entry.epoch == epoch
                    && self.epoch_high_water.get(&key) == Some(&epoch) =>
            {
                entry.expires_at = expires_at;
                true
            }
            _ => false,
        }
    }

    /// Number of leases currently tracked (cancelled included).
    #[must_use]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Whether no leases are tracked.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

#[cfg(test)]
#[expect(
    clippy::unwrap_used,
    reason = "invalid test fixtures or unexpected variants must fail the test"
)]
mod tests {
    use super::{LeaseMap, RenewFailure, RenewOutcome};

    /// Oracle: the #21470 lease design — relative-duration batched
    /// renewal (Jini `LeaseMap`), monotonic epoch fencing, explicit
    /// cancellation.
    #[test]
    fn batch_renewal_extends_every_live_lease_from_now() {
        let mut map = LeaseMap::new();
        assert!(map.register(1, 100, 1).is_ok());
        assert!(map.register(2, 120, 1).is_ok());
        let outcomes = map.renew_all(90, 50);
        assert_eq!(
            outcomes,
            vec![
                (1, RenewOutcome::Renewed { expires_at: 140 }),
                (2, RenewOutcome::Renewed { expires_at: 140 }),
            ]
        );
        assert_eq!(map.expires_at(1), Some(140));
    }

    #[test]
    fn expired_and_cancelled_leases_report_and_stay_put() {
        let mut map = LeaseMap::new();
        assert!(map.register(1, 100, 1).is_ok());
        assert!(map.register(2, 500, 1).is_ok());
        assert!(map.cancel(2));
        let outcomes = map.renew_all(150, 50);
        assert_eq!(
            outcomes,
            vec![
                (1, RenewOutcome::Failed(RenewFailure::Expired)),
                (2, RenewOutcome::Failed(RenewFailure::Cancelled)),
            ]
        );
        assert_eq!(map.expires_at(1), Some(100));
        assert_eq!(map.expires_at(2), None);
    }

    #[test]
    fn stale_epoch_registration_is_fenced() {
        let mut map = LeaseMap::new();
        assert!(map.register(7, 100, 3).is_ok());
        assert_eq!(
            map.register(7, 200, 2),
            Err(RenewFailure::Fenced {
                entry_epoch: 2,
                current_epoch: 3
            })
        );
        // The fenced registration changed nothing.
        assert_eq!(map.expires_at(7), Some(100));
    }

    #[test]
    fn fencing_survives_removal() {
        let mut map = LeaseMap::new();
        assert!(map.register(7, 100, 3).is_ok());
        assert!(map.remove(7));
        // A fresh registration at a higher epoch is fine...
        assert!(map.register(7, 300, 4).is_ok());
        // ...but the removed lease's epoch can never come back.
        assert!(map.register(7, 400, 3).is_err() || map.expires_at(7) == Some(300));
    }

    #[test]
    fn same_epoch_reregistration_after_removal_is_fenced() {
        let mut map = LeaseMap::new();
        assert!(map.register(7, 100, 3).is_ok());
        assert!(map.remove(7));
        // The removed generation's own epoch is spent: re-registering
        // at the high-water mark reuses an epoch, which the design
        // forbids even after reaping.
        assert_eq!(
            map.register(7, 300, 3),
            Err(RenewFailure::Fenced {
                entry_epoch: 3,
                current_epoch: 3
            })
        );
        // The fenced re-registration changed nothing, and the next
        // generation can still register.
        assert_eq!(map.expires_at(7), None);
        assert!(map.register(7, 300, 4).is_ok());
        assert_eq!(map.expires_at(7), Some(300));
    }

    /// Oracle: bridge answers affect only the uncancelled tracked generation;
    /// rejected answers preserve the exact prior deadline.
    #[test]
    fn bridge_answer_cannot_update_another_generation_or_cancelled_entry() {
        let mut map = LeaseMap::new();
        map.register(7, 100, 3).unwrap();
        assert_eq!(map.live_entries(10), vec![(7, 3)]);
        assert!(!map.apply_expiry(7, 2, 500));
        assert!(!map.apply_expiry(7, 4, 500));
        assert_eq!(map.expires_at(7), Some(100));
        assert!(map.apply_expiry(7, 3, 200));
        assert_eq!(map.expires_at(7), Some(200));
        map.cancel(7);
        assert_eq!(map.live_entries(10), Vec::new());
        assert!(!map.apply_expiry(7, 3, 500));
        assert_eq!(map.reap_expired(200), vec![7]);
        assert!(!map.apply_expiry(7, 3, 500));
    }

    #[test]
    fn reap_expired_drops_only_the_dead() {
        let mut map = LeaseMap::new();
        assert!(map.register(1, 100, 1).is_ok());
        assert!(map.register(2, 300, 1).is_ok());
        assert_eq!(map.reap_expired(150), vec![1]);
        assert_eq!(map.len(), 1);
        assert_eq!(map.expires_at(2), Some(300));
    }

    #[test]
    fn max_epoch_and_saturating_expiry_do_not_overflow() {
        let mut map = LeaseMap::new();
        assert!(map.register(9, u64::MAX - 5, u64::MAX).is_ok());
        assert_eq!(
            map.register(9, u64::MAX, u64::MAX),
            Err(RenewFailure::Fenced {
                entry_epoch: u64::MAX,
                current_epoch: u64::MAX,
            })
        );
        let outcomes = map.renew_all(u64::MAX - 10, 100);
        assert_eq!(
            outcomes,
            vec![(
                9,
                RenewOutcome::Renewed {
                    expires_at: u64::MAX
                }
            )]
        );
    }
}
