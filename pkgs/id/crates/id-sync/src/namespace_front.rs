//! The herd-proof front of a hub's namespace resolver (#22006,
//! IDEA-0629).
//!
//! [`crate::namespace_refresh`] and [`crate::negative_cache`] hold the
//! pieces: jittered refresh, singleflight, offline answers with a
//! staleness badge, and a bounded cache of names that resolved to
//! nothing. [`ResolverFront`] puts them in front of whatever actually
//! resolves a name (a registry, pkarr, a signed snapshot), so a hub can
//! answer a burst of lookups with at most one upstream fetch per name:
//!
//! - A name verified within its lease, and before its jittered refresh
//!   time, is answered from the front: [`Lookup::Fresh`].
//! - A name that resolved to nothing is answered from the negative cache
//!   until that answer's own lease ends: [`Lookup::Absent`].
//! - Otherwise the first lookup leads a fetch and every later one waits
//!   for it: [`Lookup::Fetch`] and [`Lookup::Wait`]. Between the refresh
//!   time and expiry, both still carry the current binding to serve, so
//!   a refresh never stalls a reader (refresh ahead).
//! - [`ResolverFront::complete`] lands the fetch and hands one
//!   [`Answer`] to the leader and every waiter. When upstream was
//!   unavailable, the answer is the last verified binding with its
//!   [`Staleness`] badge, never presented as fresh.
//!
//! The front keeps at most a fixed number of verified bindings and drops
//! the one verified longest ago first, in `O(log n)`. Names are kept only
//! as BLAKE3 digests, so the front never retains a name a user typed.
//! Times are caller-supplied milliseconds; nothing here reads a clock or
//! does I/O.

use std::collections::{BTreeMap, BTreeSet};

use crate::namespace_refresh::{
    Flight, OfflineAnswer, Singleflight, Staleness, Verified, offline_answer, refresh_at,
};
use crate::negative_cache::NegativeResolutionCache;

const NAME_CONTEXT: &str = "id-sync/namespace-front/name/v1";

/// The digest a front keys a name by.
#[must_use]
pub fn name_key(name: &[u8]) -> [u8; 32] {
    *blake3::Hasher::new_derive_key(NAME_CONTEXT)
        .update(name)
        .finalize()
        .as_bytes()
}

/// What to do with one lookup.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Lookup<V> {
    /// Answer with this binding; no fetch is needed.
    Fresh(V),
    /// The name resolved to nothing, and that answer is still current.
    Absent,
    /// Fetch the name upstream, then call [`ResolverFront::complete`].
    /// `serve` is a binding still inside its lease, to answer with
    /// meanwhile.
    Fetch {
        /// The current binding, if it has not expired.
        serve: Option<V>,
    },
    /// Another lookup is fetching the name; its [`Answer`] will be
    /// handed to this waiter. `serve` is as for [`Lookup::Fetch`].
    Wait {
        /// The waiter id [`Completion::waiters`] will name.
        waiter: u64,
        /// The current binding, if it has not expired.
        serve: Option<V>,
    },
}

/// What an upstream fetch found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Fetched<V> {
    /// A verified binding and its lease.
    Found {
        /// The binding.
        value: V,
        /// Its lease in milliseconds.
        ttl_ms: u64,
    },
    /// Upstream says the name has no binding, for this long.
    NotFound {
        /// How long the answer holds, in milliseconds.
        ttl_ms: u64,
    },
    /// Upstream could not be reached or did not answer.
    Unavailable,
}

/// The answer a landed fetch gives its leader and every waiter.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Answer<V> {
    /// The binding upstream just verified.
    Found(V),
    /// Upstream says there is no binding.
    NotFound,
    /// Upstream was unavailable; this is the last verified binding, with
    /// its staleness badge.
    Offline(OfflineAnswer<V>),
    /// Upstream was unavailable and nothing was ever verified.
    Unknown,
}

/// A landed fetch: its answer and who else was waiting for it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Completion<V> {
    /// The answer for the leader and every waiter.
    pub answer: Answer<V>,
    /// The waiters, in arrival order.
    pub waiters: Vec<u64>,
}

/// A hub's cache of verified bindings, misses and fetches in flight.
#[derive(Debug)]
pub struct ResolverFront<V> {
    requester: [u8; 32],
    max_bindings: usize,
    bindings: BTreeMap<[u8; 32], Verified<V>>,
    by_age: BTreeSet<(u64, [u8; 32])>,
    negative: NegativeResolutionCache,
    flights: Singleflight<[u8; 32]>,
}

impl<V: Clone> ResolverFront<V> {
    /// A front for the hub `requester` (the key that spreads its refresh
    /// times) that keeps at most `max_bindings` verified bindings, raised
    /// to one.
    #[must_use]
    pub fn new(requester: [u8; 32], max_bindings: usize) -> Self {
        Self {
            requester,
            max_bindings: max_bindings.max(1),
            bindings: BTreeMap::new(),
            by_age: BTreeSet::new(),
            negative: NegativeResolutionCache::new(),
            flights: Singleflight::new(),
        }
    }

