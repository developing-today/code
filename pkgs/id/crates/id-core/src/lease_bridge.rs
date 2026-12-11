//! Bridge from the unified lease contract (`lease`) to the holder-side
//! batched map (`lease_map`).
//!
//! `lease::LeaseTable` is the grantor: it holds the authoritative deadline
//! and answers a renewal per lease. `lease_map::LeaseMap` is the holder:
//! it keeps every lease the holder believes it holds, keyed by the grantor's
//! lease id and fenced by epoch. This module joins them for one batched
//! renewal round: the holder asks for a relative duration per live lease,
//! the grantor answers each on its own, and the answers are written back
//! onto the holder's map (minus the reply transit margin).
//!
//! Only relative time crosses: the map stores absolute local ticks derived
//! from the TTL the grantor answered, never the grantor's clock. The module
//! reads no clock and performs no I/O.
//!
//! Oracle: the #21470 unified lease design — Jini `LeaseMap` batched
//! renewal, relative-duration wire time anchored per side, and per-lease
//! answers for leases that cannot renew.

use std::collections::BTreeMap;

use crate::lease::{LeaseError, LeaseId, LeaseTable, WireLease};
use crate::lease_map::{LeaseKey, LeaseMap, RenewFailure};

/// One lease's result from a batched round trip with the grantor.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BatchRenewal {
    /// The grantor renewed it; the holder now believes the local deadline.
    Renewed {
        /// The renewed wire lease, relative time intact.
        lease: WireLease,
        /// The holder's local deadline after applying the answer, with the
        /// reply transit margin subtracted.
        deadline: u64,
    },
    /// The grantor refused it; the reason as the holder now knows it.
    Failed(LeaseError),
}

/// Track a received unified lease in the holder's `LeaseMap`.
///
/// `received_at` and `margin` are holder-local monotonic ticks. The margin
/// accounts for reply transit, so the holder never believes the lease ends
/// later than the grantor does; a margin that consumes the whole TTL leaves
/// the lease expired rather than accidentally extended.
pub fn track_received(
    map: &mut LeaseMap,
    lease: &WireLease,
    received_at: u64,
    margin: u64,
) -> Result<(), RenewFailure> {
    let remaining = lease.granted_ttl_ms.saturating_sub(margin);
    map.register(
        lease.id.0,
        received_at.saturating_add(remaining),
        lease.epoch,
    )
}

/// Renew every lease the holder believes live in one round trip.
///
/// Requests are built only from map entries that are not cancelled and not
/// already expired at `now`; each asks for `requested_ttl`, which the
/// grantor caps per its policy. Every answer is applied back to the map:
/// a renewal sets the local deadline to `now + granted_ttl - margin`, and a
/// grantor refusal that means the lease is gone (`Unknown` or `Expired`)
/// marks the local entry expired so a later round does not ask again.
/// Other refusals leave the entry as it was. Answers come in map key order.
pub fn renew_against(
    map: &mut LeaseMap,
    holder: &str,
    table: &mut LeaseTable,
    requested_ttl: u64,
    now: u64,
    margin: u64,
) -> Vec<(LeaseId, BatchRenewal)> {
    let requests: BTreeMap<LeaseId, u64> = map
        .live_keys(now)
        .into_iter()
        .map(|key| (LeaseId(key), requested_ttl))
        .collect();
    let answers = table.renew_all(holder, &requests, now);
    let mut outcomes = Vec::with_capacity(answers.len());
    for (id, answer) in answers {
        let outcome = match answer {
            Ok(lease) => {
                let deadline = now
                    .saturating_add(lease.granted_ttl_ms)
                    .saturating_sub(margin);
                map.set_expiry(id.0, deadline);
                BatchRenewal::Renewed { lease, deadline }
            }
            Err(error) => {
                if matches!(error, LeaseError::Unknown(_) | LeaseError::Expired(_)) {
                    map.set_expiry(id.0, now);
                }
                BatchRenewal::Failed(error)
            }
        };
        outcomes.push((id, outcome));
    }
    outcomes
}

