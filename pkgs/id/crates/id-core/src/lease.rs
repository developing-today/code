//! The unified lease primitive (#21470, slice 1).
//!
//! A lease is time-bounded authority that the grantor hands a holder and
//! that lapses unless it is renewed. The id code base has several leases
//! already (the migration operator lease, world write leases, admission
//! leases, namespace registrations), each with its own rules. This module
//! is the shared contract they can move onto, adapted from Jini's
//! distributed leasing (LE.2) and `NFSv4` fencing:
//!
//! - **Single-round negotiation.** The holder asks for a duration and the
//!   grantor answers with `min(desired, policy ceiling)` in the same reply.
//! - **Relative time on the wire.** A [`WireLease`] carries only the
//!   remaining duration (Jini's `Lease.DURATION`), never another machine's
//!   clock. Each side turns it into a deadline on its own monotonic clock,
//!   so a laptop with a wrong clock can neither kill nor immortalise a
//!   lease. All `now_ms` arguments here are that local clock.
//! - **Batched renewal.** [`LeaseTable::renew_all`] renews many leases for
//!   one holder in one call (Jini's `LeaseMap`).
//! - **Idempotent cancellation.** Cancelling a lease that is already gone
//!   is a no-op, so a retried cancel is safe.
//! - **Epoch fencing.** Every grant on a scope takes the next epoch for
//!   that scope, and epochs never go back. A write presenting an older
//!   epoch, or one whose lease lapsed, is refused by [`LeaseTable::check_fence`].
//!
//! What never expires stays out of this module on purpose: local user
//! ownership, local keys and local petnames are not leases. Signing the
//! wire form, delegated renewal and moving the existing leases onto this
//! contract are later slices; see
//! `doc/2026-12-09T19-35-00Z_design_id-lease-unified-contract/`.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use thiserror::Error;

/// A lease's identifier, unique within one grantor's [`LeaseTable`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct LeaseId(pub u64);

/// What a lease governs. Each domain has its own [`LeasePolicy`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LeaseDomain {
    /// A runtime capability or agent delegation passed to a guest.
    Capability,
    /// A pending economic hold or debit allowance.
    GrantHold,
    /// A live world or shell session (presence, input locks).
    WorldSession,
    /// The single writer of a scope, such as a world's write epoch.
    WriteEpoch,
    /// A global name or discovery registration.
    NamespaceRegistration,
}

/// The grantor's rules for one domain.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LeasePolicy {
    /// The longest first grant, in milliseconds.
    pub max_ttl_ms: u64,
    /// The longest single renewal, in milliseconds.
    pub max_renew_ttl_ms: u64,
    /// Whether leases in this domain may be renewed at all.
    pub renewable: bool,
    /// Whether at most one live lease may exist per scope (a single
    /// writer), so a second grant is refused until the first lapses or is
    /// cancelled.
    pub exclusive: bool,
}

/// A lease as it crosses the network: relative time only.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WireLease {
    /// The lease, as its grantor names it.
    pub id: LeaseId,
    /// What it governs.
    pub domain: LeaseDomain,
    /// Who holds it. A renewal or cancel by anyone else is refused.
    pub holder: String,
    /// Digest of exactly what was granted, so a lease cannot be stretched
    /// over a wider scope than it was issued for.
    pub scope: [u8; 32],
    /// The fencing epoch for `scope`; later grants carry larger epochs.
    pub epoch: u64,
    /// How long the lease had left when the grantor sent it.
    pub granted_ttl_ms: u64,
    /// Whether the holder may renew it, subject to current grantor policy.
    pub renewable: bool,
    /// The advertised renewal ceiling; current grantor policy may be stricter.
    pub max_renew_ttl_ms: u64,
}

impl WireLease {
    /// Anchors a received lease on the holder's own clock.
    ///
    /// `received_at_ms` is the holder's monotonic clock when the reply
    /// arrived, and `margin_ms` covers the time the reply spent in flight
    /// (an RTT estimate), so the holder always believes the lease ends no
    /// later than the grantor does.
    pub const fn anchor(self, received_at_ms: u64, margin_ms: u64) -> HeldLease {
        let deadline_ms =
            received_at_ms.saturating_add(self.granted_ttl_ms.saturating_sub(margin_ms));
        HeldLease {
            lease: self,
            deadline_ms,
        }
    }
}

