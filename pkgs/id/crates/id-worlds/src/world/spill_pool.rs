//! Grantor-side eligibility and deterministic successor selection for spill v2.
//!
//! This policy object is deliberately not an authority: pool membership and
//! replica observations can nominate a successor, but only applying the
//! returned lease actions through the world's serialized append actor grants
//! write authority. In particular, a candidate's local state never advances
//! the world's epoch.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use anyhow::{Context, Result, ensure};

use super::{DO_WRITE_LEASE_HOLDER, JournalEntry, WriteLease};

/// Default continuous reader observation window from design #5787 §2.
pub const READER_OBSERVATION_CYCLES: u8 = 10;

/// Why a holder is being replaced. Death permits selecting another candidate
/// without stickiness; a recovery after a polite return may prefer the prior
/// holder when all higher-priority properties tie.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FailoverCause {
    /// The previous holder's authority-clock term expired.
    HolderExpired,
    /// Recovery after a non-death transition where stickiness may break ties.
    Recovery,
}

/// The grantor's latest view of one configured pool member.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PoolMember {
    /// Authenticated node identity, as established by the host adapter.
    pub identity: String,
    /// Whether the latest report authenticated as this roster member.
    pub authenticated: bool,
    /// Whether the host can currently reach the node.
    pub reachable: bool,
    /// Whether the host considers this node healthy.
    pub healthy: bool,
    /// Current journal replay watermark reported by the reader.
    pub replay_position: u64,
    /// Authoritative journal tip observed by the grantor.
    pub journal_tip: u64,
    /// Number of worlds this host currently holds.
    pub holder_count: u32,
    /// Last authority renewal-cycle identifier observed for this reader.
    pub last_renewal_cycle: Option<u64>,
    /// Consecutive renewal observations made within the catch-up bound.
    pub tip_observation_cycles: u8,
}

impl PoolMember {
    /// Construct a configured member before any authenticated observations.
    #[must_use]
    pub fn configured(identity: impl Into<String>) -> Self {
        Self {
            identity: identity.into(),
            authenticated: false,
            reachable: false,
            healthy: false,
            replay_position: 0,
            journal_tip: 0,
            holder_count: 0,
            last_renewal_cycle: None,
            tip_observation_cycles: 0,
        }
    }

    /// Record one observation cycle. The reader-join window resets on an
    /// out-of-bound lag, authentication failure, or reachability failure.
    pub fn observe(
        &mut self,
        renewal_cycle: u64,
        authenticated: bool,
        reachable: bool,
        healthy: bool,
        replay_position: u64,
        journal_tip: u64,
        max_catch_up_lag: u64,
        holder_count: u32,
    ) {
        let was_within_bound = self.authenticated
            && self.reachable
            && self.replay_position <= self.journal_tip
            && self.journal_tip.saturating_sub(self.replay_position) <= max_catch_up_lag;
        let within_bound = authenticated
            && reachable
            && replay_position <= journal_tip
            && journal_tip.saturating_sub(replay_position) <= max_catch_up_lag;
        let next_cycle =
            self.last_renewal_cycle.and_then(|last| last.checked_add(1)) == Some(renewal_cycle);
        let same_cycle = self.last_renewal_cycle == Some(renewal_cycle);
        self.tip_observation_cycles = if within_bound {
            if same_cycle {
                self.tip_observation_cycles
            } else if was_within_bound && next_cycle {
                self.tip_observation_cycles
                    .saturating_add(1)
                    .min(READER_OBSERVATION_CYCLES)
            } else {
                1
            }
        } else {
            0
        };
        self.last_renewal_cycle = Some(renewal_cycle);
        self.authenticated = authenticated;
        self.reachable = reachable;
        self.healthy = healthy;
        self.replay_position = replay_position;
        self.journal_tip = journal_tip;
        self.holder_count = holder_count;
    }

    /// Whether this member can be selected for a grant to `journal_tip`.
    #[must_use]
    pub fn eligible(&self, journal_tip: u64, max_catch_up_lag: u64) -> bool {
        self.authenticated
            && self.reachable
            && self.journal_tip == journal_tip
            && self.replay_position <= journal_tip
            && journal_tip.saturating_sub(self.replay_position) <= max_catch_up_lag
            && self.tip_observation_cycles >= READER_OBSERVATION_CYCLES
    }

    /// Observed replay lag behind `journal_tip`, or `None` if the reported
    /// replay position exceeds the observed journal tip.
    #[must_use]
    pub const fn lag(&self) -> Option<u64> {
        self.journal_tip.checked_sub(self.replay_position)
    }

    /// Whether this member is authenticated, reachable, and replayed to the
    /// exact observed journal tip.
    #[must_use]
    pub const fn is_caught_up(&self) -> bool {
        self.authenticated && self.reachable && self.replay_position == self.journal_tip
    }

    /// Additional consecutive within-bound observation cycles needed before
    /// this member satisfies the reader-join observation window.
    #[must_use]
    pub const fn remaining_observation_cycles(&self) -> u8 {
        READER_OBSERVATION_CYCLES.saturating_sub(self.tip_observation_cycles)
    }
}

/// Grantor-side roster. Only explicitly configured identities can be
/// observed or selected; observations never grant authority by themselves.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SpillPool {
    members: BTreeMap<String, PoolMember>,
}

impl SpillPool {
    /// Add a member to the grantor's roster. Reconfiguration resets its
    /// reader observation window so stale eligibility cannot carry over.
    pub fn configure(&mut self, identity: impl Into<String>) -> &PoolMember {
        let identity = identity.into();
        let member = PoolMember::configured(identity.clone());
        match self.members.entry(identity) {
            std::collections::btree_map::Entry::Occupied(mut slot) => {
                slot.insert(member);
                slot.into_mut()
            }
            std::collections::btree_map::Entry::Vacant(slot) => slot.insert(member),
        }
    }

    /// Remove an identity from the roster. This does not change the active
    /// lease; an active holder still requires a journaled boundary.
    pub fn remove(&mut self, identity: &str) -> Option<PoolMember> {
        self.members.remove(identity)
    }

