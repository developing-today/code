#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Property-based tests for [`id_sync::receive_budget`].

use id_caps::revocation_freshness::FreshnessRefusal;
use id_sync::receive_budget::{ReceiveBudget, ReceiveHeadroomMetrics, ReceivePause};
use proptest::prelude::*;

#[derive(Debug, Clone)]
enum MetricEvent {
    Pause(ReceivePause),
    NeverConfirmed,
    Stale { age_secs: u64, max_age_secs: u64 },
    ConfirmedInFuture { confirmed_at: u64, now: u64 },
    Behind,
    Diverged,
}

fn metric_event_strategy() -> impl Strategy<Value = MetricEvent> {
    prop_oneof![
        Just(MetricEvent::Pause(ReceivePause::ObjectLimit)),
        Just(MetricEvent::Pause(ReceivePause::ByteLimit)),
        Just(MetricEvent::NeverConfirmed),
        (any::<u64>(), any::<u64>()).prop_map(|(age_secs, max_age_secs)| MetricEvent::Stale {
            age_secs,
            max_age_secs,
        }),
        (any::<u64>(), any::<u64>()).prop_map(|(confirmed_at, now)| {
            MetricEvent::ConfirmedInFuture { confirmed_at, now }
        }),
        Just(MetricEvent::Behind),
        Just(MetricEvent::Diverged),
    ]
}