/// A lease as its holder keeps it, anchored on the holder's clock.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HeldLease {
    /// The lease as it was received.
    pub lease: WireLease,
    /// The holder's own deadline: the lease is live strictly before it.
    pub deadline_ms: u64,
}

impl HeldLease {
    /// Whether the holder may still act on the lease at `now_ms`.
    pub const fn is_live(&self, now_ms: u64) -> bool {
        now_ms < self.deadline_ms
    }

    /// How long the holder has left, zero once it lapsed.
    pub const fn remaining_ms(&self, now_ms: u64) -> u64 {
        self.deadline_ms.saturating_sub(now_ms)
    }
}

/// Why a lease operation was refused.
#[derive(Clone, Debug, PartialEq, Eq, Error)]
pub enum LeaseError {
    /// A grant or renewal asked for no time at all.
    #[error("a lease needs a duration above zero")]
    ZeroDuration,
    /// The grantor has no policy for the domain, so it grants nothing.
    #[error("no lease policy for {0:?}")]
    NoPolicy(LeaseDomain),
    /// The grantor does not know the lease, or it lapsed and was reaped.
    #[error("unknown lease {0:?}")]
    Unknown(LeaseId),
    /// The lease lapsed before the request.
    #[error("lease {0:?} has expired")]
    Expired(LeaseId),
    /// The lease's domain does not allow renewal.
    #[error("lease {0:?} cannot be renewed")]
    NotRenewable(LeaseId),
    /// Someone other than the holder asked.
    #[error("lease {0:?} is held by someone else")]
    WrongHolder(LeaseId),
    /// The scope already has a live exclusive lease.
    #[error("the scope is already leased as {0:?}")]
    Conflict(LeaseId),
    /// A write presented an epoch that is not the scope's current one.
    #[error("stale epoch {presented}; the scope is at {current}")]
    StaleEpoch {
        /// The epoch the writer presented.
        presented: u64,
        /// The scope's current epoch.
        current: u64,
    },
    /// No live lease covers the scope at that epoch.
    #[error("no live lease covers the scope")]
    NotLeased,
    /// The lease holder identifier is empty or whitespace-only.
    #[error("lease holder must not be empty or whitespace-only")]
    InvalidHolder,
    /// Advancing the scope's fencing epoch would overflow `u64::MAX`.
    #[error("lease fencing epoch overflow")]
    EpochOverflow,
    /// Allocating a new lease identifier would overflow `u64::MAX` or collide.
    #[error("lease identifier space exhausted")]
    IdExhausted,
}

/// What a cancel did. Both are success: cancel is idempotent.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CancelOutcome {
    /// The lease was live (or lapsed but not yet reaped) and is now gone.
    Cancelled,
    /// There was nothing to cancel, so nothing changed.
    AlreadyGone,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Granted {
    lease: WireLease,
    deadline_ms: u64,
}

/// A grantor's leases and the fencing epoch of every scope it has leased.
#[derive(Clone, Debug, Default)]
pub struct LeaseTable {
    policies: BTreeMap<LeaseDomain, LeasePolicy>,
    leases: BTreeMap<LeaseId, Granted>,
    epochs: BTreeMap<(LeaseDomain, [u8; 32]), u64>,
    next_id: u64,
}

impl LeaseTable {
    /// A table that grants nothing until a policy is set for a domain.
    pub fn new() -> Self {
        Self::default()
    }

    /// Sets (or replaces) the policy for `domain` without changing existing
    /// grants or deadlines. Future renewals require both the lease's stored
    /// permission and the current policy's permission, and use the lesser of
    /// their renewal ceilings. A successful renewal stores that lesser ceiling,
    /// so later policy relaxation cannot widen already advertised authority.
    /// A refused renewal leaves the existing grant and deadline unchanged.
    pub fn set_policy(&mut self, domain: LeaseDomain, policy: LeasePolicy) {
        self.policies.insert(domain, policy);
    }