    /// How many verified bindings the front holds.
    #[must_use]
    pub fn bindings(&self) -> usize {
        self.bindings.len()
    }

    /// How many fetches are in flight.
    #[must_use]
    pub fn in_flight(&self) -> usize {
        self.flights.len()
    }

    /// The jittered instant at which the front starts refreshing `key`'s
    /// binding, if it holds one.
    #[must_use]
    pub fn refresh_due(&self, key: &[u8; 32]) -> Option<u64> {
        self.bindings
            .get(key)
            .map(|held| refresh_at(held.verified_at, held.ttl_ms, &self.requester, key))
    }

    /// Answers a lookup for `key` at `now`.
    pub fn lookup(&mut self, key: &[u8; 32], now: u64) -> Lookup<V> {
        let serve = match self.bindings.get(key) {
            Some(held) if now < held.verified_at.saturating_add(held.ttl_ms) => {
                if now < refresh_at(held.verified_at, held.ttl_ms, &self.requester, key) {
                    return Lookup::Fresh(held.value.clone());
                }
                Some(held.value.clone())
            }
            _ => None,
        };
        if serve.is_none() && self.negative.contains(key, now / 1000) {
            return Lookup::Absent;
        }
        match self.flights.join(key) {
            Flight::Lead => Lookup::Fetch { serve },
            Flight::Wait(waiter) => Lookup::Wait { waiter, serve },
        }
    }

    /// Lands the fetch for `key` with what upstream returned at `now`.
    pub fn complete(&mut self, key: &[u8; 32], fetched: Fetched<V>, now: u64) -> Completion<V> {
        let waiters = self.flights.land(key);
        let answer = match fetched {
            Fetched::Found { value, ttl_ms } => {
                self.negative.insert(*key, now / 1000, 0);
                self.hold(*key, value.clone(), now, ttl_ms);
                Answer::Found(value)
            }
            Fetched::NotFound { ttl_ms } => {
                self.forget(key);
                self.negative
                    .insert(*key, now / 1000, ttl_ms.div_ceil(1000));
                Answer::NotFound
            }
            Fetched::Unavailable => {
                offline_answer(self.bindings.get(key), now).map_or(Answer::Unknown, Answer::Offline)
            }
        };
        Completion { answer, waiters }
    }

    fn hold(&mut self, key: [u8; 32], value: V, now: u64, ttl_ms: u64) {
        self.forget(&key);
        while self.bindings.len() >= self.max_bindings {
            let Some(oldest) = self.by_age.pop_first() else {
                break;
            };
            self.bindings.remove(&oldest.1);
        }
        self.by_age.insert((now, key));
        self.bindings.insert(
            key,
            Verified {
                value,
                verified_at: now,
                ttl_ms,
            },
        );
    }

    fn forget(&mut self, key: &[u8; 32]) {
        if let Some(held) = self.bindings.remove(key) {
            self.by_age.remove(&(held.verified_at, *key));
        }
    }
}

