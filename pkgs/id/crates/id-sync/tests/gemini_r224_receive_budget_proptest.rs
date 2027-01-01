//! Property-based integration tests for `id_sync::receive_budget`
//! atomic admission accounting, saturating replenishment, conservation laws,
//! and headroom metric counters (Refs #5800).

use id_caps::revocation_freshness::FreshnessRefusal;
use id_sync::receive_budget::{ReceiveBudget, ReceiveHeadroomMetrics, ReceivePause};
use proptest::prelude::*;

proptest! {
    #[test]
    fn receive_budget_accept_is_atomic_and_matches_preflight_check(
        max_objects in 0_u64..10_000,
        max_bytes in 0_u64..100_000,
        req_objects in 0_u64..12_000,
        req_bytes in 0_u64..120_000,
    ) {
        let mut budget = ReceiveBudget::new(max_objects, max_bytes);
        let before = budget;

        let expected = if req_objects > max_objects {
            Err(ReceivePause::ObjectLimit)
        } else if req_bytes > max_bytes {
            Err(ReceivePause::ByteLimit)
        } else {
            Ok(())
        };

        prop_assert_eq!(budget.can_accept(req_objects, req_bytes), expected.is_ok());
        prop_assert_eq!(budget.check(req_objects, req_bytes), expected);
        prop_assert_eq!(budget, before);

        let actual = budget.accept(req_objects, req_bytes);
        prop_assert_eq!(actual, expected);
        if actual.is_ok() {
            prop_assert_eq!(budget.remaining_objects(), max_objects - req_objects);
            prop_assert_eq!(budget.remaining_bytes(), max_bytes - req_bytes);
        } else {
            prop_assert_eq!(budget, before);
        }
    }

    #[test]
    fn receive_budget_replenish_saturates_and_exhausted_predicate_holds(
        max_objects in any::<u64>(),
        max_bytes in any::<u64>(),
        add_objects in any::<u64>(),
        add_bytes in any::<u64>(),
    ) {
        let mut budget = ReceiveBudget::new(max_objects, max_bytes);
        prop_assert_eq!(budget.is_exhausted(), max_objects == 0 || max_bytes == 0);

        budget.replenish(add_objects, add_bytes);
        prop_assert_eq!(budget.remaining_objects(), max_objects.saturating_add(add_objects));
        prop_assert_eq!(budget.remaining_bytes(), max_bytes.saturating_add(add_bytes));
        prop_assert_eq!(
            budget.is_exhausted(),
            budget.remaining_objects() == 0 || budget.remaining_bytes() == 0
        );
    }

    #[test]
    fn receive_budget_multi_unit_conservation_law(
        max_objects in 0_u64..1_000,
        max_bytes in 0_u64..10_000,
        units in prop::collection::vec((0_u64..200, 0_u64..2_000), 0..32),
    ) {
        let mut budget = ReceiveBudget::new(max_objects, max_bytes);
        let mut accepted_objects = 0_u64;
        let mut accepted_bytes = 0_u64;

        for (objs, bytes) in units {
            let snap = budget;
            if budget.accept(objs, bytes).is_ok() {
                accepted_objects += objs;
                accepted_bytes += bytes;
            } else {
                prop_assert_eq!(budget, snap);
            }
        }

        prop_assert_eq!(accepted_objects + budget.remaining_objects(), max_objects);
        prop_assert_eq!(accepted_bytes + budget.remaining_bytes(), max_bytes);
    }

    #[test]
    fn receive_headroom_metrics_tracks_pauses_refusals_and_resets(
        events in prop::collection::vec(0_u8..3, 0..40),
    ) {
        prop_assert_eq!(ReceivePause::ObjectLimit.code(), "object_limit");
        prop_assert_eq!(ReceivePause::ByteLimit.code(), "byte_limit");

        let mut metrics = ReceiveHeadroomMetrics::new();
        let budget = ReceiveBudget::new(10, 100);
        let mut obj_pauses = 0_u64;
        let mut byte_pauses = 0_u64;
        let mut never_confirmed = 0_u64;

        for ev in events {
            match ev {
                0 => {
                    metrics.record_receive_pause(&ReceivePause::ObjectLimit);
                    obj_pauses += 1;
                }
                1 => {
                    metrics.record_receive_pause_with_headroom(&ReceivePause::ByteLimit, &budget);
                    byte_pauses += 1;
                }
                _ => {
                    metrics.record_freshness_refusal(&FreshnessRefusal::NeverConfirmed);
                    never_confirmed += 1;
                }
            }
        }

        prop_assert_eq!(metrics.receive_pause_count(ReceivePause::ObjectLimit), obj_pauses);
        prop_assert_eq!(metrics.receive_pause_count(ReceivePause::ByteLimit), byte_pauses);
        prop_assert_eq!(
            metrics.freshness_refusal_count(&FreshnessRefusal::NeverConfirmed),
            never_confirmed
        );
        prop_assert_eq!(metrics.total_pauses(), obj_pauses + byte_pauses);
        prop_assert_eq!(metrics.total_freshness_refusals(), never_confirmed);
        prop_assert_eq!(metrics.total_events(), obj_pauses + byte_pauses + never_confirmed);
        prop_assert_eq!(metrics.has_recorded_events(), metrics.total_events() > 0);
        prop_assert_eq!(metrics.has_refusals(), metrics.has_recorded_events());
        prop_assert_eq!(metrics.snapshot(), metrics);

        metrics.reset();
        prop_assert_eq!(metrics, ReceiveHeadroomMetrics::new());
        prop_assert_eq!(metrics.total_events(), 0);
        prop_assert!(!metrics.has_recorded_events());
    }
}
