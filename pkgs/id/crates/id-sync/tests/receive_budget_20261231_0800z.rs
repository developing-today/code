#![forbid(unsafe_code)]
//! Integration tests for `id_sync::receive_budget` (#5800).
//!
//! Covers `ReceivePause` codes, `ReceiveBudget` admission and saturating
//! replenishment boundaries, and `ReceiveHeadroomMetrics` pause/freshness
//! accounting and snapshot isolation.

use id_caps::revocation_freshness::FreshnessRefusal;
use id_sync::receive_budget::{ReceiveBudget, ReceiveHeadroomMetrics, ReceivePause};

#[test]
fn receive_pause_codes_are_stable() {
    assert_eq!(ReceivePause::ObjectLimit.code(), "object_limit");
    assert_eq!(ReceivePause::ByteLimit.code(), "byte_limit");
}

#[test]
fn budget_accepts_up_to_exact_limits_and_reports_exhaustion() {
    let mut budget = ReceiveBudget::new(3, 1_024);
    assert_eq!(budget.remaining_objects(), 3);
    assert_eq!(budget.remaining_bytes(), 1_024);
    assert!(!budget.is_exhausted());
    assert!(budget.can_accept(1, 512));

    assert_eq!(budget.accept(1, 512), Ok(()));
    assert_eq!(budget.remaining_objects(), 2);
    assert_eq!(budget.remaining_bytes(), 512);
    assert!(!budget.is_exhausted());

    assert_eq!(budget.accept(2, 512), Ok(()));
    assert_eq!(budget.remaining_objects(), 0);
    assert_eq!(budget.remaining_bytes(), 0);
    assert!(budget.is_exhausted());

    assert!(!budget.can_accept(1, 0));
    assert_eq!(budget.check(1, 0), Err(ReceivePause::ObjectLimit));
    assert_eq!(budget.check(0, 1), Err(ReceivePause::ByteLimit));
    assert_eq!(budget.accept(1, 1), Err(ReceivePause::ObjectLimit));
}

#[test]
fn object_limit_takes_precedence_when_both_caps_would_exceed() {
    let mut budget = ReceiveBudget::new(1, 100);
    assert_eq!(budget.check(2, 200), Err(ReceivePause::ObjectLimit));
    assert_eq!(budget.accept(2, 200), Err(ReceivePause::ObjectLimit));
    assert_eq!(budget.remaining_objects(), 1);
    assert_eq!(budget.remaining_bytes(), 100);
}

#[test]
fn byte_limit_pause_leaves_budget_untouched_until_replenished() {
    let mut budget = ReceiveBudget::new(5, 256);
    assert_eq!(budget.accept(1, 300), Err(ReceivePause::ByteLimit));
    assert_eq!(budget.remaining_objects(), 5);
    assert_eq!(budget.remaining_bytes(), 256);

    budget.replenish(2, 100);
    assert_eq!(budget.remaining_objects(), 7);
    assert_eq!(budget.remaining_bytes(), 356);
    assert_eq!(budget.accept(1, 300), Ok(()));
    assert_eq!(budget.remaining_objects(), 6);
    assert_eq!(budget.remaining_bytes(), 56);
}

#[test]
fn replenish_saturates_at_u64_max_without_overflow() {
    let mut budget = ReceiveBudget::new(u64::MAX - 5, u64::MAX - 10);
    budget.replenish(100, 100);
    assert_eq!(budget.remaining_objects(), u64::MAX);
    assert_eq!(budget.remaining_bytes(), u64::MAX);
}

#[test]
fn headroom_metrics_track_pauses_freshness_refusals_and_snapshot_isolation() {
    let mut budget = ReceiveBudget::new(1, 100);
    let mut metrics = ReceiveHeadroomMetrics::new();
    assert!(!metrics.has_recorded_events());
    assert!(!metrics.has_refusals());
    assert_eq!(metrics.total_events(), 0);

    assert_eq!(
        budget.accept_recorded(1, 120, &mut metrics),
        Err(ReceivePause::ByteLimit)
    );
    assert_eq!(
        budget.accept_recorded(2, 50, &mut metrics),
        Err(ReceivePause::ObjectLimit)
    );
    assert_eq!(budget.accept_recorded(1, 80, &mut metrics), Ok(()));

    metrics.record_receive_pause(&ReceivePause::ObjectLimit);
    metrics.record_receive_pause_with_headroom(&ReceivePause::ByteLimit, &budget);

    let never = FreshnessRefusal::NeverConfirmed;
    let stale = FreshnessRefusal::Stale {
        age_secs: 600,
        max_age_secs: 300,
    };
    let future = FreshnessRefusal::ConfirmedInFuture {
        confirmed_at: 2_000,
        now: 1_000,
    };
    let behind = FreshnessRefusal::Behind {
        missing: Vec::new(),
        lagging: Vec::new(),
    };

    metrics.record_freshness_refusal(&never);
    metrics.record_freshness_refusal(&stale);
    metrics.record_freshness_refusal(&future);
    metrics.record_freshness_refusal(&behind);

    assert!(metrics.has_recorded_events());
    assert!(metrics.has_refusals());
    assert_eq!(metrics.receive_pause_count(ReceivePause::ObjectLimit), 2);
    assert_eq!(metrics.receive_pause_count(ReceivePause::ByteLimit), 2);
    assert_eq!(metrics.total_pauses(), 4);
    assert_eq!(metrics.freshness_refusal_count(&never), 1);
    assert_eq!(metrics.freshness_refusal_count(&stale), 1);
    assert_eq!(metrics.freshness_refusal_count(&future), 1);
    assert_eq!(metrics.freshness_refusal_count(&behind), 1);
    assert_eq!(metrics.total_freshness_refusals(), 4);
    assert_eq!(metrics.total_events(), 8);

    let snap = metrics.snapshot();
    metrics.reset();

    assert!(!metrics.has_recorded_events());
    assert!(!metrics.has_refusals());
    assert_eq!(metrics.total_events(), 0);
    assert_eq!(snap.total_pauses(), 4);
    assert_eq!(snap.total_freshness_refusals(), 4);
    assert_eq!(snap.total_events(), 8);
}
