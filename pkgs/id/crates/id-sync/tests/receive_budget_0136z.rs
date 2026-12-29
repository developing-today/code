//! Integration tests for `id_sync::receive_budget` (#5800).

use id_sync::receive_budget::{ReceiveBudget, ReceiveHeadroomMetrics, ReceivePause};

#[test]
fn preflight_check_and_accept_prioritize_object_limit_before_byte_limit() {
    assert_eq!(ReceivePause::ObjectLimit.code(), "object_limit");
    assert_eq!(ReceivePause::ByteLimit.code(), "byte_limit");

    let mut budget = ReceiveBudget::new(2, 64);
    assert!(budget.can_accept(2, 64));
    assert!(!budget.can_accept(3, 64));
    assert!(!budget.can_accept(2, 65));
    assert!(!budget.is_exhausted());

    // When both dimensions exceed headroom, ObjectLimit takes precedence.
    assert_eq!(budget.check(3, 128), Err(ReceivePause::ObjectLimit));
    assert_eq!(budget.accept(3, 128), Err(ReceivePause::ObjectLimit));
    assert_eq!(budget.remaining_objects(), 2);
    assert_eq!(budget.remaining_bytes(), 64);

    // Only bytes exceeded -> ByteLimit, leaving headroom unchanged.
    assert_eq!(budget.check(1, 65), Err(ReceivePause::ByteLimit));
    assert_eq!(budget.accept(1, 65), Err(ReceivePause::ByteLimit));
    assert_eq!(budget.remaining_objects(), 2);
    assert_eq!(budget.remaining_bytes(), 64);

    // Exhausting one dimension marks the budget exhausted.
    assert_eq!(budget.accept(2, 10), Ok(()));
    assert!(budget.is_exhausted());
    assert_eq!(budget.remaining_objects(), 0);
    assert_eq!(budget.remaining_bytes(), 54);
}

#[test]
fn replenish_saturates_and_reopens_exhausted_budget() {
    let mut budget = ReceiveBudget::new(0, 0);
    assert!(budget.is_exhausted());

    budget.replenish(5, 1_024);
    assert!(!budget.is_exhausted());
    assert_eq!(budget.remaining_objects(), 5);
    assert_eq!(budget.remaining_bytes(), 1_024);

    budget.replenish(u64::MAX, u64::MAX);
    assert_eq!(budget.remaining_objects(), u64::MAX);
    assert_eq!(budget.remaining_bytes(), u64::MAX);
}

#[test]
fn headroom_metrics_tracks_recorded_pauses_snapshots_and_resets() {
    let mut metrics = ReceiveHeadroomMetrics::new();
    assert!(!metrics.has_recorded_events());
    assert!(!metrics.has_refusals());
    assert_eq!(metrics.total_pauses(), 0);
    assert_eq!(metrics.total_freshness_refusals(), 0);
    assert_eq!(metrics.total_events(), 0);

    let mut budget = ReceiveBudget::new(1, 100);
    assert_eq!(
        budget.accept_recorded(2, 50, &mut metrics),
        Err(ReceivePause::ObjectLimit)
    );
    assert_eq!(
        budget.accept_recorded(1, 200, &mut metrics),
        Err(ReceivePause::ByteLimit)
    );
    assert_eq!(budget.accept_recorded(1, 100, &mut metrics), Ok(()));

    metrics.record_receive_pause(&ReceivePause::ByteLimit);

    let snap = metrics.snapshot();
    assert_eq!(snap.receive_pause_count(ReceivePause::ObjectLimit), 1);
    assert_eq!(snap.receive_pause_count(ReceivePause::ByteLimit), 2);
    assert_eq!(snap.total_pauses(), 3);
    assert_eq!(snap.total_events(), 3);
    assert!(snap.has_recorded_events());
    assert!(snap.has_refusals());

    metrics.reset();
    assert_eq!(metrics, ReceiveHeadroomMetrics::new());
    assert!(!metrics.has_recorded_events());
}
