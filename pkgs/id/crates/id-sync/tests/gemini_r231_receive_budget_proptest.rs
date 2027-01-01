//! Property-based tests for `id_sync::receive_budget` (Refs #5800).
//!
//! Covers `ReceiveBudget` preflight/accept atomicity, object-before-byte pause precedence,
//! saturating replenishment, exact-fit exhaustion, and `ReceiveHeadroomMetrics` counter tracking.

use id_sync::receive_budget::{ReceiveBudget, ReceiveHeadroomMetrics, ReceivePause};
use proptest::prelude::*;

proptest! {
    #[test]
    fn budget_check_can_accept_and_accept_are_consistent_and_atomic(
        max_objects in any::<u64>(),
        max_bytes in any::<u64>(),
        req_objects in any::<u64>(),
        req_bytes in any::<u64>(),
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

        let result = budget.accept(req_objects, req_bytes);
        prop_assert_eq!(result, expected);

        match result {
            Ok(()) => {
                prop_assert_eq!(budget.remaining_objects(), max_objects - req_objects);
                prop_assert_eq!(budget.remaining_bytes(), max_bytes - req_bytes);
            }
            Err(_) => {
                prop_assert_eq!(budget.remaining_objects(), max_objects);
                prop_assert_eq!(budget.remaining_bytes(), max_bytes);
            }
        }
    }

    #[test]
    fn budget_replenish_saturates_and_accept_recorded_tracks_metrics(
        max_objects in any::<u64>(),
        max_bytes in any::<u64>(),
        add_objects in any::<u64>(),
        add_bytes in any::<u64>(),
        req_objects in any::<u64>(),
        req_bytes in any::<u64>(),
    ) {
        let mut budget = ReceiveBudget::new(max_objects, max_bytes);
        budget.replenish(add_objects, add_bytes);
        let after_obj = max_objects.saturating_add(add_objects);
        let after_bytes = max_bytes.saturating_add(add_bytes);
        prop_assert_eq!(budget.remaining_objects(), after_obj);
        prop_assert_eq!(budget.remaining_bytes(), after_bytes);

        let mut metrics = ReceiveHeadroomMetrics::new();
        prop_assert!(!metrics.has_recorded_events());
        prop_assert!(!metrics.has_refusals());
        prop_assert_eq!(metrics.total_events(), 0);

        let outcome = budget.accept_recorded(req_objects, req_bytes, &mut metrics);
        match outcome {
            Ok(()) => {
                prop_assert_eq!(metrics.total_pauses(), 0);
                prop_assert_eq!(metrics.total_events(), 0);
                prop_assert!(!metrics.has_recorded_events());
                prop_assert!(!metrics.has_refusals());
            }
            Err(pause) => {
                prop_assert_eq!(metrics.receive_pause_count(pause), 1);
                prop_assert_eq!(metrics.total_pauses(), 1);
                prop_assert_eq!(metrics.total_events(), 1);
                prop_assert!(metrics.has_recorded_events());
                prop_assert!(metrics.has_refusals());
                prop_assert_eq!(metrics.snapshot(), metrics);
            }
        }

        metrics.reset();
        prop_assert_eq!(metrics, ReceiveHeadroomMetrics::new());
        prop_assert_eq!(metrics.total_events(), 0);
    }

    #[test]
    fn budget_exact_fit_drains_to_zero_and_pause_codes_are_stable(
        max_objects in any::<u64>(),
        max_bytes in any::<u64>(),
    ) {
        let mut budget = ReceiveBudget::new(max_objects, max_bytes);
        prop_assert_eq!(budget.accept(max_objects, max_bytes), Ok(()));
        prop_assert_eq!(budget.remaining_objects(), 0);
        prop_assert_eq!(budget.remaining_bytes(), 0);
        prop_assert!(budget.is_exhausted());

        prop_assert_eq!(ReceivePause::ObjectLimit.code(), "object_limit");
        prop_assert_eq!(ReceivePause::ByteLimit.code(), "byte_limit");
    }
}
