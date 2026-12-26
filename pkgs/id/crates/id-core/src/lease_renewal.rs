//! Jittered lease renewal and a grantor-side renewal-storm guard
//! (#22841, Track A §4.6 and §5.6B).
//!
//! When a partition heals, every holder reconnects at once. Leases
//! granted in that burst share one deadline, so a holder that renews at
//! a fixed lead before its deadline renews in lockstep with every other
//! holder, and the grantor sees a Jini-style renewal storm one TTL later
//! and again every TTL after that. This module spreads the load on both
//! sides:
//!
//! - **Holder side.** [`RenewalPlan::renew_at`] picks the instant to
//!   renew a [`HeldLease`]: a fixed lead before the holder's deadline,
//!   minus a jitter drawn from a keyed BLAKE3 hash of the lease. The
//!   jitter is deterministic (the same lease renews at the same instant
//!   on every restart, so a crash loop cannot shift it into a crowd) and
//!   keyed by a holder secret (a peer cannot predict it and line its own
//!   renewals up against it). The instant never falls before the grant
//!   and never later than the lead allows.
//! - **Reconnect side.** [`RenewalPlan::reconnect_delay`] gives the
//!   delay before reconnect attempt `n`: capped exponential backoff with
//!   full jitter, from the same keyed hash, so holders that lost the
//!   grantor at the same moment do not retry at the same moments.
//! - **Grantor side.** [`StormGuard`] counts renewals per time bucket.
//!   A renewal that arrives in a full bucket is told to retry in the
//!   first bucket with room, but only when that retry still lands before
//!   the lease's deadline less the holder's lead. A renewal that cannot
//!   wait is admitted at once, over the bucket's limit: shedding load
//!   must never be the reason a live lease lapses.
//! - **Measurement.** [`worst_bucket_share`] reports the largest share
//!   of a set of renewal instants that falls in one bucket, so a test or
//!   a host can check a schedule before it ships.
//!
//! Storage and compute caps per attenuated capability (the `SpaceBank` and
//! Meter half of #22841) are already carried by `id-caps`' `QuotaCap`
//! resource vector, which only shrinks under attenuation; this module
//! covers the renewal-storm half.

use std::collections::BTreeMap;

use thiserror::Error;

use crate::lease::HeldLease;

/// The smallest jitter window a plan accepts, in permille of the TTL.
/// Below 10% the spread is too narrow to break up a burst.
pub const MIN_JITTER_PERMILLE: u16 = 100;

/// The largest jitter window, in permille of the TTL.
pub const MAX_JITTER_PERMILLE: u16 = 1000;

const RENEW_CONTEXT: &[u8] = b"id.lease.renew.v1\0";
const RECONNECT_CONTEXT: &[u8] = b"id.lease.reconnect.v1\0";

/// Why a plan was refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Error)]
pub enum PlanError {
    /// The jitter window is outside
    /// [`MIN_JITTER_PERMILLE`]..=[`MAX_JITTER_PERMILLE`].
    #[error("jitter window {0}‰ is outside 100‰..=1000‰")]
    JitterOutOfRange(u16),
    /// The reconnect backoff has a zero base or a cap below its base.
    #[error("reconnect backoff needs 0 < base <= cap")]
    BadBackoff,
}

/// How a holder schedules renewals and reconnects.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RenewalPlan {
    key: [u8; 32],
    lead_ms: u64,
    jitter_permille: u16,
    backoff_base_ms: u64,
    backoff_cap_ms: u64,
}

impl RenewalPlan {
    /// A plan keyed by the holder's secret `key`.
    ///
    /// `lead_ms` is the least time to leave before the deadline (cover
    /// for the renewal's round trip). `jitter_permille` is the width of
    /// the jitter window as a share of the lease's TTL. The reconnect
    /// backoff starts at `backoff_base_ms` and doubles up to
    /// `backoff_cap_ms`.
    ///
    /// # Errors
    ///
    /// [`PlanError::JitterOutOfRange`] or [`PlanError::BadBackoff`].
    pub const fn new(
        key: [u8; 32],
        lead_ms: u64,
        jitter_permille: u16,
        backoff_base_ms: u64,
        backoff_cap_ms: u64,
    ) -> Result<Self, PlanError> {
        if jitter_permille < MIN_JITTER_PERMILLE || jitter_permille > MAX_JITTER_PERMILLE {
            return Err(PlanError::JitterOutOfRange(jitter_permille));
        }
        if backoff_base_ms == 0 || backoff_cap_ms < backoff_base_ms {
            return Err(PlanError::BadBackoff);
        }
        Ok(Self {
            key,
            lead_ms,
            jitter_permille,
            backoff_base_ms,
            backoff_cap_ms,
        })
    }

