//! Fork quarantine with manager approval (IDEA-0301, refs #22966).
//!
//! When an author's chain forks, the default answer is removal: neither
//! branch after the fork point is applied. This module is the deferred
//! alternative from the design record. The post-fork branches wait in
//! quarantine, and a manager either approves one branch, rejects both, or
//! supplies a hand-merged view. If no decision arrives before the
//! deadline, the quarantine falls back to removal.
//!
//! - **Nothing applies while quarantined.** [`Quarantine::applied`] is
//!   empty until a decision, so readers see the chain up to the fork point
//!   only, exactly as under removal.
//! - **Decisions name what they saw.** Approving a branch or a merged view
//!   names the digest of every branch the manager was shown. A decision
//!   made over a different set of branches (one arrived later) is refused.
//! - **One decision, then final.** After a decision or a timeout, further
//!   decisions are refused, and a branch that arrives late is recorded but
//!   never applied.
//! - **A merged view is derived.** A hand-merged view is the manager's own
//!   record, named by its digest. The original branches stay as they were.
//!
//! Times are caller-supplied milliseconds; nothing here reads a clock.

use std::collections::BTreeSet;

/// A branch's digest.
pub type BranchId = [u8; 32];

/// How a quarantine ended, or that it hasn't.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    /// Waiting for a manager.
    Pending,
    /// The manager approved one branch.
    Approved(BranchId),
    /// The manager supplied a merged view, named by its digest.
    Merged(BranchId),
    /// The manager rejected every branch.
    Rejected,
    /// No decision came in time: removal, as without quarantine.
    TimedOut,
}

/// Why a decision was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QuarantineError {
    /// The quarantine already ended.
    Decided,
    /// The decision was made over a different set of branches.
    StaleView,
    /// The approved branch is not one of the quarantined branches.
    UnknownBranch,
    /// The deadline passed before the decision.
    Expired,
    /// A fork needs at least two branches.
    NotAFork,
}

/// One fork in quarantine.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Quarantine {
    fork_seq: u64,
    branches: BTreeSet<BranchId>,
    late: BTreeSet<BranchId>,
    deadline_ms: u64,
    outcome: Outcome,
}

impl Quarantine {
    /// Quarantines the branches after `fork_seq` until `deadline_ms`.
    ///
    /// # Errors
    ///
    /// [`QuarantineError::NotAFork`] with fewer than two branches.
    pub fn open(
        fork_seq: u64,
        branches: impl IntoIterator<Item = BranchId>,
        deadline_ms: u64,
    ) -> Result<Self, QuarantineError> {
        let branches: BTreeSet<BranchId> = branches.into_iter().collect();
        if branches.len() < 2 {
            return Err(QuarantineError::NotAFork);
        }
        Ok(Self {
            fork_seq,
            branches,
            late: BTreeSet::new(),
            deadline_ms,
            outcome: Outcome::Pending,
        })
    }

    /// The sequence number of the fork point.
    #[must_use]
    pub const fn fork_seq(&self) -> u64 {
        self.fork_seq
    }

    /// The quarantined branches.
    #[must_use]
    pub const fn branches(&self) -> &BTreeSet<BranchId> {
        &self.branches
    }

    /// How the quarantine stands at `now_ms`, applying the timeout.
    pub fn outcome(&mut self, now_ms: u64) -> &Outcome {
        if self.outcome == Outcome::Pending && now_ms >= self.deadline_ms {
            self.outcome = Outcome::TimedOut;
        }
        &self.outcome
    }

    /// What readers should apply after the fork point: nothing until a
    /// manager approved a branch or a merged view.
    #[must_use]
    pub const fn applied(&self) -> Option<&BranchId> {
        match &self.outcome {
            Outcome::Approved(branch) | Outcome::Merged(branch) => Some(branch),
            Outcome::Pending | Outcome::Rejected | Outcome::TimedOut => None,
        }
    }

    /// Records another branch from the same fork. While pending it joins
    /// the quarantine, so decisions made before it arrived go stale. After
    /// an outcome it is kept aside and never applied.
    pub fn add_branch(&mut self, branch: BranchId, now_ms: u64) {
        if *self.outcome(now_ms) == Outcome::Pending {
            self.branches.insert(branch);
        } else if !self.branches.contains(&branch) {
            self.late.insert(branch);
        }
    }

