#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Spec-derived test tables for `id_core::lease_renewal`.
//!
//! Covers `RenewalPlan` validation, deterministic keyed jitter bounds and
//! exponential reconnect backoff, `StormGuard` bucket admission/retry/override
//! behavior, and `RenewalAgenda` coalesced batching and answer application.

use id_core::lease::{LeaseDomain, LeaseError, LeasePolicy, LeaseTable};
use id_core::lease_renewal::{
    AgendaReport, MAX_JITTER_PERMILLE, MIN_JITTER_PERMILLE, PlanError, RenewalAgenda, RenewalPlan,
    RenewalSlot, StormGuard,
};
use std::collections::BTreeMap;

fn make_table() -> LeaseTable {
    let mut table = LeaseTable::new();
    table.set_policy(
        LeaseDomain::Capability,
        LeasePolicy {
            max_ttl_ms: 10_000,
            max_renew_ttl_ms: 10_000,
            renewable: true,
            exclusive: false,
        },
    );
    table
}

#[test]
fn renewal_plan_validation_jitter_and_backoff_table() {
    assert_eq!(MIN_JITTER_PERMILLE, 100);
    assert_eq!(MAX_JITTER_PERMILLE, 1000);

    let key = [0x42; 32];
    assert_eq!(
        RenewalPlan::new(key, 500, 99, 100, 1_000),
        Err(PlanError::JitterOutOfRange(99))
    );
    assert_eq!(
        RenewalPlan::new(key, 500, 1001, 100, 1_000),
        Err(PlanError::JitterOutOfRange(1001))
    );
    assert_eq!(
        RenewalPlan::new(key, 500, 200, 0, 1_000),
        Err(PlanError::BadBackoff)
    );
    assert_eq!(
        RenewalPlan::new(key, 500, 200, 1_000, 500),
        Err(PlanError::BadBackoff)
    );

    let plan = RenewalPlan::new(key, 1_000, 250, 100, 800).unwrap();
    assert_eq!(plan.lead_ms(), 1_000);
    assert_eq!(plan.jitter_window_ms(10_000), 2_500);

    let mut table = make_table();
    let wire = table
        .grant(LeaseDomain::Capability, "alice", [1; 32], 10_000, 0)
        .unwrap();
    let held = wire.anchor(5_000, 0);

    // Deterministic across repeated calls and clamped within [anchor, deadline - lead].
    let t1 = plan.renew_at(&held);
    let t2 = plan.renew_at(&held);
    assert_eq!(t1, t2);
    assert!(t1 >= 5_000);
    assert!(t1 <= held.deadline_ms - 1_000);

    // Backoff ceiling doubles per attempt and caps at backoff_cap_ms (800).
    for (attempt, ceiling) in [(0u32, 100u64), (1, 200), (2, 400), (3, 800), (10, 800)] {
        let d = plan.reconnect_delay(&held, attempt);
        assert!(d <= ceiling, "attempt {attempt}: {d} > {ceiling}");
    }
}

#[test]
fn storm_guard_admits_defers_and_overrides_near_deadline() {
    let mut guard = StormGuard::new(100, 2);

    // Bucket 0 [0..100) has capacity 2.
    assert_eq!(guard.admit(10, 1_000, 100), RenewalSlot::Now);
    assert_eq!(guard.admit(20, 1_000, 100), RenewalSlot::Now);
    assert_eq!(guard.taken(0), 2);

    // Third arrival in bucket 0 with plenty of slack is deferred to bucket 1 (start=100).
    assert_eq!(guard.admit(30, 1_000, 100), RenewalSlot::RetryAt(100));
    assert_eq!(guard.taken(100), 1);

    // Fourth arrival in bucket 0 with deadline 150 and lead 100 (latest=50 < 100)
    // cannot wait for bucket 1, so it is admitted NowOverLimit.
    assert_eq!(guard.admit(40, 150, 100), RenewalSlot::NowOverLimit);
    assert_eq!(guard.taken(0), 3);
}

#[test]
fn renewal_agenda_batches_applies_and_drops_lost_leases() {
    let plan = RenewalPlan::new([0x07; 32], 1_000, 200, 100, 1_000).unwrap();
    let mut agenda = RenewalAgenda::new(plan, 5_000);
    assert!(agenda.is_empty());
    assert_eq!(agenda.next_wake(), None);

    let mut table = make_table();
    let w1 = table
        .grant(LeaseDomain::Capability, "alice", [1; 32], 10_000, 0)
        .unwrap();
    let w2 = table
        .grant(LeaseDomain::Capability, "alice", [2; 32], 10_000, 0)
        .unwrap();
    let id1 = w1.id;
    let id2 = w2.id;

    agenda.hold(w1.anchor(0, 0));
    agenda.hold(w2.anchor(0, 0));
    assert_eq!(agenda.len(), 2);

    let wake = agenda.next_wake().unwrap();
    assert!(agenda.batch(wake.saturating_sub(1)).is_empty());

    // Coalesce window (5000ms) gathers both leases in one batch at wake.
    let batch = agenda.batch(wake);
    assert_eq!(batch.len(), 2);
    assert_eq!(batch.get(&id1), Some(&10_000));
    assert_eq!(batch.get(&id2), Some(&10_000));

    // Renew id1, fail id2 -> report records both and drops id2.
    let renewed_w1 = table.renew(id1, "alice", 10_000, wake).unwrap();
    let mut answers = BTreeMap::new();
    answers.insert(id1, Ok(renewed_w1));
    answers.insert(id2, Err(LeaseError::Expired(id2)));

    let report = agenda.apply(answers, wake + 50, 10);
    assert_eq!(
        report,
        AgendaReport {
            renewed: vec![id1],
            lost: vec![(id2, LeaseError::Expired(id2))],
        }
    );
    assert_eq!(agenda.len(), 1);
    assert!(agenda.get(id1).is_some());
    assert!(agenda.get(id2).is_none());
}