    /// The least time the plan leaves before a deadline.
    #[must_use]
    pub const fn lead_ms(&self) -> u64 {
        self.lead_ms
    }

    /// The jitter window for a lease with `ttl_ms`, in milliseconds.
    #[must_use]
    pub fn jitter_window_ms(&self, ttl_ms: u64) -> u64 {
        // Multiply in u128 so a TTL near u64::MAX cannot overflow; the
        // window is at most the TTL, so it always fits back in a u64.
        let window = u128::from(ttl_ms) * u128::from(self.jitter_permille) / 1000;
        u64::try_from(window).unwrap_or(ttl_ms)
    }

    /// The instant at which to renew `held`, on the holder's clock.
    ///
    /// It is `deadline - lead - jitter`, where the jitter is in
    /// `0..=jitter_window_ms(ttl)`, and it is never before the instant
    /// the lease was anchored (`deadline - ttl`).
    #[must_use]
    pub fn renew_at(&self, held: &HeldLease) -> u64 {
        let ttl = held.lease.granted_ttl_ms;
        let window = self.jitter_window_ms(ttl);
        let jitter = self.draw(RENEW_CONTEXT, held, 0) % window.saturating_add(1);
        let floor = held.deadline_ms.saturating_sub(ttl);
        held.deadline_ms
            .saturating_sub(self.lead_ms)
            .saturating_sub(jitter)
            .max(floor)
    }

    /// The delay before reconnect attempt `attempt` (counted from 0) for
    /// `held`: a draw in `0..=min(cap, base * 2^attempt)`.
    #[must_use]
    pub fn reconnect_delay(&self, held: &HeldLease, attempt: u32) -> u64 {
        let ceiling = if attempt >= self.backoff_base_ms.leading_zeros() {
            self.backoff_cap_ms
        } else {
            (self.backoff_base_ms << attempt).min(self.backoff_cap_ms)
        };
        self.draw(RECONNECT_CONTEXT, held, attempt) % ceiling.saturating_add(1)
    }

    fn draw(&self, context: &[u8], held: &HeldLease, attempt: u32) -> u64 {
        let mut hasher = blake3::Hasher::new_keyed(&self.key);
        hasher.update(context);
        hasher.update(&held.lease.id.0.to_be_bytes());
        hasher.update(&held.lease.scope);
        hasher.update(&held.lease.epoch.to_be_bytes());
        hasher.update(&attempt.to_be_bytes());
        let digest = hasher.finalize();
        u64::from_be_bytes(
            digest
                .as_bytes()
                .first_chunk::<8>()
                .copied()
                .unwrap_or_default(),
        )
    }
}

/// What the grantor tells a renewal.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RenewalSlot {
    /// Renew now; the bucket had room.
    Now,
    /// Renew now although the bucket is full, because waiting would let
    /// the lease lapse.
    NowOverLimit,
    /// Come back at this instant; it is still before the deadline less
    /// the lead.
    RetryAt(u64),
}

/// A grantor's count of renewals per time bucket.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StormGuard {
    bucket_ms: u64,
    max_per_bucket: u32,
    counts: BTreeMap<u64, u32>,
}

impl StormGuard {
    /// A guard that admits `max_per_bucket` renewals per `bucket_ms`.
    /// A zero bucket or limit is raised to one.
    #[must_use]
    pub fn new(bucket_ms: u64, max_per_bucket: u32) -> Self {
        Self {
            bucket_ms: bucket_ms.max(1),
            max_per_bucket: max_per_bucket.max(1),
            counts: BTreeMap::new(),
        }
    }

