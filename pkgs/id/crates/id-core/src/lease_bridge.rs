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
use crate::lease_map::{LeaseMap, RenewFailure};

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
    let deadline = lease.clone().anchor(received_at, margin).deadline_ms;
    map.register(lease.id.0, deadline, lease.epoch)
}

/// Renew every lease the holder believes live in one round trip.
///
/// The two sides keep independent monotonic clocks, so each takes its own
/// reading: `holder_now` decides which map entries are still live,
/// `grantor_now` is what the grantor evaluates its deadlines against, and
/// `reply_received_at` is the holder's reading when the batch answer came
/// back. The renewed deadline is anchored on the holder's clock — the
/// granted relative TTL minus `margin`, added to the receipt tick — never
/// on the grantor's clock and never by subtracting the margin after adding
/// the TTL (which would underflow near the TTL or overflow bounds).
///
/// Before the grantor is asked, each request's expected epoch (as the map
/// tracks it) is checked against the grantor's live lease at `grantor_now`.
/// A mismatch is a typed [`LeaseError::StaleEpoch`] answer and mutates
/// neither side: the map keeps its deadline and the grantor keeps the
/// superseding lease. It is reported in map key order alongside the
/// per-lease answers from the grantor.
///
/// Requests are built only from map entries that are not cancelled and not
/// already expired at `holder_now`; each asks for `requested_ttl`, which the
/// grantor caps per its policy. Every answer is applied back to the map:
/// a renewal sets the local deadline to the anchored tick, and a grantor
/// refusal that means the lease is gone (`Unknown` or `Expired`) marks the
/// local entry expired at `holder_now` so a later round does not ask again.
/// Other refusals leave the entry as it was.
pub fn renew_against(
    map: &mut LeaseMap,
    holder: &str,
    table: &mut LeaseTable,
    requested_ttl: u64,
    holder_now: u64,
    grantor_now: u64,
    reply_received_at: u64,
    margin: u64,
) -> Vec<(LeaseId, BatchRenewal)> {
    let expected_epochs: BTreeMap<LeaseId, u64> = map
        .live_entries(holder_now)
        .into_iter()
        .map(|(key, epoch)| (LeaseId(key), epoch))
        .collect();
    let mut answers = BTreeMap::new();
    let mut requests = BTreeMap::new();
    for (&id, &expected) in &expected_epochs {
        // Compare to this live lease's epoch, not the scope high-water mark:
        // LeaseTable's preexisting scope and policy semantics are unchanged.
        match table.live_lease(id, grantor_now) {
            Some(granted) if granted.epoch != expected => {
                answers.insert(
                    id,
                    Err(LeaseError::StaleEpoch {
                        presented: expected,
                        current: granted.epoch,
                    }),
                );
            }
            _ => {
                requests.insert(id, requested_ttl);
            }
        }
    }
    answers.extend(table.renew_all(holder, &requests, grantor_now));
    answers
        .into_iter()
        .filter_map(|(id, answer)| {
            let epoch = *expected_epochs.get(&id)?;
            let outcome = match answer {
                Ok(lease) if lease.id != id => BatchRenewal::Failed(LeaseError::Unknown(id)),
                Ok(lease) if lease.epoch != epoch => BatchRenewal::Failed(LeaseError::StaleEpoch {
                    presented: epoch,
                    current: lease.epoch,
                }),
                Ok(lease) => {
                    let deadline = lease.clone().anchor(reply_received_at, margin).deadline_ms;
                    map.apply_expiry(id.0, epoch, deadline);
                    BatchRenewal::Renewed { lease, deadline }
                }
                Err(error) => {
                    if matches!(error, LeaseError::Unknown(_) | LeaseError::Expired(_)) {
                        map.apply_expiry(id.0, epoch, holder_now);
                    }
                    BatchRenewal::Failed(error)
                }
            };
            Some((id, outcome))
        })
        .collect()
}

#[cfg(test)]
#[expect(
    clippy::unwrap_used,
    reason = "invalid test fixtures or unexpected variants must fail the test"
)]
mod tests {
    use super::{BatchRenewal, renew_against, track_received};
    use crate::lease::{LeaseDomain, LeaseError, LeaseId, LeasePolicy, LeaseTable, WireLease};
    use crate::lease_map::{LeaseMap, RenewFailure, RenewOutcome};

    use proptest::prelude::*;

    const SCOPE: [u8; 32] = [3; 32];

