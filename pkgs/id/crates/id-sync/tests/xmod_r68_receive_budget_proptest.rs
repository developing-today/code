//! Property-based audit tests for `id_sync::receive_budget` (Run 68, Refs #4406).
//!
//! Verifies conservation and atomicity of `ReceiveBudget::accept`, strict
//! `ObjectLimit`-before-`ByteLimit` precedence, `check`/`can_accept` agreement,
//! zero-unit and exhaustion semantics, `u64::MAX` non-wraparound, and
//! `ReceiveHeadroomMetrics` saturating accounting across `ReceivePause` and
//! `FreshnessRefusal` events.

use id_caps::revocation_freshness::FreshnessRefusal;
use id_sync::receive_budget::{ReceiveBudget, ReceiveHeadroomMetrics, ReceivePause};
use proptest::prelude::*;

fn arb_freshness_refusal() -> impl Strategy<Value = FreshnessRefusal> {
    prop_oneof![
        Just(FreshnessRefusal::NeverConfirmed),
        (any::<u64>(), any::<u64>()).prop_map(|(age_secs, max_age_secs)| {
            FreshnessRefusal::Stale {
                age_secs,
                max_age_secs,
            }
        }),
        (any::<u64>(), any::<u64>()).prop_map(|(confirmed_at, now)| {
            FreshnessRefusal::ConfirmedInFuture { confirmed_at, now }
        }),
        Just(FreshnessRefusal::Behind {
            missing: Vec::new(),
            lagging: Vec::new(),
        }),
        Just(FreshnessRefusal::Diverged { inputs: Vec::new() }),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(128))]

    #[test]
    fn prop_accept_conservation_atomicity_and_precedence(
        max_objects in 0u64..=10_000u64,
        max_bytes in 0u64..=1_000_000u64,
        units in proptest::collection::vec((0u64..=5_000u64, 0u64..=500_000u64), 1..=48),
    ) {
        let mut budget = ReceiveBudget::new(max_objects, max_bytes);
        let mut spent_objects = 0u64;
        let mut spent_bytes = 0u64;

        for (objects, bytes) in units {
            let before = budget;
            let preflight = budget.check(objects, bytes);
            let can_fit = budget.can_accept(objects, bytes);
            prop_assert_eq!(can_fit, preflight.is_ok());

            let outcome = budget.accept(objects, bytes);
            prop_assert_eq!(outcome, preflight);

            match outcome {
                Ok(()) => {
                    spent_objects += objects;
                    spent_bytes += bytes;
                    prop_assert_eq!(budget.remaining_objects() + spent_objects, max_objects);
                    prop_assert_eq!(budget.remaining_bytes() + spent_bytes, max_bytes);
                }
                Err(pause) => {
                    prop_assert_eq!(budget, before);
                    if objects > before.remaining_objects() {
                        prop_assert_eq!(pause, ReceivePause::ObjectLimit);
                    } else {
                        prop_assert_eq!(pause, ReceivePause::ByteLimit);
                    }
                }
            }

            prop_assert_eq!(
                budget.is_exhausted(),
                budget.remaining_objects() == 0 || budget.remaining_bytes() == 0
            );
        }
    }

    #[test]
    fn prop_zero_unit_always_accepted_without_mutating_headroom(
        max_objects in any::<u64>(),
        max_bytes in any::<u64>(),
    ) {
        let mut budget = ReceiveBudget::new(max_objects, max_bytes);
        let before = budget;
        prop_assert!(budget.can_accept(0, 0));
        prop_assert_eq!(budget.check(0, 0), Ok(()));
        prop_assert_eq!(budget.accept(0, 0), Ok(()));
        prop_assert_eq!(budget, before);
    }

    #[test]
    fn prop_high_u64_caps_never_wrap_around(
        obj_slack in 0u64..=100u64,
        byte_slack in 0u64..=100u64,
        extra_obj in 1u64..=100u64,
        extra_bytes in 1u64..=100u64,
    ) {
        let cap_obj = u64::MAX - obj_slack;
        let cap_bytes = u64::MAX - byte_slack;
        let mut budget = ReceiveBudget::new(cap_obj, cap_bytes);

        prop_assert_eq!(budget.accept(cap_obj, cap_bytes), Ok(()));
        prop_assert_eq!(budget.remaining_objects(), 0);
        prop_assert_eq!(budget.remaining_bytes(), 0);
        prop_assert!(budget.is_exhausted());

        prop_assert_eq!(budget.accept(extra_obj, 0), Err(ReceivePause::ObjectLimit));
        prop_assert_eq!(budget.accept(0, extra_bytes), Err(ReceivePause::ByteLimit));
        prop_assert_eq!(budget.accept(u64::MAX, u64::MAX), Err(ReceivePause::ObjectLimit));
        prop_assert_eq!(budget.remaining_objects(), 0);
        prop_assert_eq!(budget.remaining_bytes(), 0);
    }

    #[test]
    fn prop_accept_recorded_and_metrics_accounting(
        max_objects in 0u64..=500u64,
        max_bytes in 0u64..=5_000u64,
        units in proptest::collection::vec((0u64..=300u64, 0u64..=3_000u64), 1..=32),
        refusals in proptest::collection::vec(arb_freshness_refusal(), 0..=32),
    ) {
        let mut budget = ReceiveBudget::new(max_objects, max_bytes);
        let mut metrics = ReceiveHeadroomMetrics::new();
        let mut expected_obj_pauses = 0u64;
        let mut expected_byte_pauses = 0u64;

        for (objects, bytes) in units {
            if let Err(pause) = budget.accept_recorded(objects, bytes, &mut metrics) {
                match pause {
                    ReceivePause::ObjectLimit => {
                        expected_obj_pauses += 1;
                        prop_assert_eq!(pause.code(), "object_limit");
                    }
                    ReceivePause::ByteLimit => {
                        expected_byte_pauses += 1;
                        prop_assert_eq!(pause.code(), "byte_limit");
                    }
                }
            }
        }

        for refusal in &refusals {
            metrics.record_freshness_refusal(refusal);
        }

        let snap = metrics.snapshot();
        prop_assert_eq!(snap, metrics);
        prop_assert_eq!(snap.receive_pause_count(ReceivePause::ObjectLimit), expected_obj_pauses);
        prop_assert_eq!(snap.receive_pause_count(ReceivePause::ByteLimit), expected_byte_pauses);
        prop_assert_eq!(snap.total_pauses(), expected_obj_pauses + expected_byte_pauses);
        prop_assert_eq!(snap.total_freshness_refusals(), refusals.len() as u64);
        prop_assert_eq!(
            snap.total_events(),
            expected_obj_pauses + expected_byte_pauses + (refusals.len() as u64)
        );
        prop_assert_eq!(snap.has_recorded_events(), snap.total_events() > 0);

        metrics.reset();
        prop_assert_eq!(metrics, ReceiveHeadroomMetrics::new());
        prop_assert!(!metrics.has_recorded_events());
    }

    #[test]
    fn prop_metrics_saturate_at_u64_max(refusal in arb_freshness_refusal()) {
        let mut metrics = ReceiveHeadroomMetrics {
            object_limit: u64::MAX,
            byte_limit: u64::MAX,
            policy_view_never_confirmed: u64::MAX,
            policy_view_stale: u64::MAX,
            policy_view_confirmed_in_future: u64::MAX,
            policy_view_behind_required: u64::MAX,
            policy_view_diverged: u64::MAX,
        };
        metrics.record_receive_pause(&ReceivePause::ObjectLimit);
        metrics.record_receive_pause(&ReceivePause::ByteLimit);
        metrics.record_freshness_refusal(&refusal);

        prop_assert_eq!(metrics.object_limit, u64::MAX);
        prop_assert_eq!(metrics.byte_limit, u64::MAX);
        prop_assert_eq!(metrics.total_pauses(), u64::MAX);
        prop_assert_eq!(metrics.total_freshness_refusals(), u64::MAX);
        prop_assert_eq!(metrics.total_events(), u64::MAX);
        prop_assert!(metrics.has_recorded_events());
    }
}
