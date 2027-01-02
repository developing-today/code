//! ABI.md drift audit (Run 264, 2027-01-02T05:14:11Z, model: Gemini [generic]):
//! Pure Rust host-side integration test covering `id_sync::receive_budget`.
//! Verified zero FFI exports or Roc platform ABI symbols (`roc-web-wasm`/`roc-world` ABI.md); no code drift.
//!
//! Integration tests for `id_sync::receive_budget` (Refs #5800).

use id_caps::revocation_freshness::FreshnessRefusal;
use id_sync::receive_budget::{ReceiveBudget, ReceiveHeadroomMetrics, ReceivePause};

#[test]
fn receive_budget_atomic_charging_precedence_and_exhaustion() {
    let mut budget = ReceiveBudget::new(4, 1_024);
    assert!(!budget.is_exhausted());
    assert!(budget.can_accept(4, 1_024));
    assert_eq!(budget.check(4, 1_024), Ok(()));

    // When both dimensions would be exceeded, ObjectLimit takes precedence.
    assert_eq!(budget.check(5, 2_048), Err(ReceivePause::ObjectLimit));
    assert_eq!(budget.accept(5, 2_048), Err(ReceivePause::ObjectLimit));
    assert_eq!(budget.remaining_objects(), 4);
    assert_eq!(budget.remaining_bytes(), 1_024);

    // ByteLimit refusal leaves object allowance untouched.
    assert_eq!(budget.accept(2, 1_025), Err(ReceivePause::ByteLimit));
    assert_eq!(budget.remaining_objects(), 4);
    assert_eq!(budget.remaining_bytes(), 1_024);

    // Exact fit succeeds and marks the budget exhausted.
    assert_eq!(budget.accept(3, 1_024), Ok(()));
    assert_eq!(budget.remaining_objects(), 1);
    assert_eq!(budget.remaining_bytes(), 0);
    assert!(budget.is_exhausted());
    assert_eq!(budget.accept(1, 0), Ok(()));
    assert_eq!(budget.remaining_objects(), 0);
    assert_eq!(budget.accept(0, 0), Ok(()));
}

#[test]
fn receive_budget_replenish_saturates_without_wraparound() {
    let mut budget = ReceiveBudget::new(0, 0);
    assert!(budget.is_exhausted());
    budget.replenish(10, 4_096);
    assert!(!budget.is_exhausted());
    assert_eq!(budget.remaining_objects(), 10);
    assert_eq!(budget.remaining_bytes(), 4_096);

    budget.replenish(u64::MAX, u64::MAX);
    assert_eq!(budget.remaining_objects(), u64::MAX);
    assert_eq!(budget.remaining_bytes(), u64::MAX);
    assert!(budget.can_accept(u64::MAX, u64::MAX));
}

#[test]
fn receive_headroom_metrics_records_pauses_freshness_refusals_and_resets() {
    let mut metrics = ReceiveHeadroomMetrics::default();
    let mut budget = ReceiveBudget::new(1, 256);

    assert!(!metrics.has_recorded_events());
    assert!(!metrics.has_refusals());
    assert_eq!(metrics.total_events(), 0);

    assert_eq!(
        budget.accept_recorded(2, 64, &mut metrics),
        Err(ReceivePause::ObjectLimit)
    );
    assert_eq!(
        budget.accept_recorded(1, 512, &mut metrics),
        Err(ReceivePause::ByteLimit)
    );
    assert_eq!(budget.accept_recorded(1, 256, &mut metrics), Ok(()));
    metrics.record_receive_pause(&ReceivePause::ObjectLimit);

    let never = FreshnessRefusal::NeverConfirmed;
    let stale = FreshnessRefusal::Stale {
        age_secs: 120,
        max_age_secs: 30,
    };
    let future = FreshnessRefusal::ConfirmedInFuture {
        confirmed_at: 500,
        now: 400,
    };
    let behind = FreshnessRefusal::Behind {
        missing: Vec::new(),
        lagging: Vec::new(),
    };
    let diverged = FreshnessRefusal::Diverged { inputs: Vec::new() };

    metrics.record_freshness_refusal(&never);
    metrics.record_freshness_refusal(&stale);
    metrics.record_freshness_refusal(&future);
    metrics.record_freshness_refusal(&behind);
    metrics.record_freshness_refusal(&diverged);

    let snap = metrics.snapshot();
    assert_eq!(ReceivePause::ObjectLimit.code(), "object_limit");
    assert_eq!(ReceivePause::ByteLimit.code(), "byte_limit");
    assert_eq!(snap.receive_pause_count(ReceivePause::ObjectLimit), 2);
    assert_eq!(snap.receive_pause_count(ReceivePause::ByteLimit), 1);
    assert_eq!(snap.total_pauses(), 3);
    assert_eq!(snap.total_freshness_refusals(), 5);
    assert_eq!(snap.total_events(), 8);
    assert!(snap.has_recorded_events());
    assert!(snap.has_refusals());
    assert_eq!(snap.freshness_refusal_count(&never), 1);
    assert_eq!(snap.freshness_refusal_count(&stale), 1);
    assert_eq!(snap.freshness_refusal_count(&future), 1);
    assert_eq!(snap.freshness_refusal_count(&behind), 1);
    assert_eq!(snap.freshness_refusal_count(&diverged), 1);

    metrics.reset();
    assert_eq!(metrics, ReceiveHeadroomMetrics::new());
    assert!(!metrics.has_recorded_events());
}