proptest! {
    #[test]
    fn preflight_check_matches_accept_atomicity(
        max_objects in any::<u64>(),
        max_bytes in any::<u64>(),
        req_objects in any::<u64>(),
        req_bytes in any::<u64>(),
    ) {
        let mut budget = ReceiveBudget::new(max_objects, max_bytes);
        let preflight = budget.check(req_objects, req_bytes);
        let can_fit = budget.can_accept(req_objects, req_bytes);
        prop_assert_eq!(preflight.is_ok(), can_fit);
        // Preflight does not mutate headroom.
        prop_assert_eq!(budget.remaining_objects(), max_objects);
        prop_assert_eq!(budget.remaining_bytes(), max_bytes);

        let before = budget;
        let result = budget.accept(req_objects, req_bytes);
        prop_assert_eq!(result, preflight);
        match result {
            Ok(()) => {
                prop_assert_eq!(budget.remaining_objects(), max_objects - req_objects);
                prop_assert_eq!(budget.remaining_bytes(), max_bytes - req_bytes);
                prop_assert_eq!(
                    budget.is_exhausted(),
                    budget.remaining_objects() == 0 || budget.remaining_bytes() == 0
                );
            }
            Err(_) => {
                prop_assert_eq!(budget, before);
            }
        }
    }

    #[test]
    fn object_limit_takes_precedence_over_byte_limit(
        max_objects in 0u64..=(u64::MAX - 1),
        max_bytes in 0u64..=(u64::MAX - 1),
        extra_objects in 1u64..=1000,
        extra_bytes in 1u64..=1000,
    ) {
        let req_objects = max_objects.saturating_add(extra_objects);
        let req_bytes = max_bytes.saturating_add(extra_bytes);
        prop_assume!(req_objects > max_objects && req_bytes > max_bytes);

        let mut budget = ReceiveBudget::new(max_objects, max_bytes);
        let mut metrics = ReceiveHeadroomMetrics::new();
        let before = budget;

        prop_assert_eq!(
            budget.check(req_objects, req_bytes),
            Err(ReceivePause::ObjectLimit)
        );
        prop_assert_eq!(
            budget.accept_recorded(req_objects, req_bytes, &mut metrics),
            Err(ReceivePause::ObjectLimit)
        );
        prop_assert_eq!(budget, before);
        prop_assert_eq!(metrics.receive_pause_count(ReceivePause::ObjectLimit), 1);
        prop_assert_eq!(metrics.receive_pause_count(ReceivePause::ByteLimit), 0);
        prop_assert_eq!(metrics.total_pauses(), 1);
        prop_assert!(metrics.has_recorded_events());
    }

    #[test]
    fn replenish_saturates_without_wraparound(
        init_objects in any::<u64>(),
        init_bytes in any::<u64>(),
        add_objects in any::<u64>(),
        add_bytes in any::<u64>(),
    ) {
        let mut budget = ReceiveBudget::new(init_objects, init_bytes);
        budget.replenish(add_objects, add_bytes);
        prop_assert_eq!(
            budget.remaining_objects(),
            init_objects.saturating_add(add_objects)
        );
        prop_assert_eq!(
            budget.remaining_bytes(),
            init_bytes.saturating_add(add_bytes)
        );
        prop_assert!(budget.remaining_objects() >= init_objects);
        prop_assert!(budget.remaining_bytes() >= init_bytes);
    }

    #[test]
    fn headroom_metrics_counters_and_totals_invariants(
        events in prop::collection::vec(metric_event_strategy(), 0..=64),
    ) {
        let mut metrics = ReceiveHeadroomMetrics::new();
        let mut exp_obj = 0u64;
        let mut exp_byte = 0u64;
        let mut exp_never = 0u64;
        let mut exp_stale = 0u64;
        let mut exp_future = 0u64;
        let mut exp_behind = 0u64;
        let mut exp_diverged = 0u64;

        for ev in events {
            match ev {
                MetricEvent::Pause(p) => {
                    metrics.record_receive_pause(&p);
                    match p {
                        ReceivePause::ObjectLimit => exp_obj += 1,
                        ReceivePause::ByteLimit => exp_byte += 1,
                    }
                }
                MetricEvent::NeverConfirmed => {
                    metrics.record_freshness_refusal(&FreshnessRefusal::NeverConfirmed);
                    exp_never += 1;
                }
                MetricEvent::Stale {
                    age_secs,
                    max_age_secs,
                } => {
                    let r = FreshnessRefusal::Stale {
                        age_secs,
                        max_age_secs,
                    };
                    metrics.record_freshness_refusal(&r);
                    exp_stale += 1;
                }
                MetricEvent::ConfirmedInFuture { confirmed_at, now } => {
                    let r = FreshnessRefusal::ConfirmedInFuture { confirmed_at, now };
                    metrics.record_freshness_refusal(&r);
                    exp_future += 1;
                }
                MetricEvent::Behind => {
                    let r = FreshnessRefusal::Behind {
                        missing: Vec::new(),
                        lagging: Vec::new(),
                    };
                    metrics.record_freshness_refusal(&r);
                    exp_behind += 1;
                }
                MetricEvent::Diverged => {
                    let r = FreshnessRefusal::Diverged { inputs: Vec::new() };
                    metrics.record_freshness_refusal(&r);
                    exp_diverged += 1;
                }
            }
        }

        let snap = metrics.snapshot();
        prop_assert_eq!(snap, metrics);
        prop_assert_eq!(snap.object_limit, exp_obj);
        prop_assert_eq!(snap.byte_limit, exp_byte);
        prop_assert_eq!(snap.policy_view_never_confirmed, exp_never);
        prop_assert_eq!(snap.policy_view_stale, exp_stale);
        prop_assert_eq!(snap.policy_view_confirmed_in_future, exp_future);
        prop_assert_eq!(snap.policy_view_behind_required, exp_behind);
        prop_assert_eq!(snap.policy_view_diverged, exp_diverged);
        prop_assert_eq!(snap.total_pauses(), exp_obj + exp_byte);
        prop_assert_eq!(
            snap.total_freshness_refusals(),
            exp_never + exp_stale + exp_future + exp_behind + exp_diverged
        );
        prop_assert_eq!(
            snap.total_events(),
            snap.total_pauses() + snap.total_freshness_refusals()
        );
        prop_assert_eq!(snap.has_recorded_events(), snap.total_events() > 0);
        prop_assert_eq!(snap.has_refusals(), snap.has_recorded_events());

        metrics.reset();
        prop_assert_eq!(metrics, ReceiveHeadroomMetrics::default());
        prop_assert_eq!(metrics.total_events(), 0);
        prop_assert!(!metrics.has_recorded_events());
    }
}

#[test]
fn exhaustion_and_pause_codes_boundary() {
    assert_eq!(ReceivePause::ObjectLimit.code(), "object_limit");
    assert_eq!(ReceivePause::ByteLimit.code(), "byte_limit");

    assert!(ReceiveBudget::new(0, 0).is_exhausted());
    assert!(ReceiveBudget::new(0, 1).is_exhausted());
    assert!(ReceiveBudget::new(1, 0).is_exhausted());
    assert!(!ReceiveBudget::new(1, 1).is_exhausted());

    let mut max_budget = ReceiveBudget::new(u64::MAX, u64::MAX);
    assert_eq!(max_budget.accept(u64::MAX, u64::MAX), Ok(()));
    assert!(max_budget.is_exhausted());
    assert_eq!(max_budget.accept(0, 0), Ok(()));
    assert_eq!(max_budget.accept(1, 0), Err(ReceivePause::ObjectLimit));
    assert_eq!(max_budget.accept(0, 1), Err(ReceivePause::ByteLimit));
}
