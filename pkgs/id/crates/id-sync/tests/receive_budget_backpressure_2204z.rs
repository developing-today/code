//! Contract tests for receiving-side admission budget and headroom metrics (`#5800`).
//!
//! Exercises `id_sync::receive_budget`: non-mutating `can_accept`/`check`,
//! atomic `accept` (object cap checked before byte cap), `replenish`,
//! `is_exhausted`, and `ReceiveHeadroomMetrics` counter/snapshot/reset invariants.

use id_sync::receive_budget::{ReceiveBudget, ReceiveHeadroomMetrics, ReceivePause};

#[test]
fn budget_accepts_exact_fit_and_leaves_remaining_unchanged_on_pause() {
    let mut budget = ReceiveBudget::new(3, 1_000);
    assert!(!budget.is_exhausted());
    assert!(budget.can_accept(2, 600));
    assert_eq!(budget.check(2, 600), Ok(()));
    assert_eq!(budget.accept(2, 600), Ok(()));
    assert_eq!(budget.remaining_objects(), 1);
    assert_eq!(budget.remaining_bytes(), 400);

    // Object limit takes precedence over byte limit when both are exceeded.
    assert!(!budget.can_accept(2, 500));
    assert_eq!(budget.check(2, 500), Err(ReceivePause::ObjectLimit));
    assert_eq!(budget.accept(2, 500), Err(ReceivePause::ObjectLimit));
    assert_eq!(budget.remaining_objects(), 1);
    assert_eq!(budget.remaining_bytes(), 400);

    // Byte limit refuses without partial charge.
    assert_eq!(budget.check(1, 401), Err(ReceivePause::ByteLimit));
    assert_eq!(budget.accept(1, 401), Err(ReceivePause::ByteLimit));
    assert_eq!(budget.remaining_objects(), 1);
    assert_eq!(budget.remaining_bytes(), 400);

    // Exact fit succeeds and exhausts the budget.
    assert_eq!(budget.accept(1, 400), Ok(()));
    assert_eq!(budget.remaining_objects(), 0);
    assert_eq!(budget.remaining_bytes(), 0);
    assert!(budget.is_exhausted());

    // Replenishing restores headroom safely.
    budget.replenish(2, 512);
    assert!(!budget.is_exhausted());
    assert_eq!(budget.remaining_objects(), 2);
    assert_eq!(budget.remaining_bytes(), 512);
}

#[test]
fn pause_codes_and_headroom_metrics_track_snapshot_and_reset() {
    assert_eq!(ReceivePause::ObjectLimit.code(), "object_limit");
    assert_eq!(ReceivePause::ByteLimit.code(), "byte_limit");

    let budget = ReceiveBudget::new(0, 128);
    let mut metrics = ReceiveHeadroomMetrics::new();
    assert!(!metrics.has_recorded_events());
    assert!(!metrics.has_refusals());
    assert_eq!(metrics.total_pauses(), 0);
    assert_eq!(metrics.total_freshness_refusals(), 0);
    assert_eq!(metrics.total_events(), 0);

    metrics.record_receive_pause(&ReceivePause::ObjectLimit);
    metrics.record_receive_pause_with_headroom(&ReceivePause::ByteLimit, &budget);
    metrics.record_receive_pause(&ReceivePause::ByteLimit);

    assert!(metrics.has_recorded_events());
    assert!(metrics.has_refusals());
    assert_eq!(metrics.receive_pause_count(ReceivePause::ObjectLimit), 1);
    assert_eq!(metrics.receive_pause_count(ReceivePause::ByteLimit), 2);
    assert_eq!(metrics.total_pauses(), 3);
    assert_eq!(metrics.total_events(), 3);

    let snap = metrics.snapshot();
    assert_eq!(snap, metrics);

    metrics.reset();
    assert_eq!(metrics, ReceiveHeadroomMetrics::new());
    assert!(!metrics.has_recorded_events());
}
