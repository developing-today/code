//! Integration tests for `id-sync` receive-budget headroom accounting and pause metrics.

use id_sync::receive_budget::{ReceiveBudget, ReceiveHeadroomMetrics, ReceivePause};

#[test]
fn receive_budget_enforces_exact_fit_atomic_refusal_and_object_first_precedence() {
    let mut budget = ReceiveBudget::new(3, 1_024);
    assert!(!budget.is_exhausted());
    assert!(budget.can_accept(3, 1_024));
    assert_eq!(budget.check(3, 1_024), Ok(()));

    // When both limits are exceeded, object limit takes precedence and budget is unchanged.
    assert_eq!(budget.check(4, 2_048), Err(ReceivePause::ObjectLimit));
    assert_eq!(budget.accept(4, 2_048), Err(ReceivePause::ObjectLimit));
    assert_eq!(budget.remaining_objects(), 3);
    assert_eq!(budget.remaining_bytes(), 1_024);

    // Byte limit refusal leaves both counters untouched.
    assert_eq!(budget.check(2, 1_025), Err(ReceivePause::ByteLimit));
    assert_eq!(budget.accept(2, 1_025), Err(ReceivePause::ByteLimit));
    assert_eq!(budget.remaining_objects(), 3);
    assert_eq!(budget.remaining_bytes(), 1_024);

    // Exact-fit acceptance exhausts budget cleanly.
    assert_eq!(budget.accept(3, 1_024), Ok(()));
    assert!(budget.is_exhausted());
    assert_eq!(budget.remaining_objects(), 0);
    assert_eq!(budget.remaining_bytes(), 0);
}

#[test]
fn receive_budget_replenish_saturates_and_metrics_track_pauses() {
    let mut budget = ReceiveBudget::new(u64::MAX - 1, 512);
    budget.replenish(10, 512);
    assert_eq!(budget.remaining_objects(), u64::MAX);
    assert_eq!(budget.remaining_bytes(), 1_024);

    assert_eq!(ReceivePause::ObjectLimit.code(), "object_limit");
    assert_eq!(ReceivePause::ByteLimit.code(), "byte_limit");

    let mut metrics = ReceiveHeadroomMetrics::new();
    assert!(!metrics.has_recorded_events());
    assert!(!metrics.has_refusals());
    assert_eq!(metrics.total_events(), 0);

    metrics.record_receive_pause(&ReceivePause::ObjectLimit);
    metrics.record_receive_pause_with_headroom(&ReceivePause::ByteLimit, &budget);
    metrics.record_receive_pause(&ReceivePause::ByteLimit);

    let snap = metrics.snapshot();
    assert!(snap.has_recorded_events());
    assert!(snap.has_refusals());
    assert_eq!(snap.receive_pause_count(ReceivePause::ObjectLimit), 1);
    assert_eq!(snap.receive_pause_count(ReceivePause::ByteLimit), 2);
    assert_eq!(snap.total_pauses(), 3);
    assert_eq!(snap.total_freshness_refusals(), 0);
    assert_eq!(snap.total_events(), 3);

    metrics.reset();
    assert_eq!(metrics, ReceiveHeadroomMetrics::new());
}
