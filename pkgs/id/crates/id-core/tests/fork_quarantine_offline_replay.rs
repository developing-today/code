//! Offline-replay verification tests for `id_core::fork_quarantine`.
//!
//! Exercises fork opening deduplication (`NotAFork`), pending quarantine
//! non-application, stale-view invalidation on concurrent branch arrival,
//! unknown-branch rejection, terminal decision immutability (`Decided`),
//! exact deadline boundary expiration (`Expired`), and late-branch isolation.

use std::collections::BTreeSet;
use std::error::Error;

use id_core::fork_quarantine::{BranchId, Outcome, Quarantine, QuarantineError};

fn branch(tag: u8) -> BranchId {
    [tag; 32]
}

fn view(tags: &[u8]) -> BTreeSet<BranchId> {
    tags.iter().copied().map(branch).collect()
}

#[test]
fn open_deduplicates_branches_and_refuses_non_forks() {
    assert_eq!(
        Quarantine::open(10, Vec::<BranchId>::new(), 5_000),
        Err(QuarantineError::NotAFork)
    );
    assert_eq!(
        Quarantine::open(10, [branch(1)], 5_000),
        Err(QuarantineError::NotAFork)
    );
    // Duplicate identical branch IDs collapse to 1 unique branch -> NotAFork.
    assert_eq!(
        Quarantine::open(10, [branch(1), branch(1)], 5_000),
        Err(QuarantineError::NotAFork)
    );
}

#[test]
fn stale_view_unknown_branch_and_terminal_decision_immutability() -> Result<(), Box<dyn Error>> {
    let mut q = Quarantine::open(42, [branch(1), branch(2)], 1_000)?;
    assert_eq!(q.fork_seq(), 42);
    assert_eq!(q.applied(), None);
    assert_eq!(q.branches(), &view(&[1, 2]));

    // Adding a third branch before deadline invalidates any decision over {1, 2}.
    q.add_branch(branch(3), 500);
    assert_eq!(q.branches(), &view(&[1, 2, 3]));
    assert!(q.late().is_empty());

    assert_eq!(
        q.approve(branch(1), &view(&[1, 2]), 501),
        Err(QuarantineError::StaleView)
    );
    assert_eq!(
        q.merge(branch(9), &view(&[1, 2]), 501),
        Err(QuarantineError::StaleView)
    );
    assert_eq!(
        q.reject(&view(&[1, 2]), 501),
        Err(QuarantineError::StaleView)
    );

    // Approving an unknown branch with a fresh view fails with UnknownBranch.
    assert_eq!(
        q.approve(branch(99), &view(&[1, 2, 3]), 502),
        Err(QuarantineError::UnknownBranch)
    );
    assert_eq!(q.applied(), None);

    // Approving a known branch with the exact view transitions terminally to Approved.
    q.approve(branch(2), &view(&[1, 2, 3]), 503)?;
    assert_eq!(q.applied(), Some(&branch(2)));
    assert_eq!(q.outcome(503), &Outcome::Approved(branch(2)));

    // Further decisions fail with Decided even past deadline.
    assert_eq!(
        q.approve(branch(1), &view(&[1, 2, 3]), 504),
        Err(QuarantineError::Decided)
    );
    assert_eq!(
        q.merge(branch(8), &view(&[1, 2, 3]), 2_000),
        Err(QuarantineError::Decided)
    );
    assert_eq!(
        q.reject(&view(&[1, 2, 3]), 2_000),
        Err(QuarantineError::Decided)
    );

    // Late branches arriving after decision go to late() without changing branches() or applied().
    q.add_branch(branch(4), 600);
    // Re-adding an already quarantined branch does NOT enter late().
    q.add_branch(branch(1), 601);
    assert_eq!(q.late(), &view(&[4]));
    assert_eq!(q.branches(), &view(&[1, 2, 3]));
    assert_eq!(q.applied(), Some(&branch(2)));
    Ok(())
}

#[test]
fn deadline_boundary_expires_to_removal_and_isolates_late_branches() -> Result<(), Box<dyn Error>> {
    let mut q = Quarantine::open(9, [branch(1), branch(2)], 1_000)?;

    // One millisecond before deadline is still Pending.
    assert_eq!(q.outcome(999), &Outcome::Pending);
    assert_eq!(q.applied(), None);

    // Exact deadline millisecond transitions to TimedOut (removal).
    assert_eq!(q.outcome(1_000), &Outcome::TimedOut);
    assert_eq!(q.applied(), None);

    // Decisions at or after timeout fail with Expired (even if caller passes an earlier now_ms).
    assert_eq!(
        q.approve(branch(1), &view(&[1, 2]), 1_000),
        Err(QuarantineError::Expired)
    );
    assert_eq!(
        q.merge(branch(7), &view(&[1, 2]), 500),
        Err(QuarantineError::Expired)
    );
    assert_eq!(
        q.reject(&view(&[1, 2]), 1_500),
        Err(QuarantineError::Expired)
    );

    // Branch arriving after timeout is recorded in late(), never applied.
    q.add_branch(branch(5), 1_001);
    assert_eq!(q.late(), &view(&[5]));
    assert_eq!(q.applied(), None);
    Ok(())
}

#[test]
fn merge_and_reject_outcomes_are_deterministic_and_terminal() -> Result<(), Box<dyn Error>> {
    let mut q_merge = Quarantine::open(15, [branch(1), branch(2)], 500)?;
    q_merge.merge(branch(77), &view(&[1, 2]), 499)?;
    assert_eq!(q_merge.outcome(600), &Outcome::Merged(branch(77)));
    assert_eq!(q_merge.applied(), Some(&branch(77)));

    let mut q_reject = Quarantine::open(15, [branch(1), branch(2)], 500)?;
    q_reject.reject(&view(&[1, 2]), 499)?;
    assert_eq!(q_reject.outcome(600), &Outcome::Rejected);
    assert_eq!(q_reject.applied(), None);
    assert_eq!(
        q_reject.approve(branch(1), &view(&[1, 2]), 499),
        Err(QuarantineError::Decided)
    );
    Ok(())
}
