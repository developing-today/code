//! Delegated lease renewal (#21470, slice 3 of
//! `doc/2026-12-09T19-35-00Z_design_id-lease-unified-contract`).
//!
//! A holder that will be away (a phone asleep, a laptop offline) can let
//! a member relay keep its leases alive, the way Jini's
//! `LeaseRenewalService` does. The relay gets a narrow, renew-only
//! capability:
//!
//! - it names exactly which of the holder's leases the relay may renew,
//!   and the relay may renew nothing else;
//! - it is itself a lease ([`LeaseDomain::Capability`]) held by the
//!   relay, so it lapses on its own if the relay stops renewing it or
//!   the grantor stops granting it, and the holder can cancel it;
//! - it cannot cancel, re-scope or widen anything: a renewal through it
//!   is an ordinary renewal for the holder, under the same policy
//!   ceilings, and keeps each lease's epoch.

use std::collections::{BTreeMap, BTreeSet};

use thiserror::Error;

use crate::lease::{LeaseDomain, LeaseError, LeaseId, LeaseTable, WireLease};

/// The grantor's record of one renew-only delegation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RenewalDelegation {
    /// The relay allowed to renew.
    pub delegate: String,
    /// Whose leases it renews.
    pub holder: String,
    /// The holder's leases it may renew, and no others.
    pub leases: BTreeSet<LeaseId>,
    /// The capability lease that keeps this delegation alive.
    pub delegation: LeaseId,
}

/// Why a delegation or a delegated renewal was refused.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum DelegationError {
    /// Nothing was named to delegate.
    #[error("a delegation must name at least one lease")]
    Empty,
    /// The relay presenting the renewal is not the delegate.
    #[error("{0} is not the delegate")]
    NotDelegate(String),
    /// The lease is not one this delegation covers.
    #[error("lease {0:?} is not covered by the delegation")]
    NotCovered(LeaseId),
    /// The delegation's own lease lapsed, was cancelled, or is no
    /// longer the relay's capability.
    #[error("the delegation lease {0:?} is no longer live")]
    DelegationLapsed(LeaseId),
    /// The holder or delegate identifier is empty or whitespace-only.
    #[error("holder and delegate identifiers must not be empty or whitespace-only")]
    InvalidPrincipal,
    /// A holder cannot delegate renewal authority to itself.
    #[error("holder cannot delegate renewal authority to itself")]
    SelfDelegation,
    /// The grantor refused the underlying lease operation.
    #[error(transparent)]
    Lease(#[from] LeaseError),
}

impl RenewalDelegation {
    /// Lets `delegate` renew `leases` for `holder`, under a capability
    /// lease on `scope` for at most `desired_ttl_ms`.
    ///
    /// Every lease named must be live and held by `holder` now, so a
    /// holder can only delegate what is its own.
    ///
    /// # Errors
    ///
    /// [`DelegationError::Empty`] for no leases,
    /// [`DelegationError::Lease`] with [`LeaseError::Unknown`],
    /// [`LeaseError::Expired`] or [`LeaseError::WrongHolder`] for a lease
    /// that is not the holder's live lease, or whatever the capability
    /// grant refuses (for example no capability policy).
    pub fn grant(
        table: &mut LeaseTable,
        holder: &str,
        delegate: &str,
        leases: BTreeSet<LeaseId>,
        scope: [u8; 32],
        desired_ttl_ms: u64,
        now_ms: u64,
    ) -> Result<(Self, WireLease), DelegationError> {
        if holder.trim().is_empty() || delegate.trim().is_empty() {
            return Err(DelegationError::InvalidPrincipal);
        }
        if holder == delegate {
            return Err(DelegationError::SelfDelegation);
        }
        if leases.is_empty() {
            return Err(DelegationError::Empty);
        }
        for id in &leases {
            let lease = table.live_lease(*id, now_ms).ok_or_else(|| {
                // Still in the table but not live now: it lapsed and
                // was not reaped yet (every grant is live at time 0).
                if table.is_live(*id, 0) {
                    LeaseError::Expired(*id)
                } else {
                    LeaseError::Unknown(*id)
                }
            })?;
            if lease.holder != holder {
                return Err(LeaseError::WrongHolder(*id).into());
            }
            if !lease.renewable || lease.max_renew_ttl_ms == 0 {
                return Err(LeaseError::NotRenewable(*id).into());
            }
        }
        let capability = table.grant(
            LeaseDomain::Capability,
            delegate,
            scope,
            desired_ttl_ms,
            now_ms,
        )?;
        Ok((
            Self {
                delegate: delegate.to_owned(),
                holder: holder.to_owned(),
                leases,
                delegation: capability.id,
            },
            capability,
        ))
    }

