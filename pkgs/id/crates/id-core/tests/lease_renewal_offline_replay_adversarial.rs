#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Offline-replay adversarial tests for `id_core::lease_renewal`.
//!
//! Covers plan parameter validation boundaries, keyed deterministic jitter bounds under
//! extreme clocks, reconnect backoff shift/cap safety, storm-guard deferral and fail-open
//! over-limit admission, agenda mismatched-ID/unsolicited answer rejection, coalescing
//! and reaping boundaries, and worst-bucket share edge cases.

use std::collections::BTreeMap;

use id_core::lease::{HeldLease, LeaseDomain, LeaseError, LeaseId, WireLease};
use id_core::lease_renewal::{
    AgendaReport, MAX_JITTER_PERMILLE, MIN_JITTER_PERMILLE, PlanError, RenewalAgenda, RenewalPlan,
    RenewalSlot, StormGuard, worst_bucket_share,
};

fn make_wire_lease(
    id: u64,
    granted_ttl_ms: u64,
    renewable: bool,
    max_renew_ttl_ms: u64,
) -> WireLease {
    WireLease {
        id: LeaseId(id),
        domain: LeaseDomain::Capability,
        holder: "holder-alpha".to_owned(),
        scope: [0x5Au8; 32],
        epoch: 1,
        granted_ttl_ms,
        renewable,
        max_renew_ttl_ms,
    }
}

fn make_held(id: u64, ttl_ms: u64, received_at_ms: u64) -> HeldLease {
    make_wire_lease(id, ttl_ms, true, ttl_ms).anchor(received_at_ms, 0)
}

#[test]
fn offline_replay_plan_validation_rejects_out_of_range_jitter_and_invalid_backoff() {
    assert_eq!(
        RenewalPlan::new([0x11u8; 32], 1_000, MIN_JITTER_PERMILLE - 1, 100, 1_000),
        Err(PlanError::JitterOutOfRange(MIN_JITTER_PERMILLE - 1))
    );
    assert_eq!(
        RenewalPlan::new([0x11u8; 32], 1_000, MAX_JITTER_PERMILLE + 1, 100, 1_000),
        Err(PlanError::JitterOutOfRange(MAX_JITTER_PERMILLE + 1))
    );
    assert_eq!(
        RenewalPlan::new([0x11u8; 32], 1_000, MIN_JITTER_PERMILLE, 0, 1_000),
        Err(PlanError::BadBackoff)
    );
    assert_eq!(
        RenewalPlan::new([0x11u8; 32], 1_000, MIN_JITTER_PERMILLE, 500, 499),
        Err(PlanError::BadBackoff)
    );

    let min_ok = RenewalPlan::new([0x11u8; 32], 0, MIN_JITTER_PERMILLE, 1, 1).unwrap();
    let max_ok = RenewalPlan::new([0x22u8; 32], 500, MAX_JITTER_PERMILLE, 100, 100).unwrap();
    assert_eq!(min_ok.lead_ms(), 0);
    assert_eq!(max_ok.lead_ms(), 500);
    assert_eq!(max_ok.jitter_window_ms(60_000), 60_000);
}

#[test]
fn offline_replay_renew_at_is_deterministic_keyed_and_bounded_under_extreme_clocks() {
    let plan_a = RenewalPlan::new([0xAAu8; 32], 2_000, 250, 100, 30_000).unwrap();
    let plan_b = RenewalPlan::new([0xBBu8; 32], 2_000, 250, 100, 30_000).unwrap();

    let mut any_diff = false;
    for id in 1..=16u64 {
        let held = make_held(id, 60_000, 10_000);
        let at_a1 = plan_a.renew_at(&held);
        let at_a2 = plan_a.renew_at(&held);
        let at_b = plan_b.renew_at(&held);
        assert_eq!(at_a1, at_a2);
        assert!(at_a1 >= 10_000);
        assert!(at_a1 <= 70_000 - plan_a.lead_ms());
        if at_a1 != at_b {
            any_diff = true;
        }
    }
    assert!(any_diff, "distinct holder keys must shift renewal instants");

    // Extreme saturating clock boundaries never panic or underflow.
    let zero_held = make_held(1, 0, 0);
    assert_eq!(plan_a.renew_at(&zero_held), 0);

    let short_held = make_held(2, 500, 100);
    let short_at = plan_a.renew_at(&short_held);
    assert_eq!(short_at, 100);

    let max_held = HeldLease {
        lease: make_wire_lease(3, 60_000, true, 60_000),
        deadline_ms: u64::MAX,
    };
    let max_at = plan_a.renew_at(&max_held);
    assert!(max_at >= u64::MAX - 60_000);
    assert!(max_at <= u64::MAX - plan_a.lead_ms());
}

#[test]
fn offline_replay_reconnect_delay_backoff_cap_and_high_attempt_shift_safety() {
    let plan = RenewalPlan::new([0x33u8; 32], 1_000, 200, 100, 5_000).unwrap();
    let held = make_held(7, 30_000, 0);

    for attempt in [0u32, 1, 2, 10, 63, 64, 128, u32::MAX] {
        let d1 = plan.reconnect_delay(&held, attempt);
        let d2 = plan.reconnect_delay(&held, attempt);
        assert_eq!(d1, d2);
        assert!(d1 <= 5_000);
    }
    assert!(plan.reconnect_delay(&held, 0) <= 100);
    assert!(plan.reconnect_delay(&held, 1) <= 200);
}

