//! Integration tests for `id_sync::receive_budget` (#5800).

use id_sync::receive_budget::{ReceiveBudget, ReceiveHeadroomMetrics, ReceivePause};

#[test]
fn budget_exact_fit_denial_immutability_and_dimension_precedence() {
    let mut budget = ReceiveBudget::new(2, 100);
    assert_eq!(budget.remaining_objects(), 2);
    assert_eq!(budget.remaining_bytes(), 100);
    assert!(!budget.is_exhausted());
    assert!(budget.can_accept(2, 100));
    assert_eq!(budget.check(2, 100), Ok(()));

    // When both object and byte limits are exceeded, object limit takes precedence.
    assert_eq!(budget.check(3, 200), Err(ReceivePause::ObjectLimit));
    assert_eq!(budget.accept(3, 200), Err(ReceivePause::ObjectLimit));
    assert_eq!(budget.remaining_objects(), 2);
    assert_eq!(budget.remaining_bytes(), 100);

    // Byte-only refusal leaves both counters untouched.
    assert!(!budget.can_accept(1, 101));
    assert_eq!(budget.check(1, 101), Err(ReceivePause::ByteLimit));
    assert_eq!(budget.accept(1, 101), Err(ReceivePause::ByteLimit));
    assert_eq!(budget.remaining_objects(), 2);
    assert_eq!(budget.remaining_bytes(), 100);

    // Exact fit succeeds and exhausts the budget.
    assert_eq!(budget.accept(2, 100), Ok(()));
    assert_eq!(budget.remaining_objects(), 0);
    assert_eq!(budget.remaining_bytes(), 0);
    assert!(budget.is_exhausted());
}

#[test]
fn replenish_restores_headroom_and_saturates_at_u64_max() {
    let mut budget = ReceiveBudget::new(1, 64);
    assert_eq!(budget.accept(1, 64), Ok(()));
    assert!(budget.is_exhausted());

    budget.replenish(3, 256);
    assert!(!budget.is_exhausted());
    assert_eq!(budget.remaining_objects(), 3);
    assert_eq!(budget.remaining_bytes(), 256);
    assert!(budget.can_accept(3, 256));

    budget.replenish(u64::MAX, u64::MAX);
    assert_eq!(budget.remaining_objects(), u64::MAX);
    assert_eq!(budget.remaining_bytes(), u64::MAX);
}

#[test]
fn accept_recorded_and_metrics_track_pauses_snapshot_and_reset() {
    assert_eq!(ReceivePause::ObjectLimit.code(), "object_limit");
    assert_eq!(ReceivePause::ByteLimit.code(), "byte_limit");

    let mut budget = ReceiveBudget::new(2, 50);
    let mut metrics = ReceiveHeadroomMetrics::new();
    assert!(!metrics.has_recorded_events());
    assert!(!metrics.has_refusals());
    assert_eq!(metrics.total_pauses(), 0);
    assert_eq!(metrics.total_events(), 0);

    assert_eq!(
        budget.accept_recorded(1, 60, &mut metrics),
        Err(ReceivePause::ByteLimit)
    );
    assert_eq!(
        budget.accept_recorded(3, 10, &mut metrics),
        Err(ReceivePause::ObjectLimit)
    );
    assert_eq!(budget.accept_recorded(1, 20, &mut metrics), Ok(()));

    assert!(metrics.has_recorded_events());
    assert!(metrics.has_refusals());
    assert_eq!(metrics.receive_pause_count(ReceivePause::ByteLimit), 1);
    assert_eq!(metrics.receive_pause_count(ReceivePause::ObjectLimit), 1);
    assert_eq!(metrics.total_pauses(), 2);
    assert_eq!(metrics.total_freshness_refusals(), 0);
    assert_eq!(metrics.total_events(), 2);

    let snap = metrics.snapshot();
    assert_eq!(snap, metrics);

    metrics.reset();
    assert_eq!(metrics, ReceiveHeadroomMetrics::default());
    assert!(!metrics.has_recorded_events());
}