    /// Record an authenticated host observation for a roster member.
    pub fn observe(
        &mut self,
        identity: &str,
        renewal_cycle: u64,
        authenticated: bool,
        reachable: bool,
        healthy: bool,
        replay_position: u64,
        journal_tip: u64,
        max_catch_up_lag: u64,
        holder_count: u32,
    ) -> bool {
        let Some(member) = self.members.get_mut(identity) else {
            return false;
        };
        member.observe(
            renewal_cycle,
            authenticated,
            reachable,
            healthy,
            replay_position,
            journal_tip,
            max_catch_up_lag,
            holder_count,
        );
        true
    }

    /// Inspect a configured member.
    #[must_use]
    pub fn member(&self, identity: &str) -> Option<&PoolMember> {
        self.members.get(identity)
    }

    /// Number of configured members in the grantor roster.
    #[must_use]
    pub fn len(&self) -> usize {
        self.members.len()
    }

    /// Whether the grantor roster has no configured members.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.members.is_empty()
    }

    /// Iterate configured members in deterministic lexical identity order.
    pub fn members(&self) -> impl Iterator<Item = &PoolMember> {
        self.members.values()
    }

    /// Whether `identity` is present in the grantor roster.
    #[must_use]
    pub fn contains(&self, identity: &str) -> bool {
        self.members.contains_key(identity)
    }

    /// Count configured members currently reported as authenticated and reachable.
    #[must_use]
    pub fn reachable_count(&self) -> usize {
        self.members
            .values()
            .filter(|member| member.authenticated && member.reachable)
            .count()
    }

    /// Count configured members currently reported as authenticated, reachable,
    /// and healthy.
    #[must_use]
    pub fn healthy_count(&self) -> usize {
        self.members
            .values()
            .filter(|member| member.authenticated && member.reachable && member.healthy)
            .count()
    }

    /// Count configured members currently eligible for a grant at `journal_tip`.
    #[must_use]
    pub fn eligible_count(&self, journal_tip: u64, max_catch_up_lag: u64) -> usize {
        self.members
            .values()
            .filter(|member| member.eligible(journal_tip, max_catch_up_lag))
            .count()
    }

    /// Pick a deterministic eligible successor. Ordering follows #5787 §2:
    /// exact tip first, healthy first, fewest held worlds, optional stickiness,
    /// then lexical identity.
    #[must_use]
    pub fn select_successor(
        &self,
        journal_tip: u64,
        max_catch_up_lag: u64,
        previous_holder: Option<&str>,
        cause: FailoverCause,
    ) -> Option<&PoolMember> {
        self.members
            .values()
            .filter(|member| {
                member.eligible(journal_tip, max_catch_up_lag)
                    && (cause != FailoverCause::HolderExpired
                        || Some(member.identity.as_str()) != previous_holder)
            })
            .min_by_key(|member| {
                (
                    member.replay_position != journal_tip,
                    !member.healthy,
                    member.holder_count,
                    cause == FailoverCause::HolderExpired
                        || Some(member.identity.as_str()) != previous_holder,
                    member.identity.as_str(),
                )
            })
    }

    /// Plan a failover after the authority-clock term expires. The plan
    /// includes a revoke whenever a holder still stands and always puts that
    /// fence before the grant. With no eligible pool member, the DO is the
    /// safe fallback. Applying the plan remains the actor's responsibility.
    pub fn plan_failover(
        &self,
        lease: &WriteLease,
        now_ms: u64,
        journal_tip: u64,
        max_catch_up_lag: u64,
    ) -> Result<FailoverPlan, FailoverPlanError> {
        if lease.holder.is_some() && !lease.is_expired(now_ms) {
            return Err(FailoverPlanError::TermStillLive);
        }

        let former_holder = lease.holder.clone();
        let successor = self
            .select_successor(
                journal_tip,
                max_catch_up_lag,
                former_holder.as_deref(),
                FailoverCause::HolderExpired,
            )
            .map_or_else(
                || DO_WRITE_LEASE_HOLDER.to_owned(),
                |member| member.identity.clone(),
            );

        let mut actions = Vec::with_capacity(if former_holder.is_some() { 2 } else { 1 });
        let grant_epoch = if let Some(former_holder) = former_holder {
            let revoke_epoch = lease
                .epoch
                .checked_add(1)
                .ok_or(FailoverPlanError::EpochOverflow)?;
            actions.push(LeaseAction::Revoke {
                former_holder,
                epoch: revoke_epoch,
            });
            revoke_epoch
                .checked_add(1)
                .ok_or(FailoverPlanError::EpochOverflow)?
        } else {
            lease
                .epoch
                .checked_add(1)
                .ok_or(FailoverPlanError::EpochOverflow)?
        };
        actions.push(LeaseAction::Grant {
            holder: successor,
            epoch: grant_epoch,
        });

        Ok(FailoverPlan {
            actions,
            pre_grant_tip: journal_tip,
        })
    }
}

/// An ordered, authority-ready lease transition. A grant after a standing
/// holder must be preceded by a revoke action in the same plan.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LeaseAction {
    /// Fence the standing holder at this resulting epoch.
    Revoke {
        /// Identity whose lease is being fenced.
        former_holder: String,
        /// Epoch established by the revoke record.
        epoch: u64,
    },
    /// Grant authority after the predecessor fence is journaled.
    Grant {
        /// Authenticated identity selected as the next holder.
        holder: String,
        /// Epoch established by the grant record.
        epoch: u64,
    },
}

/// Deterministic failover decision. `pre_grant_tip` is the journal tip used to
/// assess the candidate. The actor must capture the actual grant position
/// after appending the grant and use that position as the resume barrier.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FailoverPlan {
    actions: Vec<LeaseAction>,
    pre_grant_tip: u64,
}

impl FailoverPlan {
    /// Ordered authority actions. The list is immutable so callers cannot
    /// accidentally move a grant ahead of its predecessor fence.
    #[must_use]
    pub fn actions(&self) -> &[LeaseAction] {
        &self.actions
    }

    /// Journal tip used to assess the successor before appending failover
    /// actions. This is not the successor's grant barrier.
    #[must_use]
    pub const fn pre_grant_tip(&self) -> u64 {
        self.pre_grant_tip
    }

    /// Whether this failover plan fences a standing holder before granting.
    #[must_use]
    pub fn requires_revoke(&self) -> bool {
        self.actions
            .iter()
            .any(|action| matches!(action, LeaseAction::Revoke { .. }))
    }

    /// The successor holder identity named by the plan's grant action.
    #[must_use]
    pub fn successor(&self) -> Option<&str> {
        self.actions.iter().find_map(|action| match action {
            LeaseAction::Grant { holder, .. } => Some(holder.as_str()),
            LeaseAction::Revoke { .. } => None,
        })
    }

