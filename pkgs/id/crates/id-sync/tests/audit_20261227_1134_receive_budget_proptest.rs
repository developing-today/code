//! Property-based tests for `id_sync::receive_budget` (#4406, #25105).
//!
//! Covers `ReceiveBudget` preflight/accept equivalence, object-before-byte
//! pause precedence, atomic rejection, sequential conservation, exact-fit
//! exhaustion, saturating replenishment, and `ReceiveHeadroomMetrics` totals.

use id_sync::receive_budget::{ReceiveBudget, ReceiveHeadroomMetrics, ReceivePause};
use proptest::prelude::*;

proptest! {
    #[test]
    fn preflight_check_matches_can_accept_and_accept_is_atomic(
        max_objects in any::<u64>(),
        max_bytes in any::<u64>(),
        req_objects in any::<u64>(),
        req_bytes in any::<u64>(),
    ) {
        let mut budget = ReceiveBudget::new(max_objects, max_bytes);
        let expected = if req_objects > max_objects {
            Err(ReceivePause::ObjectLimit)
        } else if req_bytes > max_bytes {
            Err(ReceivePause::ByteLimit)
        } else {
            Ok(())
        };

        prop_assert_eq!(budget.check(req_objects, req_bytes), expected);
        prop_assert_eq!(budget.can_accept(req_objects, req_bytes), expected.is_ok());

        let result = budget.accept(req_objects, req_bytes);
        prop_assert_eq!(result, expected);

        if expected.is_ok() {
            prop_assert_eq!(budget.remaining_objects(), max_objects - req_objects);
            prop_assert_eq!(budget.remaining_bytes(), max_bytes - req_bytes);
        } else {
            // Denied units leave the budget completely unchanged.
            prop_assert_eq!(budget.remaining_objects(), max_objects);
            prop_assert_eq!(budget.remaining_bytes(), max_bytes);
        }
        prop_assert_eq!(
            budget.is_exhausted(),
            budget.remaining_objects() == 0 || budget.remaining_bytes() == 0
        );
    }

    #[test]
    fn sequential_charges_conserve_budget_and_exact_fit_exhausts(
        max_objects in 0_u64..=10_000,
        max_bytes in 0_u64..=1_000_000,
        units in prop::collection::vec((0_u64..=2_500, 0_u64..=250_000), 0..=24),
    ) {
        let mut budget = ReceiveBudget::new(max_objects, max_bytes);
        let mut accepted_objects = 0_u64;
        let mut accepted_bytes = 0_u64;

        for (objs, bytes) in units {
            let before = budget;
            if budget.accept(objs, bytes).is_ok() {
                accepted_objects = accepted_objects.saturating_add(objs);
                accepted_bytes = accepted_bytes.saturating_add(bytes);
            } else {
                prop_assert_eq!(budget, before);
            }
            prop_assert_eq!(
                budget.remaining_objects().saturating_add(accepted_objects),
                max_objects
            );
            prop_assert_eq!(
                budget.remaining_bytes().saturating_add(accepted_bytes),
                max_bytes
            );
        }

        // Charging the exact remaining headroom always succeeds and exhausts the budget.
        let rem_obj = budget.remaining_objects();
        let rem_bytes = budget.remaining_bytes();
        prop_assert_eq!(budget.accept(rem_obj, rem_bytes), Ok(()));
        prop_assert_eq!(budget.remaining_objects(), 0);
        prop_assert_eq!(budget.remaining_bytes(), 0);
        prop_assert!(budget.is_exhausted());
    }

    #[test]
    fn replenish_uses_saturating_addition_at_u64_max(
        init_objects in any::<u64>(),
        init_bytes in any::<u64>(),
        add_objects in any::<u64>(),
        add_bytes in any::<u64>(),
    ) {
        let mut budget = ReceiveBudget::new(init_objects, init_bytes);
        budget.replenish(add_objects, add_bytes);
        prop_assert_eq!(budget.remaining_objects(), init_objects.saturating_add(add_objects));
        prop_assert_eq!(budget.remaining_bytes(), init_bytes.saturating_add(add_bytes));
    }

    #[test]
    fn accept_recorded_tracks_pause_metrics_and_reset_clears_all(
        max_objects in 0_u64..=500,
        max_bytes in 0_u64..=50_000,
        units in prop::collection::vec((0_u64..=200, 0_u64..=20_000), 1..=20),
    ) {
        let mut budget = ReceiveBudget::new(max_objects, max_bytes);
        let mut metrics = ReceiveHeadroomMetrics::new();
        let mut expected_obj_pauses = 0_u64;
        let mut expected_byte_pauses = 0_u64;

        prop_assert_eq!(ReceivePause::ObjectLimit.code(), "object_limit");
        prop_assert_eq!(ReceivePause::ByteLimit.code(), "byte_limit");
        prop_assert!(!metrics.has_recorded_events());
        prop_assert!(!metrics.has_refusals());

        for (objs, bytes) in units {
            match budget.accept_recorded(objs, bytes, &mut metrics) {
                Ok(()) => {}
                Err(ReceivePause::ObjectLimit) => {
                    expected_obj_pauses = expected_obj_pauses.saturating_add(1);
                }
                Err(ReceivePause::ByteLimit) => {
                    expected_byte_pauses = expected_byte_pauses.saturating_add(1);
                }
            }
        }

        let total = expected_obj_pauses.saturating_add(expected_byte_pauses);
        prop_assert_eq!(metrics.object_limit, expected_obj_pauses);
        prop_assert_eq!(metrics.byte_limit, expected_byte_pauses);
        prop_assert_eq!(
            metrics.receive_pause_count(ReceivePause::ObjectLimit),
            expected_obj_pauses
        );
        prop_assert_eq!(
            metrics.receive_pause_count(ReceivePause::ByteLimit),
            expected_byte_pauses
        );
        prop_assert_eq!(metrics.total_pauses(), total);
        prop_assert_eq!(metrics.total_freshness_refusals(), 0);
        prop_assert_eq!(metrics.total_events(), total);
        prop_assert_eq!(metrics.has_recorded_events(), total > 0);
        prop_assert_eq!(metrics.has_refusals(), total > 0);
        prop_assert_eq!(metrics.snapshot(), metrics);

        metrics.reset();
        prop_assert_eq!(metrics, ReceiveHeadroomMetrics::new());
        prop_assert_eq!(metrics.total_events(), 0);
        prop_assert!(!metrics.has_recorded_events());
    }
}