    /// Answers a renewal that arrives at `now_ms` for a lease whose
    /// grantor-side deadline is `deadline_ms`, from a holder that keeps
    /// `lead_ms` in hand.
    ///
    /// A retry instant is reserved in its bucket, so later renewals see
    /// it as taken.
    pub fn admit(&mut self, now_ms: u64, deadline_ms: u64, lead_ms: u64) -> RenewalSlot {
        self.forget_before(now_ms);
        let here = now_ms / self.bucket_ms;
        if self.take(here) {
            return RenewalSlot::Now;
        }
        let latest = deadline_ms.saturating_sub(lead_ms);
        let mut bucket = here;
        loop {
            bucket = match bucket.checked_add(1) {
                Some(next) => next,
                None => break,
            };
            let start = bucket.saturating_mul(self.bucket_ms);
            if start > latest || start <= now_ms {
                break;
            }
            if self.take(bucket) {
                return RenewalSlot::RetryAt(start);
            }
        }
        let count = self.counts.entry(here).or_default();
        *count = count.saturating_add(1);
        RenewalSlot::NowOverLimit
    }

    /// How many renewals the bucket holding `at_ms` has taken.
    #[must_use]
    pub fn taken(&self, at_ms: u64) -> u32 {
        self.counts
            .get(&(at_ms / self.bucket_ms))
            .copied()
            .unwrap_or(0)
    }

    fn take(&mut self, bucket: u64) -> bool {
        let count = self.counts.entry(bucket).or_default();
        if *count < self.max_per_bucket {
            *count += 1;
            true
        } else {
            false
        }
    }

    fn forget_before(&mut self, now_ms: u64) {
        let here = now_ms / self.bucket_ms;
        self.counts = self.counts.split_off(&here);
    }
}

