#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_worlds::world::WriteLease;
use id_worlds::world::spill_pool::{
    FailoverCause, FailoverPlanError, LeaseAction, PoolMember, READER_OBSERVATION_CYCLES, SpillPool,
};

#[test]
fn pool_member_requires_observation_cycles_for_eligibility() {
    let mut member = PoolMember::configured("node-a");
    for cycle in 1..u64::from(READER_OBSERVATION_CYCLES) {
        member.observe(cycle, true, true, true, 100, 100, 5, 0);
        assert!(!member.eligible(100, 5));
    }
    member.observe(
        u64::from(READER_OBSERVATION_CYCLES),
        true,
        true,
        true,
        100,
        100,
        5,
        0,
    );
    assert!(member.eligible(100, 5));
}

#[test]
fn spill_pool_plans_failover_only_after_lease_expiry() {
    let mut pool = SpillPool::default();
    pool.configure("node-a");
    pool.configure("node-b");
    for cycle in 1..=u64::from(READER_OBSERVATION_CYCLES) {
        pool.observe("node-b", cycle, true, true, true, 50, 50, 5, 0);
    }
    let chosen = pool
        .select_successor(50, 5, Some("node-a"), FailoverCause::HolderExpired)
        .unwrap();
    assert_eq!(chosen.identity, "node-b");

    let mut lease = WriteLease::bootstrap();
    lease.apply_revoke("do", 1, "handoff", 1).unwrap();
    lease.apply_grant("node-a", 2, Some(10_000), 2).unwrap();
    assert!(matches!(
        pool.plan_failover(&lease, 5_000, 50, 5),
        Err(FailoverPlanError::TermStillLive)
    ));

    let plan = pool.plan_failover(&lease, 10_001, 50, 5).unwrap();
    assert!(
        plan.actions()
            .iter()
            .any(|a| matches!(a, LeaseAction::Revoke { .. }))
    );
    assert!(
        plan.actions()
            .iter()
            .any(|a| matches!(a, LeaseAction::Grant { holder, .. } if holder == "node-b"))
    );
}