    /// Grants a lease on `scope` to `holder` for at most `desired_ttl_ms`.
    ///
    /// The grant takes the scope's next epoch. In an exclusive domain it is
    /// refused while another live lease holds the scope.
    pub fn grant(
        &mut self,
        domain: LeaseDomain,
        holder: impl Into<String>,
        scope: [u8; 32],
        desired_ttl_ms: u64,
        now_ms: u64,
    ) -> Result<WireLease, LeaseError> {
        let holder = holder.into();
        if holder.trim().is_empty() {
            return Err(LeaseError::InvalidHolder);
        }
        if desired_ttl_ms == 0 {
            return Err(LeaseError::ZeroDuration);
        }
        let policy = *self
            .policies
            .get(&domain)
            .ok_or(LeaseError::NoPolicy(domain))?;
        if policy.exclusive
            && let Some((id, _)) = self.leases.iter().find(|(_, granted)| {
                granted.lease.domain == domain
                    && granted.lease.scope == scope
                    && now_ms < granted.deadline_ms
            })
        {
            return Err(LeaseError::Conflict(*id));
        }
        let granted_ttl_ms = desired_ttl_ms.min(policy.max_ttl_ms);
        if granted_ttl_ms == 0 {
            return Err(LeaseError::ZeroDuration);
        }
        let current_epoch = self.epochs.get(&(domain, scope)).copied().unwrap_or(0);
        let epoch = current_epoch
            .checked_add(1)
            .ok_or(LeaseError::EpochOverflow)?;
        let id = LeaseId(self.next_id);
        let next_id = self.next_id.checked_add(1).ok_or(LeaseError::IdExhausted)?;
        if self.leases.contains_key(&id) {
            return Err(LeaseError::IdExhausted);
        }
        self.epochs.insert((domain, scope), epoch);
        self.next_id = next_id;
        let lease = WireLease {
            id,
            domain,
            holder,
            scope,
            epoch,
            granted_ttl_ms,
            renewable: policy.renewable,
            max_renew_ttl_ms: policy.max_renew_ttl_ms,
        };
        self.leases.insert(
            id,
            Granted {
                lease: lease.clone(),
                deadline_ms: now_ms.saturating_add(granted_ttl_ms),
            },
        );
        Ok(lease)
    }

    /// Renews one lease for at most `desired_ttl_ms` from `now_ms`.
    ///
    /// A renewal keeps the lease's epoch: it extends the same authority
    /// rather than issuing new authority. Both the stored terms and current
    /// domain policy must allow renewal; the returned ceiling is their minimum
    /// and becomes the stored ceiling for subsequent renewals. `max_ttl_ms`
    /// applies only to first grants. Refusal never changes the existing grant.
    pub fn renew(
        &mut self,
        id: LeaseId,
        holder: &str,
        desired_ttl_ms: u64,
        now_ms: u64,
    ) -> Result<WireLease, LeaseError> {
        if desired_ttl_ms == 0 {
            return Err(LeaseError::ZeroDuration);
        }
        let granted = self.leases.get_mut(&id).ok_or(LeaseError::Unknown(id))?;
        if granted.lease.holder != holder {
            return Err(LeaseError::WrongHolder(id));
        }
        if now_ms >= granted.deadline_ms {
            return Err(LeaseError::Expired(id));
        }
        let policy = self
            .policies
            .get(&granted.lease.domain)
            .ok_or(LeaseError::NoPolicy(granted.lease.domain))?;
        if !granted.lease.renewable || !policy.renewable {
            return Err(LeaseError::NotRenewable(id));
        }
        let renewal_ceiling_ms = granted.lease.max_renew_ttl_ms.min(policy.max_renew_ttl_ms);
        let ttl_ms = desired_ttl_ms.min(renewal_ceiling_ms);
        if ttl_ms == 0 {
            return Err(LeaseError::NotRenewable(id));
        }
        granted.deadline_ms = now_ms.saturating_add(ttl_ms);
        granted.lease.granted_ttl_ms = ttl_ms;
        granted.lease.max_renew_ttl_ms = renewal_ceiling_ms;
        Ok(granted.lease.clone())
    }

