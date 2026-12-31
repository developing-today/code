//! Integration tests for `id_sync::receive_budget` local receive admission
//! accounting, atomic pause precedence, saturating replenish, and
//! zero-allocation `ReceiveHeadroomMetrics` observability (Refs #5800, #4406).

use id_sync::receive_budget::{ReceiveBudget, ReceiveHeadroomMetrics, ReceivePause};

#[test]
fn preflight_check_and_atomic_accept_prioritize_object_limit_over_byte_limit() {
    let mut budget = ReceiveBudget::new(2, 100);
    assert!(!budget.is_exhausted());
    assert!(budget.can_accept(2, 100));
    assert_eq!(budget.check(2, 100), Ok(()));

    // When both limits are exceeded simultaneously, ObjectLimit wins and state is unchanged.
    assert!(!budget.can_accept(3, 500));
    assert_eq!(budget.check(3, 500), Err(ReceivePause::ObjectLimit));
    assert_eq!(budget.accept(3, 500), Err(ReceivePause::ObjectLimit));
    assert_eq!(budget.remaining_objects(), 2);
    assert_eq!(budget.remaining_bytes(), 100);

    // ByteLimit refusal also leaves both allowances untouched.
    assert_eq!(budget.check(1, 101), Err(ReceivePause::ByteLimit));
    assert_eq!(budget.accept(1, 101), Err(ReceivePause::ByteLimit));
    assert_eq!(budget.remaining_objects(), 2);
    assert_eq!(budget.remaining_bytes(), 100);

    // Exact-fit acceptance exhausts both dimensions cleanly.
    assert_eq!(budget.accept(2, 100), Ok(()));
    assert!(budget.is_exhausted());
    assert_eq!(budget.remaining_objects(), 0);
    assert_eq!(budget.remaining_bytes(), 0);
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
    assert_eq!(budget.accept(2, 128), Ok(()));
    assert_eq!(budget.remaining_objects(), 1);
    assert_eq!(budget.remaining_bytes(), 128);

    // Saturating arithmetic prevents overflow on large replenishments.
    budget.replenish(u64::MAX, u64::MAX);
    assert_eq!(budget.remaining_objects(), u64::MAX);
    assert_eq!(budget.remaining_bytes(), u64::MAX);
}

#[test]
fn accept_recorded_and_headroom_metrics_track_pauses_snapshots_and_reset() {
    let mut budget = ReceiveBudget::new(2, 128);
    let mut metrics = ReceiveHeadroomMetrics::new();

    assert_eq!(ReceivePause::ObjectLimit.code(), "object_limit");
    assert_eq!(ReceivePause::ByteLimit.code(), "byte_limit");
    assert!(!metrics.has_recorded_events());
    assert!(!metrics.has_refusals());
    assert_eq!(metrics.total_events(), 0);

    // Successful unit does not increment pause counters.
    assert_eq!(budget.accept_recorded(1, 64, &mut metrics), Ok(()));
    assert_eq!(metrics.total_pauses(), 0);
    assert!(!metrics.has_recorded_events());

    // Object pause and byte pause increment their respective counters atomically.
    assert_eq!(
        budget.accept_recorded(2, 10, &mut metrics),
        Err(ReceivePause::ObjectLimit)
    );
    assert_eq!(
        budget.accept_recorded(1, 65, &mut metrics),
        Err(ReceivePause::ByteLimit)
    );
    metrics.record_receive_pause(&ReceivePause::ByteLimit);

    let snap = metrics.snapshot();
    assert_eq!(snap.receive_pause_count(ReceivePause::ObjectLimit), 1);
    assert_eq!(snap.receive_pause_count(ReceivePause::ByteLimit), 2);
    assert_eq!(snap.total_pauses(), 3);
    assert_eq!(snap.total_freshness_refusals(), 0);
    assert_eq!(snap.total_events(), 3);
    assert!(snap.has_recorded_events());
    assert!(snap.has_refusals());

    metrics.reset();
    assert_eq!(metrics, ReceiveHeadroomMetrics::default());
    assert_eq!(metrics.total_events(), 0);
    assert!(!metrics.has_recorded_events());
    // Snapshot taken prior to reset remains intact.
    assert_eq!(snap.total_events(), 3);
}