    proptest! {
        /// Oracle: relative TTL anchored independently in each clock domain;
        /// grantor liveness changes exactly at `grantor_now` + granted `TTL`.
        #[test]
        fn clock_offsets_do_not_cross_domains(
            holder_start in 0u64..1_000_000,
            grantor_start in 0u64..1_000_000,
            elapsed in 0u64..500,
            transit in 0u64..100,
            ttl in 1u64..60_000,
            margin in any::<u64>(),
        ) {
            let mut table = table();
            let lease = table.grant(LeaseDomain::Capability, "alice", SCOPE, 1_000, grantor_start).unwrap();
            let mut map = LeaseMap::new();
            track_received(&mut map, &lease, holder_start, 0).unwrap();
            let holder_now = holder_start + elapsed;
            let grantor_now = grantor_start + elapsed;
            let receipt = holder_now + transit;
            let answers = renew_against(&mut map, "alice", &mut table, ttl, holder_now, grantor_now, receipt, margin);
            let granted = ttl.min(30_000);
            let expected = receipt.saturating_add(granted.saturating_sub(margin));
            prop_assert!(matches!(&answers[0].1, BatchRenewal::Renewed { deadline, .. } if *deadline == expected), "renewal must use holder receipt anchor");
            prop_assert_eq!(map.expires_at(lease.id.0), Some(expected));
            prop_assert!(table.is_live(lease.id, grantor_now + granted - 1));
            prop_assert!(!table.is_live(lease.id, grantor_now + granted));
        }

        /// Oracle: canonical `WireLease::anchor`, including full u64 saturation.
        #[test]
        fn both_receipt_paths_use_canonical_anchor(
            receipt in any::<u64>(), margin in any::<u64>(), ttl in 1u64..60_000,
        ) {
            let mut table = table();
            let lease = table.grant(LeaseDomain::Capability, "alice", SCOPE, 1_000, 0).unwrap();
            let mut map = LeaseMap::new();
            track_received(&mut map, &lease, 0, 0).unwrap();
            let answers = renew_against(&mut map, "alice", &mut table, ttl, 100, 100, receipt, margin);
            if let BatchRenewal::Renewed { lease: renewed, deadline } = &answers[0].1 {
                let expected = renewed.clone().anchor(receipt, margin).deadline_ms;
                prop_assert_eq!(*deadline, expected);
                prop_assert_eq!(map.expires_at(lease.id.0), Some(expected));
                let mut received = LeaseMap::new();
                track_received(&mut received, renewed, receipt, margin).unwrap();
                prop_assert_eq!(received.expires_at(lease.id.0), Some(expected));
            } else { prop_assert!(false, "live matching lease must renew"); }
        }

        /// Oracle: any unequal expected epoch leaves both original deadlines
        /// and grantor wire terms unchanged, including epochs above the current one.
        #[test]
        fn every_epoch_mismatch_is_non_mutating(expected in any::<u64>().prop_filter("not current epoch", |e| *e != 1)) {
            let mut table = table();
            let lease = table.grant(LeaseDomain::Capability, "alice", SCOPE, 1_000, 0).unwrap();
            let mut map = LeaseMap::new();
            map.register(lease.id.0, 1_000, expected).unwrap();
            let answers = renew_against(&mut map, "alice", &mut table, 5_000, 100, 100, 200, 0);
            prop_assert_eq!(&answers[0].1, &BatchRenewal::Failed(LeaseError::StaleEpoch { presented: expected, current: 1 }));
            prop_assert_eq!(map.expires_at(lease.id.0), Some(1_000));
            prop_assert_eq!(table.live_lease(lease.id, 100), Some(&lease));
            prop_assert!(!table.is_live(lease.id, 1_000));
        }
    }

    /// Oracle: receipt + saturating(TTL - margin), not saturating(receipt + TTL) - margin.
    #[test]
    fn saturation_preserves_receipt_and_remaining_duration() {
        for (receipt, margin) in [(u64::MAX - 2, 4), (u64::MAX, 0), (u64::MAX, u64::MAX)] {
            let mut table = table();
            let lease = table
                .grant(LeaseDomain::Capability, "alice", SCOPE, 1_000, 0)
                .unwrap();
            let mut map = LeaseMap::new();
            track_received(&mut map, &lease, 0, 0).unwrap();
            renew_against(&mut map, "alice", &mut table, 5, 100, 100, receipt, margin);
            assert_eq!(
                map.expires_at(lease.id.0),
                Some(receipt.saturating_add(5u64.saturating_sub(margin)))
            );
        }
    }