#[cfg(test)]
mod tests {
    use super::{BatchRenewal, renew_against, track_received};
    use crate::lease::{LeaseDomain, LeaseError, LeaseId, LeasePolicy, LeaseTable, WireLease};
    use crate::lease_map::{LeaseMap, RenewFailure, RenewOutcome};

    const SCOPE: [u8; 32] = [3; 32];

    fn table() -> LeaseTable {
        let mut table = LeaseTable::new();
        table.set_policy(
            LeaseDomain::Capability,
            LeasePolicy {
                max_ttl_ms: 60_000,
                max_renew_ttl_ms: 30_000,
                renewable: true,
                exclusive: false,
            },
        );
        table
    }

    fn wire(id: u64, epoch: u64, ttl: u64) -> WireLease {
        WireLease {
            id: LeaseId(id),
            domain: LeaseDomain::Capability,
            holder: "alice".to_owned(),
            scope: SCOPE,
            epoch,
            granted_ttl_ms: ttl,
            renewable: true,
            max_renew_ttl_ms: 100,
        }
    }

    /// Oracle: #21470 contract — one batched round trip, relative TTL on the
    /// wire, each side anchors on its own clock, per-lease answers.
    #[test]
    fn one_round_trip_renews_a_batch_and_writes_each_answer_back() {
        let mut table = table();
        let a = table
            .grant(LeaseDomain::Capability, "alice", SCOPE, 1_000, 0)
            .unwrap();
        let b = table
            .grant(LeaseDomain::Capability, "alice", [4; 32], 1_000, 0)
            .unwrap();
        let mut map = LeaseMap::new();
        track_received(&mut map, &a, 0, 0).unwrap();
        track_received(&mut map, &b, 0, 0).unwrap();

        let answers = renew_against(&mut map, "alice", &mut table, 5_000, 200, 0);
        assert_eq!(answers.len(), 2);
        for (id, outcome) in &answers {
            assert!(
                matches!(outcome, BatchRenewal::Renewed { .. }),
                "{id:?}: {outcome:?}"
            );
        }
        assert_eq!(map.expires_at(a.id.0), Some(5_200));
        assert_eq!(map.expires_at(b.id.0), Some(5_200));
        // The grantor's own view moved too, and it kept the epoch.
        let granted = table.renew(a.id, "alice", 5_000, 200).unwrap();
        assert_eq!(granted.epoch, a.epoch);
    }

    #[test]
    fn renewal_is_capped_by_the_grantor_policy() {
        let mut table = table();
        let lease = table
            .grant(LeaseDomain::Capability, "alice", SCOPE, 1_000, 0)
            .unwrap();
        let mut map = LeaseMap::new();
        track_received(&mut map, &lease, 0, 0).unwrap();
        let answers = renew_against(&mut map, "alice", &mut table, 60_000, 100, 10);
        // max_renew_ttl_ms is 30_000; margin 10 shortens the local deadline.
        assert_eq!(
            answers,
            vec![(
                lease.id,
                BatchRenewal::Renewed {
                    lease: table.live_lease(lease.id, 100).unwrap().clone(),
                    deadline: 100 + 30_000 - 10,
                }
            )]
        );
        assert_eq!(map.expires_at(lease.id.0), Some(30_090));
    }

    #[test]
    fn a_locally_expired_lease_is_not_asked_and_stays_expired() {
        let mut table = table();
        let lease = table
            .grant(LeaseDomain::Capability, "alice", SCOPE, 100, 0)
            .unwrap();
        let mut map = LeaseMap::new();
        track_received(&mut map, &lease, 0, 0).unwrap();
        // The holder now believes it expired; it is not in the request.
        assert!(renew_against(&mut map, "alice", &mut table, 5_000, 150, 0).is_empty());
        assert_eq!(map.expires_at(lease.id.0), Some(100));
        assert_eq!(
            map.renew_all(150, 5_000),
            vec![(lease.id.0, RenewOutcome::Failed(RenewFailure::Expired))]
        );
    }