/// Whether an answer may be shown as current.
#[must_use]
pub const fn is_current<V>(answer: &Answer<V>) -> bool {
    match answer {
        Answer::Found(_) | Answer::NotFound => true,
        Answer::Offline(offline) => matches!(offline.staleness, Staleness::WithinLease { .. }),
        Answer::Unknown => false,
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;

    const HUB: [u8; 32] = [4; 32];
    const TTL: u64 = 60_000;

    fn front() -> ResolverFront<&'static str> {
        ResolverFront::new(HUB, 1_000)
    }

    #[test]
    fn a_herd_of_lookups_makes_one_upstream_fetch() {
        let mut front = front();
        let key = name_key(b"alice.example");
        assert_eq!(front.lookup(&key, 0), Lookup::Fetch { serve: None });
        let mut waiters = Vec::new();
        for _ in 0..999 {
            match front.lookup(&key, 1) {
                Lookup::Wait {
                    waiter,
                    serve: None,
                } => waiters.push(waiter),
                other => panic!("expected a waiter, got {other:?}"),
            }
        }
        assert_eq!(front.in_flight(), 1);
        let done = front.complete(
            &key,
            Fetched::Found {
                value: "node-a",
                ttl_ms: TTL,
            },
            10,
        );
        assert_eq!(done.answer, Answer::Found("node-a"));
        assert_eq!(done.waiters, waiters);
        assert_eq!(front.in_flight(), 0);
        assert_eq!(front.lookup(&key, 20), Lookup::Fresh("node-a"));
    }

    #[test]
    fn past_the_refresh_time_one_lookup_refreshes_while_all_still_answer() {
        let mut front = front();
        let key = name_key(b"bob.example");
        front.lookup(&key, 0);
        front.complete(
            &key,
            Fetched::Found {
                value: "v1",
                ttl_ms: TTL,
            },
            0,
        );
        let due = front.refresh_due(&key).unwrap();
        assert!(due > 0 && due < TTL);
        assert_eq!(front.lookup(&key, due - 1), Lookup::Fresh("v1"));
        assert_eq!(front.lookup(&key, due), Lookup::Fetch { serve: Some("v1") });
        assert!(matches!(
            front.lookup(&key, due + 1),
            Lookup::Wait {
                serve: Some("v1"),
                ..
            }
        ));
        // Upstream is down during the refresh: the binding is still in
        // its lease, so it is served with a within-lease badge.
        let done = front.complete(&key, Fetched::Unavailable, due + 2);
        assert!(is_current(&done.answer));
        assert_eq!(done.waiters.len(), 1);
    }

    #[test]
    fn a_miss_is_answered_locally_until_its_own_lease_ends() {
        let mut front = front();
        let key = name_key(b"nobody.example");
        front.lookup(&key, 0);
        let done = front.complete(&key, Fetched::NotFound { ttl_ms: 5_000 }, 0);
        assert_eq!(done.answer, Answer::NotFound);
        for now in [1, 1_000, 4_999] {
            assert_eq!(front.lookup(&key, now), Lookup::Absent);
        }
        assert_eq!(front.lookup(&key, 5_000), Lookup::Fetch { serve: None });
    }

    #[test]
    fn an_outage_after_expiry_serves_the_last_binding_badged_stale() {
        let mut front = front();
        let key = name_key(b"carol.example");
        front.lookup(&key, 0);
        front.complete(
            &key,
            Fetched::Found {
                value: "old",
                ttl_ms: TTL,
            },
            0,
        );
        assert_eq!(front.lookup(&key, TTL), Lookup::Fetch { serve: None });
        let done = front.complete(&key, Fetched::Unavailable, TTL + 5);
        assert_eq!(
            done.answer,
            Answer::Offline(OfflineAnswer {
                value: "old",
                staleness: Staleness::Stale { age_ms: TTL + 5 },
            })
        );
        assert!(!is_current(&done.answer));
        let other = name_key(b"never.example");
        front.lookup(&other, 0);
        assert_eq!(
            front.complete(&other, Fetched::Unavailable, 1).answer,
            Answer::Unknown
        );
    }

    #[test]
    fn a_binding_replaces_a_cached_miss_and_a_miss_replaces_a_binding() {
        let mut front = front();
        let key = name_key(b"dave.example");
        front.lookup(&key, 0);
        front.complete(&key, Fetched::NotFound { ttl_ms: 60_000 }, 0);
        // A later fetch (another hub told us, say) finds a binding.
        front.complete(
            &key,
            Fetched::Found {
                value: "new",
                ttl_ms: TTL,
            },
            1_000,
        );
        assert_eq!(front.lookup(&key, 1_001), Lookup::Fresh("new"));
        front.complete(&key, Fetched::NotFound { ttl_ms: 60_000 }, 2_000);
        assert_eq!(front.bindings(), 0);
        assert_eq!(front.lookup(&key, 3_000), Lookup::Absent);
    }

    #[test]
    fn the_front_keeps_a_bounded_number_of_bindings_oldest_out_first() {
        let mut front: ResolverFront<u32> = ResolverFront::new(HUB, 3);
        let keys: Vec<[u8; 32]> = (0..5_u32)
            .map(|n| name_key(format!("n{n}").as_bytes()))
            .collect();
        for (n, key) in (0_u32..).zip(&keys) {
            front.lookup(key, u64::from(n));
            front.complete(
                key,
                Fetched::Found {
                    value: n,
                    ttl_ms: TTL,
                },
                u64::from(n),
            );
        }
        assert_eq!(front.bindings(), 3);
        assert!(front.refresh_due(&keys[0]).is_none());
        assert!(front.refresh_due(&keys[1]).is_none());
        assert_eq!(front.lookup(&keys[4], 10), Lookup::Fresh(4));
    }

    #[test]
    fn hubs_given_the_same_names_at_once_refresh_at_spread_out_times() {
        let mut front = front();
        let mut dues = Vec::new();
        for n in 0..500_u32 {
            let key = name_key(format!("name-{n}").as_bytes());
            front.lookup(&key, 0);
            front.complete(
                &key,
                Fetched::Found {
                    value: "x",
                    ttl_ms: TTL,
                },
                0,
            );
            dues.push(front.refresh_due(&key).unwrap() / 1_000);
        }
        let mut per_second: BTreeMap<u64, usize> = BTreeMap::new();
        for due in dues {
            *per_second.entry(due).or_default() += 1;
        }
        assert!(per_second.len() >= 15);
        assert!(per_second.values().all(|count| *count < 100));
    }
}
