//! Integration tests for `id_sync::receive_budget` local ingress accounting,
//! atomic pause checks, saturating replenishment, and zero-allocation
//! `ReceiveHeadroomMetrics` telemetry.
//!
//! Refs #5800.

use id_caps::revocation_freshness::FreshnessRefusal;
use id_sync::receive_budget::{ReceiveBudget, ReceiveHeadroomMetrics, ReceivePause};

#[test]
fn receive_budget_check_and_accept_are_atomic_and_prioritize_object_limit() {
    let mut budget = ReceiveBudget::new(5, 1_000);
    assert_eq!(budget.remaining_objects(), 5);
    assert_eq!(budget.remaining_bytes(), 1_000);
    assert!(!budget.is_exhausted());
    assert!(budget.can_accept(5, 1_000));
    assert!(!budget.can_accept(6, 100));
    assert!(!budget.can_accept(1, 1_001));

    // When both objects and bytes exceed headroom, ObjectLimit takes precedence.
    assert_eq!(budget.check(6, 2_000), Err(ReceivePause::ObjectLimit));
    assert_eq!(budget.accept(6, 2_000), Err(ReceivePause::ObjectLimit));
    assert_eq!(budget.remaining_objects(), 5);
    assert_eq!(budget.remaining_bytes(), 1_000);

    // ByteLimit denial must leave both counters untouched.
    assert_eq!(budget.check(2, 1_001), Err(ReceivePause::ByteLimit));
    assert_eq!(budget.accept(2, 1_001), Err(ReceivePause::ByteLimit));
    assert_eq!(budget.remaining_objects(), 5);
    assert_eq!(budget.remaining_bytes(), 1_000);

    assert_eq!(budget.accept(3, 400), Ok(()));
    assert_eq!(budget.remaining_objects(), 2);
    assert_eq!(budget.remaining_bytes(), 600);
}

#[test]
fn receive_budget_exact_fit_exhaustion_and_saturating_replenish() {
    let mut budget = ReceiveBudget::new(2, 512);
    assert_eq!(budget.accept(2, 256), Ok(()));
    assert_eq!(budget.remaining_objects(), 0);
    assert_eq!(budget.remaining_bytes(), 256);
    assert!(budget.is_exhausted());

    budget.replenish(3, 128);
    assert!(!budget.is_exhausted());
    assert_eq!(budget.remaining_objects(), 3);
    assert_eq!(budget.remaining_bytes(), 384);

    // Replenishment uses saturating arithmetic near u64::MAX.
    budget.replenish(u64::MAX, u64::MAX);
    assert_eq!(budget.remaining_objects(), u64::MAX);
    assert_eq!(budget.remaining_bytes(), u64::MAX);
}

#[test]
fn accept_recorded_tracks_pause_counts_and_stable_codes() {
    assert_eq!(ReceivePause::ObjectLimit.code(), "object_limit");
    assert_eq!(ReceivePause::ByteLimit.code(), "byte_limit");

    let mut budget = ReceiveBudget::new(2, 100);
    let mut metrics = ReceiveHeadroomMetrics::new();
    assert!(!metrics.has_recorded_events());
    assert!(!metrics.has_refusals());

    assert_eq!(budget.accept_recorded(1, 60, &mut metrics), Ok(()));
    assert_eq!(metrics.total_events(), 0);

    assert_eq!(
        budget.accept_recorded(2, 10, &mut metrics),
        Err(ReceivePause::ObjectLimit)
    );
    assert_eq!(
        budget.accept_recorded(1, 50, &mut metrics),
        Err(ReceivePause::ByteLimit)
    );

    assert_eq!(metrics.receive_pause_count(ReceivePause::ObjectLimit), 1);
    assert_eq!(metrics.receive_pause_count(ReceivePause::ByteLimit), 1);
    assert_eq!(metrics.total_pauses(), 2);
    assert_eq!(metrics.total_freshness_refusals(), 0);
    assert_eq!(metrics.total_events(), 2);
    assert!(metrics.has_recorded_events());
    assert!(metrics.has_refusals());
}

#[test]
fn headroom_metrics_snapshot_freshness_refusals_and_reset() {
    let budget = ReceiveBudget::new(10, 4_096);
    let mut metrics = ReceiveHeadroomMetrics::new();

    metrics.record_receive_pause(&ReceivePause::ObjectLimit);
    metrics.record_receive_pause_with_headroom(&ReceivePause::ByteLimit, &budget);
    metrics.record_freshness_refusal(&FreshnessRefusal::NeverConfirmed);

    let snap = metrics.snapshot();
    assert_eq!(snap.total_pauses(), 2);
    assert_eq!(snap.total_freshness_refusals(), 1);
    assert_eq!(
        snap.freshness_refusal_count(&FreshnessRefusal::NeverConfirmed),
        1
    );
    assert_eq!(snap.total_events(), 3);

    metrics.reset();
    assert_eq!(metrics.total_events(), 0);
    assert!(!metrics.has_recorded_events());
    // Prior snapshot remains immutable after reset.
    assert_eq!(snap.total_events(), 3);
}
