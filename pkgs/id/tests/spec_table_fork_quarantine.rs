//! Spec-derived test table: `fork_quarantine` state machine and guards (issue #20793).
//!
//! Contract in `pkgs/id/crates/id-core/src/fork_quarantine.rs`:
//! - `Quarantine::open` requires at least two distinct branch digests; fewer than
//!   two returns `QuarantineError::NotAFork`.
//! - While `Outcome::Pending`, `applied()` is `None` and `add_branch` extends the
//!   quarantined `branches()` set (which makes any prior `seen` set stale).
//! - At `now_ms >= deadline_ms`, a pending quarantine transitions to
//!   `Outcome::TimedOut` (`applied() == None`), and any decision fails with
//!   `QuarantineError::Expired`.
//! - A decision requires `seen == branches` (`QuarantineError::StaleView` otherwise).
//! - `approve` additionally requires `branch` to be in `branches`
//!   (`QuarantineError::UnknownBranch` otherwise).
//! - Once `Approved`, `Merged`, or `Rejected`, further decisions fail with
//!   `QuarantineError::Decided`, and newly arriving branches go to `late()` without
//!   mutating `branches()` or `applied()`.
//!
//! Coverage statement: covers open validation, timeout boundary, stale-view and
//! unknown-branch guards, approve/merge/reject terminal states, and late-branch
//! recording.

use std::collections::BTreeSet;

use id_core::fork_quarantine::{BranchId, Outcome, Quarantine, QuarantineError};

fn branch(id: u8) -> BranchId {
    [id; 32]
}

fn branch_set(ids: &[u8]) -> BTreeSet<BranchId> {
    ids.iter().copied().map(branch).collect()
}

#[test]
fn spec_table_open_requires_at_least_two_distinct_branches() {
    assert_eq!(
        Quarantine::open(10, [], 1_000),
        Err(QuarantineError::NotAFork)
    );
    assert_eq!(
        Quarantine::open(10, [branch(1)], 1_000),
        Err(QuarantineError::NotAFork)
    );
    assert_eq!(
        Quarantine::open(10, [branch(1), branch(1)], 1_000),
        Err(QuarantineError::NotAFork)
    );

    let ok = Quarantine::open(42, [branch(1), branch(2)], 1_000);
    assert!(ok.is_ok());
    if let Ok(mut q) = ok {
        assert_eq!(q.fork_seq(), 42);
        assert_eq!(q.branches(), &branch_set(&[1, 2]));
        assert_eq!(q.outcome(999), &Outcome::Pending);
        assert_eq!(q.applied(), None);
        assert!(q.late().is_empty());
    }
}

#[test]
fn spec_table_timeout_boundary_and_late_branches() -> Result<(), QuarantineError> {
    let mut q = Quarantine::open(5, [branch(1), branch(2)], 500)?;
    assert_eq!(q.outcome(499), &Outcome::Pending);
    assert_eq!(q.outcome(500), &Outcome::TimedOut);
    assert_eq!(q.applied(), None);

    let seen = branch_set(&[1, 2]);
    assert_eq!(
        q.approve(branch(1), &seen, 500),
        Err(QuarantineError::Expired)
    );
    assert_eq!(
        q.merge(branch(9), &seen, 500),
        Err(QuarantineError::Expired)
    );
    assert_eq!(q.reject(&seen, 500), Err(QuarantineError::Expired));

    q.add_branch(branch(3), 500);
    q.add_branch(branch(1), 501);
    assert_eq!(q.branches(), &branch_set(&[1, 2]));
    assert_eq!(q.late(), &branch_set(&[3]));
    assert_eq!(q.applied(), None);
    Ok(())
}

#[test]
fn spec_table_approve_guards_and_finality() -> Result<(), QuarantineError> {
    let mut q = Quarantine::open(7, [branch(1), branch(2)], 1_000)?;
    let stale_seen = branch_set(&[1, 2]);
    q.add_branch(branch(3), 100);
    assert_eq!(q.branches(), &branch_set(&[1, 2, 3]));

    assert_eq!(
        q.approve(branch(1), &stale_seen, 200),
        Err(QuarantineError::StaleView)
    );

    let full_seen = branch_set(&[1, 2, 3]);
    assert_eq!(
        q.approve(branch(9), &full_seen, 200),
        Err(QuarantineError::UnknownBranch)
    );

    q.approve(branch(2), &full_seen, 200)?;
    assert_eq!(q.outcome(2_000), &Outcome::Approved(branch(2)));
    assert_eq!(q.applied(), Some(&branch(2)));

    assert_eq!(
        q.approve(branch(1), &full_seen, 201),
        Err(QuarantineError::Decided)
    );
    assert_eq!(
        q.merge(branch(8), &full_seen, 201),
        Err(QuarantineError::Decided)
    );
    assert_eq!(q.reject(&full_seen, 201), Err(QuarantineError::Decided));

    q.add_branch(branch(4), 250);
    assert_eq!(q.late(), &branch_set(&[4]));
    assert_eq!(q.applied(), Some(&branch(2)));
    Ok(())
}

#[test]
fn spec_table_merge_and_reject_outcomes() -> Result<(), QuarantineError> {
    let seen = branch_set(&[1, 2]);

    let mut q_merge = Quarantine::open(8, [branch(1), branch(2)], 1_000)?;
    q_merge.merge(branch(99), &seen, 300)?;
    assert_eq!(q_merge.outcome(2_000), &Outcome::Merged(branch(99)));
    assert_eq!(q_merge.applied(), Some(&branch(99)));
    assert_eq!(q_merge.branches(), &seen);
    assert_eq!(q_merge.reject(&seen, 301), Err(QuarantineError::Decided));

    let mut q_reject = Quarantine::open(9, [branch(1), branch(2)], 1_000)?;
    q_reject.reject(&seen, 400)?;
    assert_eq!(q_reject.outcome(2_000), &Outcome::Rejected);
    assert_eq!(q_reject.applied(), None);
    assert_eq!(
        q_reject.approve(branch(1), &seen, 401),
        Err(QuarantineError::Decided)
    );
    Ok(())
}