    #[test]
    fn a_grantor_that_no_longer_has_the_lease_marks_it_expired_locally() {
        let mut table = table();
        let lease = table
            .grant(LeaseDomain::Capability, "alice", SCOPE, 1_000, 0)
            .unwrap();
        let mut map = LeaseMap::new();
        track_received(&mut map, &lease, 0, 0).unwrap();
        // The grantor reaped it while the holder still believed it live.
        table.reap(1_000);
        let answers = renew_against(&mut map, "alice", &mut table, 5_000, 900, 0);
        // The holder believed it live at 900 (deadline 1000), so it asked.
        assert_eq!(answers.len(), 1);
        assert!(matches!(
            &answers[0].1,
            BatchRenewal::Failed(LeaseError::Unknown(_))
        ));
        // Now it is locally expired, so the next round asks nothing.
        assert_eq!(map.expires_at(lease.id.0), Some(900));
        assert!(renew_against(&mut map, "alice", &mut table, 5_000, 900, 0).is_empty());
    }

    #[test]
    fn a_holder_mismatch_is_refused_and_leaves_the_local_deadline() {
        let mut table = table();
        let lease = table
            .grant(LeaseDomain::Capability, "bob", SCOPE, 1_000, 0)
            .unwrap();
        let mut map = LeaseMap::new();
        track_received(&mut map, &lease, 0, 0).unwrap();
        let answers = renew_against(&mut map, "alice", &mut table, 5_000, 100, 0);
        assert_eq!(answers.len(), 1);
        assert!(matches!(
            &answers[0].1,
            BatchRenewal::Failed(LeaseError::WrongHolder(_))
        ));
        assert_eq!(map.expires_at(lease.id.0), Some(1_000));
    }

    #[test]
    fn a_cancelled_lease_is_not_renewed_and_reports_on_the_map() {
        let mut map = LeaseMap::new();
        assert!(map.register(7, 1_000, 2).is_ok());
        assert!(map.cancel(7));
        assert!(renew_against(&mut map, "alice", &mut table(), 5_000, 100, 0).is_empty());
        assert_eq!(
            map.renew_all(100, 5_000),
            vec![(7, RenewOutcome::Failed(RenewFailure::Cancelled))]
        );
    }

    /// Oracle: mismatched holder/grantor generations must change neither side.
    #[test]
    fn mismatched_epoch_does_not_mutate_either_side() {
        for expected_epoch in [0, 2] {
            let mut table = table();
            let lease = table.grant(LeaseDomain::Capability, "alice", SCOPE, 1_000, 0).unwrap();
            let mut map = LeaseMap::new();
            map.register(lease.id.0, 1_000, expected_epoch).unwrap();
            let answers = renew_against(&mut map, "alice", &mut table, 5_000, 100, 0);
            assert!(matches!(answers[0].1, BatchRenewal::Failed(LeaseError::StaleEpoch { presented, current }) if presented == expected_epoch && current == lease.epoch));
            assert_eq!(map.expires_at(lease.id.0), Some(1_000));
            assert_eq!(table.live_lease(lease.id, 100), Some(&lease));
            assert!(!table.is_live(lease.id, 1_000));
        }
    }

    /// Oracle: both bridge paths use WireLease::anchor's saturating duration arithmetic.
    #[test]
    fn renewal_margin_cannot_move_deadline_before_receipt() {
        let mut table = table();
        let lease = table.grant(LeaseDomain::Capability, "alice", SCOPE, 1_000, 0).unwrap();
        let mut map = LeaseMap::new();
        track_received(&mut map, &lease, 0, 0).unwrap();
        renew_against(&mut map, "alice", &mut table, 5, 100, u64::MAX);
        assert_eq!(map.expires_at(lease.id.0), Some(100));
    }

    #[test]
    fn transit_margin_can_consume_ttl_without_underflow() {
        let mut map = LeaseMap::new();
        track_received(&mut map, &wire(9, 1, 5), 20, 10).unwrap();
        assert_eq!(map.expires_at(9), Some(20));
        assert_eq!(
            map.renew_all(20, 10),
            vec![(9, RenewOutcome::Failed(RenewFailure::Expired))]
        );
    }
}
