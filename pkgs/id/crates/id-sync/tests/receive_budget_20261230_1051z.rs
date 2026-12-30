//! Integration tests for `id_sync::receive_budget` local admission accounting,
//! atomic pause checks, saturating replenishment, and zero-allocation headroom
//! observability counters (Refs #5800).

use id_caps::revocation_freshness::FreshnessRefusal;
use id_sync::receive_budget::{ReceiveBudget, ReceiveHeadroomMetrics, ReceivePause};

#[test]
fn pause_codes_and_preflight_precedence_match_contract() {
    assert_eq!(ReceivePause::ObjectLimit.code(), "object_limit");
    assert_eq!(ReceivePause::ByteLimit.code(), "byte_limit");

    let budget = ReceiveBudget::new(3, 1_024);
    assert_eq!(budget.remaining_objects(), 3);
    assert_eq!(budget.remaining_bytes(), 1_024);
    assert!(!budget.is_exhausted());
    assert!(budget.can_accept(3, 1_024));
    assert_eq!(budget.check(3, 1_024), Ok(()));

    // When both dimensions are exceeded, ObjectLimit takes precedence over ByteLimit.
    assert!(!budget.can_accept(4, 2_048));
    assert_eq!(budget.check(4, 2_048), Err(ReceivePause::ObjectLimit));
    assert_eq!(budget.check(2, 2_048), Err(ReceivePause::ByteLimit));
    // Preflight checks never mutate remaining headroom.
    assert_eq!(budget.remaining_objects(), 3);
    assert_eq!(budget.remaining_bytes(), 1_024);
}

#[test]
fn accept_is_atomic_on_denial_and_exhausts_on_exact_fit() {
    let mut budget = ReceiveBudget::new(2, 500);

    // Denied by bytes: objects must remain untouched.
    assert_eq!(budget.accept(1, 501), Err(ReceivePause::ByteLimit));
    assert_eq!(budget.remaining_objects(), 2);
    assert_eq!(budget.remaining_bytes(), 500);

    // Denied by objects: bytes must remain untouched.
    assert_eq!(budget.accept(3, 100), Err(ReceivePause::ObjectLimit));
    assert_eq!(budget.remaining_objects(), 2);
    assert_eq!(budget.remaining_bytes(), 500);

    // Exact fit succeeds and marks the budget exhausted.
    assert_eq!(budget.accept(2, 500), Ok(()));
    assert_eq!(budget.remaining_objects(), 0);
    assert_eq!(budget.remaining_bytes(), 0);
    assert!(budget.is_exhausted());
}

#[test]
fn replenish_restores_headroom_with_saturating_arithmetic() {
    let mut budget = ReceiveBudget::new(1, 100);
    assert_eq!(budget.accept(1, 100), Ok(()));
    assert!(budget.is_exhausted());

    budget.replenish(4, 2_048);
    assert!(!budget.is_exhausted());
    assert_eq!(budget.remaining_objects(), 4);
    assert_eq!(budget.remaining_bytes(), 2_048);

    // Saturating addition prevents overflow.
    budget.replenish(u64::MAX, u64::MAX);
    assert_eq!(budget.remaining_objects(), u64::MAX);
    assert_eq!(budget.remaining_bytes(), u64::MAX);
}

#[test]
fn headroom_metrics_track_pauses_freshness_refusals_snapshots_and_reset() {
    let mut budget = ReceiveBudget::new(1, 256);
    let mut metrics = ReceiveHeadroomMetrics::new();

    assert!(!metrics.has_recorded_events());
    assert!(!metrics.has_refusals());
    assert_eq!(metrics.total_events(), 0);

    assert_eq!(
        budget.accept_recorded(2, 128, &mut metrics),
        Err(ReceivePause::ObjectLimit)
    );
    assert_eq!(
        budget.accept_recorded(1, 512, &mut metrics),
        Err(ReceivePause::ByteLimit)
    );
    metrics.record_receive_pause(&ReceivePause::ByteLimit);
    metrics.record_freshness_refusal(&FreshnessRefusal::NeverConfirmed);

    assert!(metrics.has_recorded_events());
    assert!(metrics.has_refusals());
    assert_eq!(metrics.receive_pause_count(ReceivePause::ObjectLimit), 1);
    assert_eq!(metrics.receive_pause_count(ReceivePause::ByteLimit), 2);
    assert_eq!(metrics.total_pauses(), 3);
    assert_eq!(
        metrics.freshness_refusal_count(&FreshnessRefusal::NeverConfirmed),
        1
    );
    assert_eq!(metrics.total_freshness_refusals(), 1);
    assert_eq!(metrics.total_events(), 4);

    let snap = metrics.snapshot();
    assert_eq!(snap, metrics);

    metrics.reset();
    assert_eq!(metrics, ReceiveHeadroomMetrics::new());
    assert!(!metrics.has_recorded_events());
    // Snapshot retains prior counts independently.
    assert_eq!(snap.total_events(), 4);
}
