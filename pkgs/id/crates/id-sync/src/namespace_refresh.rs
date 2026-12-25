//! Herd-proof namespace refresh (#22006, IDEA-0629).
//!
//! When an upstream namespace registry restarts or a popular name
//! expires everywhere at once, every hub re-resolves at the same moment.
//! This module holds the pure pieces that keep that from becoming a herd,
//! beside the bounded negative cache in [`crate::negative_cache`]:
//!
//! - **Jittered refresh.** [`refresh_at`] spreads a lease's refresh time
//!   over ±20% around three quarters of its lifetime, chosen
//!   deterministically from the requester and the name. The result always
//!   falls strictly before expiry, so a binding never lapses while its
//!   refresh is pending.
//! - **Singleflight.** [`Singleflight`] lets the first request for a key
//!   fetch and makes later requests for that key wait for the same
//!   result. One upstream fetch serves every waiter, and a failed fetch
//!   releases them all at once.
//! - **Offline fallback with a staleness badge.** [`offline_answer`] serves
//!   the last verified binding when upstream is down. It labels the answer
//!   with its age, and with [`Staleness::Stale`] once that age passes the
//!   binding's lease, so callers never present a stale binding as fresh.
//!
//! Times are caller-supplied milliseconds; nothing here reads a clock.

use std::collections::BTreeMap;

const JITTER_CONTEXT: &str = "id-sync/namespace-refresh/jitter/v1";

/// The share of a lease's lifetime at which refresh is centred, in
/// thousandths.
pub const REFRESH_CENTRE_PER_MILLE: u64 = 750;
/// How far refresh may move from its centre either way, in thousandths
/// of the centre.
pub const JITTER_PER_MILLE: u64 = 200;

/// When to refresh a lease granted at `granted_at` for `ttl_ms`.
///
/// The time is `granted_at + ttl * 0.75 * (1 ± 0.2)`, with the offset
/// taken from a keyed hash of `requester` and `name`, so one requester
/// refreshes one name at the same point every time while different
/// requesters spread out. It is always strictly before
/// `granted_at + ttl_ms` for a lease of at least 2 ms, and never before
/// `granted_at`.
#[must_use]
pub fn refresh_at(granted_at: u64, ttl_ms: u64, requester: &[u8; 32], name: &[u8]) -> u64 {
    let centre = u128::from(ttl_ms) * u128::from(REFRESH_CENTRE_PER_MILLE) / 1000;
    let spread = centre * u128::from(JITTER_PER_MILLE) / 1000;
    let mut hasher = blake3::Hasher::new_derive_key(JITTER_CONTEXT);
    hasher.update(requester);
    hasher.update(&(name.len() as u64).to_be_bytes());
    hasher.update(name);
    let digest = hasher.finalize();
    let mut word = [0u8; 8];
    word.copy_from_slice(&digest.as_bytes()[..8]);
    let draw = u128::from(u64::from_be_bytes(word));
    // An offset in [0, 2 * spread], shifted to [-spread, +spread].
    let offset = if spread == 0 {
        0
    } else {
        draw % (2 * spread + 1)
    };
    let delay = (centre + offset).saturating_sub(spread);
    let latest = u128::from(ttl_ms.saturating_sub(1));
    let delay = u64::try_from(delay.min(latest)).unwrap_or(u64::MAX);
    granted_at.saturating_add(delay)
}

/// What a request for a key should do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Flight {
    /// Fetch: this request leads the flight.
    Lead,
    /// Wait for the leader's result, under this waiter id.
    Wait(u64),
}

/// One flight per key: the leader fetches, everyone else waits.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Singleflight<K: Ord> {
    flights: BTreeMap<K, Vec<u64>>,
    next_waiter: u64,
}

impl<K: Ord + Clone> Singleflight<K> {
    /// No flights.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            flights: BTreeMap::new(),
            next_waiter: 0,
        }
    }

    /// Joins or starts the flight for `key`.
    pub fn join(&mut self, key: &K) -> Flight {
        if let Some(waiters) = self.flights.get_mut(key) {
            let waiter = self.next_waiter;
            self.next_waiter += 1;
            waiters.push(waiter);
            Flight::Wait(waiter)
        } else {
            self.flights.insert(key.clone(), Vec::new());
            Flight::Lead
        }
    }

    /// Ends the flight for `key`, success or failure alike, and returns
    /// the waiters to hand the leader's result to, in arrival order.
    pub fn land(&mut self, key: &K) -> Vec<u64> {
        self.flights.remove(key).unwrap_or_default()
    }

    /// Whether a flight for `key` is under way.
    #[must_use]
    pub fn in_flight(&self, key: &K) -> bool {
        self.flights.contains_key(key)
    }

    /// How many flights are under way.
    #[must_use]
    pub fn len(&self) -> usize {
        self.flights.len()
    }

    /// Whether no flight is under way.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.flights.is_empty()
    }
}

