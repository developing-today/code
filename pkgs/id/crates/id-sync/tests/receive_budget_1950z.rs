//! Integration tests for `id_sync::receive_budget`.
//!
//! Covers local receive-side admission accounting (`ReceiveBudget`), pause code
//! precedence, saturating replenishment, and zero-allocation headroom telemetry
//! (`ReceiveHeadroomMetrics`).

use id_sync::receive_budget::{ReceiveBudget, ReceiveHeadroomMetrics, ReceivePause};

#[test]
fn object_limit_takes_precedence_when_both_dimensions_exceed_headroom() {
    let mut budget = ReceiveBudget::new(2, 50);
    let mut metrics = ReceiveHeadroomMetrics::new();

    assert!(!budget.can_accept(3, 100));
    assert_eq!(budget.check(3, 100), Err(ReceivePause::ObjectLimit));
    assert_eq!(
        budget.accept_recorded(3, 100, &mut metrics),
        Err(ReceivePause::ObjectLimit)
    );

    // Denied unit must leave both dimensions untouched and record exactly one pause.
    assert_eq!(budget.remaining_objects(), 2);
    assert_eq!(budget.remaining_bytes(), 50);
    assert_eq!(metrics.receive_pause_count(ReceivePause::ObjectLimit), 1);
    assert_eq!(metrics.receive_pause_count(ReceivePause::ByteLimit), 0);
    assert_eq!(metrics.total_pauses(), 1);
    assert_eq!(metrics.total_events(), 1);
    assert!(metrics.has_recorded_events());
    assert!(metrics.has_refusals());
}

#[test]
fn exact_fit_exhaustion_zero_cost_units_and_replenish_flow() {
    let mut budget = ReceiveBudget::new(1, 64);

    // Zero-cost unit succeeds even without consuming headroom.
    assert!(budget.can_accept(0, 0));
    assert_eq!(budget.accept(0, 0), Ok(()));
    assert!(!budget.is_exhausted());

    // Exact fit exhausts both dimensions.
    assert_eq!(budget.accept(1, 64), Ok(()));
    assert!(budget.is_exhausted());
    assert_eq!(budget.remaining_objects(), 0);
    assert_eq!(budget.remaining_bytes(), 0);
    assert_eq!(budget.accept(0, 0), Ok(()));
    assert_eq!(budget.accept(1, 0), Err(ReceivePause::ObjectLimit));
    assert_eq!(budget.accept(0, 1), Err(ReceivePause::ByteLimit));

    // Replenishing only objects still leaves budget exhausted until bytes > 0.
    budget.replenish(2, 0);
    assert!(budget.is_exhausted());
    budget.replenish(0, 128);
    assert!(!budget.is_exhausted());
    assert!(budget.can_accept(2, 128));

    // Saturating replenish near u64::MAX never wraps around.
    budget.replenish(u64::MAX, u64::MAX);
    assert_eq!(budget.remaining_objects(), u64::MAX);
    assert_eq!(budget.remaining_bytes(), u64::MAX);
}

#[test]
fn headroom_metrics_snapshot_reset_and_saturating_counters() {
    let mut metrics = ReceiveHeadroomMetrics::default();
    assert!(!metrics.has_recorded_events());
    assert!(!metrics.has_refusals());
    assert_eq!(metrics.total_pauses(), 0);
    assert_eq!(metrics.total_freshness_refusals(), 0);
    assert_eq!(metrics.total_events(), 0);

    assert_eq!(ReceivePause::ObjectLimit.code(), "object_limit");
    assert_eq!(ReceivePause::ByteLimit.code(), "byte_limit");

    let budget = ReceiveBudget::new(1, 32);
    metrics.record_receive_pause(&ReceivePause::ObjectLimit);
    metrics.record_receive_pause_with_headroom(&ReceivePause::ByteLimit, &budget);

    let snap = metrics.snapshot();
    assert_eq!(snap.object_limit, 1);
    assert_eq!(snap.byte_limit, 1);
    assert_eq!(snap.total_pauses(), 2);
    assert_eq!(snap.total_events(), 2);

    // Saturating addition protects against u64 overflow in long-lived daemons.
    metrics.object_limit = u64::MAX;
    metrics.record_receive_pause(&ReceivePause::ObjectLimit);
    assert_eq!(metrics.object_limit, u64::MAX);
    assert_eq!(metrics.total_pauses(), u64::MAX);

    metrics.reset();
    assert_eq!(metrics, ReceiveHeadroomMetrics::new());
    assert!(!metrics.has_recorded_events());
    assert_eq!(metrics.total_events(), 0);
}