    /// Renews many leases for one holder at once, answering each on its
    /// own: one refusal does not stop the others.
    pub fn renew_all(
        &mut self,
        holder: &str,
        requests: &BTreeMap<LeaseId, u64>,
        now_ms: u64,
    ) -> BTreeMap<LeaseId, Result<WireLease, LeaseError>> {
        requests
            .iter()
            .map(|(id, desired)| (*id, self.renew(*id, holder, *desired, now_ms)))
            .collect()
    }

    /// Cancels a lease at once. Cancelling a lease the grantor no longer
    /// has is [`CancelOutcome::AlreadyGone`], so a retried cancel is safe.
    pub fn cancel(&mut self, id: LeaseId, holder: &str) -> Result<CancelOutcome, LeaseError> {
        match self.leases.get(&id) {
            None => Ok(CancelOutcome::AlreadyGone),
            Some(granted) if granted.lease.holder != holder => Err(LeaseError::WrongHolder(id)),
            Some(_) => {
                self.leases.remove(&id);
                Ok(CancelOutcome::Cancelled)
            }
        }
    }

    /// Whether a write presenting `epoch` on `scope` may go ahead now.
    ///
    /// It may only when `epoch` is the scope's current epoch and the lease
    /// that carries it is still live. A partitioned holder whose delayed
    /// write arrives after its lease lapsed, or after the scope moved on to
    /// a later epoch, is refused.
    pub fn check_fence(
        &self,
        domain: LeaseDomain,
        scope: &[u8; 32],
        epoch: u64,
        now_ms: u64,
    ) -> Result<(), LeaseError> {
        let current = self
            .epochs
            .get(&(domain, *scope))
            .copied()
            .ok_or(LeaseError::NotLeased)?;
        if epoch != current {
            return Err(LeaseError::StaleEpoch {
                presented: epoch,
                current,
            });
        }
        let live = self.leases.values().any(|granted| {
            granted.lease.domain == domain
                && granted.lease.scope == *scope
                && granted.lease.epoch == epoch
                && now_ms < granted.deadline_ms
        });
        if live {
            Ok(())
        } else {
            Err(LeaseError::NotLeased)
        }
    }

    /// Lease `id` as granted, if it is live at `now_ms`.
    pub fn live_lease(&self, id: LeaseId, now_ms: u64) -> Option<&WireLease> {
        self.leases
            .get(&id)
            .filter(|granted| now_ms < granted.deadline_ms)
            .map(|granted| &granted.lease)
    }

    /// Whether lease `id` is live at `now_ms`.
    pub fn is_live(&self, id: LeaseId, now_ms: u64) -> bool {
        self.leases
            .get(&id)
            .is_some_and(|granted| now_ms < granted.deadline_ms)
    }

