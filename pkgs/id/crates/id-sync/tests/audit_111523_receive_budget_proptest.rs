//! Property-based tests for `id_sync::receive_budget`.
//!
//! Covers atomic `ReceiveBudget` admission, object-before-byte pause
//! precedence, saturating `replenish` at `u64::MAX`, exhaustion predicates,
//! and `ReceiveHeadroomMetrics` accounting across pauses and freshness
//! refusals.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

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
    #[test]
    fn receive_budget_atomic_accept_check_and_precedence(
        max_objects in 0u64..=10_000u64,
        max_bytes in 0u64..=1_000_000u64,
        req_objects in 0u64..=12_000u64,
        req_bytes in 0u64..=1_200_000u64
    ) {
        let mut budget = ReceiveBudget::new(max_objects, max_bytes);
        prop_assert_eq!(budget.remaining_objects(), max_objects);
        prop_assert_eq!(budget.remaining_bytes(), max_bytes);
        prop_assert_eq!(budget.is_exhausted(), max_objects == 0 || max_bytes == 0);

        let expected = if req_objects > max_objects {
            Err(ReceivePause::ObjectLimit)
        } else if req_bytes > max_bytes {
            Err(ReceivePause::ByteLimit)
        } else {
            Ok(())
        };

        prop_assert_eq!(budget.can_accept(req_objects, req_bytes), expected.is_ok());
        prop_assert_eq!(budget.check(req_objects, req_bytes), expected);

        let mut metrics = ReceiveHeadroomMetrics::new();
        let outcome = budget.accept_recorded(req_objects, req_bytes, &mut metrics);
        prop_assert_eq!(outcome, expected);

        match outcome {
            Ok(()) => {
                prop_assert_eq!(budget.remaining_objects(), max_objects - req_objects);
                prop_assert_eq!(budget.remaining_bytes(), max_bytes - req_bytes);
                prop_assert_eq!(metrics.total_events(), 0);
                prop_assert!(!metrics.has_recorded_events());
            }
            Err(pause) => {
                prop_assert_eq!(budget.remaining_objects(), max_objects);
                prop_assert_eq!(budget.remaining_bytes(), max_bytes);
                prop_assert_eq!(metrics.receive_pause_count(pause), 1);
                prop_assert_eq!(metrics.total_pauses(), 1);
                prop_assert!(metrics.has_recorded_events());
                prop_assert_eq!(metrics.has_refusals(), metrics.has_recorded_events());
            }
        }
    }

    #[test]
    fn receive_budget_replenish_saturates_at_u64_max(
        start_obj in any::<u64>(),
        start_bytes in any::<u64>(),
        add_obj in any::<u64>(),
        add_bytes in any::<u64>()
    ) {
        let mut budget = ReceiveBudget::new(start_obj, start_bytes);
        budget.replenish(add_obj, add_bytes);
        prop_assert_eq!(budget.remaining_objects(), start_obj.saturating_add(add_obj));
        prop_assert_eq!(budget.remaining_bytes(), start_bytes.saturating_add(add_bytes));
    }

    #[test]
    fn receive_headroom_metrics_tracks_pauses_and_freshness_refusals(
        pauses in prop::collection::vec(
            prop_oneof![Just(ReceivePause::ObjectLimit), Just(ReceivePause::ByteLimit)],
            0..32
        ),
        refusals in prop::collection::vec(arb_freshness_refusal(), 0..32)
    ) {
        prop_assert_eq!(ReceivePause::ObjectLimit.code(), "object_limit");
        prop_assert_eq!(ReceivePause::ByteLimit.code(), "byte_limit");

        let mut metrics = ReceiveHeadroomMetrics::default();
        for pause in &pauses {
            metrics.record_receive_pause(pause);
        }
        for refusal in &refusals {
            metrics.record_freshness_refusal(refusal);
        }

        let snap = metrics.snapshot();
        prop_assert_eq!(snap, metrics);
        prop_assert_eq!(snap.total_pauses(), u64::try_from(pauses.len()).unwrap());
        prop_assert_eq!(
            snap.total_freshness_refusals(),
            u64::try_from(refusals.len()).unwrap()
        );
        prop_assert_eq!(
            snap.total_events(),
            u64::try_from(pauses.len() + refusals.len()).unwrap()
        );
        prop_assert_eq!(snap.has_recorded_events(), !pauses.is_empty() || !refusals.is_empty());
        prop_assert_eq!(snap.has_refusals(), snap.has_recorded_events());

        metrics.reset();
        prop_assert_eq!(metrics, ReceiveHeadroomMetrics::new());
        prop_assert_eq!(metrics.total_events(), 0);
        prop_assert!(!metrics.has_recorded_events());
    }
}
