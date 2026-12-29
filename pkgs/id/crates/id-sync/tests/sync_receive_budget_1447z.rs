//! Integration tests for `id_sync::receive_budget` local admission accounting,
//! saturating replenishment, pause precedence, and zero-allocation headroom metrics
//! (`Refs #5800`).

use id_sync::receive_budget::{ReceiveBudget, ReceiveHeadroomMetrics, ReceivePause};

#[test]
fn preflight_check_prioritizes_object_limit_and_accept_is_atomic() {
    let mut budget = ReceiveBudget::new(2, 100);
    assert!(!budget.is_exhausted());
    assert!(budget.can_accept(2, 100));
    assert_eq!(budget.check(2, 100), Ok(()));

    // When both object and byte limits are exceeded, object_limit wins.
    assert_eq!(budget.check(3, 500), Err(ReceivePause::ObjectLimit));
    assert_eq!(budget.check(1, 101), Err(ReceivePause::ByteLimit));

    // Denied accept leaves both dimensions untouched.
    let snapshot = budget;
    assert_eq!(budget.accept(1, 101), Err(ReceivePause::ByteLimit));
    assert_eq!(budget, snapshot);

    // Exact fit exhausts both dimensions.
    assert_eq!(budget.accept(2, 100), Ok(()));
    assert_eq!(budget.remaining_objects(), 0);
    assert_eq!(budget.remaining_bytes(), 0);
    assert!(budget.is_exhausted());
}

#[test]
fn replenish_uses_saturating_arithmetic_and_metrics_track_pauses_cleanly() {
    let mut budget = ReceiveBudget::new(u64::MAX - 1, u64::MAX - 10);
    budget.replenish(100, 100);
    assert_eq!(budget.remaining_objects(), u64::MAX);
    assert_eq!(budget.remaining_bytes(), u64::MAX);

    let mut tight = ReceiveBudget::new(1, 64);
    let mut metrics = ReceiveHeadroomMetrics::new();
    assert!(!metrics.has_recorded_events());
    assert_eq!(metrics.total_events(), 0);

    assert_eq!(
        tight.accept_recorded(2, 16, &mut metrics),
        Err(ReceivePause::ObjectLimit)
    );
    assert_eq!(
        tight.accept_recorded(1, 128, &mut metrics),
        Err(ReceivePause::ByteLimit)
    );
    assert_eq!(tight.accept_recorded(1, 64, &mut metrics), Ok(()));

    assert_eq!(ReceivePause::ObjectLimit.code(), "object_limit");
    assert_eq!(ReceivePause::ByteLimit.code(), "byte_limit");
    assert_eq!(metrics.receive_pause_count(ReceivePause::ObjectLimit), 1);
    assert_eq!(metrics.receive_pause_count(ReceivePause::ByteLimit), 1);
    assert_eq!(metrics.total_pauses(), 2);
    assert_eq!(metrics.total_events(), 2);
    assert!(metrics.has_recorded_events());

    let snap = metrics.snapshot();
    assert_eq!(snap, metrics);
    metrics.reset();
    assert_eq!(metrics.total_events(), 0);
    assert!(!metrics.has_recorded_events());
}