/// The largest share, in permille, of `instants` that falls in one
/// `bucket_ms` bucket. Zero for no instants.
#[must_use]
pub fn worst_bucket_share(instants: &[u64], bucket_ms: u64) -> u32 {
    if instants.is_empty() {
        return 0;
    }
    let bucket_ms = bucket_ms.max(1);
    let mut counts: BTreeMap<u64, u64> = BTreeMap::new();
    for instant in instants {
        *counts.entry(instant / bucket_ms).or_default() += 1;
    }
    let worst = counts.values().copied().max().unwrap_or(0);
    let total = u64::try_from(instants.len()).unwrap_or(u64::MAX);
    u32::try_from(worst.saturating_mul(1000) / total).unwrap_or(1000)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use proptest::prelude::*;

    use super::*;
    use crate::lease::{LeaseDomain, LeaseId, WireLease};

    fn held(id: u64, ttl_ms: u64, received_at_ms: u64) -> HeldLease {
        WireLease {
            id: LeaseId(id),
            domain: LeaseDomain::Capability,
            holder: "holder".to_owned(),
            scope: [7; 32],
            epoch: 1,
            granted_ttl_ms: ttl_ms,
            renewable: true,
            max_renew_ttl_ms: ttl_ms,
        }
        .anchor(received_at_ms, 0)
    }

    fn plan() -> RenewalPlan {
        RenewalPlan::new([9; 32], 2_000, 250, 100, 30_000).unwrap()
    }

    #[test]
    fn a_plan_refuses_a_narrow_window_or_a_broken_backoff() {
        assert_eq!(
            RenewalPlan::new([0; 32], 0, 99, 1, 1),
            Err(PlanError::JitterOutOfRange(99))
        );
        assert_eq!(
            RenewalPlan::new([0; 32], 0, 1001, 1, 1),
            Err(PlanError::JitterOutOfRange(1001))
        );
        assert_eq!(
            RenewalPlan::new([0; 32], 0, 100, 0, 1),
            Err(PlanError::BadBackoff)
        );
        assert_eq!(
            RenewalPlan::new([0; 32], 0, 100, 5, 4),
            Err(PlanError::BadBackoff)
        );
    }

    #[test]
    fn a_burst_of_leases_granted_together_renews_spread_out() {
        // 1000 holders reconnect in the same instant after a partition
        // heals and get 60 s leases: a fixed lead would put every renewal
        // in one 1 s bucket.
        let plan = plan();
        let instants: Vec<u64> = (0..1000)
            .map(|id| plan.renew_at(&held(id, 60_000, 0)))
            .collect();
        assert!(worst_bucket_share(&instants, 1_000) < 100);
        let fixed: Vec<u64> = (0..1000).map(|_| 60_000 - 2_000).collect();
        assert_eq!(worst_bucket_share(&fixed, 1_000), 1000);
    }

    #[test]
    fn the_same_lease_renews_at_the_same_instant_and_another_key_moves_it() {
        let lease = held(42, 60_000, 0);
        assert_eq!(plan().renew_at(&lease), plan().renew_at(&lease));
        let other = RenewalPlan::new([1; 32], 2_000, 250, 100, 30_000).unwrap();
        let moved = (0..64).any(|id| {
            let lease = held(id, 60_000, 0);
            other.renew_at(&lease) != plan().renew_at(&lease)
        });
        assert!(moved);
    }

    #[test]
    fn reconnect_delays_grow_to_the_cap_and_spread() {
        let plan = plan();
        let lease = held(3, 60_000, 0);
        for attempt in 0..80 {
            let ceiling = (100_u128 << attempt).min(30_000);
            assert!(u128::from(plan.reconnect_delay(&lease, attempt)) <= ceiling);
        }
        let first: Vec<u64> = (0..500)
            .map(|id| plan.reconnect_delay(&held(id, 60_000, 0), 8))
            .collect();
        assert!(worst_bucket_share(&first, 1_000) < 200);
    }

    #[test]
    fn a_full_bucket_defers_only_while_the_lease_can_wait() {
        let mut guard = StormGuard::new(1_000, 2);
        assert_eq!(guard.admit(10, 60_000, 2_000), RenewalSlot::Now);
        assert_eq!(guard.admit(20, 60_000, 2_000), RenewalSlot::Now);
        assert_eq!(guard.admit(30, 60_000, 2_000), RenewalSlot::RetryAt(1_000));
        assert_eq!(guard.taken(1_000), 1);
        // A lease two seconds from its deadline cannot be pushed to the
        // next bucket and still keep its lead: admit it over the limit.
        assert_eq!(guard.admit(40, 2_500, 2_000), RenewalSlot::NowOverLimit);
        assert_eq!(guard.taken(40), 3);
    }

    #[test]
    fn old_buckets_are_forgotten() {
        let mut guard = StormGuard::new(1_000, 1);
        assert_eq!(guard.admit(0, 60_000, 0), RenewalSlot::Now);
        assert_eq!(guard.admit(5_000, 60_000, 0), RenewalSlot::Now);
        assert_eq!(guard.taken(0), 0);
    }

    proptest! {
        #[test]
        fn renew_at_stays_inside_its_window(
            id in any::<u64>(),
            ttl in 1_u64..10_000_000,
            received in 0_u64..1_000_000_000,
            lead in 0_u64..20_000,
            permille in MIN_JITTER_PERMILLE..=MAX_JITTER_PERMILLE,
        ) {
            let plan = RenewalPlan::new([5; 32], lead, permille, 1, 1).unwrap();
            let lease = held(id, ttl, received);
            let at = plan.renew_at(&lease);
            let window = plan.jitter_window_ms(ttl);
            prop_assert!(at >= lease.deadline_ms.saturating_sub(ttl));
            prop_assert!(at <= lease.deadline_ms.saturating_sub(lead).max(received));
            prop_assert!(
                at >= lease.deadline_ms.saturating_sub(lead).saturating_sub(window)
                    .max(received)
            );
        }

        #[test]
        fn the_guard_never_defers_a_renewal_past_its_lead(
            arrivals in proptest::collection::vec((0_u64..10_000, 1_u64..20_000), 1..200),
            lead in 0_u64..5_000,
            limit in 1_u32..5,
        ) {
            let mut guard = StormGuard::new(500, limit);
            let mut sorted = arrivals;
            sorted.sort_unstable();
            for (now, ttl) in sorted {
                let deadline = now + ttl;
                if let RenewalSlot::RetryAt(at) = guard.admit(now, deadline, lead) {
                    prop_assert!(at > now);
                    prop_assert!(at <= deadline.saturating_sub(lead));
                }
            }
        }
    }
}