    /// The epoch established by the plan's grant action.
    #[must_use]
    pub fn grant_epoch(&self) -> Option<u64> {
        self.actions.iter().find_map(|action| match action {
            LeaseAction::Grant { epoch, .. } => Some(*epoch),
            LeaseAction::Revoke { .. } => None,
        })
    }
}

/// Journal reason recorded on a failover revocation (design #5787 §1
/// step 1): the fence exists because the standing holder's term expired
/// on the authority clock.
pub const FAILOVER_REVOKE_REASON: &str = "term expired";

impl FailoverPlan {
    /// Execute the plan against the lease it was planned from: assign
    /// each action a durable lease position (#13711) continuing the
    /// lease's own chain, build the ordered journal entries, and prove
    /// the whole sequence against a scratch copy of the lease state
    /// machine before any entry exists. A plan whose lease has moved
    /// since planning — a different holder, an advanced epoch, a
    /// position already consumed — is refused here, so a grant can
    /// never be journaled ahead of its predecessor's fence and the
    /// epoch chain stays a single per-world monotonic chain (design
    /// #5787 §1 steps 1–3, §2).
    ///
    /// The successor's term is `term_ms` from `now_ms`; a DO self-grant
    /// is unterminated, as at bootstrap. The returned execution's
    /// `grant_position` is the replay barrier of §1 step 4: the
    /// successor must replay through it before it may write.
    ///
    /// # Errors
    ///
    /// The lease state machine's refusal of a stale plan, a zero term
    /// for a native successor, or an epoch/position/expiry overflow.
    pub fn execute(
        &self,
        lease: &WriteLease,
        now_ms: u64,
        term_ms: u64,
    ) -> Result<FailoverExecution> {
        let mut scratch = lease.clone();
        let mut intermediate_lease: Option<WriteLease> = None;
        let mut entries = Vec::with_capacity(self.actions.len());
        let mut successor = None;
        let mut grant_epoch = 0;
        let mut grant_position = 0;
        let mut position = lease.last_position();
        for action in &self.actions {
            position = position
                .checked_add(1)
                .context("failover lease position overflow")?;
            match action {
                LeaseAction::Revoke {
                    former_holder,
                    epoch,
                } => {
                    scratch.apply_revoke(
                        former_holder,
                        *epoch,
                        FAILOVER_REVOKE_REASON,
                        position,
                    )?;
                    entries.push(JournalEntry::LeaseRevoked {
                        former_holder: former_holder.clone(),
                        epoch: *epoch,
                        reason: FAILOVER_REVOKE_REASON.to_owned(),
                        position,
                    });
                    intermediate_lease = Some(scratch.clone());
                }
                LeaseAction::Grant { holder, epoch } => {
                    let expires_at_ms = if holder == DO_WRITE_LEASE_HOLDER {
                        None
                    } else {
                        ensure!(term_ms > 0, "a native failover grant requires a term");
                        Some(
                            now_ms
                                .checked_add(term_ms)
                                .context("failover grant expiry overflow")?,
                        )
                    };
                    scratch.apply_grant(holder, *epoch, expires_at_ms, position)?;
                    entries.push(JournalEntry::LeaseGranted {
                        holder: holder.clone(),
                        epoch: *epoch,
                        expires_at_ms,
                        position,
                    });
                    successor = Some(holder.clone());
                    grant_epoch = *epoch;
                    grant_position = position;
                }
            }
        }
        let successor = successor.context("failover plan carries no grant action")?;
        Ok(FailoverExecution {
            entries,
            intermediate_lease: intermediate_lease.unwrap_or_else(|| lease.clone()),
            resulting_lease: scratch,
            successor,
            grant_epoch,
            grant_position,
        })
    }
}

/// A failover plan executed against its lease ([`FailoverPlan::execute`]):
/// the journal entries to append, in order, and the lease state after
/// every prefix of them. Appending the entries one at a time and
/// adopting [`FailoverExecution::intermediate_lease`] after the revoke
/// keeps live state equal to the journaled prefix at every step, so a
/// crash between the revoke and the grant leaves the world
/// unavailable — every writer refused `holder-lost` — never
/// split-brained (design #5787 §1, §7).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FailoverExecution {
    entries: Vec<JournalEntry>,
    intermediate_lease: WriteLease,
    resulting_lease: WriteLease,
    successor: String,
    grant_epoch: u64,
    grant_position: u64,
}

impl FailoverExecution {
    /// The ordered journal entries: the predecessor's fence first,
    /// the successor's grant last, each stamped with its durable
    /// lease position.
    #[must_use]
    pub fn entries(&self) -> &[JournalEntry] {
        &self.entries
    }

    /// The lease after the fence but before the grant: the state of
    /// the fence-to-grant window, in which no holder stands. For a
    /// plan that needed no fence this is the pre-execution lease.
    #[must_use]
    pub const fn intermediate_lease(&self) -> &WriteLease {
        &self.intermediate_lease
    }

    /// The lease after the full plan: the successor holds at
    /// `grant_epoch`.
    #[must_use]
    pub const fn resulting_lease(&self) -> &WriteLease {
        &self.resulting_lease
    }

    /// The identity the grant names.
    #[must_use]
    pub fn successor(&self) -> &str {
        &self.successor
    }

    /// The epoch the grant establishes.
    #[must_use]
    pub const fn grant_epoch(&self) -> u64 {
        self.grant_epoch
    }

    /// The grant entry's durable lease position: the replay barrier
    /// the successor must reach before it may write (design #5787
    /// §1 step 4).
    #[must_use]
    pub const fn grant_position(&self) -> u64 {
        self.grant_position
    }