    /// `presenter` renews `id` for the holder through this delegation.
    ///
    /// # Errors
    ///
    /// [`DelegationError::NotDelegate`],
    /// [`DelegationError::NotCovered`],
    /// [`DelegationError::DelegationLapsed`], or the renewal's own
    /// [`LeaseError`].
    pub fn renew(
        &self,
        table: &mut LeaseTable,
        presenter: &str,
        id: LeaseId,
        desired_ttl_ms: u64,
        now_ms: u64,
    ) -> Result<WireLease, DelegationError> {
        self.check(table, presenter, now_ms)?;
        if id == self.delegation || !self.leases.contains(&id) {
            return Err(DelegationError::NotCovered(id));
        }
        Ok(table.renew(id, &self.holder, desired_ttl_ms, now_ms)?)
    }

    /// Renews many covered leases at once, answering each on its own.
    pub fn renew_all(
        &self,
        table: &mut LeaseTable,
        presenter: &str,
        requests: &BTreeMap<LeaseId, u64>,
        now_ms: u64,
    ) -> BTreeMap<LeaseId, Result<WireLease, DelegationError>> {
        requests
            .iter()
            .map(|(id, desired)| (*id, self.renew(table, presenter, *id, *desired, now_ms)))
            .collect()
    }

    fn check(
        &self,
        table: &LeaseTable,
        presenter: &str,
        now_ms: u64,
    ) -> Result<(), DelegationError> {
        if presenter != self.delegate {
            return Err(DelegationError::NotDelegate(presenter.to_owned()));
        }
        let live = table
            .live_lease(self.delegation, now_ms)
            .is_some_and(|lease| {
                lease.domain == LeaseDomain::Capability && lease.holder == self.delegate
            });
        if live {
            Ok(())
        } else {
            Err(DelegationError::DelegationLapsed(self.delegation))
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use crate::lease::{CancelOutcome, LeasePolicy};

    const HOLDER: &str = "phone";
    const RELAY: &str = "relay";

    fn policy(max_ttl_ms: u64, exclusive: bool) -> LeasePolicy {
        LeasePolicy {
            max_ttl_ms,
            max_renew_ttl_ms: max_ttl_ms,
            renewable: true,
            exclusive,
        }
    }

    /// A table with one world session held by the phone, delegated to
    /// the relay for 5 s.
    fn delegated() -> (LeaseTable, WireLease, RenewalDelegation) {
        let mut table = LeaseTable::new();
        table.set_policy(LeaseDomain::WorldSession, policy(10_000, true));
        table.set_policy(LeaseDomain::Capability, policy(5_000, false));
        let session = table
            .grant(LeaseDomain::WorldSession, HOLDER, [1; 32], 10_000, 0)
            .unwrap();
        let (delegation, _) = RenewalDelegation::grant(
            &mut table,
            HOLDER,
            RELAY,
            BTreeSet::from([session.id]),
            [9; 32],
            60_000,
            0,
        )
        .unwrap();
        (table, session, delegation)
    }

    #[test]
    fn the_relay_keeps_the_holders_lease_alive() {
        let (mut table, session, delegation) = delegated();
        let renewed = delegation
            .renew(&mut table, RELAY, session.id, 10_000, 4_000)
            .unwrap();
        // Still the holder's lease, same epoch, capped by policy.
        assert_eq!(renewed.holder, HOLDER);
        assert_eq!(renewed.epoch, session.epoch);
        assert_eq!(renewed.granted_ttl_ms, 10_000);
        assert!(table.is_live(session.id, 13_999));
    }

    #[test]
    fn only_the_delegate_may_renew() {
        let (mut table, session, delegation) = delegated();
        assert_eq!(
            delegation.renew(&mut table, "mallory", session.id, 1_000, 1_000),
            Err(DelegationError::NotDelegate("mallory".to_owned()))
        );
    }

    #[test]
    fn uncovered_leases_are_refused() {
        let (mut table, _session, delegation) = delegated();
        let other = table
            .grant(LeaseDomain::WorldSession, HOLDER, [2; 32], 10_000, 0)
            .unwrap();
        assert_eq!(
            delegation.renew(&mut table, RELAY, other.id, 1_000, 1_000),
            Err(DelegationError::NotCovered(other.id))
        );
    }

    #[test]
    fn the_delegation_lapses_on_its_own() {
        let (mut table, session, delegation) = delegated();
        // The capability was capped at 5 s.
        assert_eq!(
            delegation.renew(&mut table, RELAY, session.id, 1_000, 5_000),
            Err(DelegationError::DelegationLapsed(delegation.delegation))
        );
    }

    #[test]
    fn cancelling_the_capability_revokes_the_delegation() {
        let (mut table, session, delegation) = delegated();
        assert_eq!(
            table.cancel(delegation.delegation, RELAY),
            Ok(CancelOutcome::Cancelled)
        );
        assert_eq!(
            delegation.renew(&mut table, RELAY, session.id, 1_000, 1_000),
            Err(DelegationError::DelegationLapsed(delegation.delegation))
        );
    }

    #[test]
    fn a_holder_cannot_delegate_someone_elses_lease() {
        let (mut table, _session, _delegation) = delegated();
        let theirs = table
            .grant(LeaseDomain::WorldSession, "laptop", [3; 32], 10_000, 0)
            .unwrap();
        assert_eq!(
            RenewalDelegation::grant(
                &mut table,
                HOLDER,
                RELAY,
                BTreeSet::from([theirs.id]),
                [9; 32],
                1_000,
                0,
            ),
            Err(DelegationError::Lease(LeaseError::WrongHolder(theirs.id)))
        );
    }

    #[test]
    fn an_empty_or_lapsed_delegation_is_refused() {
        let (mut table, session, _delegation) = delegated();
        assert_eq!(
            RenewalDelegation::grant(&mut table, HOLDER, RELAY, BTreeSet::new(), [9; 32], 1, 0),
            Err(DelegationError::Empty)
        );
        assert_eq!(
            RenewalDelegation::grant(
                &mut table,
                HOLDER,
                RELAY,
                BTreeSet::from([session.id]),
                [9; 32],
                1_000,
                10_000,
            ),
            Err(DelegationError::Lease(LeaseError::Expired(session.id)))
        );
    }

    #[test]
    fn batched_renewal_answers_each_lease_on_its_own() {
        let (mut table, session, delegation) = delegated();
        let requests = BTreeMap::from([(session.id, 2_000), (LeaseId(99), 2_000)]);
        let answers = delegation.renew_all(&mut table, RELAY, &requests, 1_000);
        assert!(answers[&session.id].is_ok());
        assert_eq!(
            answers[&LeaseId(99)],
            Err(DelegationError::NotCovered(LeaseId(99)))
        );
    }

    #[test]
    fn self_delegation_blank_principals_and_nonrenewable_leases_are_refused() {
        let (mut table, session, _) = delegated();
        assert_eq!(
            RenewalDelegation::grant(
                &mut table,
                HOLDER,
                HOLDER,
                BTreeSet::from([session.id]),
                [9; 32],
                1_000,
                0,
            ),
            Err(DelegationError::SelfDelegation)
        );
        assert_eq!(
            RenewalDelegation::grant(
                &mut table,
                HOLDER,
                "   ",
                BTreeSet::from([session.id]),
                [9; 32],
                1_000,
                0,
            ),
            Err(DelegationError::InvalidPrincipal)
        );
        table.set_policy(
            LeaseDomain::GrantHold,
            LeasePolicy {
                max_ttl_ms: 5_000,
                max_renew_ttl_ms: 0,
                renewable: false,
                exclusive: false,
            },
        );
        let hold = table
            .grant(LeaseDomain::GrantHold, HOLDER, [4; 32], 5_000, 0)
            .unwrap();
        assert_eq!(
            RenewalDelegation::grant(
                &mut table,
                HOLDER,
                RELAY,
                BTreeSet::from([hold.id]),
                [9; 32],
                1_000,
                0,
            ),
            Err(DelegationError::Lease(LeaseError::NotRenewable(hold.id)))
        );
    }

    #[test]
    fn delegation_cannot_renew_its_own_capability_lease() {
        let (mut table, _session, mut delegation) = delegated();
        delegation.leases.insert(delegation.delegation);
        assert_eq!(
            delegation.renew(&mut table, RELAY, delegation.delegation, 1_000, 1_000),
            Err(DelegationError::NotCovered(delegation.delegation))
        );
    }
}
