//! Additive contract tests for `id_sync::receive_budget` (Refs #5800).

use id_caps::revocation_freshness::FreshnessRefusal;
use id_sync::receive_budget::{ReceiveBudget, ReceiveHeadroomMetrics, ReceivePause};

#[test]
fn receive_budget_preflight_atomic_accept_and_replenish_saturation() {
    let mut budget = ReceiveBudget::new(3, 100);
    assert_eq!(budget.remaining_objects(), 3);
    assert_eq!(budget.remaining_bytes(), 100);
    assert!(!budget.is_exhausted());

    // Preflight checks do not mutate budget; object limit takes precedence over bytes.
    assert!(budget.can_accept(3, 100));
    assert!(!budget.can_accept(4, 200));
    assert_eq!(budget.check(4, 200), Err(ReceivePause::ObjectLimit));
    assert_eq!(budget.check(1, 101), Err(ReceivePause::ByteLimit));
    assert_eq!(budget.remaining_objects(), 3);
    assert_eq!(budget.remaining_bytes(), 100);

    // Failed accept leaves both dimensions unchanged.
    assert_eq!(budget.accept(2, 101), Err(ReceivePause::ByteLimit));
    assert_eq!(budget.remaining_objects(), 3);
    assert_eq!(budget.remaining_bytes(), 100);

    // Exact consumption exhausts the budget cleanly.
    assert_eq!(budget.accept(3, 100), Ok(()));
    assert!(budget.is_exhausted());
    assert_eq!(budget.remaining_objects(), 0);
    assert_eq!(budget.remaining_bytes(), 0);

    // Replenish restores headroom and saturates safely at u64::MAX.
    budget.replenish(2, 50);
    assert!(!budget.is_exhausted());
    assert_eq!(budget.accept(1, 25), Ok(()));
    budget.replenish(u64::MAX, u64::MAX);
    assert_eq!(budget.remaining_objects(), u64::MAX);
    assert_eq!(budget.remaining_bytes(), u64::MAX);
}

#[test]
fn receive_headroom_metrics_tracks_pauses_freshness_snapshots_and_reset() {
    let mut budget = ReceiveBudget::new(2, 64);
    let mut metrics = ReceiveHeadroomMetrics::new();

    assert!(!metrics.has_recorded_events());
    assert!(!metrics.has_refusals());
    assert_eq!(metrics.total_events(), 0);
    assert_eq!(ReceivePause::ObjectLimit.code(), "object_limit");
    assert_eq!(ReceivePause::ByteLimit.code(), "byte_limit");

    assert_eq!(
        budget.accept_recorded(3, 10, &mut metrics),
        Err(ReceivePause::ObjectLimit)
    );
    assert_eq!(
        budget.accept_recorded(1, 65, &mut metrics),
        Err(ReceivePause::ByteLimit)
    );
    metrics.record_freshness_refusal(&FreshnessRefusal::NeverConfirmed);

    assert!(metrics.has_recorded_events());
    assert!(metrics.has_refusals());
    assert_eq!(metrics.receive_pause_count(ReceivePause::ObjectLimit), 1);
    assert_eq!(metrics.receive_pause_count(ReceivePause::ByteLimit), 1);
    assert_eq!(
        metrics.freshness_refusal_count(&FreshnessRefusal::NeverConfirmed),
        1
    );
    assert_eq!(metrics.total_pauses(), 2);
    assert_eq!(metrics.total_freshness_refusals(), 1);
    assert_eq!(metrics.total_events(), 3);

    let snap = metrics.snapshot();
    assert_eq!(snap, metrics);

    metrics.reset();
    assert_eq!(metrics.total_events(), 0);
    assert!(!metrics.has_recorded_events());
    assert_eq!(snap.total_events(), 3);
}