    /// Whether a node that has replayed through `replayed_position`
    /// has reached the grant barrier and may resume as the successor.
    #[must_use]
    pub const fn resume_ready(&self, replayed_position: u64) -> bool {
        replayed_position >= self.grant_position
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum FailoverPlanError {
    /// The current holder has not expired on the authority clock.
    #[error("write lease term has not expired on the authority clock")]
    TermStillLive,
    /// No next epoch can be represented by the journal format.
    #[error("write lease epoch overflow")]
    EpochOverflow,
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use crate::world::{LeaseRejectionReason, LeaseWriteRejection};
    use proptest::prelude::*;

    fn eligible_member(pool: &mut SpillPool, identity: &str, tip: u64, load: u32) {
        pool.configure(identity);
        for cycle in 0..u64::from(READER_OBSERVATION_CYCLES) {
            assert!(pool.observe(identity, cycle, true, true, true, tip, tip, 0, load));
        }
    }

    #[test]
    fn reader_join_requires_ten_distinct_consecutive_renewal_cycles() {
        let mut pool = SpillPool::default();
        pool.configure("reader");
        for cycle in 0..u64::from(READER_OBSERVATION_CYCLES - 1) {
            pool.observe("reader", cycle, true, true, true, 7, 7, 0, 0);
        }
        pool.observe("reader", 8, true, true, true, 7, 7, 0, 0);
        assert!(!pool.member("reader").unwrap().eligible(7, 0));
        pool.observe("reader", 9, true, true, true, 5, 7, 1, 0);
        for cycle in 10..19 {
            pool.observe("reader", cycle, true, true, true, 7, 7, 0, 0);
        }
        assert!(!pool.member("reader").unwrap().eligible(7, 0));
        pool.observe("reader", 19, true, true, true, 7, 7, 0, 0);
        assert!(pool.member("reader").unwrap().eligible(7, 0));
        pool.observe("reader", 21, true, true, true, 7, 7, 0, 0);
        assert!(!pool.member("reader").unwrap().eligible(7, 0));
    }

    #[test]
    fn selection_prefers_tip_health_load_and_then_identity_deterministically() {
        let mut pool = SpillPool::default();
        eligible_member(&mut pool, "lagging", 20, 0);
        eligible_member(&mut pool, "z-healthy", 20, 1);
        eligible_member(&mut pool, "a-healthy", 20, 1);
        eligible_member(&mut pool, "unhealthy", 20, 0);
        pool.observe("lagging", 10, true, true, true, 19, 20, 1, 0);
        pool.observe("unhealthy", 10, true, true, false, 20, 20, 0, 0);
        assert_eq!(
            pool.select_successor(20, 1, None, FailoverCause::HolderExpired)
                .map(|member| member.identity.as_str()),
            Some("a-healthy")
        );
        assert_eq!(
            pool.select_successor(20, 1, Some("z-healthy"), FailoverCause::Recovery)
                .map(|member| member.identity.as_str()),
            Some("z-healthy")
        );
        assert_eq!(
            pool.select_successor(20, 1, Some("z-healthy"), FailoverCause::HolderExpired)
                .map(|member| member.identity.as_str()),
            Some("a-healthy")
        );
    }

    #[test]
    fn failover_fences_before_grant_and_advances_each_epoch() {
        let mut pool = SpillPool::default();
        eligible_member(&mut pool, "successor", 50, 0);
        let mut lease = WriteLease::bootstrap();
        lease
            .apply_handoff(DO_WRITE_LEASE_HOLDER, "dead", 1, Some(30_000), 0)
            .unwrap();

        assert_eq!(
            pool.plan_failover(&lease, 29_999, 50, 0),
            Err(FailoverPlanError::TermStillLive)
        );
        let plan = pool.plan_failover(&lease, 30_000, 50, 0).unwrap();
        assert_eq!(
            plan.actions(),
            vec![
                LeaseAction::Revoke {
                    former_holder: "dead".into(),
                    epoch: 2,
                },
                LeaseAction::Grant {
                    holder: "successor".into(),
                    epoch: 3,
                },
            ]
        );
        assert_eq!(plan.pre_grant_tip(), 50);
        lease.apply_revoke("dead", 2, "term expired", 0).unwrap();
        lease.apply_grant("successor", 3, Some(60_000), 0).unwrap();
        assert_eq!(lease.holder.as_deref(), Some("successor"));
        assert_eq!(lease.epoch, 3);
        assert!(lease.validate_history().is_ok());
    }

    #[test]
    fn no_eligible_successor_falls_back_to_do_after_fencing() {
        let pool = SpillPool::default();
        let mut lease = WriteLease::bootstrap();
        lease
            .apply_handoff(DO_WRITE_LEASE_HOLDER, "dead", 1, Some(1), 0)
            .unwrap();
        assert_eq!(
            pool.plan_failover(&lease, 1, 50, 0).unwrap().actions(),
            vec![
                LeaseAction::Revoke {
                    former_holder: "dead".into(),
                    epoch: 2,
                },
                LeaseAction::Grant {
                    holder: DO_WRITE_LEASE_HOLDER.into(),
                    epoch: 3,
                },
            ]
        );
    }

    #[test]
    fn no_standing_holder_grants_at_the_next_epoch() {
        let pool = SpillPool::default();
        let mut lease = WriteLease::bootstrap();
        lease
            .apply_handoff(DO_WRITE_LEASE_HOLDER, "dead", 1, Some(1), 0)
            .unwrap();
        lease.apply_revoke("dead", 2, "term expired", 0).unwrap();
        assert_eq!(
            pool.plan_failover(&lease, 1, 50, 0).unwrap().actions(),
            vec![LeaseAction::Grant {
                holder: DO_WRITE_LEASE_HOLDER.into(),
                epoch: 3,
            }]
        );
    }

    #[test]
    fn writes_during_the_fence_window_are_retryable_holder_lost() {
        let mut lease = WriteLease::bootstrap();
        lease
            .apply_handoff(DO_WRITE_LEASE_HOLDER, "old", 1, Some(10), 0)
            .unwrap();
        lease.apply_revoke("old", 2, "term expired", 0).unwrap();
        assert_eq!(
            lease.check_writer("old", 1, 10),
            Err(LeaseRejectionReason::HolderLost)
        );
    }

    #[test]
    fn fenced_holder_reconnect_is_rejected_and_auditable() {
        let mut lease = WriteLease::bootstrap();
        lease
            .apply_handoff(DO_WRITE_LEASE_HOLDER, "old", 1, Some(10), 0)
            .unwrap();
        lease.apply_revoke("old", 2, "term expired", 0).unwrap();
        lease.apply_grant("new", 3, Some(30), 0).unwrap();
        assert_eq!(
            lease.check_writer("old", 1, 11),
            Err(LeaseRejectionReason::NotHolder)
        );
        lease
            .apply_rejection(LeaseWriteRejection {
                writer: "old".into(),
                presented_epoch: 1,
                operation_id: "reconnected-command".into(),
                observed_epoch: 3,
                reason: LeaseRejectionReason::NotHolder,
                received_at_ms: 11,
                position: 0,
            })
            .unwrap();
        assert_eq!(lease.rejections().count(), 1);
    }

    #[test]
    fn failover_and_handback_races_have_one_serialized_winner() {
        // Handback linearizes before expiry. The resulting DO lease blocks
        // automatic failover from the old holder.
        let mut handback_first = WriteLease::bootstrap();
        handback_first
            .apply_handoff(DO_WRITE_LEASE_HOLDER, "native", 1, Some(30), 0)
            .unwrap();
        assert!(handback_first.check_writer("native", 1, 29).is_ok());
        handback_first
            .apply_handoff("native", DO_WRITE_LEASE_HOLDER, 2, None, 0)
            .unwrap();
        assert_eq!(
            SpillPool::default().plan_failover(&handback_first, 30, 0, 0),
            Err(FailoverPlanError::TermStillLive)
        );

        // Expiry linearizes first. The old holder is fenced and cannot hand
        // back; automatic recovery uses revoke then grant from that state.
        let mut failover_first = WriteLease::bootstrap();
        failover_first
            .apply_handoff(DO_WRITE_LEASE_HOLDER, "native", 1, Some(30), 0)
            .unwrap();
        assert_eq!(
            failover_first.check_writer("native", 1, 30),
            Err(LeaseRejectionReason::Expired)
        );
        let plan = SpillPool::default()
            .plan_failover(&failover_first, 30, 0, 0)
            .unwrap();
        assert!(matches!(
            plan.actions()[0],
            LeaseAction::Revoke { epoch: 2, .. }
        ));
        assert!(matches!(
            plan.actions()[1],
            LeaseAction::Grant { epoch: 3, .. }
        ));
    }

    #[test]
    fn grant_storm_cannot_regrant_before_the_new_term_expires() {
        let pool = SpillPool::default();
        let mut lease = WriteLease::bootstrap();
        lease
            .apply_handoff(DO_WRITE_LEASE_HOLDER, "first", 1, Some(10), 0)
            .unwrap();
        lease.apply_revoke("first", 2, "term expired", 0).unwrap();
        lease.apply_grant("second", 3, Some(40), 0).unwrap();
        assert_eq!(
            pool.plan_failover(&lease, 39, 0, 0),
            Err(FailoverPlanError::TermStillLive)
        );
        let next = pool.plan_failover(&lease, 40, 0, 0).unwrap();
        assert!(matches!(
            next.actions()[0],
            LeaseAction::Revoke { epoch: 4, .. }
        ));
        assert!(matches!(
            next.actions()[1],
            LeaseAction::Grant { epoch: 5, .. }
        ));
        lease.validate_history().unwrap();
    }

    proptest! {
        #[test]
        fn every_failover_plan_fences_and_advances_one_global_epoch_chain(base_epoch in 1_u64..128) {
            let mut lease = WriteLease::bootstrap();
            let mut holder = DO_WRITE_LEASE_HOLDER.to_owned();
            for epoch in 1..=base_epoch {
                let next_holder = format!("holder-{epoch}");
                lease.apply_handoff(&holder, &next_holder, epoch, Some(1), 0).unwrap();
                holder = next_holder;
            }

            let plan = SpillPool::default().plan_failover(&lease, 1, 0, 0).unwrap();
            prop_assert_eq!(plan.actions().len(), 2);
            let LeaseAction::Revoke { former_holder, epoch: revoke_epoch } = &plan.actions()[0] else {
                prop_assert!(false, "a standing holder must be fenced before grant");
                unreachable!();
            };
            let LeaseAction::Grant { holder: successor, epoch: grant_epoch } = &plan.actions()[1] else {
                prop_assert!(false, "grant must follow the fence");
                unreachable!();
            };
            prop_assert_eq!(former_holder, &holder);
            prop_assert_eq!(*revoke_epoch, base_epoch + 1);
            prop_assert_eq!(*grant_epoch, base_epoch + 2);

            lease.apply_revoke(former_holder, *revoke_epoch, "expired", 0).unwrap();
            lease.apply_grant(successor, *grant_epoch, Some(2), 0).unwrap();
            prop_assert!(lease.validate_history().is_ok());
        }
    }

    fn stamped_expired_lease() -> (SpillPool, WriteLease) {
        let mut pool = SpillPool::default();
        eligible_member(&mut pool, "successor", 50, 0);
        let mut lease = WriteLease::bootstrap();
        lease
            .apply_handoff(DO_WRITE_LEASE_HOLDER, "dead", 1, Some(30_000), 4)
            .unwrap();
        (pool, lease)
    }

    #[test]
    fn execution_journals_fence_then_grant_and_names_the_barrier() {
        // Oracle: design #5787 §7, holder death with a caught-up
        // successor — revoke at e+1, grant at e+2, positions continuing
        // the lease chain, and the grant position is the barrier.
        let (pool, lease) = stamped_expired_lease();
        let plan = pool.plan_failover(&lease, 30_000, 50, 0).unwrap();
        let execution = plan.execute(&lease, 30_000, 30_000).unwrap();
        assert_eq!(
            execution.entries(),
            vec![
                JournalEntry::LeaseRevoked {
                    former_holder: "dead".into(),
                    epoch: 2,
                    reason: FAILOVER_REVOKE_REASON.into(),
                    position: 5,
                },
                JournalEntry::LeaseGranted {
                    holder: "successor".into(),
                    epoch: 3,
                    expires_at_ms: Some(60_000),
                    position: 6,
                },
            ]
            .as_slice()
        );
        assert_eq!(execution.successor(), "successor");
        assert_eq!(execution.grant_epoch(), 3);
        assert_eq!(execution.grant_position(), 6);
        assert!(!execution.resume_ready(5));
        assert!(execution.resume_ready(6));

        // Inside the fence-to-grant window no holder stands: every
        // writer is refused holder-lost, never silently admitted.
        let window = execution.intermediate_lease();
        assert_eq!(window.holder, None);
        assert_eq!(
            window.check_writer("dead", 1, 30_000),
            Err(LeaseRejectionReason::HolderLost)
        );

        let resulting = execution.resulting_lease();
        assert_eq!(resulting.holder.as_deref(), Some("successor"));
        assert_eq!(resulting.epoch, 3);
        assert_eq!(resulting.last_position(), 6);
        resulting.validate_history().unwrap();
        // The fenced holder stays fenced at the new epoch.
        assert_eq!(
            resulting.check_writer("dead", 1, 30_001),
            Err(LeaseRejectionReason::NotHolder)
        );
        assert_eq!(resulting.check_writer("successor", 3, 30_001), Ok(()));
    }

    #[test]
    fn execution_without_an_eligible_successor_grants_the_do_untermed() {
        // Oracle: design #5787 §7, holder death with no eligible
        // successor — the DO takes the grant itself, unterminated,
        // rather than granting a lagging replica.
        let pool = SpillPool::default();
        let mut lease = WriteLease::bootstrap();
        lease
            .apply_handoff(DO_WRITE_LEASE_HOLDER, "dead", 1, Some(1), 0)
            .unwrap();
        let plan = pool.plan_failover(&lease, 1, 50, 0).unwrap();
        let execution = plan.execute(&lease, 1, 30_000).unwrap();
        assert_eq!(execution.successor(), DO_WRITE_LEASE_HOLDER);
        assert!(matches!(
            execution.entries()[1],
            JournalEntry::LeaseGranted {
                expires_at_ms: None,
                ..
            }
        ));
        assert_eq!(execution.resulting_lease().expires_at_ms, None);
    }

    #[test]
    fn execution_without_a_standing_holder_is_a_single_grant() {
        let pool = SpillPool::default();
        let mut lease = WriteLease::bootstrap();
        lease
            .apply_handoff(DO_WRITE_LEASE_HOLDER, "dead", 1, Some(1), 0)
            .unwrap();
        lease.apply_revoke("dead", 2, "term expired", 0).unwrap();
        let plan = pool.plan_failover(&lease, 1, 50, 0).unwrap();
        let execution = plan.execute(&lease, 1, 30_000).unwrap();
        assert_eq!(execution.entries().len(), 1);
        // No fence window opens: the intermediate state is the
        // pre-execution lease, already holder-less.
        assert_eq!(execution.intermediate_lease(), &lease);
        assert_eq!(execution.grant_epoch(), 3);
    }

    #[test]
    fn execution_refuses_a_plan_whose_lease_has_moved() {
        // A plan is bound to the lease it was planned from: if the
        // world moved on (here, recovery already happened by hand),
        // executing the stale plan must fail before any entry exists,
        // so no grant can ever be journaled from it.
        let (pool, lease) = stamped_expired_lease();
        let plan = pool.plan_failover(&lease, 30_000, 50, 0).unwrap();
        let mut moved = lease.clone();
        moved.apply_revoke("dead", 2, "term expired", 5).unwrap();
        moved
            .apply_grant(DO_WRITE_LEASE_HOLDER, 3, None, 6)
            .unwrap();
        assert!(plan.execute(&moved, 30_000, 30_000).is_err());
        assert!(
            plan.execute(&WriteLease::bootstrap(), 30_000, 30_000)
                .is_err()
        );
    }

    #[test]
    fn execution_requires_a_term_for_a_native_successor() {
        let (pool, lease) = stamped_expired_lease();
        let plan = pool.plan_failover(&lease, 30_000, 50, 0).unwrap();
        assert!(plan.execute(&lease, 30_000, 0).is_err());
    }

    #[test]
    fn q2_failover_measurements_pin_the_design_bounds() {
        // Q2 deciding evidence (design #5787 Q2, owned by #7572):
        // measured detection, grant, and replay-to-ready under the
        // standing defaults — 30 s term, 10 s renewal. The oracle is
        // the design's own arithmetic: detection-plus-revoke is
        // bounded by one term, a caught-up successor resumes in
        // grant-plus-one-append time from the fence, and renewal
        // costs one journaled control append per renewal.
        const TERM_MS: u64 = 30_000;
        const RENEWAL_MS: u64 = 10_000;

        // Renewal cost: a live holder renewing every RENEWAL_MS for
        // 300 s of authority time journals exactly 30 control
        // appends — 0.1 appends/s per spilled world — and its epoch
        // never moves.
        let mut lease = WriteLease::bootstrap();
        lease
            .apply_handoff(DO_WRITE_LEASE_HOLDER, "holder", 1, Some(TERM_MS), 1)
            .unwrap();
        let mut renewals = 0_u64;
        let mut position = 1_u64;
        for tick in 1..=30_u64 {
            position += 1;
            lease
                .apply_renew("holder", 1, tick * RENEWAL_MS + TERM_MS, position)
                .unwrap();
            renewals += 1;
        }
        assert_eq!(renewals, 30);
        assert_eq!(lease.epoch, 1);
        assert_eq!(lease.expires_at_ms, Some(300_000 + TERM_MS));

        // Detection: this lease was last stamped at t=0 with a full
        // term, so it expires at TERM_MS. A holder dying
        // `death_offset` after that stamp is fenced exactly at
        // expiry — never one millisecond earlier — so the measured
        // detection latency is TERM_MS - death_offset: worst case
        // exactly one term, when death follows a renewal immediately.
        let mut pool = SpillPool::default();
        eligible_member(&mut pool, "successor", 1, 0);
        let mut lease = WriteLease::bootstrap();
        lease
            .apply_handoff(DO_WRITE_LEASE_HOLDER, "holder", 1, Some(TERM_MS), 1)
            .unwrap();
        for (death_offset, expected_detection) in [
            (0_u64, 30_000_u64),
            (10_000, 20_000),
            (20_000, 10_000),
            (29_999, 1),
        ] {
            assert_eq!(
                pool.plan_failover(&lease, TERM_MS - 1, 1, 0),
                Err(FailoverPlanError::TermStillLive),
                "a death {death_offset} ms after the stamp must not be fenced before expiry"
            );
            assert!(pool.plan_failover(&lease, TERM_MS, 1, 0).is_ok());
            assert_eq!(TERM_MS - death_offset, expected_detection);
        }

        // Grant: executing the plan at expiry journals the fence and
        // the grant as two consecutive appends — the grant lands
        // exactly one append after the fence, at epoch e+2 (the
        // revoke consumes e+1), carrying a fresh full term.
        let plan = pool.plan_failover(&lease, TERM_MS, 1, 0).unwrap();
        let execution = plan.execute(&lease, TERM_MS, TERM_MS).unwrap();
        assert_eq!(execution.successor(), "successor");
        assert_eq!(execution.grant_epoch(), 3);
        assert_eq!(execution.entries().len(), 2);
        let positions: Vec<u64> = execution
            .entries()
            .iter()
            .map(|entry| match entry {
                JournalEntry::LeaseRevoked { position, .. }
                | JournalEntry::LeaseGranted { position, .. } => *position,
                other => panic!("failover journals only lease entries, got {other:?}"),
            })
            .collect();
        assert_eq!(positions, vec![2, 3]);
        assert_eq!(execution.grant_position(), positions[1]);
        assert_eq!(
            execution.resulting_lease().expires_at_ms,
            Some(TERM_MS + TERM_MS)
        );

        // Replay-to-ready: the successor observed at the pre-failover
        // tip (position 1) must replay the two failover entries; one
        // that has already replayed the fence replays one; at the
        // grant position it is ready.
        assert!(!execution.resume_ready(1));
        assert!(!execution.resume_ready(2));
        assert!(execution.resume_ready(3));
        assert_eq!(execution.grant_position() - 1, 2);
    }

    #[test]
    fn a_lagging_replica_is_never_granted_to_save_time() {
        // Oracle: design #5787 §7, holder death with no eligible
        // successor — a replica beyond the catch-up bound is never
        // granted "to save time"; the DO takes the grant itself.
        // The bound is the deciding line: the same replica, observed
        // for the full window inside the bound, is granted.
        let mut pool = SpillPool::default();
        pool.configure("lagging");
        for cycle in 0..u64::from(READER_OBSERVATION_CYCLES) {
            assert!(pool.observe("lagging", cycle, true, true, true, 40, 50, 0, 0));
        }
        assert!(!pool.member("lagging").unwrap().eligible(50, 0));
        assert!(!pool.member("lagging").unwrap().eligible(50, 5));

        let mut lease = WriteLease::bootstrap();
        lease
            .apply_handoff(DO_WRITE_LEASE_HOLDER, "dead", 1, Some(1), 0)
            .unwrap();
        assert_eq!(
            pool.plan_failover(&lease, 1, 50, 5).unwrap().actions(),
            vec![
                LeaseAction::Revoke {
                    former_holder: "dead".into(),
                    epoch: 2,
                },
                LeaseAction::Grant {
                    holder: DO_WRITE_LEASE_HOLDER.into(),
                    epoch: 3,
                },
            ]
        );

        // Inside the bound (lag 10 <= max 10) for the full window,
        // the same replica becomes the successor.
        for cycle in 0..u64::from(READER_OBSERVATION_CYCLES) {
            assert!(pool.observe("lagging", cycle, true, true, true, 40, 50, 10, 0));
        }
        assert!(pool.member("lagging").unwrap().eligible(50, 10));
        assert_eq!(
            pool.plan_failover(&lease, 1, 50, 10).unwrap().actions(),
            vec![
                LeaseAction::Revoke {
                    former_holder: "dead".into(),
                    epoch: 2,
                },
                LeaseAction::Grant {
                    holder: "lagging".into(),
                    epoch: 3,
                },
            ]
        );
    }

    #[test]
    fn fenced_holder_rejoins_only_through_the_reader_path() {
        // Oracle: design #5787 §7, partitioned old holder reconnects
        // after failover — it rejoins, if at all, as a reader (§2),
        // never by resuming its old epoch. The reader-then-holder
        // window applies to the fenced holder exactly as to a fresh
        // member: partial window, no grant; full window, grant at
        // the next epoch pair — and the old epoch stays fenced.
        let (mut pool, lease) = stamped_expired_lease();
        let plan = pool.plan_failover(&lease, 30_000, 50, 0).unwrap();
        let execution = plan.execute(&lease, 30_000, 30_000).unwrap();
        let mut lease = execution.resulting_lease().clone();
        assert_eq!(lease.holder.as_deref(), Some("successor"));
        assert_eq!(
            lease.check_writer("dead", 1, 30_001),
            Err(LeaseRejectionReason::NotHolder)
        );

        // The fenced holder rejoins the roster as a reader at the
        // new tip (the grant position). Nine cycles in, it is still
        // not eligible, and the successor's death at 60_000 would
        // fall back to the DO rather than to the half-windowed
        // former holder.
        pool.configure("dead");
        for cycle in 0..u64::from(READER_OBSERVATION_CYCLES - 1) {
            assert!(pool.observe("dead", cycle, true, true, true, 6, 6, 0, 0));
        }
        assert!(!pool.member("dead").unwrap().eligible(6, 0));
        assert_eq!(
            pool.plan_failover(&lease, 60_000, 6, 0).unwrap().actions(),
            vec![
                LeaseAction::Revoke {
                    former_holder: "successor".into(),
                    epoch: 4,
                },
                LeaseAction::Grant {
                    holder: DO_WRITE_LEASE_HOLDER.into(),
                    epoch: 5,
                },
            ]
        );

        // The tenth consecutive cycle completes the window: the
        // former holder is the selected successor again.
        assert!(pool.observe(
            "dead",
            u64::from(READER_OBSERVATION_CYCLES - 1),
            true,
            true,
            true,
            6,
            6,
            0,
            0
        ));
        assert!(pool.member("dead").unwrap().eligible(6, 0));
        let plan = pool.plan_failover(&lease, 60_000, 6, 0).unwrap();
        let execution = plan.execute(&lease, 60_000, 30_000).unwrap();
        lease = execution.resulting_lease().clone();
        assert_eq!(lease.holder.as_deref(), Some("dead"));
        assert_eq!(lease.epoch, 5);
        // Re-granted at the new epoch only: the old epoch is fenced
        // forever, and the successor it displaced is fenced too.
        assert_eq!(
            lease.check_writer("dead", 1, 60_001),
            Err(LeaseRejectionReason::StaleEpoch)
        );
        assert_eq!(lease.check_writer("dead", 5, 60_001), Ok(()));
        assert_eq!(
            lease.check_writer("successor", 3, 60_001),
            Err(LeaseRejectionReason::NotHolder)
        );
        lease.validate_history().unwrap();
    }

    #[test]
    fn grant_storm_executions_chain_one_epoch_sequence() {
        // Oracle: design #5787 §7, grant storm — repeated holder
        // deaths degrade recovery to v1 expiry pacing (no regrant
        // before the new term expires), the journal shows every
        // transition, and no two grants overlap an epoch: each
        // executed failover advances the chain by exactly two
        // (revoke e+1, grant e+2) at consecutive positions.
        let mut pool = SpillPool::default();
        eligible_member(&mut pool, "second", 50, 0);
        eligible_member(&mut pool, "third", 50, 0);
        let mut lease = WriteLease::bootstrap();
        lease
            .apply_handoff(DO_WRITE_LEASE_HOLDER, "first", 1, Some(30_000), 4)
            .unwrap();

        // Death 1: "first" expires; "second" wins the identity
        // tie-break among equally caught-up members.
        let plan = pool.plan_failover(&lease, 30_000, 50, 0).unwrap();
        let execution = plan.execute(&lease, 30_000, 30_000).unwrap();
        assert_eq!(execution.successor(), "second");
        assert_eq!(execution.grant_epoch(), 3);
        assert_eq!(execution.grant_position(), 6);
        lease = execution.resulting_lease().clone();

        // Flap pacing: one millisecond before the new term lapses,
        // no further failover may be planned.
        assert_eq!(
            pool.plan_failover(&lease, 59_999, 6, 0),
            Err(FailoverPlanError::TermStillLive)
        );

        // Death 2: "third" re-qualifies at the new tip; "second" is
        // fenced in turn. Inside the fence window its writes are
        // holder-lost, never admitted.
        pool.configure("third");
        for cycle in 0..u64::from(READER_OBSERVATION_CYCLES) {
            assert!(pool.observe("third", cycle, true, true, true, 6, 6, 0, 0));
        }
        let plan = pool.plan_failover(&lease, 60_000, 6, 0).unwrap();
        let execution = plan.execute(&lease, 60_000, 30_000).unwrap();
        assert_eq!(execution.successor(), "third");
        assert_eq!(execution.grant_epoch(), 5);
        assert_eq!(execution.grant_position(), 8);
        assert_eq!(
            execution
                .intermediate_lease()
                .check_writer("second", 3, 60_000),
            Err(LeaseRejectionReason::HolderLost)
        );
        lease = execution.resulting_lease().clone();

        // Death 3: "second" rejoins through the reader window at
        // the new tip and is granted again — at epoch 7, never at
        // an earlier epoch.
        pool.configure("second");
        for cycle in 0..u64::from(READER_OBSERVATION_CYCLES) {
            assert!(pool.observe("second", cycle, true, true, true, 8, 8, 0, 0));
        }
        let plan = pool.plan_failover(&lease, 90_000, 8, 0).unwrap();
        let execution = plan.execute(&lease, 90_000, 30_000).unwrap();
        assert_eq!(execution.successor(), "second");
        assert_eq!(execution.grant_epoch(), 7);
        assert_eq!(execution.grant_position(), 10);
        lease = execution.resulting_lease().clone();
        assert_eq!(lease.holder.as_deref(), Some("second"));
        assert_eq!(lease.epoch, 7);
        lease.validate_history().unwrap();
    }

    #[test]
    fn roster_observability_and_reconfigure_reset_eligibility() {
        let mut pool = SpillPool::default();
        assert!(pool.is_empty());
        assert_eq!(pool.len(), 0);
        assert_eq!(pool.eligible_count(20, 0), 0);

        eligible_member(&mut pool, "node-b", 20, 1);
        eligible_member(&mut pool, "node-a", 20, 0);
        assert!(!pool.is_empty());
        assert_eq!(pool.len(), 2);
        assert_eq!(pool.eligible_count(20, 0), 2);
        let ordered: Vec<&str> = pool.members().map(|m| m.identity.as_str()).collect();
        assert_eq!(ordered, vec!["node-a", "node-b"]);

        // Reconfiguring an existing identity resets its observation window.
        pool.configure("node-a");
        assert_eq!(pool.len(), 2);
        assert_eq!(pool.eligible_count(20, 0), 1);
        assert!(pool.contains("node-a"));
        assert!(!pool.contains("node-z"));
        assert_eq!(pool.reachable_count(), 1);
        assert_eq!(pool.healthy_count(), 1);

        let a = pool.member("node-a").unwrap();
        assert_eq!(a.remaining_observation_cycles(), READER_OBSERVATION_CYCLES);
        assert!(!a.is_caught_up());

        let b = pool.member("node-b").unwrap();
        assert_eq!(b.lag(), Some(0));
        assert!(b.is_caught_up());
        assert_eq!(b.remaining_observation_cycles(), 0);
    }

    #[test]
    fn failover_plan_introspection_reports_revoke_successor_and_epoch() {
        let mut pool = SpillPool::default();
        eligible_member(&mut pool, "node-b", 12, 0);

        let mut lease = WriteLease::bootstrap();
        lease
            .apply_handoff(DO_WRITE_LEASE_HOLDER, "node-a", 1, Some(30_000), 0)
            .unwrap();
        let plan = pool.plan_failover(&lease, 40_000, 12, 0).unwrap();
        assert!(plan.requires_revoke());
        assert_eq!(plan.successor(), Some("node-b"));
        assert_eq!(plan.grant_epoch(), Some(3));
        assert_eq!(plan.pre_grant_tip(), 12);
    }

    #[test]
    fn spill_pool_serde_types_reject_unknown_fields() {
        let member = PoolMember::configured("node-a");
        let mut member_val = serde_json::to_value(&member).expect("serialize PoolMember");
        assert_eq!(
            serde_json::from_value::<PoolMember>(member_val.clone()).expect("roundtrip PoolMember"),
            member
        );
        member_val
            .as_object_mut()
            .expect("json object")
            .insert("unexpected_extra".to_owned(), serde_json::json!(true));
        let err = serde_json::from_value::<PoolMember>(member_val)
            .expect_err("PoolMember must reject unknown fields");
        assert!(
            err.to_string().contains("unknown field"),
            "unexpected error: {err}"
        );

        let mut pool = SpillPool::default();
        eligible_member(&mut pool, "node-b", 12, 0);
        let mut pool_val = serde_json::to_value(&pool).expect("serialize SpillPool");
        assert_eq!(
            serde_json::from_value::<SpillPool>(pool_val.clone()).expect("roundtrip SpillPool"),
            pool
        );
        pool_val
            .as_object_mut()
            .expect("json object")
            .insert("unexpected_extra".to_owned(), serde_json::json!(true));
        let err = serde_json::from_value::<SpillPool>(pool_val)
            .expect_err("SpillPool must reject unknown fields");
        assert!(
            err.to_string().contains("unknown field"),
            "unexpected error: {err}"
        );
    }
}