#[test]
fn offline_replay_storm_guard_deferral_fail_open_and_zero_parameter_guards() {
    // Zero bucket_ms and max_per_bucket clamp safely to 1 without division by zero.
    let mut min_guard = StormGuard::new(0, 0);
    assert_eq!(min_guard.admit(0, 10, 1), RenewalSlot::Now);
    assert_eq!(min_guard.admit(0, 10, 1), RenewalSlot::RetryAt(1));
    assert_eq!(min_guard.taken(0), 1);
    assert_eq!(min_guard.taken(1), 1);

    // Normal bucket shedding + fail-open when retry would risk lease lapse.
    let mut guard = StormGuard::new(1_000, 2);
    assert_eq!(guard.admit(1_200, 10_000, 1_000), RenewalSlot::Now);
    assert_eq!(guard.admit(1_500, 10_000, 1_000), RenewalSlot::Now);
    assert_eq!(guard.taken(1_000), 2);

    // 3rd arrival has headroom -> deferred to start of bucket 2 (2_000 ms).
    assert_eq!(
        guard.admit(1_600, 10_000, 1_000),
        RenewalSlot::RetryAt(2_000)
    );
    assert_eq!(guard.taken(2_000), 1);

    // 4th arrival cannot wait until 2_000 ms (latest = 2_500 - 1_000 = 1_500) -> NowOverLimit.
    assert_eq!(guard.admit(1_600, 2_500, 1_000), RenewalSlot::NowOverLimit);
    assert_eq!(guard.taken(1_000), 3);

    // Advancing now_ms forgets past buckets.
    assert_eq!(guard.admit(3_100, 10_000, 1_000), RenewalSlot::Now);
    assert_eq!(guard.taken(1_000), 0);
    assert_eq!(guard.taken(2_000), 0);
    assert_eq!(guard.taken(3_000), 1);
}

#[test]
fn offline_replay_agenda_apply_rejects_mismatched_lease_id_and_drops_refused() {
    let plan = RenewalPlan::new([0x44u8; 32], 1_000, 200, 100, 5_000).unwrap();
    let mut agenda = RenewalAgenda::new(plan, 500);
    agenda.hold(make_held(1, 20_000, 1_000));
    agenda.hold(make_held(2, 20_000, 1_000));
    agenda.hold(make_held(3, 20_000, 1_000));

    let mut answers = BTreeMap::new();
    // Mismatched WireLease ID under key LeaseId(1) must be rejected and dropped.
    answers.insert(LeaseId(1), Ok(make_wire_lease(99, 20_000, true, 20_000)));
    // Grantor refusal drops LeaseId(2).
    answers.insert(LeaseId(2), Err(LeaseError::Expired(LeaseId(2))));
    // Matching WireLease re-anchors LeaseId(3).
    answers.insert(LeaseId(3), Ok(make_wire_lease(3, 25_000, true, 25_000)));
    // Unsolicited unknown LeaseId(777) must be ignored and never injected.
    answers.insert(LeaseId(777), Ok(make_wire_lease(777, 20_000, true, 20_000)));

    let report = agenda.apply(answers, 5_000, 200);
    assert_eq!(
        report,
        AgendaReport {
            renewed: vec![LeaseId(3)],
            lost: vec![
                (LeaseId(1), LeaseError::Unknown(LeaseId(1))),
                (LeaseId(2), LeaseError::Expired(LeaseId(2))),
            ],
        }
    );
    assert_eq!(agenda.len(), 1);
    assert!(agenda.get(LeaseId(1)).is_none());
    assert!(agenda.get(LeaseId(2)).is_none());
    assert!(agenda.get(LeaseId(777)).is_none());
    let held3 = agenda.get(LeaseId(3)).unwrap();
    assert_eq!(held3.deadline_ms, 5_000 + (25_000 - 200));
}

#[test]
fn offline_replay_agenda_batch_coalescing_non_renewable_and_reap_boundaries() {
    let plan = RenewalPlan::new([0x55u8; 32], 1_000, 200, 100, 5_000).unwrap();
    let mut agenda = RenewalAgenda::new(plan.clone(), 5_000);

    // Non-renewable and zero-ceiling leases are held but never scheduled.
    let non_renew = make_wire_lease(10, 10_000, false, 10_000).anchor(0, 0);
    let zero_ceil = make_wire_lease(11, 10_000, true, 0).anchor(0, 0);
    agenda.hold(non_renew);
    agenda.hold(zero_ceil);
    assert_eq!(agenda.len(), 2);
    assert_eq!(agenda.next_wake(), None);
    assert!(agenda.batch(5_000).is_empty());

    // Renewable lease with granted_ttl_ms > max_renew_ttl_ms clamps batch duration to ceiling.
    let clamped = make_wire_lease(12, 20_000, true, 12_000).anchor(0, 0);
    let wake = plan.renew_at(&clamped);
    agenda.hold(clamped);
    assert_eq!(agenda.next_wake(), Some(wake));
    assert!(agenda.batch(wake.saturating_sub(1)).is_empty());

    let batch = agenda.batch(wake);
    assert_eq!(batch.get(&LeaseId(12)), Some(&12_000));
    assert!(!batch.contains_key(&LeaseId(10)));
    assert!(!batch.contains_key(&LeaseId(11)));

    // Reap drops leases at exact deadline boundary now == deadline_ms.
    let reaped = agenda.reap(10_000);
    assert_eq!(reaped, vec![LeaseId(10), LeaseId(11)]);
    assert_eq!(agenda.len(), 1);
    assert!(agenda.get(LeaseId(12)).is_some());
}

#[test]
fn offline_replay_worst_bucket_share_edge_cases() {
    assert_eq!(worst_bucket_share(&[], 1_000), 0);
    assert_eq!(worst_bucket_share(&[42, 42, 42], 0), 1_000);
    assert_eq!(worst_bucket_share(&[100, 200, 999], 1_000), 1_000);
    assert_eq!(worst_bucket_share(&[0, 1_000, 2_000, 3_000], 1_000), 250);
}
