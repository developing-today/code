//! Integration tests for `id_sync::receive_budget` (Refs #5800).
//!
//! Verifies local admission accounting invariants, object-before-byte denial
//! precedence, zero-mutation on denial, saturating replenishment, and
//! zero-allocation `ReceiveHeadroomMetrics` telemetry behavior.

use id_sync::receive_budget::{ReceiveBudget, ReceiveHeadroomMetrics, ReceivePause};

#[test]
fn receive_pause_codes_are_stable() {
    assert_eq!(ReceivePause::ObjectLimit.code(), "object_limit");
    assert_eq!(ReceivePause::ByteLimit.code(), "byte_limit");
}

#[test]
fn budget_preflight_and_exact_fit_acceptance() {
    let mut budget = ReceiveBudget::new(3, 1024);
    assert_eq!(budget.remaining_objects(), 3);
    assert_eq!(budget.remaining_bytes(), 1024);
    assert!(!budget.is_exhausted());

    assert!(budget.can_accept(0, 0));
    assert_eq!(budget.check(0, 0), Ok(()));
    assert_eq!(budget.accept(0, 0), Ok(()));
    assert_eq!(budget.remaining_objects(), 3);
    assert_eq!(budget.remaining_bytes(), 1024);

    assert!(budget.can_accept(2, 600));
    assert_eq!(budget.accept(2, 600), Ok(()));
    assert_eq!(budget.remaining_objects(), 1);
    assert_eq!(budget.remaining_bytes(), 424);
    assert!(!budget.is_exhausted());

    // Exact fit drains both dimensions and marks budget exhausted.
    assert!(budget.can_accept(1, 424));
    assert_eq!(budget.check(1, 424), Ok(()));
    assert_eq!(budget.accept(1, 424), Ok(()));
    assert_eq!(budget.remaining_objects(), 0);
    assert_eq!(budget.remaining_bytes(), 0);
    assert!(budget.is_exhausted());
}

#[test]
fn budget_denial_precedence_and_zero_mutation() {
    let mut budget = ReceiveBudget::new(2, 500);

    // When both objects and bytes exceed headroom, ObjectLimit takes precedence.
    assert!(!budget.can_accept(3, 600));
    assert_eq!(budget.check(3, 600), Err(ReceivePause::ObjectLimit));
    assert_eq!(budget.accept(3, 600), Err(ReceivePause::ObjectLimit));
    assert_eq!(budget.remaining_objects(), 2);
    assert_eq!(budget.remaining_bytes(), 500);

    // When objects fit but bytes exceed headroom, ByteLimit is returned without mutation.
    assert!(!budget.can_accept(2, 501));
    assert_eq!(budget.check(2, 501), Err(ReceivePause::ByteLimit));
    assert_eq!(budget.accept(2, 501), Err(ReceivePause::ByteLimit));
    assert_eq!(budget.remaining_objects(), 2);
    assert_eq!(budget.remaining_bytes(), 500);
}

#[test]
fn exhaustion_triggers_when_either_dimension_reaches_zero() {
    let mut obj_drained = ReceiveBudget::new(1, 100);
    assert_eq!(obj_drained.accept(1, 10), Ok(()));
    assert_eq!(obj_drained.remaining_objects(), 0);
    assert_eq!(obj_drained.remaining_bytes(), 90);
    assert!(obj_drained.is_exhausted());

    let mut byte_drained = ReceiveBudget::new(5, 100);
    assert_eq!(byte_drained.accept(1, 100), Ok(()));
    assert_eq!(byte_drained.remaining_objects(), 4);
    assert_eq!(byte_drained.remaining_bytes(), 0);
    assert!(byte_drained.is_exhausted());
}

#[test]
fn replenish_restores_headroom_and_saturates_at_u64_max() {
    let mut budget = ReceiveBudget::new(1, 128);
    assert_eq!(budget.accept(1, 128), Ok(()));
    assert!(budget.is_exhausted());

    budget.replenish(4, 2048);
    assert!(!budget.is_exhausted());
    assert_eq!(budget.remaining_objects(), 4);
    assert_eq!(budget.remaining_bytes(), 2048);

    budget.replenish(u64::MAX, u64::MAX);
    assert_eq!(budget.remaining_objects(), u64::MAX);
    assert_eq!(budget.remaining_bytes(), u64::MAX);
}

#[test]
fn accept_recorded_and_headroom_metrics_lifecycle() {
    let mut budget = ReceiveBudget::new(2, 256);
    let mut metrics = ReceiveHeadroomMetrics::new();
    assert_eq!(metrics, ReceiveHeadroomMetrics::default());
    assert!(!metrics.has_recorded_events());
    assert!(!metrics.has_refusals());
    assert_eq!(metrics.total_pauses(), 0);
    assert_eq!(metrics.total_freshness_refusals(), 0);
    assert_eq!(metrics.total_events(), 0);

    // Accepted unit does not record any pause.
    assert_eq!(budget.accept_recorded(1, 100, &mut metrics), Ok(()));
    assert!(!metrics.has_recorded_events());
    assert_eq!(budget.remaining_objects(), 1);
    assert_eq!(budget.remaining_bytes(), 156);

    // Denied object limit increments only object_limit and leaves budget unchanged.
    assert_eq!(
        budget.accept_recorded(2, 50, &mut metrics),
        Err(ReceivePause::ObjectLimit)
    );
    assert_eq!(metrics.receive_pause_count(ReceivePause::ObjectLimit), 1);
    assert_eq!(metrics.receive_pause_count(ReceivePause::ByteLimit), 0);
    assert_eq!(budget.remaining_objects(), 1);
    assert_eq!(budget.remaining_bytes(), 156);

    // Denied byte limit increments only byte_limit.
    assert_eq!(
        budget.accept_recorded(1, 200, &mut metrics),
        Err(ReceivePause::ByteLimit)
    );
    assert_eq!(metrics.receive_pause_count(ReceivePause::ByteLimit), 1);
    assert_eq!(metrics.total_pauses(), 2);
    assert_eq!(metrics.total_events(), 2);
    assert!(metrics.has_recorded_events());
    assert!(metrics.has_refusals());

    // Direct recording and value snapshot isolation.
    metrics.record_receive_pause(&ReceivePause::ByteLimit);
    let snap = metrics.snapshot();
    assert_eq!(snap.object_limit, 1);
    assert_eq!(snap.byte_limit, 2);
    assert_eq!(snap.total_pauses(), 3);

    metrics.reset();
    assert_eq!(metrics, ReceiveHeadroomMetrics::new());
    assert!(!metrics.has_recorded_events());
    assert_eq!(snap.total_pauses(), 3);
}

#[test]
fn headroom_metrics_counters_saturate_without_overflow() {
    let mut metrics = ReceiveHeadroomMetrics::new();
    metrics.object_limit = u64::MAX;
    metrics.byte_limit = u64::MAX;

    metrics.record_receive_pause(&ReceivePause::ObjectLimit);
    let budget = ReceiveBudget::new(0, 0);
    metrics.record_receive_pause_with_headroom(&ReceivePause::ByteLimit, &budget);

    assert_eq!(metrics.object_limit, u64::MAX);
    assert_eq!(metrics.byte_limit, u64::MAX);
    assert_eq!(metrics.total_pauses(), u64::MAX);
    assert_eq!(metrics.total_events(), u64::MAX);
}