    /// Branches that arrived after the outcome.
    #[must_use]
    pub const fn late(&self) -> &BTreeSet<BranchId> {
        &self.late
    }

    fn check(&mut self, seen: &BTreeSet<BranchId>, now_ms: u64) -> Result<(), QuarantineError> {
        match self.outcome(now_ms) {
            Outcome::Pending => {}
            Outcome::TimedOut => return Err(QuarantineError::Expired),
            _ => return Err(QuarantineError::Decided),
        }
        if *seen != self.branches {
            return Err(QuarantineError::StaleView);
        }
        Ok(())
    }

    /// Approves `branch`, having been shown `seen`.
    ///
    /// # Errors
    ///
    /// [`QuarantineError`] as the module docs describe.
    pub fn approve(
        &mut self,
        branch: BranchId,
        seen: &BTreeSet<BranchId>,
        now_ms: u64,
    ) -> Result<(), QuarantineError> {
        self.check(seen, now_ms)?;
        if !self.branches.contains(&branch) {
            return Err(QuarantineError::UnknownBranch);
        }
        self.outcome = Outcome::Approved(branch);
        Ok(())
    }

    /// Applies the manager's merged view `merged`, having been shown `seen`.
    ///
    /// # Errors
    ///
    /// [`QuarantineError`] as the module docs describe.
    pub fn merge(
        &mut self,
        merged: BranchId,
        seen: &BTreeSet<BranchId>,
        now_ms: u64,
    ) -> Result<(), QuarantineError> {
        self.check(seen, now_ms)?;
        self.outcome = Outcome::Merged(merged);
        Ok(())
    }

    /// Rejects every branch, having been shown `seen`.
    ///
    /// # Errors
    ///
    /// [`QuarantineError`] as the module docs describe.
    pub fn reject(
        &mut self,
        seen: &BTreeSet<BranchId>,
        now_ms: u64,
    ) -> Result<(), QuarantineError> {
        self.check(seen, now_ms)?;
        self.outcome = Outcome::Rejected;
        Ok(())
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;

    fn b(n: u8) -> BranchId {
        [n; 32]
    }

    fn seen(ids: &[u8]) -> BTreeSet<BranchId> {
        ids.iter().copied().map(b).collect()
    }

    #[test]
    fn nothing_applies_until_approved() {
        let mut q = Quarantine::open(7, [b(1), b(2)], 1_000).unwrap();
        assert_eq!(q.applied(), None);
        assert_eq!(q.outcome(10), &Outcome::Pending);
        q.approve(b(2), &seen(&[1, 2]), 10).unwrap();
        assert_eq!(q.applied(), Some(&b(2)));
        assert_eq!(q.reject(&seen(&[1, 2]), 20), Err(QuarantineError::Decided));
    }

    #[test]
    fn timeout_falls_back_to_removal() {
        let mut q = Quarantine::open(7, [b(1), b(2)], 1_000).unwrap();
        assert_eq!(q.outcome(1_000), &Outcome::TimedOut);
        assert_eq!(q.applied(), None);
        assert_eq!(
            q.approve(b(1), &seen(&[1, 2]), 1_001),
            Err(QuarantineError::Expired)
        );
    }

    #[test]
    fn a_late_branch_makes_earlier_views_stale() {
        let mut q = Quarantine::open(7, [b(1), b(2)], 1_000).unwrap();
        q.add_branch(b(3), 5);
        assert_eq!(
            q.approve(b(1), &seen(&[1, 2]), 10),
            Err(QuarantineError::StaleView)
        );
        q.merge(b(9), &seen(&[1, 2, 3]), 10).unwrap();
        assert_eq!(q.applied(), Some(&b(9)));
        q.add_branch(b(4), 20);
        assert!(q.late().contains(&b(4)));
        assert_eq!(q.applied(), Some(&b(9)));
    }

    #[test]
    fn refuses_unknown_branches_and_non_forks() {
        assert_eq!(
            Quarantine::open(1, [b(1)], 10),
            Err(QuarantineError::NotAFork)
        );
        let mut q = Quarantine::open(1, [b(1), b(2)], 10).unwrap();
        assert_eq!(
            q.approve(b(5), &seen(&[1, 2]), 0),
            Err(QuarantineError::UnknownBranch)
        );
        q.reject(&seen(&[1, 2]), 0).unwrap();
        assert_eq!(q.applied(), None);
        assert_eq!(q.outcome(0), &Outcome::Rejected);
    }
}