    /// Oracle: stale generations fail per lease without stopping valid batch
    /// entries, and lease-local epochs (not scope high water) are compared.
    #[test]
    fn mixed_batch_preserves_order_and_only_renews_matching_generations() {
        let mut table = table();
        let stale = table
            .grant(LeaseDomain::Capability, "alice", SCOPE, 1_000, 0)
            .unwrap();
        // Same nonexclusive scope intentionally advances the scope epoch;
        // renewing the older live lease must retain LeaseTable's semantics.
        let valid = table
            .grant(LeaseDomain::Capability, "alice", SCOPE, 1_000, 0)
            .unwrap();
        let later = table
            .grant(LeaseDomain::Capability, "alice", SCOPE, 1_000, 0)
            .unwrap();
        let mut map = LeaseMap::new();
        map.register(stale.id.0, 1_000, stale.epoch + 1).unwrap();
        track_received(&mut map, &valid, 0, 0).unwrap();
        track_received(&mut map, &later, 0, 0).unwrap();
        map.cancel(later.id.0);
        let answers = renew_against(&mut map, "alice", &mut table, 5_000, 100, 100, 110, 0);
        assert_eq!(
            answers.iter().map(|(id, _)| *id).collect::<Vec<_>>(),
            vec![stale.id, valid.id]
        );
        assert_eq!(
            answers[0].1,
            BatchRenewal::Failed(LeaseError::StaleEpoch {
                presented: stale.epoch + 1,
                current: stale.epoch
            })
        );
        assert!(
            matches!(&answers[1].1, BatchRenewal::Renewed { lease, deadline: 5_110 } if lease.epoch == valid.epoch)
        );
        assert_eq!(map.expires_at(stale.id.0), Some(1_000));
        assert!(!table.is_live(stale.id, 1_000));
        assert!(!table.is_live(later.id, 1_000));
        assert!(table.is_live(valid.id, 1_000));
    }

    /// Oracle: a holder-local live lease cannot revive a grantor-expired lease,
    /// even when the holder's numeric tick is smaller than the grantor's.
    #[test]
    fn grantor_expiration_uses_only_grantor_clock() {
        let mut table = table();
        let lease = table
            .grant(LeaseDomain::Capability, "alice", SCOPE, 1_000, 10_000)
            .unwrap();
        let mut map = LeaseMap::new();
        track_received(&mut map, &lease, 0, 0).unwrap();
        let answers = renew_against(&mut map, "alice", &mut table, 5_000, 100, 11_000, 110, 0);
        assert_eq!(
            answers,
            vec![(
                lease.id,
                BatchRenewal::Failed(LeaseError::Expired(lease.id))
            )]
        );
        assert_eq!(map.expires_at(lease.id.0), Some(100));
        assert!(!table.is_live(lease.id, 11_000));
    }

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

        let answers = renew_against(&mut map, "alice", &mut table, 5_000, 200, 200, 200, 0);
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
        let answers = renew_against(&mut map, "alice", &mut table, 60_000, 100, 100, 100, 10);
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
        assert_eq!(
            renew_against(&mut map, "alice", &mut table, 5_000, 150, 150, 150, 0),
            Vec::new()
        );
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
        let answers = renew_against(&mut map, "alice", &mut table, 5_000, 900, 900, 900, 0);
        // The holder believed it live at 900 (deadline 1000), so it asked.
        assert_eq!(answers.len(), 1);
        assert!(matches!(
            &answers[0].1,
            BatchRenewal::Failed(LeaseError::Unknown(_))
        ));
        // Now it is locally expired, so the next round asks nothing.
        assert_eq!(map.expires_at(lease.id.0), Some(900));
        assert_eq!(
            renew_against(&mut map, "alice", &mut table, 5_000, 900, 900, 900, 0),
            Vec::new()
        );
    }

    #[test]
    fn a_holder_mismatch_is_refused_and_leaves_the_local_deadline() {
        let mut table = table();
        let lease = table
            .grant(LeaseDomain::Capability, "bob", SCOPE, 1_000, 0)
            .unwrap();
        let mut map = LeaseMap::new();
        track_received(&mut map, &lease, 0, 0).unwrap();
        let answers = renew_against(&mut map, "alice", &mut table, 5_000, 100, 100, 100, 0);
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
        assert_eq!(
            renew_against(&mut map, "alice", &mut table(), 5_000, 100, 100, 100, 0),
            Vec::new()
        );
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
            let lease = table
                .grant(LeaseDomain::Capability, "alice", SCOPE, 1_000, 0)
                .unwrap();
            let mut map = LeaseMap::new();
            map.register(lease.id.0, 1_000, expected_epoch).unwrap();
            let answers = renew_against(&mut map, "alice", &mut table, 5_000, 100, 100, 100, 0);
            assert!(
                matches!(answers[0].1, BatchRenewal::Failed(LeaseError::StaleEpoch { presented, current }) if presented == expected_epoch && current == lease.epoch)
            );
            assert_eq!(map.expires_at(lease.id.0), Some(1_000));
            assert_eq!(table.live_lease(lease.id, 100), Some(&lease));
            assert!(!table.is_live(lease.id, 1_000));
        }
    }

    /// Oracle: both bridge paths use `WireLease::anchor`'s saturating duration arithmetic.
    #[test]
    fn renewal_margin_cannot_move_deadline_before_receipt() {
        let mut table = table();
        let lease = table
            .grant(LeaseDomain::Capability, "alice", SCOPE, 1_000, 0)
            .unwrap();
        let mut map = LeaseMap::new();
        track_received(&mut map, &lease, 0, 0).unwrap();
        renew_against(&mut map, "alice", &mut table, 5, 100, 100, 100, u64::MAX);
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