/// How current an offline answer is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Staleness {
    /// Within the binding's last lease.
    WithinLease {
        /// Milliseconds since the binding was last verified.
        age_ms: u64,
    },
    /// Past the binding's last lease: serve it only badged as stale.
    Stale {
        /// Milliseconds since the binding was last verified.
        age_ms: u64,
    },
}

/// A binding served without upstream, with its badge.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OfflineAnswer<V> {
    /// The last verified binding.
    pub value: V,
    /// How current it is.
    pub staleness: Staleness,
}

/// The last verified binding for a name, as a local petname store keeps
/// it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Verified<V> {
    /// The binding.
    pub value: V,
    /// When it was last verified against upstream.
    pub verified_at: u64,
    /// The lease it was verified under.
    pub ttl_ms: u64,
}

/// The answer to serve while upstream is down, or `None` when nothing
/// was ever verified for the name.
#[must_use]
pub fn offline_answer<V: Clone>(last: Option<&Verified<V>>, now: u64) -> Option<OfflineAnswer<V>> {
    let last = last?;
    let age_ms = now.saturating_sub(last.verified_at);
    let staleness = if age_ms < last.ttl_ms {
        Staleness::WithinLease { age_ms }
    } else {
        Staleness::Stale { age_ms }
    };
    Some(OfflineAnswer {
        value: last.value.clone(),
        staleness,
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    #[test]
    fn refresh_is_deterministic_and_spread() {
        let requester = [7; 32];
        let first = refresh_at(1_000, 60_000, &requester, b"atlas");
        assert_eq!(first, refresh_at(1_000, 60_000, &requester, b"atlas"));
        let times: std::collections::BTreeSet<u64> = (0u8..64)
            .map(|n| refresh_at(0, 60_000, &[n; 32], b"atlas"))
            .collect();
        assert!(times.len() > 32, "requesters should spread out");
        assert!(times.iter().all(|&t| (36_000..=54_000).contains(&t)));
    }

    #[test]
    fn singleflight_leads_once_and_releases_all_waiters() {
        let mut flights = Singleflight::new();
        assert_eq!(flights.join(&"atlas"), Flight::Lead);
        assert_eq!(flights.join(&"atlas"), Flight::Wait(0));
        assert_eq!(flights.join(&"atlas"), Flight::Wait(1));
        assert_eq!(flights.join(&"other"), Flight::Lead);
        assert_eq!(flights.len(), 2);
        assert_eq!(flights.land(&"atlas"), vec![0, 1]);
        assert!(!flights.in_flight(&"atlas"));
        assert_eq!(flights.join(&"atlas"), Flight::Lead);
        assert_eq!(flights.land(&"missing"), Vec::<u64>::new());
    }

    #[test]
    fn offline_answers_are_badged() {
        let last = Verified {
            value: "binding",
            verified_at: 1_000,
            ttl_ms: 500,
        };
        assert_eq!(offline_answer::<&str>(None, 2_000), None);
        assert_eq!(
            offline_answer(Some(&last), 1_200).unwrap().staleness,
            Staleness::WithinLease { age_ms: 200 }
        );
        assert_eq!(
            offline_answer(Some(&last), 1_500).unwrap().staleness,
            Staleness::Stale { age_ms: 500 }
        );
    }

    proptest! {
        #[test]
        fn refresh_always_precedes_expiry(
            granted_at in 0u64..u64::MAX / 2,
            ttl_ms in 2u64..u64::MAX / 4,
            requester in any::<[u8; 32]>(),
            name in prop::collection::vec(any::<u8>(), 0..32),
        ) {
            let at = refresh_at(granted_at, ttl_ms, &requester, &name);
            prop_assert!(at >= granted_at);
            prop_assert!(at < granted_at + ttl_ms);
            // Within ±20% of three quarters of the lease.
            let delay = u128::from(at - granted_at);
            let centre = u128::from(ttl_ms) * 750 / 1000;
            prop_assert!(delay + centre / 5 + 1 >= centre);
            prop_assert!(delay <= centre + centre / 5 + 1);
        }
    }
}