    /// Drops every lapsed lease and returns their ids. Epochs are kept, so
    /// a scope's next grant still fences out its old holders.
    pub fn reap(&mut self, now_ms: u64) -> Vec<LeaseId> {
        let lapsed: Vec<LeaseId> = self
            .leases
            .iter()
            .filter(|(_, granted)| now_ms >= granted.deadline_ms)
            .map(|(id, _)| *id)
            .collect();
        for id in &lapsed {
            self.leases.remove(id);
        }
        lapsed
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;

    const SCOPE: [u8; 32] = [7; 32];
    const OTHER: [u8; 32] = [9; 32];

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
        table.set_policy(
            LeaseDomain::WriteEpoch,
            LeasePolicy {
                max_ttl_ms: 10_000,
                max_renew_ttl_ms: 10_000,
                renewable: true,
                exclusive: true,
            },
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
        table
    }

    #[test]
    fn a_grant_is_the_lesser_of_the_ask_and_the_ceiling() {
        let mut table = table();
        let short = table
            .grant(LeaseDomain::Capability, "alice", SCOPE, 1_000, 0)
            .unwrap();
        assert_eq!(short.granted_ttl_ms, 1_000);
        let capped = table
            .grant(LeaseDomain::Capability, "alice", SCOPE, u64::MAX, 0)
            .unwrap();
        assert_eq!(capped.granted_ttl_ms, 60_000);
        assert_ne!(short.id, capped.id);
        assert_eq!(
            table.grant(LeaseDomain::Capability, "alice", SCOPE, 0, 0),
            Err(LeaseError::ZeroDuration)
        );
        assert_eq!(
            table.grant(LeaseDomain::WorldSession, "alice", SCOPE, 1, 0),
            Err(LeaseError::NoPolicy(LeaseDomain::WorldSession))
        );
    }

    #[test]
    fn the_wire_form_is_relative_and_each_side_anchors_it_locally() {
        let mut table = table();
        let lease = table
            .grant(LeaseDomain::Capability, "alice", SCOPE, 10_000, 1_000_000)
            .unwrap();
        // The holder's clock is wildly different from the grantor's; only
        // the duration crossed the wire, so that does not matter.
        let json = serde_json::to_string(&lease).unwrap();
        assert!(!json.contains("1000000"));
        let received: WireLease = serde_json::from_str(&json).unwrap();
        let held = received.anchor(5, 200);
        assert_eq!(held.deadline_ms, 5 + 10_000 - 200);
        assert!(held.is_live(9_804));
        assert!(!held.is_live(9_805));
        assert_eq!(held.remaining_ms(9_000), 805);
        assert_eq!(held.remaining_ms(20_000), 0);
        // A margin longer than the lease leaves nothing, not an underflow.
        let lease = table
            .grant(LeaseDomain::Capability, "alice", SCOPE, 100, 0)
            .unwrap();
        assert!(!lease.anchor(50, 500).is_live(50));
    }

    #[test]
    fn renewal_extends_from_now_keeps_the_epoch_and_respects_its_ceiling() {
        let mut table = table();
        let lease = table
            .grant(LeaseDomain::Capability, "alice", SCOPE, 1_000, 0)
            .unwrap();
        let renewed = table.renew(lease.id, "alice", 50_000, 900).unwrap();
        assert_eq!(renewed.granted_ttl_ms, 30_000);
        assert_eq!(renewed.epoch, lease.epoch);
        assert!(table.is_live(lease.id, 30_899));
        assert!(!table.is_live(lease.id, 30_900));
        assert_eq!(
            table.renew(lease.id, "mallory", 1_000, 1_000),
            Err(LeaseError::WrongHolder(lease.id))
        );
        assert_eq!(
            table.renew(lease.id, "alice", 1_000, 30_900),
            Err(LeaseError::Expired(lease.id))
        );
        assert_eq!(
            table.renew(LeaseId(99), "alice", 1_000, 0),
            Err(LeaseError::Unknown(LeaseId(99)))
        );
        let hold = table
            .grant(LeaseDomain::GrantHold, "alice", SCOPE, 5_000, 0)
            .unwrap();
        assert!(!hold.renewable);
        assert_eq!(
            table.renew(hold.id, "alice", 1_000, 1),
            Err(LeaseError::NotRenewable(hold.id))
        );
    }

    #[test]
    fn test_policy_replacement_is_domain_local_and_batch_results_are_independent() {
        // Oracle: only the replaced domain's renewal is refused. First-grant
        // TTL is not a renewal ceiling, and refusal preserves existing life.
        let mut table = table();
        let capability = table
            .grant(LeaseDomain::Capability, "alice", SCOPE, 1_000, 0)
            .unwrap();
        let writer = table
            .grant(LeaseDomain::WriteEpoch, "alice", OTHER, 1_000, 0)
            .unwrap();
        let before = table.leases[&capability.id].clone();
        let mut policy = table.policies[&capability.domain];
        policy.renewable = false;
        table.set_policy(capability.domain, policy);
        let mut writer_policy = table.policies[&writer.domain];
        writer_policy.max_ttl_ms = 0;
        table.set_policy(writer.domain, writer_policy);
        let requests = [(capability.id, 5_000), (writer.id, 5_000)]
            .into_iter()
            .collect();
        let results = table.renew_all("alice", &requests, 1);
        assert_eq!(
            results[&capability.id],
            Err(LeaseError::NotRenewable(capability.id))
        );
        assert_eq!(&table.leases[&capability.id], &before);
        assert_eq!(results[&writer.id].as_ref().unwrap().granted_ttl_ms, 5_000);
        assert!(table.is_live(writer.id, 5_000));
    }

    proptest::proptest! {
        #![proptest_config(proptest::test_runner::Config::with_cases(1_024))]

        // Oracle: renewal authority is the intersection of the advertised
        // ceiling and current domain policy; successful narrowing is sticky.
        #[test]
        fn test_policy_narrowing_caps_renewal(
            original_cap in 2_u64..=u64::MAX,
            current_cap in 1_u64..=u64::MAX,
            desired in 1_u64..=u64::MAX,
        ) {
            let mut table = table();
            let mut policy = table.policies[&LeaseDomain::Capability];
            policy.max_renew_ttl_ms = original_cap;
            table.set_policy(LeaseDomain::Capability, policy);
            let lease = table.grant(LeaseDomain::Capability, "alice", SCOPE, 1_000, 0).unwrap();
            let before = table.leases[&lease.id].clone();
            let narrowed_cap = current_cap.min(original_cap - 1);
            policy.max_renew_ttl_ms = narrowed_cap;
            table.set_policy(LeaseDomain::Capability, policy);
            proptest::prop_assert_eq!(&table.leases[&lease.id], &before);
            let renewed = table.renew(lease.id, "alice", desired, 1).unwrap();
            proptest::prop_assert_eq!(renewed.granted_ttl_ms, desired.min(narrowed_cap));
            proptest::prop_assert_eq!(renewed.max_renew_ttl_ms, narrowed_cap);
            proptest::prop_assert_eq!(renewed.epoch, lease.epoch);
            proptest::prop_assert_eq!(table.leases[&lease.id].deadline_ms, 1_u64.saturating_add(desired.min(narrowed_cap)));
            policy.max_renew_ttl_ms = u64::MAX;
            table.set_policy(LeaseDomain::Capability, policy);
            let again = table.renew(lease.id, "alice", u64::MAX, 1).unwrap();
            proptest::prop_assert_eq!(again.granted_ttl_ms, narrowed_cap);
        }

        // Oracle: disabling renewal (flag or zero ceiling) refuses without
        // changing the grant, its deadline, epoch, or currently valid fence.
        #[test]
        fn test_policy_disabled_renewal_preserves_grant(
            cap in 1_u64..=u64::MAX,
            desired in 1_u64..=u64::MAX,
            disable_by_flag in proptest::bool::ANY,
        ) {
            let mut table = table();
            let lease = table.grant(LeaseDomain::Capability, "alice", SCOPE, 1_000, 0).unwrap();
            let before = table.leases[&lease.id].clone();
            let mut policy = table.policies[&lease.domain];
            policy.renewable = !disable_by_flag;
            policy.max_renew_ttl_ms = if disable_by_flag { cap } else { 0 };
            table.set_policy(lease.domain, policy);
            proptest::prop_assert_eq!(table.renew(lease.id, "alice", desired, 1), Err(LeaseError::NotRenewable(lease.id)));
            proptest::prop_assert_eq!(&table.leases[&lease.id], &before);
            proptest::prop_assert_eq!(table.check_fence(lease.domain, &SCOPE, lease.epoch, 999), Ok(()));
            proptest::prop_assert!(!table.is_live(lease.id, 1_000));
        }

        // Oracle: widening domain policy cannot create renewal authority
        // absent from the original wire terms (flag or zero ceiling).
        #[test]
        fn test_policy_widening_cannot_authorize_nonrenewable_grant(
            cap in 1_u64..=u64::MAX,
            original_flag in proptest::bool::ANY,
        ) {
            let mut table = table();
            let mut policy = table.policies[&LeaseDomain::Capability];
            policy.renewable = original_flag;
            policy.max_renew_ttl_ms = if original_flag { 0 } else { cap };
            table.set_policy(LeaseDomain::Capability, policy);
            let lease = table.grant(LeaseDomain::Capability, "alice", SCOPE, 1_000, 0).unwrap();
            let before = table.leases[&lease.id].clone();
            policy.renewable = true;
            policy.max_renew_ttl_ms = cap;
            table.set_policy(LeaseDomain::Capability, policy);
            proptest::prop_assert_eq!(table.renew(lease.id, "alice", cap, 1), Err(LeaseError::NotRenewable(lease.id)));
            proptest::prop_assert_eq!(&table.leases[&lease.id], &before);
        }
    }

    #[test]
    fn a_batched_renewal_answers_each_lease_on_its_own() {
        let mut table = table();
        let a = table
            .grant(LeaseDomain::Capability, "alice", SCOPE, 1_000, 0)
            .unwrap();
        let b = table
            .grant(LeaseDomain::Capability, "alice", OTHER, 1_000, 0)
            .unwrap();
        let bobs = table
            .grant(LeaseDomain::Capability, "bob", SCOPE, 1_000, 0)
            .unwrap();
        let requests: BTreeMap<LeaseId, u64> = [
            (a.id, 5_000),
            (b.id, 5_000),
            (bobs.id, 5_000),
            (LeaseId(99), 5_000),
        ]
        .into_iter()
        .collect();
        let answers = table.renew_all("alice", &requests, 500);
        assert_eq!(answers.len(), 4);
        assert_eq!(answers[&a.id].as_ref().unwrap().granted_ttl_ms, 5_000);
        assert!(answers[&b.id].is_ok());
        assert_eq!(answers[&bobs.id], Err(LeaseError::WrongHolder(bobs.id)));
        assert_eq!(answers[&LeaseId(99)], Err(LeaseError::Unknown(LeaseId(99))));
        assert!(table.is_live(a.id, 5_499));
        assert!(!table.is_live(bobs.id, 1_000));
    }

    #[test]
    fn cancel_is_immediate_and_idempotent() {
        let mut table = table();
        let lease = table
            .grant(LeaseDomain::Capability, "alice", SCOPE, 1_000, 0)
            .unwrap();
        assert_eq!(
            table.cancel(lease.id, "mallory"),
            Err(LeaseError::WrongHolder(lease.id))
        );
        assert!(table.is_live(lease.id, 0));
        assert_eq!(
            table.cancel(lease.id, "alice"),
            Ok(CancelOutcome::Cancelled)
        );
        assert!(!table.is_live(lease.id, 0));
        assert_eq!(
            table.cancel(lease.id, "alice"),
            Ok(CancelOutcome::AlreadyGone)
        );
        assert_eq!(
            table.renew(lease.id, "alice", 1_000, 0),
            Err(LeaseError::Unknown(lease.id))
        );
    }

    #[test]
    fn an_exclusive_scope_has_one_live_writer_and_old_epochs_are_fenced() {
        let mut table = table();
        let first = table
            .grant(LeaseDomain::WriteEpoch, "alice", SCOPE, 10_000, 0)
            .unwrap();
        assert_eq!(
            table.grant(LeaseDomain::WriteEpoch, "bob", SCOPE, 10_000, 5_000),
            Err(LeaseError::Conflict(first.id))
        );
        // Another scope is unaffected.
        assert!(
            table
                .grant(LeaseDomain::WriteEpoch, "bob", OTHER, 10_000, 5_000)
                .is_ok()
        );
        assert_eq!(
            table.check_fence(LeaseDomain::WriteEpoch, &SCOPE, first.epoch, 9_999),
            Ok(())
        );

        // Alice partitions; her lease lapses and Bob takes the scope over.
        assert_eq!(
            table.check_fence(LeaseDomain::WriteEpoch, &SCOPE, first.epoch, 10_000),
            Err(LeaseError::NotLeased)
        );
        let second = table
            .grant(LeaseDomain::WriteEpoch, "bob", SCOPE, 10_000, 10_000)
            .unwrap();
        assert!(second.epoch > first.epoch);
        assert_eq!(
            table.check_fence(LeaseDomain::WriteEpoch, &SCOPE, first.epoch, 10_001),
            Err(LeaseError::StaleEpoch {
                presented: first.epoch,
                current: second.epoch,
            })
        );
        assert_eq!(
            table.check_fence(LeaseDomain::WriteEpoch, &SCOPE, second.epoch, 10_001),
            Ok(())
        );
        assert_eq!(
            table.check_fence(LeaseDomain::WriteEpoch, &[0; 32], 1, 0),
            Err(LeaseError::NotLeased)
        );
    }

    #[test]
    fn reaping_drops_lapsed_leases_but_never_resets_an_epoch() {
        let mut table = table();
        let first = table
            .grant(LeaseDomain::WriteEpoch, "alice", SCOPE, 1_000, 0)
            .unwrap();
        let other = table
            .grant(LeaseDomain::Capability, "alice", OTHER, 60_000, 0)
            .unwrap();
        assert_eq!(table.reap(1_000), vec![first.id]);
        assert!(table.is_live(other.id, 1_000));
        assert_eq!(
            table.renew(first.id, "alice", 1_000, 1_000),
            Err(LeaseError::Unknown(first.id))
        );
        let next = table
            .grant(LeaseDomain::WriteEpoch, "bob", SCOPE, 1_000, 1_000)
            .unwrap();
        assert_eq!(next.epoch, first.epoch + 1);
    }

    #[test]
    fn grant_rejects_blank_holder_without_mutating_epoch_or_id() {
        let mut table = table();
        assert_eq!(
            table.grant(LeaseDomain::Capability, "", SCOPE, 1_000, 0),
            Err(LeaseError::InvalidHolder)
        );
        assert_eq!(
            table.grant(LeaseDomain::Capability, "   \t\n", SCOPE, 1_000, 0),
            Err(LeaseError::InvalidHolder)
        );
        assert_eq!(table.next_id, 0);
        assert!(table.epochs.is_empty());
        assert!(table.leases.is_empty());
    }

    #[test]
    fn grant_fails_closed_on_epoch_overflow_and_id_exhaustion() {
        let mut table = table();
        table
            .epochs
            .insert((LeaseDomain::WriteEpoch, SCOPE), u64::MAX);
        assert_eq!(
            table.grant(LeaseDomain::WriteEpoch, "alice", SCOPE, 1_000, 0),
            Err(LeaseError::EpochOverflow)
        );
        assert_eq!(table.next_id, 0);
        assert!(table.leases.is_empty());

        table.next_id = u64::MAX;
        assert_eq!(
            table.grant(LeaseDomain::Capability, "alice", OTHER, 1_000, 0),
            Err(LeaseError::IdExhausted)
        );
        assert!(!table.epochs.contains_key(&(LeaseDomain::Capability, OTHER)));
        assert!(table.leases.is_empty());
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod serde_deny_unknown_fields_tests {
    use super::*;

    #[test]
    fn lease_policy_and_wire_lease_round_trip_and_reject_unknown_field() {
        let policy = LeasePolicy {
            max_ttl_ms: 60_000,
            max_renew_ttl_ms: 30_000,
            renewable: true,
            exclusive: true,
        };
        let mut policy_val = serde_json::to_value(policy).unwrap();
        assert_eq!(
            serde_json::from_value::<LeasePolicy>(policy_val.clone()).unwrap(),
            policy
        );
        policy_val
            .as_object_mut()
            .unwrap()
            .insert("injected".to_owned(), serde_json::json!(true));
        assert!(
            serde_json::from_value::<LeasePolicy>(policy_val)
                .unwrap_err()
                .to_string()
                .contains("unknown field")
        );

        let wire = WireLease {
            id: LeaseId(1),
            domain: LeaseDomain::Capability,
            holder: "alice".to_owned(),
            scope: [0x55; 32],
            epoch: 1,
            granted_ttl_ms: 30_000,
            renewable: true,
            max_renew_ttl_ms: 15_000,
        };
        let mut wire_val = serde_json::to_value(&wire).unwrap();
        assert_eq!(
            serde_json::from_value::<WireLease>(wire_val.clone()).unwrap(),
            wire
        );
        wire_val
            .as_object_mut()
            .unwrap()
            .insert("injected".to_owned(), serde_json::json!(true));
        assert!(
            serde_json::from_value::<WireLease>(wire_val)
                .unwrap_err()
                .to_string()
                .contains("unknown field")
        );
    }
}
